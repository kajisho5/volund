#include "runtime/engine.hpp"
#include "runtime/samples.hpp"
#include "runtime/values.hpp"
#include <algorithm>
#include <climits>
#include <cmath>

namespace volund::detail {

namespace {
constexpr double kTiny = 1e-6;         // ホスト値の差がこれより小さければ、急な変化とはみなさない
constexpr double kSameSlope = 0.1;     // 傾きの違いがこの割合までなら、1 本の線とみなす
constexpr double kForever = 3600.0;    // これより長い残響は「ずっと続く」
}  // namespace

Engine::Engine(const PluginInfo& info, EffectBase& fx) : fx_(fx) {
    const auto count = static_cast<std::size_t>(info.paramCount);
    slots_.resize(count);
    moving_.resize(count);
    writes_.resize(count);
    ParamSet& set = Access::params(fx);
    for (std::size_t i = 0; i < count; ++i) {
        Slot& s = slots_[i];
        s.info = &info.params[i];
        s.frame = s.info->slot < 0;
        s.p = s.frame ? frame_.bind(s.info->id) : Access::slot(set, s.info->slot);
        Access::info(*s.p) = s.info;
        Access::goal(*s.p) = defaultHost(*s.info);
    }
    jumpAll();
}

// ---- つまみ -----------------------------------------------------------------

void Engine::touch(int i) {
    Slot& s = slots_[static_cast<std::size_t>(i)];
    if (s.moving) return;
    s.moving = true;
    moving_[static_cast<std::size_t>(movingCount_++)] = i;
}

void Engine::set(int i, double x) {
    Slot& s = slots_[static_cast<std::size_t>(i)];
    x = cleanHost(*s.info, x);
    if (x == Access::goal(*s.p)) return;
    Access::goal(*s.p) = x;
    s.goal = toPlain(*s.info, x);
    touch(i);
}

// 同じ傾きが続いているあいだは 1 本の線とみなし、次の格子の頭までで、いちばん長い線を覚えておく
void Engine::along(int i, double moved, double samples) {
    Slot& s = slots_[static_cast<std::size_t>(i)];
    if (moved == 0.0) return;
    if (std::fabs(moved * s.length - s.moved * samples) <= kSameSlope * std::fabs(s.moved * samples)) {
        s.moved += moved;
        s.length += samples;
    } else if (samples > s.length) {
        s.moved = moved;
        s.length = samples;
    }
    touch(i);
}

// 目標に向けて 1 格子ぶん進め、格子の終わりでの値を返す。
// 線で送られてきた動きには、そのまま付いていく（遅れは 1 格子）。急に変わった分だけを、span 格子かけて直線でつなぐ
double Engine::approach(Slot& s, double goal) {
    double jump = goal - s.last;
    s.last = goal;
    if (s.span <= 0.0) return goal;
    if (s.length > kGrid / 2 && s.moved * jump > 0.0 && s.rest * jump >= 0.0) {
        // 全範囲を span 格子で動くより速い分は、線でもなめらかにする
        const double most = std::min({std::fabs(jump), std::fabs(s.moved) / s.length * kGrid, 1.0 / s.span});
        jump -= std::copysign(most, jump);
    }
    s.length = s.moved = 0.0;
    if (std::fabs(jump) > kTiny) {
        // つないでいる途中にまた変わったら、それぞれの残り時間を大きさで平均する。何回変わっても、遅れは span の半分になる
        const double a = std::fabs(s.rest), b = std::fabs(jump);
        s.left = s.rest * jump >= 0.0 ? (a * s.left + b * s.span) / (a + b) : s.span;
        s.rest += jump;
        s.pace = s.rest / s.left;
    }
    if (s.left > 1.0) {
        s.left -= 1.0;
        s.rest -= s.pace;
    } else {
        s.left = s.rest = 0.0;
    }
    return goal - s.rest;
}

// 格子の頭で 1 つ進める。次の格子でも見る必要があれば true
bool Engine::step(Slot& s) {
    ParamBase& p = *s.p;
    const ParamInfo& info = *s.info;
    const double goal = Access::goal(p);
    bool& changed = Access::changed(p);
    changed = s.fresh;
    s.fresh = false;

    if (!Access::ranged(p)) {
        const int index = static_cast<int>(goal);
        changed = changed || index != Access::index(p);
        Access::x(p) = Access::plain(p) = goal;
        Access::index(p) = index;
        return changed;
    }

    double& x = Access::x(p);
    double from = Access::end(p);
    if (x != goal || s.last != goal) x = approach(s, goal);
    s.length = 0.0;
    const double to = x == goal ? s.goal : toPlain(info, x), plain = s.goal;
    if (s.span <= 0.0) from = to;
    changed = changed || static_cast<float>(from) != Access::now(p) || plain != Access::plain(p);
    Access::plain(p) = plain;
    Access::line(p, from, to);
    Access::end(p) = to;
    Access::offset(p) = 0;
    if (Access::leveled(p)) {
        const double gain = from == to && !changed ? s.gainEnd : plainToGain(info, to);
        Access::gainLine(p, s.span <= 0.0 ? gain : s.gainEnd, gain);
        s.gainEnd = gain;
    }
    return changed || x != goal || from != to;
}

void Engine::jumpSlot(Slot& s) {
    ParamBase& p = *s.p;
    const double goal = Access::goal(p), plain = s.goal = toPlain(*s.info, goal);
    Access::x(p) = s.last = goal;
    s.rest = s.left = s.length = 0.0;
    Access::plain(p) = Access::end(p) = plain;
    Access::index(p) = static_cast<int>(goal);
    if (Access::ranged(p)) Access::line(p, plain, plain);
    if (Access::leveled(p)) {
        s.gainEnd = plainToGain(*s.info, plain);
        Access::gainLine(p, s.gainEnd, s.gainEnd);
    }
    Access::offset(p) = 0;
    Access::changed(p) = s.fresh = true;
}

void Engine::advance() {
    int kept = 0;
    for (int m = 0; m < movingCount_; ++m) {
        const int i = moving_[static_cast<std::size_t>(m)];
        Slot& s = slots_[static_cast<std::size_t>(i)];
        if (step(s)) moving_[static_cast<std::size_t>(kept++)] = i;
        else s.moving = false;
    }
    movingCount_ = kept;
}

// 計算を休んでいる間は、なめらかにつながず、すぐ目標の値にする
void Engine::settle() {
    for (int m = 0; m < movingCount_; ++m) {
        Slot& s = slots_[static_cast<std::size_t>(moving_[static_cast<std::size_t>(m)])];
        jumpSlot(s);
        s.moving = false;
    }
    movingCount_ = 0;
}

// 次の control() で、全部のつまみを「変わった」と知らせる
void Engine::freshen() {
    for (int i = 0; i < static_cast<int>(slots_.size()); ++i) {
        slots_[static_cast<std::size_t>(i)].fresh = true;
        Access::changed(*slots_[static_cast<std::size_t>(i)].p) = true;
        touch(i);
    }
}

void Engine::jumpAll() {
    for (Slot& s : slots_) jumpSlot(s);
    freshen();
}

void Engine::jump(const double* hostValues) {
    for (std::size_t i = 0; i < slots_.size(); ++i) Access::goal(*slots_[i].p) = cleanHost(*slots_[i].info, hostValues[i]);
    jumpAll();
}

void Engine::collectWrites() {
    for (std::size_t i = 0; i < slots_.size(); ++i) {
        Slot& s = slots_[i];
        if (s.frame || !Access::requested(*s.p)) continue;
        Access::requested(*s.p) = false;
        set(static_cast<int>(i), toHost(*s.info, Access::request(*s.p)));
        bool waiting = false;
        for (int w = writeRead_; w < writeCount_; ++w) waiting = waiting || writes_[static_cast<std::size_t>(w)] == static_cast<int>(i);
        if (!waiting) writes_[static_cast<std::size_t>(writeCount_++)] = static_cast<int>(i);
    }
}

bool Engine::nextWrite(int& param, double& hostValue) {
    if (writeRead_ == writeCount_) {
        writeRead_ = writeCount_ = 0;
        return false;
    }
    param = writes_[static_cast<std::size_t>(writeRead_++)];
    hostValue = Access::goal(*slots_[static_cast<std::size_t>(param)].p);
    return true;
}

// ---- 始まり -----------------------------------------------------------------

void Engine::prepare(double rate, int channels, bool offline, const double* hostValues) {
    rate_ = rate;
    channels_ = channels;
    for (Slot& s : slots_) s.span = std::max(0.0, rate * static_cast<double>(s.info->smoothMs) * 0.001 / kGrid);
    transport_ = {};
    Access::transport(fx_) = {};
    jump(hostValues);

    arena_.clear();
    Setup setup;
    setup.rate = rate;
    setup.channels = channels;
    setup.offline = offline;
    Access::arena(setup, arena_);
    Access::rate(fx_, static_cast<float>(rate));
    fx_.prepare(setup);
    latency_ = std::max(0, fx_.latency());
    frame_.prepare(rate, channels, latency_);
    reset();
}

void Engine::reset() {
    jumpAll();
    fx_.reset();
    frame_.reset();
    phase_ = quiet_ = 0;
    gridQuiet_ = true;
    state_ = frame_.resting() ? State::Bypassed : State::Running;
    readTail();
}

void Engine::readTail() {
    const double t = fx_.tail();
    tail_.store(t >= 0.0 ? t : 0.0, std::memory_order_relaxed);  // NaN も 0 にする
}

// ホストが変な値を渡しても、製品には届けない
void Engine::transport(const Transport& t) {
    const auto finite = [](double v) { return std::isfinite(v) ? v : 0.0; };
    const auto sane = [](int v) { return v >= 1 && v <= 64; };
    transport_.playing = t.playing;
    transport_.tempo = t.tempo >= 1.0 && t.tempo <= 1000.0 ? t.tempo : 0.0;
    transport_.beat = finite(t.beat);
    transport_.bar = finite(t.bar);
    const bool meter = sane(t.numerator) && sane(t.denominator);
    transport_.numerator = meter ? t.numerator : 4;
    transport_.denominator = meter ? t.denominator : 4;
}

// ---- 休み -------------------------------------------------------------------

// 入力が何格子ぶん無音なら、計算を休んでよいか
int Engine::restAfter() const {
    const double seconds = state_ == State::Bypassed ? 0.0 : fx_.memory();
    if (!(seconds < kForever)) return INT_MAX;
    return static_cast<int>(std::ceil(std::max(0.0, seconds) * rate_ / kGrid)) + (latency_ + kGrid - 1) / kGrid + 1;
}

// 音が戻った。休みに入った時点で音の記憶は −120 dB 以下なので、空の状態から始める。
// 格子の途中なら、頭までさかのぼって無音を入れ、区切り方が違っても同じ音にする
void Engine::wake() {
    frame_.settle();
    state_ = frame_.resting() ? State::Bypassed : State::Running;
    if (state_ == State::Bypassed) return;
    fx_.reset();
    freshen();
    begin();
    if (phase_ == 0) return;
    alignas(64) static constexpr float kZeros[kGrid] = {};
    const float* in[kMaxChannels] = {kZeros, kZeros};
    float* out[kMaxChannels] = {spare_[0], spare_[1]};
    Block block{phase_, channels_, in, out, sideOn_ ? in : nullptr};
    fx_.process(block);
}

// 計算している間の、格子の頭
void Engine::begin() {
    if (state_ == State::Bypassed && Access::goal(frame_.p.bypass) == 0.0) {
        state_ = State::Running;
        fx_.reset();
        freshen();
        frame_.woke();
    }
    const bool moved = movingCount_ > 0;
    advance();
    if (moved || frame_.busy()) frame_.grid();
    if (frame_.resting()) {
        state_ = State::Bypassed;
        return;
    }
    fx_.control();
    if (moved) readTail();
}

void Engine::head() {
    quiet_ = gridQuiet_ ? std::min(quiet_ + 1, INT_MAX - 1) : 0;
    gridQuiet_ = true;
    Transport& t = Access::transport(fx_) = transport_;
    transport_.beat += t.playing ? t.tempo / 60.0 * kGrid / rate_ : 0.0;
    if (state_ != State::Silent && quiet_ > 0 && quiet_ >= restAfter()) state_ = State::Silent;
    if (state_ == State::Silent) settle();
    else begin();
}

// ---- 音 ---------------------------------------------------------------------

std::uint32_t Engine::nextHead(std::uint32_t at, std::uint32_t time) const {
    const std::uint32_t first = at + static_cast<std::uint32_t>((kGrid - phase_) % kGrid);
    return time <= first ? first : first + (time - first + kGrid - 1) / kGrid * kGrid;
}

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

        if (phase_ == 0) head();
        if (sound != 0) {
            gridQuiet_ = false;
            if (state_ == State::Silent) wake();
        }
        piece(io, at, frames);
        phase_ = (phase_ + frames) % kGrid;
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
        return;
    }
    sounded_ = true;
    const float* in[kMaxChannels] = {in_[0], in_[1]};
    const float* const* dry = frame_.dry(in, channels_, frames);
    if (state_ == State::Bypassed) {
        for (int c = 0; c < channels_; ++c) std::copy_n(dry[c], frames, out[c]);
        return;
    }

    for (int m = 0; m < movingCount_; ++m)
        Access::offset(*slots_[static_cast<std::size_t>(moving_[static_cast<std::size_t>(m)])].p) = phase_;
    const float* side[kMaxChannels] = {side_[0], side_[1]};
    Block block{frames, channels_, in, out, sideOn_ ? side : nullptr};
    fx_.process(block);
    if (Access::takeRequests(Access::params(fx_))) collectWrites();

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
        frame_.apply(out, dry, channels_, phase_, frames);
        if (fine()) return;
    }
    // 製品が壊れた値を出した。この区切りを無音にし、記憶を消してやり直す
    for (int c = 0; c < channels_; ++c) silence(out[c], frames);
    fx_.reset();
    faults_.fetch_add(1, std::memory_order_relaxed);
}

}  // namespace volund::detail
