// 音声スレッドで動く部分：格子、休み、共通の枠（docs/spec.md 7 章）
#pragma once
#include "runtime/core.hpp"
#include "runtime/frame.hpp"
#include <atomic>
#include <vector>

namespace volund::detail {

struct Io {
    const float* const* in = nullptr;
    const float* const* side = nullptr;
    float* const* out = nullptr;
    int inChannels = 0, sideChannels = 0, outChannels = 0;
};

// ホストが教えた、曲の中の位置
struct Place {
    Transport transport;
    std::int64_t sample = 0;  // 曲の頭から数えたサンプル
    bool known = false;       // sample が分かっているか
};

class Engine {
public:
    Engine(const PluginInfo& info, EffectBase& fx);

    // メインスレッド。process() とは同時に呼ばれない
    void prepare(double rate, int channels, bool offline, const double* hostValues);
    int latency() const { return core_.latency(); }

    // どのスレッドからでも
    double tail() const { return tail_.load(std::memory_order_relaxed); }  // 秒
    bool hasFaults() const { return faults_.load(std::memory_order_relaxed) != 0; }
    std::uint32_t takeFaults() { return faults_.exchange(0, std::memory_order_relaxed); }

    // 音声スレッド
    void reset();
    void set(int param, double hostValue) { home(param).knobs->set(home(param).at, hostValue); }  // 次の格子の頭から効く
    void along(int param, double moved, double samples) { home(param).knobs->along(home(param).at, moved, samples); }  // set() までの動きのうち、ホストが線で送ってきた区間
    void jump(const double* hostValues);  // 読み込んだとき。次の格子の頭で、つながずにその値にする
    void place(const Place& p);           // 次に run() する音の、曲の中の位置
    std::uint32_t nextHead(std::uint32_t at, std::uint32_t time) const;  // time 以降の、最初の格子の頭
    void run(const Io& io, std::uint32_t from, std::uint32_t to);
    void beginBlock() { sounded_ = false; }
    bool resting() const { return state_ == State::Silent; }  // 今は計算を休んでいる
    bool sounded() const { return sounded_; }                 // beginBlock() のあと、無音でない音を出したかもしれない
    bool hasWrites() const { return core_.hasWrites(); }
    bool nextWrite(int& param, double& hostValue);  // 製品が write() した値。なくなったら false

private:
    enum class State { Running, Bypassed, Silent };
    struct Home {  // つまみの置き場所
        Knobs* knobs;
        int at;
    };
    const Home& home(int param) const { return homes_[static_cast<std::size_t>(param)]; }

    void head();
    void wake();
    std::uint32_t take(const float* const* from, int channels, std::uint32_t at, float (*to)[kGrid], int frames);
    void piece(const Io& io, std::uint32_t at, int frames);
    int restAfter() const;
    void readTail();

    Core core_;
    Knobs shared_;  // 共通の枠のつまみ
    Frame frame_;
    std::vector<Home> homes_;
    std::vector<int> params_;  // 製品のつまみが、全体の何番目のパラメータか

    double rate_ = 48000.0, beatsPerSample_ = 0.0;
    int channels_ = 2, phase_ = 0, quiet_ = 0;
    State state_ = State::Running;
    bool gridQuiet_ = true, sideOn_ = false, sounded_ = false;
    bool cut_ = false;                      // 曲の位置が飛んだ。格子の途中でも、次の音から新しい格子にする
    bool placed_ = false, trusted_ = true;  // 曲の位置が分かっているか、信用できるか
    std::int64_t song_ = 0;                 // 次の音の、曲の中の位置
    Transport transport_;                   // 次の音での値
    std::atomic<double> tail_{0.0};
    std::atomic<std::uint32_t> faults_{0};

    alignas(64) float in_[kMaxChannels][kGrid] = {};
    alignas(64) float side_[kMaxChannels][kGrid] = {};
    alignas(64) float spare_[kMaxChannels][kGrid] = {};
};

}  // namespace volund::detail
