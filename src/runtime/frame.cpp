#include "runtime/frame.hpp"
#include <algorithm>
#include <cstring>

namespace volund::detail {

namespace {
constexpr double kPi = 3.14159265358979323846;
constexpr double kAutoLimitDb = 18.0, kAutoSeconds = 2.0, kAutoGateLufs = -60.0;
constexpr double kBlockSeconds = 0.1, kBypassSeconds = 0.01;
}  // namespace

// ---- 音の大きさ -------------------------------------------------------------

void Loudness::prepare(double rate) {
    {   // 頭の形の影響（高い音を持ち上げる）
        const double k = std::tan(kPi * 1681.974450955533 / rate), q = 0.7071752369554196;
        const double vh = std::pow(10.0, 3.999843853973347 / 20.0), vb = std::pow(vh, 0.4996667741545416);
        const double a0 = 1.0 + k / q + k * k;
        shelf_ = {(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0,
                  2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0};
    }
    {   // 低い音を落とす
        const double k = std::tan(kPi * 38.13547087602444 / rate), q = 0.5003270373238773;
        const double a0 = 1.0 + k / q + k * k;
        highpass_ = {1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0};
    }
    reset();
}

void Loudness::reset() {
    std::memset(z_, 0, sizeof z_);
    std::memset(block_, 0, sizeof block_);
    sum_ = 0.0;
    count_ = 0;
    at_ = filled_ = 0;
}

void Loudness::add(const float* const* x, int channels, int frames) {
    for (int c = 0; c < channels; ++c) {
        double* z = z_[c];
        double sum = 0.0;
        for (int i = 0; i < frames; ++i) {
            const double v = x[c][i];
            const double s = shelf_.b0 * v + z[0];
            z[0] = shelf_.b1 * v - shelf_.a1 * s + z[1];
            z[1] = shelf_.b2 * v - shelf_.a2 * s;
            const double h = highpass_.b0 * s + z[2];
            z[2] = highpass_.b1 * s - highpass_.a1 * h + z[3];
            z[3] = highpass_.b2 * s - highpass_.a2 * h;
            sum += h * h;
        }
        sum_ += sum;
    }
    count_ += frames;
}

void Loudness::closeBlock() {
    block_[at_] = count_ > 0 ? sum_ / static_cast<double>(count_) : 0.0;
    at_ = (at_ + 1) % kBlocks;
    filled_ = std::min(filled_ + 1, kBlocks);
    sum_ = 0.0;
    count_ = 0;
}

double Loudness::lufs() const {
    double mean = 0.0;
    for (int i = 0; i < filled_; ++i) mean += block_[i];
    mean /= std::max(1, filled_);
    return mean > 1e-20 ? -0.691 + 10.0 * std::log10(mean) : -200.0;
}

// ---- 枠 ---------------------------------------------------------------------

ParamBase* Frame::bind(const char* id) {
    if (std::strcmp(id, "volund.bypass") == 0) return &p.bypass;
    if (std::strcmp(id, "volund.mix") == 0) return hasMix_ = true, &p.mix;
    if (std::strcmp(id, "volund.output") == 0) return hasOutput_ = true, &p.output;
    if (std::strcmp(id, "volund.autogain") == 0) return hasAuto_ = true, &p.autogain;
    if (std::strcmp(id, "volund.delta") == 0) return hasDelta_ = true, &p.delta;
    return nullptr;
}

void Frame::prepare(double rate, int channels, int latency) {
    latency_ = latency;
    for (int c = 0; c < kMaxChannels; ++c)
        ring_[c].assign(latency > 0 && c < channels ? static_cast<std::size_t>(latency) : 0, 0.0f);
    bypassFade_.prepare(rate, kBypassSeconds);
    deltaFade_.prepare(rate, kBypassSeconds);
    blockGrids_ = std::max(1, static_cast<int>(std::lround(rate * kBlockSeconds / kGrid)));
    dryLoud_.prepare(rate);
    wetLoud_.prepare(rate);
    reset();
}

void Frame::reset() {
    for (auto& r : ring_) std::fill(r.begin(), r.end(), 0.0f);
    ringAt_ = 0;
    settle();
    dryLoud_.reset();
    wetLoud_.reset();
    gridsLeft_ = blockGrids_;
    autoDb_ = 0.0;
    auto0_ = auto1_ = 1.0f;
    autoStep_ = 0.0f;
}

void Frame::settle() {
    warm_ = 0;
    busy_ = true;
    bypassFade_.jump(p.bypass != 0);
    deltaFade_.jump(hasDelta_ && p.delta != 0);
    resting_ = p.bypass != 0;
}

void Frame::grid() {
    const bool bypass = p.bypass != 0;
    if (!bypass && warm_ > 0) {  // 遅延のある製品は、中身がそろうまで原音を出しておく
        --warm_;
        bypassFade_.hold(1.0f);
    } else {
        bypassFade_.grid(bypass);
    }
    resting_ = bypass && bypassFade_.is(1.0f);

    if (hasAuto_) {
        if (--gridsLeft_ <= 0) {
            gridsLeft_ = blockGrids_;
            updateAutoGain();
        }
        const float goal = p.autogain != 0 ? static_cast<float>(std::pow(10.0, autoDb_ / 20.0)) : 1.0f;
        auto0_ = auto1_;
        auto1_ += (goal - auto1_) * 0.05f;
        if (std::fabs(goal - auto1_) < 1e-6f) auto1_ = goal;
        autoStep_ = (auto1_ - auto0_) / static_cast<float>(kGrid);
    }
    if (hasDelta_) deltaFade_.grid(p.delta != 0);

    plain_ = bypassFade_.is(0.0f) && (!hasAuto_ || (auto0_ == 1.0f && autoStep_ == 0.0f)) && (!hasDelta_ || deltaFade_.is(0.0f)) &&
             (!hasMix_ || (Access::flat(p.mix) && p.mix.now() == 100.0f)) &&
             (!hasOutput_ || (Access::flat(p.output) && p.output.now() == 0.0f));
    busy_ = hasAuto_ || warm_ > 0 || !bypassFade_.still() || (hasDelta_ && !deltaFade_.still());
}

void Frame::updateAutoGain() {
    dryLoud_.closeBlock();
    wetLoud_.closeBlock();
    const double dry = dryLoud_.lufs(), wet = wetLoud_.lufs();
    if (dry <= kAutoGateLufs || wet <= -199.0) return;
    const double goal = std::clamp(dry - wet, -kAutoLimitDb, kAutoLimitDb);
    autoDb_ += (goal - autoDb_) * (1.0 - std::exp(-kBlockSeconds / kAutoSeconds));
}

const float* const* Frame::delay(const float* const* in, int channels, int frames) {
    int at = ringAt_;
    for (int c = 0; c < channels; ++c) {
        at = ringAt_;
        float* ring = ring_[c].data();
        for (int i = 0; i < frames; ++i) {
            delayed_[c][i] = ring[at];
            ring[at] = in[c][i];
            if (++at == latency_) at = 0;
        }
    }
    ringAt_ = at;
    return delayedPointers_;
}

void Frame::apply(float* const* wet, const float* const* dry, int channels, int k, int frames) {
    if (hasAuto_) {
        dryLoud_.add(dry, channels, frames);
        wetLoud_.add(wet, channels, frames);
    }
    if (plain_) return;

    float level[kGrid], keep[kGrid], delta[kGrid], fade[kGrid];
    for (int i = 0; i < frames; ++i) {
        level[i] = hasOutput_ ? p.output.gain(i) : 1.0f;
        keep[i] = hasMix_ ? p.mix[i] * 0.01f : 1.0f;
        delta[i] = hasDelta_ ? deltaFade_.at(k + i) : 0.0f;
        fade[i] = bypassFade_.at(k + i);
    }
    for (int c = 0; c < channels; ++c) {
        float* w = wet[c];
        const float* d = dry[c];
        for (int i = 0; i < frames; ++i) {
            const float automatic = auto0_ + autoStep_ * static_cast<float>(k + i);
            const float full = w[i] * automatic;
            const float mixed = keep[i] >= 1.0f ? full : d[i] + keep[i] * (full - d[i]);
            const float base = mixed - delta[i] * d[i];  // Delta は「変わった分だけ」
            const float y = base * level[i];
            w[i] = fade[i] <= 0.0f ? y : fade[i] >= 1.0f ? d[i] : y + fade[i] * (d[i] - y);
        }
    }
}

}  // namespace volund::detail
