#include "runtime/engine.hpp"
#include "runtime/samples.hpp"
#include <algorithm>
#include <climits>
#include <cmath>
#include <stdexcept>

namespace volund::detail {

namespace {
constexpr double kForever = 3600.0;  // これより長い残響は「ずっと続く」
constexpr std::int64_t kFarthest = std::int64_t{1} << 60;  // 曲の位置として、ありえない大きさ
constexpr double kFarBeat = 1.0e9;                         // 同じく、拍で
constexpr double kLongestLatency = 10.0;                   // 秒
constexpr double kNearBar = 1.0e-6;                        // 計算の誤差で、小節の頭のわずかに手前になることがある（拍）

int inGrid(std::int64_t sample) {  // 曲の頭から数えた格子の、何番目か
    const auto r = static_cast<int>(sample % kGrid);
    return r < 0 ? r + kGrid : r;
}
}  // namespace

Engine::Engine(const PluginInfo& info, EffectBase& fx) : core_(fx), sidechain_(info.sidechain), canReplay_(info.replay) {
    for (int i = 0; i < info.paramCount; ++i) {
        const ParamInfo& p = info.params[i];
        if (p.slot < 0) {
            homes_.push_back({&sharedInbox_, shared_.size()});
            sharedInbox_.add(p);
            shared_.add(p, *frame_.bind(p.id));
        } else {
            homes_.push_back({&core_.inbox, core_.knobs.size()});
            params_.push_back(i);
            core_.add(p, *Access::slot(Access::params(fx), p.slot));
        }
    }
    goals_.resize(homes_.size());
}

void Engine::jump(const double* hostValues) {
    for (std::size_t i = 0; i < homes_.size(); ++i) homes_[i].inbox->jump(homes_[i].at, hostValues[i]);
}

bool Engine::nextWrite(int& param, double& hostValue) {
    int knob = 0;
    if (!core_.nextWrite(knob, hostValue)) return false;
    param = params_[static_cast<std::size_t>(knob)];
    return true;
}

// ---- 始まり -----------------------------------------------------------------

void Engine::prepare(double rate, int channels, bool offline, const double* hostValues) {
    rate_ = rate;
    channels_ = channels;
    beatsPerSample_ = 0.0;
    transport_ = {};
    jump(hostValues);
    core_.knobs.prepare(rate);
    shared_.prepare(rate);
    settle();
    replay_.reset();
    for (int c = 0; c < kMaxChannels; ++c) now_[c] = in_[c], sideNow_[c] = side_[c];
    for (int c = channels; c < kMaxChannels; ++c)
        for (float* x : {in_[c], side_[c]}) std::fill_n(x, kGrid, unused_);
    core_.prepare(rate, channels, offline);
    if (core_.latency() > rate * kLongestLatency) throw std::length_error("latency() が 10 秒を超えている");
    frame_.prepare(rate, channels, core_.latency());
    const bool worth = plan_.use == ReplayPlan::Use::Always || (plan_.use == ReplayPlan::Use::WhenHeavy && plan_.cost >= Replay::kWorth);
    if (canReplay_ && !offline && worth) replay_ = std::make_unique<Replay>(core_, rate, channels, sidechain_, plan_);
    reset();
}

// 届いた変化も、つなぐ途中の動きも、今すぐ目標の値にする
void Engine::settle() {
    const auto all = [this](Inbox& inbox, Knobs& knobs) {
        for (int i = 0; i < knobs.size(); ++i) goals_[static_cast<std::size_t>(i)] = inbox.wanted(i);
        knobs.settle(goals_.data());
        inbox.clear();
    };
    all(core_.inbox, core_.knobs);
    all(sharedInbox_, shared_);
}

void Engine::reset() {
    settle();
    core_.reset();
    if (replay_ != nullptr) replay_->restart();
    frame_.reset();
    phase_ = quiet_ = 0;
    gridQuiet_ = trusted_ = true;
    cut_ = placed_ = broken_ = false;
    state_ = frame_.resting() ? State::Bypassed : State::Running;
    readTail();
}

void Engine::readTail() {
    tailTempo_ = transport_.tempo;
    const double t = replay_ != nullptr ? replay_->tail() : core_.tail();
    tail_.store(t >= 0.0 ? t : 0.0, std::memory_order_relaxed);  // NaN も 0 にする
}

// ---- 曲の位置 ---------------------------------------------------------------

// 再生している間、格子は曲の頭から数える。同じ所を何度再生しても、同じ区切りで計算するため。
// 位置が飛んだら、そこで新しい格子を始める
void Engine::place(const Place& p) {
    // ホストが変な値を渡しても、製品には届けない
    const auto finite = [](double v) { return std::fabs(v) < kFarBeat ? v : 0.0; };
    const auto sane = [](int v) { return v >= 1 && v <= 64; };
    const Transport& t = p.transport;
    transport_.playing = t.playing;
    transport_.tempo = t.tempo >= 1.0 && t.tempo <= 1000.0 ? t.tempo : 0.0;
    transport_.beat = finite(t.beat);
    transport_.bar = finite(t.bar);
    const bool meter = sane(t.numerator) && sane(t.denominator);
    transport_.numerator = meter ? t.numerator : 4;
    transport_.denominator = meter ? t.denominator : 4;
    beatsPerSample_ = t.playing ? transport_.tempo / 60.0 / rate_ : 0.0;
    bar_ = p.hasBar && t.playing ? 4.0 * transport_.numerator / transport_.denominator : 2.0 * kFarBeat;

    if (!t.playing || !p.known || p.sample > kFarthest || p.sample < -kFarthest) {
        placed_ = false;
        trusted_ = true;
        return;
    }
    // 1 格子より小さいずれは、ホストの丸めとみなして数え続ける。
    // 続けて 2 回飛んだときは、位置を信用せず、また普通に進むようになるまで待つ
    const std::int64_t off = p.sample - song_;
    const bool first = !placed_, steady = !first && off > -kGrid && off < kGrid;
    if (!steady) song_ = p.sample;
    if ((steady || trusted_) && (!steady || phase_ != inGrid(song_))) {
        cut_ = cut_ || phase_ != 0 || inGrid(song_) != 0;
        phase_ = inGrid(song_);
    }
    placed_ = true;
    trusted_ = first || steady;
}

std::uint32_t Engine::nextHead(std::uint32_t at, std::uint32_t time) const {
    if (cut_ && time <= at) return at;
    const std::uint32_t first = at + static_cast<std::uint32_t>((kGrid - phase_) % kGrid);
    return time <= first ? first : first + (time - first + kGrid - 1) / kGrid * kGrid;
}

// 次の音の格子が、曲の頭から数えて何番目か。曲の位置と格子がそろっていなければ kNowhere
std::int64_t Engine::grid() const {
    if (!placed_ || phase_ != inGrid(song_)) return kNowhere;
    return (song_ - phase_) / kGrid;
}

// ---- 格子の頭 ---------------------------------------------------------------

// 入力がこれだけ無音なら、残っている音はもうない
bool Engine::quietFor(double seconds) const {
    const double s = std::fmax(0.0, seconds);  // NaN も 0 にする
    return s < kForever && quiet_ >= std::ceil(s * rate_ / kGrid) + (core_.latency() + kGrid - 1) / kGrid + 1;
}

bool Engine::canRest() const {
    if (state_ == State::Silent) return false;
    if (state_ == State::Bypassed) return quietFor(0.0);
    if (!quietFor(frame_.memory())) return false;
    const Replay::Rest rest = replay_ != nullptr ? replay_->rest() : Replay::Rest::Ask;
    return rest == Replay::Rest::Ask ? quietFor(core_.memory()) : rest == Replay::Rest::Now;
}

inline void Engine::head() {
    cut_ = broken_ = false;
    quiet_ = gridQuiet_ ? std::min(quiet_ + 1, INT_MAX - 1) : 0;
    gridQuiet_ = true;
    if (transport_.beat - transport_.bar >= bar_ - kNearBar) {  // ブロックの途中で、次の小節に入った
        transport_.bar += std::floor((transport_.beat - transport_.bar + kNearBar) / bar_) * bar_;
        transport_.beat = std::fmax(transport_.beat, transport_.bar);
    }
    core_.place(transport_);
    const State before = state_;
    if (quiet_ != 0 && canRest()) state_ = State::Silent;

    const bool turned = shared_.advance(sharedInbox_);
    if (frame_.resting() && frame_.p.bypass == 0) frame_.woke();
    if (turned || frame_.busy()) frame_.grid();
    if (state_ != State::Silent) {
        const bool returns = state_ == State::Bypassed;
        state_ = frame_.resting() ? State::Bypassed : State::Running;
        if (returns && state_ == State::Running) {
            core_.reset();
            core_.knobs.tellAll(true);
            if (replay_ != nullptr) replay_->restart();
        }
    }
    bool moved = false;
    if (replay_ != nullptr && state_ == State::Running) {
        moved = replay_->head(phase_, grid(), transport_);
    } else {
        if (replay_ != nullptr && before == State::Running) replay_->leave(state_ == State::Silent);
        moved = core_.knobs.advance(core_.inbox);  // 計算を休んでいても、つまみは進めておく
        if (state_ != State::Running) return;
        core_.control();
    }
    if (moved || transport_.tempo != tailTempo_) readTail();
}

// 音が戻った。休みに入った時点で音の記憶は −120 dB 以下なので、空の状態から始める。
// 格子の途中なら、頭までさかのぼって無音を入れ、区切り方が違っても同じ音にする
void Engine::wake() {
    state_ = frame_.resting() ? State::Bypassed : State::Running;
    if (state_ == State::Bypassed) return;
    core_.reset();
    core_.knobs.tellAll(false);
    if (replay_ != nullptr) {
        replay_->restart();
        replay_->wake(phase_, grid(), transport_, sideOn_);
        readTail();
        return;
    }
    core_.control();
    readTail();
    if (phase_ == 0) return;
    alignas(64) static constexpr float kZeros[kGrid] = {};
    const float* in[kMaxChannels] = {kZeros, kZeros};
    float* out[kMaxChannels] = {spare_[0], spare_[1]};
    core_.process(in, sideOn_ ? in : nullptr, out, 0, phase_);
}

// ---- 音 ---------------------------------------------------------------------

// 入力を写しながら、壊れた値と無音を調べる。写すので、ホストが入力と出力に同じ場所を渡してもよい。
// 足りないチャンネルには、最後のチャンネルを使う（モノのサイドチェーンなど）。無音なら 0 を返す
inline std::uint32_t Engine::take(const float* const* from, int channels, std::uint32_t at, float* const* to, int frames) {
    std::uint32_t all = 0;
    for (int c = 0; c < channels_; ++c) {
        const float* x = channels > 0 ? from[std::min(c, channels - 1)] : nullptr;
        if (x == nullptr) {
            silence(to[c], frames);
            continue;
        }
        const std::uint32_t bits = copyBits(x + at, to[c], frames);
        if (bits >= kLoud) removeBroken(to[c], frames);
        all |= bits;
    }
    return all;
}

inline void Engine::piece(const Io& io, std::uint32_t at, int frames) {
    float* out[kMaxChannels];
    for (int c = 0; c < kMaxChannels; ++c) out[c] = c < io.outChannels && io.out[c] != nullptr ? io.out[c] + at : spare_[c];
    for (int c = channels_; c < io.outChannels; ++c)
        if (io.out[c] != nullptr) silence(io.out[c] + at, frames);

    if (state_ == State::Silent) {
        for (int c = 0; c < channels_; ++c) silence(out[c], frames);
        frame_.rest(frames);
        return;
    }
    sounded_ = true;
    const float* in[kMaxChannels] = {now_[0], now_[1]};
    const float* const* dry = frame_.dry(in, channels_, frames);
    if (state_ == State::Bypassed) {
        for (int c = 0; c < channels_; ++c) std::copy_n(dry[c], frames, out[c]);
        return;
    }
    if (broken_) {
        for (int c = 0; c < channels_; ++c) silence(out[c], frames);
        frame_.rest(frames);
        return;
    }
    const float* side[kMaxChannels] = {sideNow_[0], sideNow_[1]};
    if (replay_ != nullptr) replay_->process(out, phase_, frames, sideOn_);
    else core_.process(in, sideOn_ ? side : nullptr, out, phase_, frames);

    const auto fine = [&] {
        std::uint32_t all = 0;
        for (int c = 0; c < channels_; ++c) all |= bitsOf(out[c], frames);
        if (all < kLoud) return true;
        for (int c = 0; c < channels_; ++c)
            if (hasBroken(out[c], frames)) return false;
        return true;
    };
    if (fine()) {
        if (frame_.idle()) return;
        shared_.offset(phase_);
        frame_.apply(out, dry, channels_, phase_, frames);
        if (fine()) return;
    }
    broke(out, frames);
}

// 製品が壊れた値を出した。この格子の残りを無音にし、次の格子の頭から、空の状態でやり直す
void Engine::broke(float* const* out, int frames) {
    for (int c = 0; c < channels_; ++c) silence(out[c], frames);
    core_.reset();
    if (replay_ != nullptr) replay_->quit();
    core_.knobs.tellAll(true);
    broken_ = true;
    faults_.fetch_add(1, std::memory_order_relaxed);
}

std::uint32_t Engine::run(const Io& io, std::uint32_t from, std::uint32_t to) {
    std::uint32_t at = from;
    while (at < to) {
        const int frames = static_cast<int>(std::min<std::uint32_t>(static_cast<std::uint32_t>(kGrid - phase_), to - at));
        const bool starts = phase_ == 0 || cut_;
        if (replay_ != nullptr) {  // 過ぎた音を取っておく場所に、じかに受け取る
            if (starts) replay_->turn();
            for (int c = 0; c < channels_; ++c) {
                now_[c] = replay_->in(c) + phase_;
                if (sidechain_) sideNow_[c] = replay_->side(c) + phase_;
            }
        }
        std::uint32_t sound = take(io.in, io.inChannels, at, now_, frames);
        sideOn_ = io.sideChannels > 0;
        if (sideOn_) {
            sound |= take(io.side, io.sideChannels, at, sideNow_, frames);
            if (channels_ == 1 && io.sideChannels > 1 && io.side[1] != nullptr) sound |= average(io.side[1] + at, sideNow_[0], frames);
        }

        if (starts) head();
        if (sound != 0) {
            gridQuiet_ = false;
            if (state_ == State::Silent) wake();
        }
        piece(io, at, frames);
        phase_ = phase_ + frames < kGrid ? phase_ + frames : 0;
        song_ += frames;
        transport_.beat += beatsPerSample_ * frames;
        at += static_cast<std::uint32_t>(frames);
        if (hasWrites()) break;
    }
    return at;
}

}  // namespace volund::detail
