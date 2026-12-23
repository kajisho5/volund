// プラグイン 1 個。ホストがどの形式でも同じ部分：設定の値、音の始まりと終わり、保存
#pragma once
#include "runtime/engine.hpp"
#include "runtime/inspect.hpp"
#include <atomic>
#include <memory>
#include <string>
#include <vector>

namespace volund::detail {

// 形式ごとに違う、ホストへの頼みごと
class HostCalls {
public:
    virtual void askRestart() = 0;  // どのスレッドからでも：止めて、もう一度始めてほしい
    virtual void askMain() = 0;     // 音声スレッドから：メインスレッドで report() を呼んでほしい

protected:
    ~HostCalls() = default;
};

class Instance {
public:
    Instance(const Product& product, HostCalls& host);

    const PluginInfo& info() const { return info_; }
    const ParamInfo& param(int i) const { return info_.params[i]; }
    int indexOf(std::uint32_t n) const { return n < indexOf_.size() ? indexOf_[n] : -1; }
    double value(int i) const { return values_[static_cast<std::size_t>(i)].load(std::memory_order_relaxed); }

    // ---- メインスレッド ----
    bool canLayout(int main, int side) const;
    bool layout(int main, int side);  // side はサイドチェーン。なければ 0 を渡す
    int mainChannels() const { return main_; }
    int sideChannels() const { return side_; }
    void offline(bool on);
    bool activate(double rate);
    void deactivate();
    bool active() const { return active_.load(std::memory_order_relaxed); }
    int starts() const { return starts_; }                   // activate() できた回数
    void restartAsked() { restarting_.store(false, std::memory_order_relaxed); }  // ホストに頼む直前に呼ぶ。応じてもらえなくても、次に変わったときにまた頼める
    std::string report();  // 起きた不具合の知らせ。なければ空
    void show(int i, double hostValue);  // ホストが教えてくれた値を、表示と保存のために覚える。音には process() で届く
    std::vector<unsigned char> save() const;
    bool load(const unsigned char* data, std::size_t size);
    const Inspector& inspector() const { return inspector_; }

    // ---- どのスレッドからでも ----
    int latency() const { return latency_.load(std::memory_order_relaxed); }
    std::uint32_t tail() const;  // サンプル数。ずっと続くなら最大値

    // ---- 音声スレッド ----
    void begin(std::uint32_t frames);  // ブロックの最初に呼ぶ
    void end();    // ブロックの最後に呼ぶ
    void fail();   // 音の計算の途中で例外が出た。次に activate() するまで、もう鳴らさない
    void reset();
    void along(int i, double moved, double samples);  // change() までの動きのうち、ホストが線で送ってきた区間
    void change(int i, double hostValue);
    void place(const Place& p) { engine_.place(p); }  // 次に run() する音の、曲の中の位置
    std::uint32_t nextHead(std::uint32_t at, std::uint32_t time) const { return engine_.nextHead(at, time); }
    std::uint32_t run(const Io& io, std::uint32_t from, std::uint32_t to) { return engine_.run(io, from, to); }
    // 製品が write() した値を、send(何番目か, 何番目の知らせか) で、1 つにつき steps 回伝える。
    // ホストの置き場が足りず send が false を返したら、残りは次に呼ばれたときに続きから送る
    bool hasWrites() const { return waiting_ > 0 || engine_.hasWrites(); }
    template <class Send>
    void sendWrites(int steps, Send send) {
        collectWrites();
        for (int i = 0; waiting_ > 0 && i < info_.paramCount; ++i)
            for (unsigned char& step = steps_[static_cast<std::size_t>(i)]; step != 0;) {
                if (!send(i, static_cast<int>(step))) return;
                step = step < steps ? static_cast<unsigned char>(step + 1) : 0;
                if (step == 0) --waiting_;
            }
    }
    bool resting() const { return engine_.resting(); }
    bool sounded() const { return engine_.sounded(); }
    double heard(int i) const { return scratch_[static_cast<std::size_t>(i)]; }  // 音声スレッドに届いている値

private:
    void collectWrites();
    void force(int pace);
    void askRestart() {
        if (!restarting_.exchange(true, std::memory_order_relaxed)) host_.askRestart();
    }

    const Product& product_;
    const PluginInfo& info_;
    HostCalls& host_;
    std::unique_ptr<EffectBase> fx_;
    Engine engine_;
    ReplayPlan plan_;            // 記憶を使うかどうか。ふだんは、計算の重さで決める
    const Inspector inspector_;
    std::unique_ptr<std::atomic<double>[]> values_;  // ホスト値の最新
    std::vector<double> scratch_;                    // 音声スレッドが持つ写し
    std::vector<double> incoming_;                   // 読み込まれた設定を写す場所
    std::vector<int> indexOf_;                       // 番号 → 何番目か
    std::vector<unsigned char> steps_;               // write() した値ごとに、次に伝えるのが何番目の知らせか。0 なら伝え終わっている
    int waiting_ = 0;                                // そのうち、まだ伝え終わっていないものの数
    std::atomic<std::uint32_t> loads_{0};
    std::atomic<bool> restarting_{false};
    std::atomic<int> latency_{0};
    std::atomic<double> rate_{48000.0};
    std::uint32_t seenLoads_ = 0;
    int main_ = 2, side_ = 0, starts_ = 0;
    std::atomic<bool> active_{false};
    bool offline_ = false;
    std::string trouble_;  // 音を始められなかった理由
    std::atomic<bool> failed_{false};
};

}  // namespace volund::detail
