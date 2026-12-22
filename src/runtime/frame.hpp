// 共通の枠（docs/spec.md 8 章）：製品の処理 → Auto gain → Mix → Output → Delta → Bypass
#pragma once
#include "runtime/access.hpp"
#include <cmath>
#include <vector>

namespace volund::detail {

// 0〜1 を、決まった時間で直線に動く。値は格子の頭で決まる
class Fade {
public:
    void prepare(double rate, double seconds) { speed_ = kGrid / (rate * seconds); }
    void jump(bool on) { start_ = end_ = on ? 1.0f : 0.0f, step_ = 0.0f; }
    void grid(bool on) {
        start_ = end_;
        const double goal = on ? 1.0 : 0.0;
        const double next = on ? std::fmin(goal, start_ + speed_) : std::fmax(goal, start_ - speed_);
        end_ = static_cast<float>(next);
        step_ = (end_ - start_) / static_cast<float>(kGrid);
    }
    void hold(float value) { start_ = end_ = value, step_ = 0.0f; }
    float at(int k) const { return start_ + step_ * static_cast<float>(k); }
    bool is(float value) const { return start_ == value && step_ == 0.0f; }
    bool still() const { return step_ == 0.0f; }

private:
    double speed_ = 1.0;
    float start_ = 0.0f, end_ = 0.0f, step_ = 0.0f;
};

// 音の大きさ（ITU-R BS.1770 の重み付け、直近 3 秒）
class Loudness {
public:
    void prepare(double rate);
    void reset();
    void add(const float* const* x, int channels, int frames);
    void skip(int frames) { count_ += frames; }  // 無音だった
    void closeBlock();       // 100 ms ごと
    double lufs() const;     // 直近 3 秒。音がなければ -200

private:
    struct Stage {
        double b0 = 1, b1 = 0, b2 = 0, a1 = 0, a2 = 0;
    };
    static constexpr int kBlocks = 30;
    Stage shelf_, highpass_;
    double z_[kMaxChannels][4] = {};
    double sum_ = 0.0, block_[kBlocks] = {};
    long count_ = 0;
    int at_ = 0, filled_ = 0;
};

struct FrameParams : ParamSetOf<5> {
    Choice<int> bypass{*this, 0};
    Range mix{*this, 1};
    Level output{*this, 2};
    Choice<int> autogain{*this, 3};
    Choice<int> delta{*this, 4};
};

class Frame {
public:
    FrameParams p;

    // 共通の枠のパラメータなら、その入れ物を返す
    ParamBase* bind(const char* id);
    void prepare(double rate, int channels, int latency);
    void reset();
    void settle();                                    // 切り替えの途中なら、すぐ終わらせる

    void grid();                                      // 格子の頭。パラメータを決めたあとに呼ぶ
    bool busy() const { return busy_; }               // つまみが動いていなくても、次の格子の頭で grid() が要る
    bool idle() const { return plain_ && !hasAuto_; }  // apply() しても何も変わらない
    bool resting() const { return resting_; }         // 完全に素通し。製品の処理を休んでよい
    void woke() { warm_ = (latency_ + kGrid - 1) / kGrid, busy_ = true; }  // Bypass が切れた
    void rest(int frames) {                           // 計算を休み、無音を出した
        if (hasAuto_) dryLoud_.skip(frames), wetLoud_.skip(frames);
    }
    double memory() const { return hasAuto_ && p.autogain != 0 ? 3.2 : 0.0; }  // 何秒前までの音が、今の音に影響するか

    // 原音を、製品の遅延と同じだけ遅らせる。遅延がなければ、渡したものがそのまま返る
    const float* const* dry(const float* const* in, int channels, int frames) { return latency_ == 0 ? in : delay(in, channels, frames); }
    // k は、格子の何番目から始まるか
    void apply(float* const* wet, const float* const* dry, int channels, int k, int frames);

private:
    void updateAutoGain();
    const float* const* delay(const float* const* in, int channels, int frames);

    bool hasMix_ = false, hasOutput_ = false, hasAuto_ = false, hasDelta_ = false;
    bool resting_ = false, plain_ = true, busy_ = true;
    int latency_ = 0, warm_ = 0, ringAt_ = 0, blockGrids_ = 150, gridsLeft_ = 150;
    std::vector<float> ring_[kMaxChannels];
    alignas(64) float delayed_[kMaxChannels][kGrid] = {};
    const float* delayedPointers_[kMaxChannels] = {delayed_[0], delayed_[1]};
    Fade bypassFade_, deltaFade_;
    Loudness dryLoud_, wetLoud_;
    double autoDb_ = 0.0;
    float auto0_ = 1.0f, auto1_ = 1.0f, autoStep_ = 0.0f;
};

}  // namespace volund::detail
