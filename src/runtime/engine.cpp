#include "runtime/engine.hpp"
#include "runtime/samples.hpp"
#include <algorithm>
#include <climits>
#include <cmath>

namespace volund::detail {

namespace {
constexpr double kForever = 3600.0;  // これより長い残響は「ずっと続く」

int inGrid(std::int64_t sample) {  // 曲の頭から数えた格子の、何番目か
    const auto r = static_cast<int>(sample % kGrid);
    return r < 0 ? r + kGrid : r;
}
}  // namespace

Engine::Engine(const PluginInfo& info, EffectBase& fx) : core_(fx) {
    for (int i = 0; i < info.paramCount; ++i) {
        const ParamInfo& p = info.params[i];
        const bool common = p.slot < 0;
        Knobs& knobs = common ? shared_ : core_.knobs;
        homes_.push_back({&knobs, knobs.size()});
        if (!common) params_.push_back(i);
        knobs.add(p, common ? *frame_.bind(p.id) : *Access::slot(Access::params(fx), p.slot));
    }
}

void Engine::jump(const double* hostValues) {
    for (std::size_t i = 0; i < homes_.size(); ++i) homes_[i].knobs->jump(homes_[i].at, hostValues[i]);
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
    for (Knobs* knobs : {&core_.knobs, &shared_}) {
        knobs->prepare(rate);
        knobs->settle();
    }
    core_.prepare(rate, channels, offline);
    frame_.prepare(rate, channels, core_.latency());
    reset();
}

void Engine::reset() {
    core_.knobs.settle();
    shared_.settle();
    core_.reset();
    frame_.reset();
    phase_ = quiet_ = 0;
    gridQuiet_ = trusted_ = true;
    cut_ = placed_ = false;
    state_ = frame_.resting() ? State::Bypassed : State::Running;
    readTail();
}

void Engine::readTail() {
    const double t = core_.tail();
    tail_.store(t >= 0.0 ? t : 0.0, std::memory_order_relaxed);  // NaN も 0 にする
}

// ---- 曲の位置 ---------------------------------------------------------------

// 再生している間、格子は曲の頭から数える。同じ所を何度再生しても、同じ区切りで計算するため。
// 位置が飛んだら、そこで新しい格子を始める
void Engine::place(const Place& p) {
    // ホストが変な値を渡しても、製品には届けない
    const auto finite = [](double v) { return std::isfinite(v) ? v : 0.0; };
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

    if (!t.playing || !p.known) {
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

// ---- 格子の頭 ---------------------------------------------------------------

// 入力が何格子ぶん無音なら、計算を休んでよいか
int Engine::restAfter() const {
    const double seconds = state_ == State::Bypassed ? 0.0 : std::fmax(core_.memory(), frame_.memory());
    if (!(seconds < kForever)) return INT_MAX;
    return static_cast<int>(std::ceil(std::max(0.0, seconds) * rate_ / kGrid)) + (core_.latency() + kGrid - 1) / kGrid + 1;
}

void Engine::head() {
    cut_ = false;
    quiet_ = gridQuiet_ ? std::min(quiet_ + 1, INT_MAX - 1) : 0;
    gridQuiet_ = true;
    core_.place(transport_);
    if (state_ != State::Silent && quiet_ > 0 && quiet_ >= restAfter()) state_ = State::Silent;

    const bool turned = shared_.advance();
    if (frame_.resting() && frame_.p.bypass == 0) frame_.woke();
    if (turned || frame_.busy()) frame_.grid();
    if (state_ != State::Silent) {
        const bool returns = state_ == State::Bypassed;
        state_ = frame_.resting() ? State::Bypassed : State::Running;
        if (returns && state_ == State::Running) {
            core_.reset();
            core_.knobs.tellAll(true);
        }
    }
    const bool moved = core_.knobs.advance();  // 計算を休んでいても、つまみは進めておく
    if (state_ != State::Running) return;
    core_.control();
    if (moved) readTail();
}

// 音が戻った。休みに入った時点で音の記憶は −120 dB 以下なので、空の状態から始める。
// 格子の途中なら、頭までさかのぼって無音を入れ、区切り方が違っても同じ音にする
void Engine::wake() {
    state_ = frame_.resting() ? State::Bypassed : State::Running;
    if (state_ == State::Bypassed) return;
    core_.reset();
    core_.knobs.tellAll(false);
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
std::uint32_t Engine::take(const float* const* from, int channels, std::uint32_t at, float (*to)[kGrid], int frames) {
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

void Engine::run(const Io& io, std::uint32_t from, std::uint32_t to) {
    for (std::uint32_t at = from; at < to;) {
        const int frames = static_cast<int>(std::min<std::uint32_t>(static_cast<std::uint32_t>(kGrid - phase_), to - at));
        std::uint32_t sound = take(io.in, io.inChannels, at, in_, frames);
        sideOn_ = io.sideChannels > 0;
        if (sideOn_) sound |= take(io.side, io.sideChannels, at, side_, frames);

        if (phase_ == 0 || cut_) head();
        if (sound != 0) {
            gridQuiet_ = false;
            if (state_ == State::Silent) wake();
        }
        piece(io, at, frames);
        phase_ = (phase_ + frames) % kGrid;
        song_ += frames;
        transport_.beat += beatsPerSample_ * frames;
        at += static_cast<std::uint32_t>(frames);
    }
}

void Engine::piece(const Io& io, std::uint32_t at, int frames) {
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
    const float* in[kMaxChannels] = {in_[0], in_[1]};
    const float* const* dry = frame_.dry(in, channels_, frames);
    if (state_ == State::Bypassed) {
        for (int c = 0; c < channels_; ++c) std::copy_n(dry[c], frames, out[c]);
        return;
    }
    const float* side[kMaxChannels] = {side_[0], side_[1]};
    core_.process(in, sideOn_ ? side : nullptr, out, phase_, frames);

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
    // 製品が壊れた値を出した。この区切りを無音にし、記憶を消してやり直す
    for (int c = 0; c < channels_; ++c) silence(out[c], frames);
    core_.reset();
    faults_.fetch_add(1, std::memory_order_relaxed);
}

}  // namespace volund::detail
