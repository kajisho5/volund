#include "runtime/replay.hpp"
#include "runtime/samples.hpp"
#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstring>

namespace volund::detail {

namespace {
constexpr int kProof = 8;         // 何格子続けて音が合えば、覚えた音を信用するか
constexpr int kStrange = 4096;    // 指紋は同じなのに音が違う格子が、これだけたまったら使うのをやめる
constexpr double kLongest = 30.0;      // memory() がこの秒数より長い製品には使わない
constexpr double kShare = 0.3;         // 追いつく計算に使ってよい、音の長さに対する割合
constexpr double kFadeSeconds = 0.005;
constexpr double kHoldSeconds = 10.0;  // 見る長さを短くするまでに待つ時間
constexpr double kPromise = 0.020, kLongPromise = 0.200;  // 変えてから、新しい音に移り終わるまで。後のほうは memory() が 1 秒を超える製品
constexpr float kSame = 1e-6f;   // 覚えた音と同じとみなす差（−120 dB）
constexpr float kClose = 1e-5f;  // memory() の秒数が足りているとみなす差（−100 dB）

using Clock = std::chrono::steady_clock;
double since(Clock::time_point t) { return std::chrono::duration<double>(Clock::now() - t).count(); }

std::int64_t placeOf(std::int64_t grid) { return grid >= 0 ? grid / kReel : -((-grid + kReel - 1) / kReel); }
int seatOf(std::int64_t grid) { return static_cast<int>(grid - placeOf(grid) * kReel); }

// 計算の端数で指紋が変わらないように、細かい桁を落とす
std::uint64_t rounded(double v, double scale) { return static_cast<std::uint64_t>(std::llround(v * scale)); }
std::uint64_t printOfGoal(std::size_t knob, double goal) { return mix(rounded(goal, 4294967296.0) ^ kSalt[0], (knob + 1) * kSalt[1]); }
}  // namespace

// ---- 始まりと終わり ---------------------------------------------------------

Replay::Replay(Core& core, double rate, int channels, bool sidechain, const ReplayPlan& plan)
    : core_(core), rate_(rate), channels_(channels), laneCount_(sidechain ? channels * 2 : channels), plan_(plan), cost_(std::max(plan.cost, 1e-9)),
      reach_(core.knobs.reach()), supply_(rate, channels, laneCount_, core.knobs.size()), goals_(static_cast<std::size_t>(core.knobs.size())),
      before_(goals_.size()), then_(goals_.size()), cabinet_(std::make_unique<Cabinet>()), visits_(4096), fadeLength_(std::max(1, static_cast<int>(rate * kFadeSeconds))) {
    measure();
    if (usable_) history_ = std::make_unique<History>(need_ + need_ / 4 + 16, laneCount_, core.knobs.size());
    if (!plan_.direct) {
        keeper_ = Warehouse::open();
        keeper_->join(supply_);
    }
    beginBlock(kGrid);
    restart();
}

Replay::~Replay() {
    if (keeper_) keeper_->leave(supply_);
}

// 音の記憶が seconds 秒、遅延が latency のとき、何格子前まで見れば、今の音を作り直せるか
int Replay::needed(double seconds, int latency) const {
    if (!(seconds < kLongest)) return kTooFar;
    return reach_ + static_cast<int>(std::ceil(std::max(0.0, seconds) * rate_ / kGrid)) + (latency + kGrid - 1) / kGrid + 2 + kProof;
}

// 製品の設定が変わったかもしれない。見る長さを決め直す。設定で短くなっても、しばらくは長いほうに合わせておく。
// 長かったときの音がまだ残っているし、また長くなったとき、その間の古い音を読む製品もあるため（ディレイなど）
void Replay::measure() {
    const double seconds = core_.memory();
    const int latency = core_.latency();
    if (!(seconds == seconds_ && latency == latency_)) asks_ = needed(seconds_ = seconds, latency_ = latency);
    const int now = asks_;
    if (now >= need_) {
        if (now > need_ && !chain_.marked()) {  // 古い格子は、もう外してしまった
            thin_ = short_ = true;
            if (open_) now_.whole = false;
        }
        need_ = now;
        recent_ = calm_ = 0;
    } else {
        recent_ = std::max(recent_, now);
        if (++calm_ > std::max(need_, static_cast<int>(kHoldSeconds * rate_ / kGrid))) {
            need_ = recent_;
            recent_ = calm_ = 0;
        }
    }
    usable_ = need_ < kTooFar;
    if (!usable_ || plan_.use == ReplayPlan::Use::Always) return;
    const double promise = work() * kGrid <= rate_ * 1.0 ? kPromise : kLongPromise;
    usable_ = work() * cost_ / kShare + kFadeSeconds <= promise;
}

// 1 格子の計算にかかった時間。ほかの仕事に割り込まれて長く見えることがあるので、短いほうを信じる
VOLUND_APART void Replay::learn(double secondsPerGrid) { cost_ += (secondsPerGrid - cost_) * (secondsPerGrid < cost_ ? 0.25 : 0.05); }

bool Replay::ready() {
    if (!on_ || !usable_) return false;
    if (history_ && history_->size >= need_ + 4) return true;
    supply_.askHistory(need_ + need_ / 4 + 16);
    if (plan_.direct) supply_.serve(supply_.quota());
    return false;
}

void Replay::restart() {
    source_ = Source::Core;
    chasing_ = doubt_ = endless_ = open_ = false;
    fade_ = agree_ = ahead_ = 0;
    last_ = slot_ = found_ = old_ = {};
    trail_ = {};
    park_ = {};
    begins_ = true;
    marked_ = core_.knobs.arrived();
    need_ = 0;  // 前の音はもう関係ないので、今の設定の長さから始める
    measure();
    active_ = ready();
}

void Replay::leave(bool rests) {
    if (!active_) return;
    if (rests && last_) last_.lead(kRest, 0);
    if (chasing_) core_.knobs.settle(goals_.data());
    source_ = Source::Core;
    chasing_ = open_ = false;
    fade_ = 0;
    last_ = {};
}

VOLUND_APART void Replay::stop() {
    on_ = false;
    supply_.askReels(false);
    if (chasing_ || source_ != Source::Core) {  // 製品は過去にいるので、空の状態から続ける
        core_.reset();
        core_.knobs.settle(goals_.data());
        source_ = Source::Core;
        chasing_ = false;
        fade_ = 0;
    }
    if (fade_ == 0) active_ = open_ = false;
}

int Replay::pace() const {
    if (plan_.pace > 0) return plan_.pace;
    return static_cast<int>(std::min(4096.0, std::max(2.0, kShare * kGrid / rate_ / cost_)));
}

void Replay::beginBlock(std::uint32_t frames) {
    const int grids = static_cast<int>(std::min<std::uint32_t>((frames + kGrid - 1) / kGrid, 4096)), p = pace();
    allow_ = p * std::max(1, grids);
    budget_ = kShare * frames / rate_;
    near_ = work() / std::max(1, p - 1) + 2 * grids + kProof;
}

// ---- 過ぎた格子 -------------------------------------------------------------

int Replay::indexOf(std::int64_t n) const {
    const int i = index_ - static_cast<int>(n_ - n);
    return i < 0 ? i + history_->size : i;
}

void Replay::turn() {
    if (open_) {
        open_ = false;
        if (!sealed_) {  // 途中で切れた
            seal();
            const float* const sound[kMaxChannels] = {fresh_[0], fresh_[1]};
            if (source_ == Source::Core) record(sound);
            else if (source_ == Source::Tape && !follow()) stray();
        }
        if (source_ != Source::Core) keep();
        ++n_;
        index_ = index_ + 1 == history_->size ? 0 : index_ + 1;
    }
    if (active_ && source_ == Source::Core && fade_ == 0 && (!on_ || !usable_ || history_->size < need_ + 4)) active_ = false;
    if (active_) return;
    if (on_ && usable_) {
        if (History* h = supply_.history()) {
            if (history_) supply_.giveBack(history_.release());
            history_.reset(h);
            index_ = 0;
        }
        if (ready()) {  // 途中からなので、範囲がたまるまでは覚えない
            active_ = begins_ = true;
            marked_ = false;
            last_ = {};
        }
    } else if (!on_ && cabinet_->size() > 0 && supply_.canReturn()) {
        Reel* r = cabinet_->oldest();
        cabinet_->take(r);
        supply_.giveBack(r);
    }
}

// 製品を停めている間に届いたものは、追いつくときに使うので、取っておく
void Replay::keep() {
    const std::size_t bytes = sizeof(float) * kGrid * static_cast<std::size_t>(laneCount_);
    history_->moments[static_cast<std::size_t>(index_)] = now_;
    std::memcpy(history_->lanesOf(index_), lanes_, bytes);
    const int next = index_ + 1 == history_->size ? 0 : index_ + 1;
    fetch(&history_->moments[static_cast<std::size_t>(next)], sizeof(Moment));
    fetch(history_->lanesOf(next), bytes);
}

// つまみの変化を置く場所を空ける
VOLUND_APART void Replay::makeRoom(std::uint32_t changes) {
    const std::uint32_t size = history_->changeSize, at = changed_ % size;
    if (at + changes > size) changed_ += size - at;  // 1 格子の分は、続けて置く
    while (oldest_ < n_ && changed_ + changes - past(oldest_).changes > size) {
        if (source_ != Source::Core) {
            if (!chasing_) startChase();
            chase(true);
        }
        drop();
        thin_ = true;
    }
}

void Replay::open(int from, std::int64_t grid, const Transport& t, int count) {
    if (begins_) {
        begins_ = false;
        oldest_ = n_;
        targets_ = 0;
        for (std::size_t i = 0; i < goals_.size(); ++i) {
            before_[i] = goals_[i] = core_.knobs.goal(static_cast<int>(i));
            targets_ += printOfGoal(i, goals_[i]);
        }
        if (marked_) chain_.start(mix(targets_ ^ kSalt[2], kSalt[3]));
        else chain_.start();
        thin_ = !marked_;
    }
    const auto begin = [this] { now_.before = chain_.stamp(), now_.whole = !thin_; };
    begin();
    if (count > 0) makeRoom(static_cast<std::uint32_t>(count)), begin();
    now_.grid = grid;
    now_.transport = t;
    now_.from = now_.to = static_cast<std::uint8_t>(from);
    now_.sideOn = false;
    now_.past = {0, changed_, static_cast<std::uint32_t>(count)};
    for (int k = 0; k < count; ++k) {
        const Change& c = core_.inbox.data()[k];
        const auto knob = static_cast<std::size_t>(c.knob);
        history_->changes[changed_++ % history_->changeSize] = c;
        targets_ += printOfGoal(knob, c.goal) - printOfGoal(knob, goals_[knob]);
        goals_[knob] = c.goal;
    }
    if (count > 0) core_.inbox.clear();
    open_ = true;
    sealed_ = false;
    if (grid != kNowhere && placeOf(grid) != place_) visit(placeOf(grid));
}

std::uint64_t Replay::printOf(const Moment& m) const {
    std::uint64_t h = targets_ ^ kSalt[4];
    const Change* c = changesOf(m.past);
    for (std::uint32_t k = 0; k < m.past.count; ++k, ++c)
        h = mix(h ^ rounded(c->goal, 4294967296.0), (static_cast<std::uint64_t>(c->knob) * 2 + c->jump) * kSalt[2] + kSalt[3]) ^
            mix(rounded(c->moved, 4294967296.0) ^ kSalt[0], rounded(c->length, 1024.0) ^ kSalt[1]);
    if (core_.asked()) {  // 曲の位置で音が変わる製品
        const Transport& t = m.transport;
        h = mix(h ^ rounded(t.beat, 1048576.0), rounded(t.bar, 1048576.0) ^ kSalt[1]);
        h = mix(h ^ rounded(t.tempo, 1048576.0), static_cast<std::uint64_t>(t.numerator * 512 + t.denominator * 2 + t.playing) ^ kSalt[2]);
    }
    if (m.from != 0 || m.to != kGrid) h = mix(h ^ static_cast<std::uint64_t>(m.from * 64 + m.to), kSalt[3]);
    for (int lane = 0; lane < (m.sideOn ? laneCount_ : channels_); ++lane) h = detail::printOf(lanes_[lane] + m.from, m.to - m.from, h);
    return h;
}

// 格子の中身が全部そろった。指紋を作り、もう影響しない古い格子を外す
void Replay::seal() {
    now_.past.print = printOf(now_);
    past(n_) = now_.past;
    chain_.add(now_.past.print);
    sealed_ = true;
    if (source_ != Source::Tape) found_ = {};
    else found_ = slot_ && slot_.note().print == now_.past.print ? slot_ : exact(now_);
    trim();
    here_ = {now_.before, chain_.stamp(), now_.past.print, n_, now_.to};
}

void Replay::trim() {
    while (window() > need_) drop();
    if (window() >= history_->size - 1) {
        drop();
        thin_ = true;
    } else if (window() >= need_) {
        thin_ = false;
    }
}

void Replay::drop() {
    const Past& p = past(oldest_++);
    chain_.drop(p.print);
    const Change* c = changesOf(p);
    for (std::uint32_t k = 0; k < p.count; ++k, ++c) before_[static_cast<std::size_t>(c->knob)] = c->goal;
}

// つまみを、n 番目の格子に入る前の状態に戻す
void Replay::rewind(std::int64_t n) {
    const std::int64_t from = std::max(oldest_, n - std::max(1, reach_));  // これより前の動きは、値に影響しない
    std::copy(before_.begin(), before_.end(), then_.begin());
    for (std::int64_t k = oldest_; k < from; ++k) {
        const Past& p = past(k);
        const Change* c = changesOf(p);
        for (std::uint32_t i = 0; i < p.count; ++i, ++c) then_[static_cast<std::size_t>(c->knob)] = c->goal;
    }
    core_.knobs.settle(then_.data());
    for (std::int64_t k = from; k < n; ++k) core_.knobs.advance(changesOf(past(k)), static_cast<int>(past(k).count));
}

// ---- 覚えた音 ---------------------------------------------------------------

// 覚えた道の続き。同じところから枝分かれしていれば、前に通ったほうを選ぶ
Replay::Slot Replay::find(const Trail& t) const {
    if (t.grid == kNowhere || t.grid == kRest) return {};
    Slot s{nullptr, seatOf(t.grid)};
    cabinet_->each(placeOf(t.grid), [&](Reel& r) {
        if (!(r.notes[s.at].before == t.stamp)) return;
        if (s.reel == nullptr || r.id == t.id || (s.reel->id != t.id && r.used > s.reel->used)) s.reel = &r;
    });
    return s;
}

// 同じものが届いたときに覚えたもの。room を渡すと、なかったときに新しく書ける所を入れて返す
Replay::Slot Replay::exact(const Moment& m, Slot* room) const {
    if (m.grid == kNowhere || !m.whole) return {};
    Slot s{nullptr, seatOf(m.grid)}, empty = s;
    cabinet_->each(placeOf(m.grid), [&](Reel& r) {
        const Note& note = r.notes[s.at];
        if (note.before == m.before && note.print == m.past.print) s.reel = &r;
        else if (note.before.empty() && (!empty || r.used > empty.reel->used)) empty.reel = &r;
    });
    if (room != nullptr) *room = empty;
    return s;
}

// 前は途中で切れた格子を、今度は切れずに進んでいる。同じところから始まって、end まで音があるもの
Replay::Slot Replay::longer(const Slot& s, int end) const {
    Slot best;
    cabinet_->each(s.reel->place, [&](Reel& r) {
        const Note& note = r.notes[s.at];
        if (note.before == s.note().before && note.from == s.from() && note.to >= end && (!best || r.used > best.reel->used)) best = {&r, s.at};
    });
    return best;
}

Replay::Slot Replay::any(std::int64_t grid) const {
    if (grid == kNowhere) return {};
    Slot s{nullptr, seatOf(grid)};
    cabinet_->each(placeOf(grid), [&](Reel& r) {
        if (!r.notes[s.at].before.empty() && (s.reel == nullptr || r.used > s.reel->used)) s.reel = &r;
    });
    return s;
}

VOLUND_APART void Replay::visit(std::int64_t place) {
    place_ = place;
    Visit& v = visits_[static_cast<std::size_t>(place) % visits_.size()];
    since_ = v.place == place ? n_ - v.time : -1;
    v = {place, n_};
}

void Replay::forget(const Reel* r) {
    for (Slot* s : {&last_, &slot_, &found_, &old_})
        if (s->reel == r) *s = {};
}

// 新しい 1 巻き。もらえなければ nullptr
VOLUND_APART Reel* Replay::blank(std::int64_t place) {
    supply_.askReels(true);
    if (plan_.direct) supply_.serve(plan_.reels > 0 ? plan_.reels : 4096);
    const int quota = supply_.quota();
    while (cabinet_->size() > quota && supply_.canReturn()) {
        Reel* old = cabinet_->oldest();
        forget(old);
        cabinet_->take(old);
        supply_.giveBack(old);
    }
    int ways = 0;
    Reel* r = nullptr;
    cabinet_->each(place, [&](Reel& x) {
        ++ways;
        if (r == nullptr || x.used < r->used) r = &x;
    });
    if (ways < Cabinet::kWays) {
        if (cabinet_->full(place)) {
            r = cabinet_->oldestAt(place);
        } else if (cabinet_->size() < quota) {
            r = supply_.reel();
        } else {
            // 同じ所を回っていて全部は入りきらないなら、次に使うのがいちばん遠いのは、この場所。先に覚えた分を残す
            r = cabinet_->oldest();
            if (r != nullptr && since_ >= 0 && n_ - r->used < since_) r = nullptr;
        }
    }
    if (r == nullptr) return nullptr;
    if (r->place != kNowhere) {
        forget(r);
        cabinet_->take(r);
    }
    cabinet_->put(r, place, n_);
    return r;
}

// room は、exact() が返した所
Replay::Slot Replay::store(Slot room, const Moment& m, const Stamp& after, const float* const* sound) {
    if (!room) room = {blank(placeOf(m.grid)), seatOf(m.grid)};
    if (!room) return {};
    Note& note = room.note();
    note.before = m.before;
    note.after = after;
    note.print = m.past.print;
    note.next = m.grid + 1;
    note.nextId = room.reel->id;
    note.tail = static_cast<float>(core_.tail());
    note.from = m.from;
    note.to = m.to;
    write(room, m, sound);
    return room;
}

void Replay::write(const Slot& s, const Moment& m, const float* const* sound) {
    for (int c = 0; c < channels_; ++c) {
        float* to = s.reel->at(c, s.at);
        if (m.from == 0 && m.to == kGrid) {
            std::memcpy(to, sound[c], sizeof(float) * kGrid);
            continue;
        }
        silence(to, m.from);
        std::copy(sound[c] + m.from, sound[c] + m.to, to + m.from);
        silence(to + m.to, kGrid - m.to);
    }
}

// この格子を通った。見通していた道のとおりなら、残りが 1 つ減る。違う道に来たら、見通し直す
void Replay::use(const Slot& s) {
    bool foreseen = false;
    if (last_) {
        const Trail t = last_.trail();
        foreseen = t.grid == s.grid() && t.id == s.reel->id;
        last_.lead(s.grid(), s.reel->id);
    }
    cabinet_->touch(s.reel, n_);
    last_ = s;
    if (s.at + 1 < kReel) {  // 次の格子でも、この巻きを使うはず
        fetch(&s.reel->notes[s.at + 1], sizeof(Note));
        fetch(s.reel->at(0, s.at + 1), sizeof(float) * kGrid * static_cast<std::size_t>(channels_));
    }
    if (foreseen && ahead_ > 0) --ahead_;
    else scoutFrom(s);
}

bool Replay::near(const Slot& s, const Moment& m, const float* const* sound, float tolerance) const {
    float most = 0.0f, peak = 1.0f;
    for (int c = 0; c < channels_; ++c) {
        const float* kept = s.sound(c);
        for (int i = m.from; i < m.to; ++i) {
            most = std::max(most, std::fabs(sound[c][i] - kept[i]));
            peak = std::max(peak, std::fabs(kept[i]));
        }
    }
    return most <= tolerance * peak;
}

// 前はここから別の所へ飛んだとして、今度はまっすぐ進んでも、続きの音を出せるか
bool Replay::covered(const Slot& s) const {
    const Trail t = s.trail();
    if (t.grid == kRest || (s.note().before == park_.before && s.note().print == park_.print)) return true;
    if (s.to() == kGrid) return t.grid == s.grid() + 1 || find({s.grid() + 1, t.stamp, 0});
    return static_cast<bool>(longer(s, kGrid));
}

// この先を、前に通った道に沿って少しずつ調べる。道が長く続いていると分かるまでは、計算をやめない
VOLUND_APART void Replay::scout(int steps) {
    const int far = 2 * (work() + near_) + kProof;
    while (steps-- > 0 && !endless_ && ahead_ < far) {
        if (scout_.grid == kRest) {
            endless_ = true;
            return;
        }
        const Slot s = find(scout_);
        if (!s || !covered(s)) return;
        scout_ = s.trail();
        ++ahead_;
    }
}

void Replay::scoutFrom(const Slot& s) {
    scout_ = s.trail();
    ahead_ = 0;
    endless_ = false;
}

// ---- 音の流れ ---------------------------------------------------------------

VOLUND_MERGED bool Replay::head(int from, std::int64_t grid, const Transport& t) {
    if (!active_) {
        const bool moved = core_.knobs.advance(core_.inbox.data(), core_.inbox.size());
        core_.inbox.clear();
        core_.control();
        measure();
        return moved;
    }
    open(from, grid, t, core_.inbox.size());
    const Moment& m = now_;
    if (source_ == Source::Core && leap(from)) source_ = Source::Tape;
    bool moved = false;
    if (!chasing_) {
        moved = core_.knobs.advance(changesOf(m.past), static_cast<int>(m.past.count));
        if (source_ == Source::Core) {  // 覚えた音を返している間は、製品を呼ばない
            core_.control();
            measure();
        }
    }
    if (source_ == Source::Tape) {
        slot_ = m.whole ? find({grid, m.before, last_ ? last_.trail().id : 0}) : Slot{};
        if (slot_ && slot_.from() != from) slot_ = {};
        if (slot_) {
            if (!chasing_ && !endless_ && ahead_ <= near_) scout(near_ + 1 - ahead_);
            if (!chasing_ && !endless_ && ahead_ <= near_) startChase();  // 覚えた道がもうすぐ終わる。音が続いているうちに、先に追いつく
        } else if (!chasing_ && m.whole && !park_.after.empty() && m.before == park_.after) {
            resume();
            core_.control();
            measure();
            moved = true;
        } else {
            stray();
        }
    } else if (source_ == Source::Old || fade_ > 0) {
        followOld();
    }
    if (chasing_) {
        chase(false);
        if (at_ == n_) arrive(from);
    }
    if (chasing_) return source_ == Source::Tape;
    moved = moved || told_;
    told_ = false;
    return moved;
}

void Replay::wake(int from, std::int64_t grid, const Transport& t, bool sideOn) {
    if (active_) open(0, grid, t, 0);  // この格子の間に届いたつまみの変化は、次の格子で効かせる
    core_.control();
    sideOn = sideOn && laneCount_ > channels_;
    if (active_) {
        now_.sideOn = sideOn;
        now_.to = static_cast<std::uint8_t>(from);
    }
    if (from == 0) return;
    for (int c = 0; c < channels_; ++c) {
        silence(in(c), from);
        if (sideOn) silence(side(c), from);
    }
    float* out[kMaxChannels] = {fresh_[0], fresh_[1]};
    compute(lanes_[0], out, 0, from, sideOn);
}

// 1 格子に届いた音を、製品に通す
void Replay::compute(const float* lanes, float* const* out, int from, int frames, bool sideOn) {
    const float* input[kMaxChannels] = {};
    const float* sides[kMaxChannels] = {};
    for (int c = 0; c < channels_; ++c) {
        input[c] = lanes + c * kGrid + from;
        if (sideOn) sides[c] = lanes + (channels_ + c) * kGrid + from;
    }
    core_.process(input, sideOn ? sides : nullptr, out, from, frames);
}

VOLUND_MERGED void Replay::process(float* const* out, int from, int frames, bool sideOn) {
    sideOn = sideOn && laneCount_ > channels_;
    if (!active_) {
        compute(lanes_[0], out, from, frames, sideOn);
        if (on_ && core_.wrote()) stop();
        return;
    }
    Moment& m = now_;
    if (m.to == m.from) m.sideOn = sideOn;  // サイドチェーンのつなぎ方は、格子ごとに決める
    else if (m.sideOn && !sideOn)
        for (int c = 0; c < channels_; ++c) silence(side(c) + from, frames);
    const int end = from + frames;
    const bool last = end == kGrid;
    m.to = static_cast<std::uint8_t>(end);
    if (last) seal();

    float* rest[kMaxChannels] = {out[0], channels_ > 1 ? out[1] : nullptr};
    if (source_ == Source::Tape) {
        // 格子の中身が全部そろっていれば、確かめてから返す。途中なら先に返し、そろったときに確かめる
        if (!last && slot_ && slot_.to() < end)
            if (const Slot s = longer(slot_, end)) slot_ = s;
        if (last ? follow() : slot_ && slot_.to() >= end) {
            play(last ? last_ : slot_, out, from, frames);
            return;
        }
        if (const Slot parked = parkedIn(from, end)) {  // 停めた所までは覚えた音で、その先を計算する
            const int to = parked.to();
            play(parked, out, from, to - from);
            for (int c = 0; c < channels_; ++c) {
                std::copy(parked.sound(c) + m.from, parked.sound(c) + to, fresh_[c] + m.from);
                rest[c] += to - from;
            }
            from = to;
            resume();
        } else {
            stray();
            chase(false);
            if (at_ == n_) arrive(from);
        }
    }
    if (source_ == Source::Old) {
        play(old_, out, from, frames);
        played_ = true;
        return;
    }
    const bool timed = last && from == 0 && plan_.pace == 0 && timed_++ % 64 == 0;
    const Clock::time_point start = timed ? Clock::now() : Clock::time_point{};
    compute(lanes_[0], rest, from, end - from, m.sideOn);
    if (timed) learn(since(start));
    if (on_ && core_.wrote()) {  // つまみを自分で動かす製品は、呼ばないと動きが変わる
        stop();
        return;
    }
    if (last && from == 0 && fade_ == 0) {  // 1 格子をひと続きに計算した
        record(rest);
        return;
    }
    if (m.whole)
        for (int c = 0; c < channels_; ++c) std::copy_n(rest[c], end - from, fresh_[c] + from);
    if (fade_ > 0) blend(rest, from, end - from);
    const float* const sound[kMaxChannels] = {fresh_[0], fresh_[1]};
    if (last) record(sound);
}

// 届いたものが、覚えた道と合っているか
bool Replay::follow() {
    if (!found_) return false;
    ++spared_;
    use(found_);
    scout(32);
    return true;
}

// 計算した 1 格子を覚える。前に覚えたものと続けて合い、その先も長く続いていれば、計算をやめて覚えた音に移る
void Replay::record(const float* const* sound) {
    const Moment& m = now_;
    if (!on_ || !m.whole || m.grid == kNowhere) {
        last_ = {};
        agree_ = 0;
        return;
    }
    Slot room, s = exact(m, &room);
    if (!s) {
        agree_ = 0;
        s = store(room, m, here_.after, sound);
    } else if (near(s, m, sound, kSame)) {
        ++agree_;
        strange_ = std::max(0, strange_ - 1);
    } else {  // 入力と設定だけでは決まらない音（揺れ、乱数）
        agree_ = 0;
        write(s, m, sound);
        if (++strange_ > kStrange) {
            stop();
            return;
        }
    }
    if (!s) {
        last_ = {};
        return;
    }
    use(s);
    if (agree_ < kProof) return;
    scout(32);
    if (fade_ > 0 || (!endless_ && ahead_ < 2 * (work() + near_) + kProof)) return;
    source_ = Source::Tape;
    park_ = here_;
}

// 製品を停めた所が、今の格子の from から end までの間にあれば、そこまでの音
VOLUND_APART Replay::Slot Replay::parkedIn(int from, int end) const {
    if (chasing_ || park_.before.empty() || park_.to < from || park_.to >= end) return {};
    Moment m = now_;
    if (!m.whole || park_.to <= m.from || !(m.before == park_.before)) return {};
    m.to = static_cast<std::uint8_t>(park_.to);
    m.past.print = printOf(m);
    return m.past.print == park_.print ? exact(m) : Slot{};
}

// 繰り返しの終わりから始まりへ飛んだとき。飛んだ先も覚えていれば、製品をここに停めて、すぐ覚えた音に移る。
// 次にここへ来て、飛ばずに進むことになったら、停めた所から続きを計算する
bool Replay::leap(int from) {
    const Moment& m = now_;
    if (agree_ < kProof || fade_ > 0 || !on_ || !m.whole || !last_) return false;
    if (m.grid == last_.grid() + 1 && last_.to() == kGrid) return false;
    const Slot s = find({m.grid, m.before, last_.trail().id});
    if (!s || s.from() != from) return false;
    park_ = here_;
    scoutFrom(s);
    scout(near_ + 64);
    if (endless_ || ahead_ > near_ + 32) return true;
    park_ = {};
    return false;
}

// 停めておいた所から、続きを計算する
VOLUND_APART void Replay::resume() {
    source_ = Source::Core;
    park_ = {};
    agree_ = 0;
}

void Replay::play(const Slot& s, float* const* out, int from, int frames) const {
    for (int c = 0; c < channels_; ++c) {
        if (s) std::memcpy(out[c], s.sound(c) + from, sizeof(float) * static_cast<std::size_t>(frames));
        else silence(out[c], frames);
    }
}

// 覚えた道から外れた。追いつくまでは、前の音を続ける
VOLUND_APART void Replay::stray() {
    source_ = Source::Old;
    played_ = false;
    old_ = slot_;
    trail_ = old_ ? old_.trail() : last_ ? last_.trail() : Trail{};
    if (!old_) followOld();
    last_ = {};
    if (!chasing_) startChase();
}

// 間に鳴らす音：前の道の続き。曲の別の所へ飛んだなら、そこで覚えた別の音
VOLUND_APART void Replay::followOld() {
    const std::int64_t grid = now_.grid;
    Slot s = find(trail_);
    if (!s || s.grid() != grid)
        if (const Slot other = any(grid)) s = other;
    old_ = s;
    if (!s) return;
    trail_ = s.trail();
    cabinet_->touch(s.reel, n_);
}

// 製品を停めた所の続きを計算するか、空の状態から直前の音を計算し直すか、近いほうを選ぶ
VOLUND_APART void Replay::startChase() {
    at_ = park_.n + 1;
    if (n_ - at_ < work()) {  // 続きなら、ずっと計算していたときと同じ音になる
        right_ = at_;
        rewind(at_);
    } else {
        at_ = n_ - work() + 1;
        right_ = thin_ ? INT64_MAX : at_ + work() - kProof;
        core_.reset();
        rewind(at_);
        core_.knobs.tellAll(true);
    }
    park_ = {};
    chasing_ = true;
    doubt_ = short_ = false;
}

VOLUND_APART void Replay::chase(bool now) {
    if (plan_.pace > 0) {
        for (; at_ < n_ && (now || allow_ > 0); --allow_) again(at_++);
        return;
    }
    if (at_ == n_) return;
    const auto start = Clock::now();
    const std::int64_t first = at_;
    while (at_ < n_) {
        again(at_++);
        if (!now && (at_ - first) % 4 == 0 && since(start) >= budget_) break;
    }
    const double spent = since(start);
    budget_ -= spent;
    if (at_ - first >= kProof) learn(spent / static_cast<double>(at_ - first));
}

// 過ぎた 1 格子を、もう一度計算する
void Replay::again(std::int64_t n) {
    const Moment& m = moment(n);
    core_.knobs.advance(changesOf(m.past), static_cast<int>(m.past.count));
    core_.place(m.transport);
    core_.control();
    float* out[kMaxChannels] = {fresh_[0] + m.from, fresh_[1] + m.from};
    compute(history_->lanesOf(indexOf(n)), out, m.from, m.to - m.from, m.sideOn);
    measure();
    if (n < right_ || !m.whole || short_ || m.grid == kNowhere) return;
    const float* const sound[kMaxChannels] = {fresh_[0], fresh_[1]};
    Slot room;
    if (const Slot s = exact(m, &room)) doubt_ = doubt_ || !near(s, m, sound, kClose);
    else if (moment(n + 1).whole) store(room, m, moment(n + 1).before, sound);
}

// 1 つ前の格子の終わりまで追いついた。ここから先は、計算した音にする
VOLUND_APART void Replay::arrive(int from) {
    const Moment& m = now_;
    core_.knobs.advance(changesOf(m.past), static_cast<int>(m.past.count));
    core_.place(m.transport);
    core_.control();
    if (from > m.from) {
        float* out[kMaxChannels] = {fresh_[0] + m.from, fresh_[1] + m.from};
        compute(lanes_[0], out, m.from, from - m.from, m.sideOn);
    }
    fade_ = source_ == Source::Old && played_ ? fadeLength_ : 0;
    if (source_ == Source::Tape) {
        agree_ = kProof;  // 追いつきながら、覚えた音と合うことを確かめてある
    } else {
        agree_ = 0;
        last_ = {};
    }
    source_ = Source::Core;
    chasing_ = false;
    told_ = true;
    measure();
    if (doubt_) {
        misled_ = true;
        stop();
    } else if (core_.wrote()) {
        stop();
    }
}

VOLUND_APART void Replay::blend(float* const* out, int from, int frames) {
    const float step = 1.0f / static_cast<float>(fadeLength_);
    for (int c = 0; c < channels_; ++c) {
        const float* old = old_ ? old_.sound(c) + from : nullptr;
        for (int i = 0; i < std::min(frames, fade_); ++i) {
            const float before = old != nullptr ? old[i] : 0.0f;
            out[c][i] += (before - out[c][i]) * static_cast<float>(fade_ - i) * step;
        }
    }
    fade_ = std::max(0, fade_ - frames);
    if (fade_ == 0) old_ = {};
}

}  // namespace volund::detail
