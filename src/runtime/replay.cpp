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
    : core_(core), rate_(rate), channels_(channels), lanes_(sidechain ? channels * 2 : channels), plan_(plan), cost_(std::max(plan.cost, 1e-9)),
      reach_(core.knobs.reach()), supply_(rate, channels, lanes_, core.knobs.size()), goals_(static_cast<std::size_t>(core.knobs.size())),
      past_(goals_.size()), cabinet_(std::make_unique<Cabinet>()), visits_(4096), fadeLength_(std::max(1, static_cast<int>(rate * kFadeSeconds))) {
    measure();
    if (usable_) history_ = std::make_unique<History>(need_ + need_ / 4 + 16, lanes_, core.knobs.size());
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

// 製品の今の設定で、何格子前まで見れば、今の音を作り直せるか
int Replay::needed() const {
    const double seconds = core_.memory();
    if (!(seconds < kLongest)) return kTooFar;
    return reach_ + static_cast<int>(std::ceil(std::max(0.0, seconds) * rate_ / kGrid)) + (core_.latency() + kGrid - 1) / kGrid + 2 + kProof;
}

// 製品の設定が変わったかもしれない。見る長さを決め直す。設定で短くなっても、しばらくは長いほうに合わせておく。
// 長かったときの音がまだ残っているし、また長くなったとき、その間の古い音を読む製品もあるため（ディレイなど）
void Replay::measure() {
    const int now = needed();
    if (now >= need_) {
        if (now > need_ && !chain_.marked()) {  // 古い格子は、もう外してしまった
            thin_ = short_ = true;
            if (open_) moment(n_).whole = false;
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
void Replay::learn(double secondsPerGrid) { cost_ += (secondsPerGrid - cost_) * (secondsPerGrid < cost_ ? 0.25 : 0.05); }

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

void Replay::stop() {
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

Moment& Replay::moment(std::int64_t n) const { return history_->moments[static_cast<std::size_t>(indexOf(n))]; }

const Change* Replay::changesOf(const Moment& m) const { return &history_->changes[static_cast<std::size_t>(m.changes % history_->changeSize)]; }

void Replay::turn() {
    if (open_) {
        open_ = false;
        if (!sealed_) {  // 途中で切れた
            seal();
            if (source_ == Source::Core) record();
            else if (source_ == Source::Tape && !follow()) stray();
        }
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

// つまみの変化を置く場所を空ける
void Replay::makeRoom(int changes) {
    const std::uint64_t size = history_->changeSize, count = static_cast<std::uint64_t>(changes);
    if (changed_ % size + count > size) changed_ += size - changed_ % size;  // 1 格子の分は、続けて置く
    while (oldest_ < n_ && changed_ + count - moment(oldest_).changes > size) {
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
            past_[i] = goals_[i] = core_.knobs.goal(static_cast<int>(i));
            targets_ += printOfGoal(i, goals_[i]);
        }
        if (marked_) chain_.start(mix(targets_ ^ kSalt[2], kSalt[3]));
        else chain_.start();
        thin_ = !marked_;
    }
    makeRoom(count);

    Moment& m = moment(n_);
    m.before = chain_.stamp();
    m.whole = !thin_;
    m.grid = grid;
    m.transport = t;
    m.from = m.to = static_cast<std::uint8_t>(from);
    m.sideOn = false;
    m.changes = changed_;
    m.changeCount = count;
    for (int k = 0; k < count; ++k) {
        const Change& c = core_.inbox.data()[k];
        const auto knob = static_cast<std::size_t>(c.knob);
        history_->changes[static_cast<std::size_t>(changed_++ % history_->changeSize)] = c;
        targets_ += printOfGoal(knob, c.goal) - printOfGoal(knob, goals_[knob]);
        goals_[knob] = c.goal;
    }
    if (count > 0) core_.inbox.clear();
    open_ = true;
    sealed_ = false;
    if (grid != kNowhere && placeOf(grid) != place_) visit(placeOf(grid));
}

std::uint64_t Replay::printOf(const Moment& m, int index) const {
    std::uint64_t h = targets_ ^ kSalt[4];
    const Change* c = changesOf(m);
    for (int k = 0; k < m.changeCount; ++k, ++c)
        h = mix(h ^ rounded(c->goal, 4294967296.0), (static_cast<std::uint64_t>(c->knob) * 2 + c->jump) * kSalt[2] + kSalt[3]) ^
            mix(rounded(c->moved, 4294967296.0) ^ kSalt[0], rounded(c->length, 1024.0) ^ kSalt[1]);
    if (core_.asked()) {  // 曲の位置で音が変わる製品
        const Transport& t = m.transport;
        h = mix(h ^ rounded(t.beat, 1048576.0), rounded(t.bar, 1048576.0) ^ kSalt[1]);
        h = mix(h ^ rounded(t.tempo, 1048576.0), static_cast<std::uint64_t>(t.numerator * 512 + t.denominator * 2 + t.playing) ^ kSalt[2]);
    }
    if (m.from != 0 || m.to != kGrid) h = mix(h ^ static_cast<std::uint64_t>(m.from * 64 + m.to), kSalt[3]);
    for (int c2 = 0; c2 < (m.sideOn ? lanes_ : channels_); ++c2) h = detail::printOf(history_->lane(index, c2) + m.from, m.to - m.from, h);
    return h;
}

// 格子の中身が全部そろった。指紋を作り、もう影響しない古い格子を外す
void Replay::seal() {
    Moment& m = moment(n_);
    m.print = printOf(m, index_);
    chain_.add(m.print);
    sealed_ = true;
    found_ = source_ == Source::Tape ? exact(m) : Slot{};
    trim();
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
    const Moment& m = moment(oldest_);
    chain_.drop(m.print);
    const Change* c = changesOf(m);
    for (int k = 0; k < m.changeCount; ++k, ++c) past_[static_cast<std::size_t>(c->knob)] = c->goal;
    ++oldest_;
}

// ---- 覚えた音 ---------------------------------------------------------------

// 覚えた道の続き。同じところから枝分かれしていれば、前に通ったほうを選ぶ
Replay::Slot Replay::find(const Trail& t) const {
    if (t.grid == kNowhere || t.grid == kRest) return {};
    Slot s{nullptr, seatOf(t.grid)};
    cabinet_->each(placeOf(t.grid), [&](Reel& r) {
        if (!(r.before[s.at] == t.stamp)) return;
        if (s.reel == nullptr || r.id == t.id || (s.reel->id != t.id && r.used > s.reel->used)) s.reel = &r;
    });
    return s;
}

Replay::Slot Replay::exact(const Moment& m) const {
    if (m.grid == kNowhere || !m.whole) return {};
    Slot s{nullptr, seatOf(m.grid)};
    cabinet_->each(placeOf(m.grid), [&](Reel& r) {
        if (r.before[s.at] == m.before && r.print[s.at] == m.print) s.reel = &r;
    });
    return s;
}

// 前は途中で切れた格子を、今度は切れずに進んでいる。同じところから始まって、end まで音があるもの
Replay::Slot Replay::longer(const Slot& s, int end) const {
    Slot best;
    cabinet_->each(s.reel->place, [&](Reel& r) {
        if (r.before[s.at] == s.reel->before[s.at] && r.from[s.at] == s.from() && r.to[s.at] >= end && (!best || r.used > best.reel->used)) best = {&r, s.at};
    });
    return best;
}

Replay::Slot Replay::any(std::int64_t grid) const {
    if (grid == kNowhere) return {};
    Slot s{nullptr, seatOf(grid)};
    cabinet_->each(placeOf(grid), [&](Reel& r) {
        if (!r.before[s.at].empty() && (s.reel == nullptr || r.used > s.reel->used)) s.reel = &r;
    });
    return s;
}

void Replay::visit(std::int64_t place) {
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
Reel* Replay::blank(std::int64_t place) {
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

Replay::Slot Replay::store(const Moment& m, const Stamp& after, const float (*sound)[kGrid]) {
    Slot s{nullptr, seatOf(m.grid)};
    cabinet_->each(placeOf(m.grid), [&](Reel& r) {
        if (r.before[s.at].empty() && (s.reel == nullptr || r.used > s.reel->used)) s.reel = &r;
    });
    if (s.reel == nullptr) s.reel = blank(placeOf(m.grid));
    if (s.reel == nullptr) return {};
    s.reel->before[s.at] = m.before;
    s.reel->print[s.at] = m.print;
    s.reel->after[s.at] = after;
    s.reel->tail[s.at] = static_cast<float>(core_.tail());
    s.lead(m.grid + 1, s.reel->id);
    s.reel->from[s.at] = m.from;
    s.reel->to[s.at] = m.to;
    write(s, m, sound);
    return s;
}

void Replay::write(const Slot& s, const Moment& m, const float (*sound)[kGrid]) {
    for (int c = 0; c < channels_; ++c) {
        float* to = s.reel->at(c, s.at);
        std::memcpy(to, sound[c], sizeof(float) * kGrid);
        silence(to, m.from);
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
    if (foreseen && ahead_ > 0) --ahead_;
    else scoutFrom(s);
}

bool Replay::near(const Slot& s, const Moment& m, const float (*sound)[kGrid], float tolerance) const {
    float most = 0.0f, peak = 1.0f;
    for (int c = 0; c < channels_; ++c) {
        const float* kept = s.reel->at(c, s.at);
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
    if (t.grid == kRest || (s.reel->before[s.at] == park_.before && s.reel->print[s.at] == park_.print)) return true;
    if (s.to() == kGrid) return t.grid == s.grid() + 1 || find({s.grid() + 1, t.stamp, 0});
    return static_cast<bool>(longer(s, kGrid));
}

// この先を、前に通った道に沿って少しずつ調べる。道が長く続いていると分かるまでは、計算をやめない
void Replay::scout(int steps) {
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

bool Replay::head(int from, std::int64_t grid, const Transport& t) {
    if (!active_) {
        const bool moved = core_.knobs.advance(core_.inbox.data(), core_.inbox.size());
        core_.inbox.clear();
        core_.control();
        measure();
        return moved;
    }
    open(from, grid, t, core_.inbox.size());
    const Moment& m = moment(n_);
    if (source_ == Source::Core && leap(from)) source_ = Source::Tape;
    bool moved = false;
    if (!chasing_) {
        moved = core_.knobs.advance(changesOf(m), m.changeCount);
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
    sideOn = sideOn && lanes_ > channels_;
    if (active_) {
        moment(n_).sideOn = sideOn;
        moment(n_).to = static_cast<std::uint8_t>(from);
    }
    if (from == 0) return;
    for (int c = 0; c < channels_; ++c) {
        silence(in(c), from);
        if (sideOn) silence(side(c), from);
    }
    float* out[kMaxChannels] = {fresh_[0], fresh_[1]};
    compute(index_, out, 0, from, sideOn);
}

// i 番目の置き場の音を、製品に通す
void Replay::compute(int i, float* const* out, int from, int frames, bool sideOn) {
    const float* input[kMaxChannels] = {};
    const float* sides[kMaxChannels] = {};
    for (int c = 0; c < channels_; ++c) {
        input[c] = (history_ ? history_->lane(i, c) : spare_[c]) + from;
        if (sideOn) sides[c] = (history_ ? history_->lane(i, channels_ + c) : spare_[channels_ + c]) + from;
    }
    core_.process(input, sideOn ? sides : nullptr, out, from, frames);
}

void Replay::process(float* const* out, int from, int frames, bool sideOn) {
    sideOn = sideOn && lanes_ > channels_;
    if (!active_) {
        compute(index_, out, from, frames, sideOn);
        if (on_ && core_.wrote()) stop();
        return;
    }
    Moment& m = moment(n_);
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
                std::copy(parked.reel->at(c, parked.at) + m.from, parked.reel->at(c, parked.at) + to, fresh_[c] + m.from);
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
    compute(index_, rest, from, end - from, m.sideOn);
    if (timed) learn(since(start));
    if (on_ && core_.wrote()) {  // つまみを自分で動かす製品は、呼ばないと動きが変わる
        stop();
        return;
    }
    if (m.whole)
        for (int c = 0; c < channels_; ++c) std::copy_n(rest[c], end - from, fresh_[c] + from);
    if (fade_ > 0) blend(rest, from, end - from);
    if (last) record();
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
void Replay::record() {
    const Moment& m = moment(n_);
    if (!on_ || !m.whole || m.grid == kNowhere) {
        last_ = {};
        agree_ = 0;
        return;
    }
    Slot s = exact(m);
    if (!s) {
        agree_ = 0;
        s = store(m, chain_.stamp(), fresh_);
    } else if (near(s, m, fresh_, kSame)) {
        ++agree_;
        strange_ = std::max(0, strange_ - 1);
    } else {  // 入力と設定だけでは決まらない音（揺れ、乱数）
        agree_ = 0;
        write(s, m, fresh_);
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
    park();
}

// 製品は、今の格子の終わりにいる。ここに停める
void Replay::park() {
    const Moment& m = moment(n_);
    park_ = {m.before, chain_.stamp(), m.print, m.to};
}

// 製品を停めた所が、今の格子の from から end までの間にあれば、そこまでの音
Replay::Slot Replay::parkedIn(int from, int end) const {
    if (chasing_ || park_.before.empty() || park_.to < from || park_.to >= end) return {};
    Moment m = moment(n_);
    if (!m.whole || park_.to <= m.from || !(m.before == park_.before)) return {};
    m.to = static_cast<std::uint8_t>(park_.to);
    m.print = printOf(m, index_);
    return m.print == park_.print ? exact(m) : Slot{};
}

// 繰り返しの終わりから始まりへ飛んだとき。飛んだ先も覚えていれば、製品をここに停めて、すぐ覚えた音に移る。
// 次にここへ来て、飛ばずに進むことになったら、停めた所から続きを計算する
bool Replay::leap(int from) {
    const Moment& m = moment(n_);
    if (agree_ < kProof || fade_ > 0 || !on_ || !m.whole || !last_) return false;
    if (m.grid == last_.grid() + 1 && last_.to() == kGrid) return false;
    const Slot s = find({m.grid, m.before, last_.trail().id});
    if (!s || s.from() != from) return false;
    const Moment& before = moment(n_ - 1);
    park_ = {before.before, m.before, before.print, before.to};
    scoutFrom(s);
    scout(near_ + 64);
    if (endless_ || ahead_ > near_ + 32) return true;
    park_ = {};
    return false;
}

// 停めておいた所から、続きを計算する
void Replay::resume() {
    source_ = Source::Core;
    park_ = {};
    agree_ = 0;
}

void Replay::play(const Slot& s, float* const* out, int from, int frames) const {
    for (int c = 0; c < channels_; ++c) {
        if (s) std::memcpy(out[c], s.reel->at(c, s.at) + from, sizeof(float) * static_cast<std::size_t>(frames));
        else silence(out[c], frames);
    }
}

// 覚えた道から外れた。追いつくまでは、前の音を続ける
void Replay::stray() {
    source_ = Source::Old;
    played_ = false;
    old_ = slot_;
    trail_ = old_ ? old_.trail() : last_ ? last_.trail() : Trail{};
    if (!old_) followOld();
    last_ = {};
    if (!chasing_) startChase();
}

// 間に鳴らす音：前の道の続き。曲の別の所へ飛んだなら、そこで覚えた別の音
void Replay::followOld() {
    const std::int64_t grid = moment(n_).grid;
    Slot s = find(trail_);
    if (!s || s.grid() != grid)
        if (const Slot other = any(grid)) s = other;
    old_ = s;
    if (!s) return;
    trail_ = s.trail();
    cabinet_->touch(s.reel, n_);
}

void Replay::startChase() {
    core_.reset();
    core_.knobs.settle(past_.data());
    park_ = {};
    at_ = oldest_;
    sound_ = std::max(oldest_, n_ - work() + 1);
    right_ = thin_ ? INT64_MAX : chain_.marked() && sound_ == oldest_ ? oldest_ : sound_ + work() - kProof;
    chasing_ = true;
    doubt_ = short_ = false;
}

void Replay::chase(bool now) {
    for (; at_ < n_ && at_ < sound_; ++at_) {  // 古いところは、つまみだけを進める
        const Moment& m = moment(at_);
        core_.knobs.advance(changesOf(m), m.changeCount);
        core_.place(m.transport);
        core_.control();
        measure();
    }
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
    core_.knobs.advance(changesOf(m), m.changeCount);
    core_.place(m.transport);
    core_.control();
    float* out[kMaxChannels] = {fresh_[0] + m.from, fresh_[1] + m.from};
    compute(indexOf(n), out, m.from, m.to - m.from, m.sideOn);
    measure();
    if (n < right_ || !m.whole || short_ || m.grid == kNowhere) return;
    if (const Slot s = exact(m)) doubt_ = doubt_ || !near(s, m, fresh_, kClose);
    else if (moment(n + 1).whole) store(m, moment(n + 1).before, fresh_);
}

// 1 つ前の格子の終わりまで追いついた。ここから先は、計算した音にする
void Replay::arrive(int from) {
    const Moment& m = moment(n_);
    core_.knobs.advance(changesOf(m), m.changeCount);
    core_.place(m.transport);
    core_.control();
    if (from > m.from) {
        float* out[kMaxChannels] = {fresh_[0] + m.from, fresh_[1] + m.from};
        compute(index_, out, m.from, from - m.from, m.sideOn);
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

void Replay::blend(float* const* out, int from, int frames) {
    const float step = 1.0f / static_cast<float>(fadeLength_);
    for (int c = 0; c < channels_; ++c) {
        const float* old = old_ ? old_.reel->at(c, old_.at) + from : nullptr;
        for (int i = 0; i < std::min(frames, fade_); ++i) {
            const float before = old != nullptr ? old[i] : 0.0f;
            out[c][i] += (before - out[c][i]) * static_cast<float>(fade_ - i) * step;
        }
    }
    fade_ = std::max(0, fade_ - frames);
    if (fade_ == 0) old_ = {};
}

}  // namespace volund::detail
