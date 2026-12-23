// 製品と、そのつまみ。ここにある状態だけで、続きの音が決まる
#pragma once
#include "runtime/knobs.hpp"

namespace volund::detail {

class Core {
public:
    explicit Core(EffectBase& fx) : fx_(fx) {}
    Inbox inbox;
    Knobs knobs;
    void add(const ParamInfo& info, ParamBase& p) { inbox.add(info), knobs.add(info, p); }

    // メインスレッド。つまみの値を決めてから呼ぶ
    void prepare(double rate, int channels, bool offline);
    int latency() const { return latency_; }

    // 音声スレッド
    void place(const Transport& t) { Access::transport(fx_) = t; }  // 格子の頭での、曲の位置
    void reset() { fx_.reset(); }
    void control() { fx_.control(); }
    // from は、格子の何番目から始まるか。side はサイドチェーン。つながっていなければ nullptr
    void process(const float* const* in, const float* const* side, float* const* out, int from, int frames) {
        knobs.offset(from);
        Block block{frames, channels_, in, out, side, from};
        fx_.process(block);
        if (Access::takeRequests(Access::params(fx_))) collectWrites();
    }
    double tail() const { return fx_.tail(); }      // 秒
    double memory() const { return fx_.memory(); }  // 秒
    bool asked() const { return Access::asked(fx_); }  // 製品が、曲の位置を読んだことがあるか
    double weigh(double light, bool sidechain);  // Engine::weigh() を参照
    bool hasWrites() const { return writeCount_ > 0; }
    bool wrote() const { return wrote_; }  // prepare() のあと、製品が一度でも write() したか
    bool nextWrite(int& knob, double& hostValue);  // 製品が write() した値。なくなったら false

private:
    void collectWrites();

    EffectBase& fx_;
    Arena arena_;
    int channels_ = 2, latency_ = 0;
    std::vector<int> writes_;
    int writeCount_ = 0, writeRead_ = 0;
    bool wrote_ = false;
};

}  // namespace volund::detail
