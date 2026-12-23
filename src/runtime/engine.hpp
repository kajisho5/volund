// 音声スレッドで動く部分：格子、休み、共通の枠（docs/spec.md 7 章）
#pragma once
#include "runtime/core.hpp"
#include "runtime/frame.hpp"
#include "runtime/replay.hpp"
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
    bool hasBar = false;      // transport.bar が分かっているか
};

class Engine {
public:
    Engine(const PluginInfo& info, EffectBase& fx);

    // メインスレッド。process() とは同時に呼ばれない
    void prepare(double rate, int channels, bool offline, const double* hostValues);
    int latency() const { return core_.latency(); }
    void plan(const ReplayPlan& p) { plan_ = p; }  // 次の prepare() から効く
    void expose(bool on) { unused_ = on ? std::numeric_limits<float>::quiet_NaN() : 0.0f; }  // 検査のとき。次の prepare() から効く
    // 1 格子の計算にかかる秒数を、試しの音を通して量る。light の半分より短いと分かったら、そこでやめる。
    // 学習した値などが変わってしまうことがあるので、このために作った 1 個でだけ呼ぶ
    double weigh(double light) { return core_.weigh(light, sidechain_); }
    const Replay* replay() const { return replay_.get(); }  // 使っていなければ nullptr

    // どのスレッドからでも
    double tail() const { return tail_.load(std::memory_order_relaxed); }  // 秒
    double memory() const { return core_.memory(); }
    bool hasFaults() const { return faults_.load(std::memory_order_relaxed) != 0; }
    std::uint32_t takeFaults() { return faults_.exchange(0, std::memory_order_relaxed); }

    // 音声スレッド
    void reset();
    void set(int param, double hostValue) { home(param).inbox->set(home(param).at, hostValue); }  // 次の格子の頭から効く
    void along(int param, double moved, double samples) { home(param).inbox->along(home(param).at, moved, samples); }  // set() までの動きのうち、ホストが線で送ってきた区間
    void jump(const double* hostValues);  // 読み込んだとき。次の格子の頭で、つながずにその値にする
    void place(const Place& p);           // 次に run() する音の、曲の中の位置
    std::uint32_t nextHead(std::uint32_t at, std::uint32_t time) const;  // time 以降の、最初の格子の頭
    // 着いた所を返す。製品が write() した値が効く時刻に着いたら、そこでホストに伝えられるように、to の前でも止まる
    std::uint32_t run(const Io& io, std::uint32_t from, std::uint32_t to);
    void beginBlock(std::uint32_t frames) {
        sounded_ = false;
        if (replay_ != nullptr) replay_->beginBlock(frames);
    }
    bool resting() const { return state_ == State::Silent; }  // 今は計算を休んでいる
    bool sounded() const { return sounded_; }                 // beginBlock() のあと、無音でない音を出したかもしれない
    bool hasWrites() const { return core_.hasWrites() && phase_ == 0; }  // 製品が write() した値で、もう効くものがあるか
    bool nextWrite(int& param, double& hostValue);  // 製品が write() した値。なくなったら false

private:
    enum class State { Running, Bypassed, Silent };
    struct Home {  // つまみの置き場所
        Inbox* inbox;
        int at;
    };
    const Home& home(int param) const { return homes_[static_cast<std::size_t>(param)]; }

    void head();
    void wake();
    std::uint32_t take(const float* const* from, int channels, std::uint32_t at, float* const* to, int frames);
    void piece(const Io& io, std::uint32_t at, int frames);
    void broke(float* const* out, int frames);
    bool quietFor(double seconds) const;
    bool canRest() const;
    std::int64_t grid() const;
    void readTail();
    void settle();

    Core core_;
    Inbox sharedInbox_;  // 共通の枠のつまみ
    Knobs shared_;
    Frame frame_;
    std::vector<Home> homes_;
    std::vector<int> params_;  // 製品のつまみが、全体の何番目のパラメータか
    std::vector<double> goals_;
    ReplayPlan plan_;
    float unused_ = 0.0f;  // 使わないチャンネル（モノのときの 2 つ目）の入力に入れておく値
    bool sidechain_ = false, canReplay_ = true;

    double rate_ = 48000.0, beatsPerSample_ = 0.0;
    int channels_ = 2, phase_ = 0, quiet_ = 0;
    State state_ = State::Running;
    bool gridQuiet_ = true, sideOn_ = false, sounded_ = false;
    bool broken_ = false;                   // 製品が壊れた値を出した。次の格子の頭まで無音にする
    bool cut_ = false;                      // 曲の位置が飛んだ。格子の途中でも、次の音から新しい格子にする
    bool placed_ = false, trusted_ = true;  // 曲の位置が分かっているか、信用できるか
    double bar_ = 0.0;                      // 1 小節の長さ（拍）。小節の頭が分からなければ、とても大きい数
    std::int64_t song_ = 0;                 // 次の音の、曲の中の位置
    Transport transport_;                   // 次の音での値
    std::atomic<double> tail_{0.0};
    double tailTempo_ = 0.0;  // tail_ を読んだときのテンポ
    std::atomic<std::uint32_t> faults_{0};

    alignas(64) float in_[kMaxChannels][kGrid] = {};
    alignas(64) float side_[kMaxChannels][kGrid] = {};
    alignas(64) float spare_[kMaxChannels][kGrid] = {};
    float* now_[kMaxChannels] = {in_[0], in_[1]};          // 今の区切りの入力を置いた所
    float* sideNow_[kMaxChannels] = {side_[0], side_[1]};  // 同じく、サイドチェーン
    std::unique_ptr<Replay> replay_;  // 2 回目から計算しない。軽い製品では使わない
};

}  // namespace volund::detail
