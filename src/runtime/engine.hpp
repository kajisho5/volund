// 音声スレッドで動く部分：格子、つまみのなめらかさ、休み、共通の枠（docs/spec.md 7 章）
#pragma once
#include "runtime/frame.hpp"
#include <atomic>
#include <memory>
#include <vector>

namespace volund::detail {

struct Io {
    const float* const* in = nullptr;
    const float* const* side = nullptr;
    float* const* out = nullptr;
    int inChannels = 0, sideChannels = 0, outChannels = 0;
};

class Engine {
public:
    Engine(const PluginInfo& info, EffectBase& fx);

    // メインスレッド。process() とは同時に呼ばれない
    void prepare(double rate, int channels, bool offline, const double* hostValues);
    int latency() const { return latency_; }

    // どのスレッドからでも
    double tail() const { return tail_.load(std::memory_order_relaxed); }  // 秒
    bool hasFaults() const { return faults_.load(std::memory_order_relaxed) != 0; }
    std::uint32_t takeFaults() { return faults_.exchange(0, std::memory_order_relaxed); }

    // 音声スレッド
    void reset();
    void set(int param, double hostValue);     // 次の格子の頭から効く
    void jump(const double* hostValues);       // 読み込んだとき。次の格子の頭ですぐその値にする
    std::uint32_t nextHead(std::uint32_t at, std::uint32_t time) const;  // time 以降の、最初の格子の頭
    void run(const Io& io, std::uint32_t from, std::uint32_t to);
    void transport(const Transport& t);        // 次に run() する位置での値
    void beginBlock() { sounded_ = false; }
    bool resting() const { return state_ == State::Silent; }  // 今は計算を休んでいる
    bool sounded() const { return sounded_; }                 // beginBlock() のあと、無音でない音を出したかもしれない
    bool hasWrites() const { return writeCount_ > 0; }
    bool nextWrite(int& param, double& hostValue);  // 製品が write() した値。なくなったら false

private:
    enum class State { Running, Bypassed, Silent };
    struct Slot {
        const ParamInfo* info = nullptr;
        ParamBase* p = nullptr;
        double pull = 1.0;     // 1 格子で目標に近づく割合
        double gainEnd = 1.0;  // 格子の終わりのゲイン（dB のとき）
        double goal = 0.0;     // つまみが指している、人が読む値
        bool db = false, frame = false, moving = false, fresh = true;
    };

    void touch(int i);
    bool step(Slot& s);
    void jumpSlot(Slot& s);
    void advance();
    void settle();
    void freshen();
    void jumpAll();
    void head();
    void begin();
    void wake();
    std::uint32_t take(const float* const* from, int channels, std::uint32_t at, float (*to)[kGrid], int frames);
    void piece(const Io& io, std::uint32_t at, int frames);
    int restAfter() const;
    void collectWrites();
    void readTail();

    EffectBase& fx_;
    Frame frame_;
    Arena arena_;
    std::vector<Slot> slots_;
    std::vector<int> moving_, writes_;
    int movingCount_ = 0, writeCount_ = 0, writeRead_ = 0;

    double rate_ = 48000.0;
    int channels_ = 2, latency_ = 0, phase_ = 0, quiet_ = 0;
    State state_ = State::Running;
    bool gridQuiet_ = true, sideOn_ = false, sounded_ = false;
    Transport transport_;
    std::atomic<double> tail_{0.0};
    std::atomic<std::uint32_t> faults_{0};

    alignas(64) float in_[kMaxChannels][kGrid] = {};
    alignas(64) float side_[kMaxChannels][kGrid] = {};
    alignas(64) float spare_[kMaxChannels][kGrid] = {};
};

}  // namespace volund::detail
