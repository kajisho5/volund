// テストの道具：手で書いた小さな製品と、それを CLAP の口から動かす小さなホスト
#pragma once
#include <clap/clap.h>
#include <doctest.h>
#include <volund/volund.hpp>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <initializer_list>
#include <limits>
#include <random>
#include <string>
#include <utility>
#include <vector>

namespace lab {

using namespace volund::detail;
using volund::Block;
using volund::EffectBase;
using volund::kGrid;
using volund::Setup;

constexpr double kEndless = std::numeric_limits<double>::infinity();

// ---- 製品 -------------------------------------------------------------------

// パラメータの番号。1〜5 は共通の枠、6 からが製品のもの
enum : std::uint32_t { kBypass = 1, kMix, kOutput, kAuto, kDelta, kGain, kLevel, kMode, kSize };

struct Params : ParamSetOf<4> {
    volund::Level gain{*this, 0};        // −60〜+12 dB。20 ms でつなぐ
    volund::Range level{*this, 1};       // 0〜1。つながず、すぐ変わる
    volund::Choice<int> mode{*this, 2};  // A・B・C
    volund::Choice<int> size{*this, 3};  // Small・Large。変えると作り直し
};
using Effect = volund::Effect<Params>;

extern const PluginInfo kInfo, kSideInfo;  // 2 つ目はサイドチェーンつき

// 次に作るプラグインの中身を決める
void use(const PluginInfo& info, EffectBase* (*create)());
template <class Fx>
void use(const PluginInfo& info = kInfo) {
    use(info, []() -> EffectBase* { return new Fx; });
}

// 入力にゲインをかける。B は上下を逆に、C は半分にする
struct Gain : Effect {
    void process(Block& b) override {
        const float s = p.mode == 1 ? -1.0f : p.mode == 2 ? 0.5f : 1.0f;
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] * p.gain.gain(i) * s;
    }
    double tail() const override { return 0.0; }
};

// 遅れて出る製品。Small は 100、Large は 1000 サンプル
struct Late : Effect {
    void prepare(const Setup& s) override {
        late_ = p.size == 0 ? 100 : 1000;
        for (float*& line : line_) line = s.buffer<float>(static_cast<std::size_t>(late_));
    }
    void reset() override {
        for (float* line : line_) std::fill_n(line, late_, 0.0f);
        at_ = 0;
    }
    void process(Block& b) override {
        for (int i = 0; i < b.frames; ++i) {
            for (int c = 0; c < b.channels; ++c) {
                b.out[c][i] = line_[c][at_] * p.gain.gain(i);
                line_[c][at_] = b.in[c][i];
            }
            at_ = (at_ + 1) % late_;
        }
    }
    int latency() const override { return late_; }
    double tail() const override { return 0.0; }

private:
    float* line_[2] = {};
    int late_ = 100, at_ = 0;
};

// 48 サンプルごとに半分になって繰り返す残響。明るさは control() で決める
struct Echo : Effect {
    static constexpr int kEvery = 48;
    void prepare(const Setup& s) override {
        for (float*& line : line_) line = s.buffer<float>(kEvery);
    }
    void reset() override {
        for (float* line : line_) std::fill_n(line, kEvery, 0.0f);
        dull_[0] = dull_[1] = 0.0f;
        at_ = 0;
    }
    void control() override { bright_ = 0.5f + 0.5f * p.level.now(); }
    void process(Block& b) override {
        for (int i = 0; i < b.frames; ++i) {
            for (int c = 0; c < b.channels; ++c) {
                dull_[c] += bright_ * (line_[c][at_] - dull_[c]);
                line_[c][at_] = b.in[c][i] + 0.5f * dull_[c];
                b.out[c][i] = line_[c][at_] * p.gain.gain(i);
            }
            at_ = (at_ + 1) % kEvery;
        }
    }
    double tail() const override { return 16.0 * kEvery / rate(); }  // 1 回で 6 dB。16 回で 96 dB

private:
    float* line_[2] = {};
    float dull_[2] = {}, bright_ = 1.0f;
    int at_ = 0;
};

// 入力がなくても鳴り続ける
struct Hum : Effect {
    void reset() override { at_ = 0; }
    void process(Block& b) override {
        for (int i = 0; i < b.frames; ++i, at_ = (at_ + 1) % 100)
            for (int c = 0; c < b.channels; ++c) b.out[c][i] = b.in[c][i] + 0.001f * static_cast<float>(at_ + 1);
    }
    double tail() const override { return kEndless; }

private:
    int at_ = 0;
};

// つまみの値をそのまま音にする。左が gain（dB）、右が level
struct Scope : Effect {
    void process(Block& b) override {
        for (int i = 0; i < b.frames; ++i) b.out[0][i] = p.gain[i], b.out[1][i] = p.level[i];
    }
    double tail() const override { return kEndless; }
};

// 段階のつまみを音にする。左が mode、右が「変わったか」
struct Digits : Effect {
    void process(Block& b) override {
        for (int i = 0; i < b.frames; ++i) b.out[0][i] = static_cast<float>(p.mode.value()), b.out[1][i] = p.mode.changed() ? 1.0f : 0.0f;
    }
    double tail() const override { return kEndless; }
};

// サイドチェーンの音を足す。曲の速さと位置も覚えておく
struct Key : Effect {
    static inline bool connected = false;
    static inline volund::Transport heard;
    void control() override { heard = transport(); }
    void process(Block& b) override {
        connected = b.side != nullptr;
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = b.in[c][i] + (connected ? b.side[c][i] : 0.0f);
    }
    double tail() const override { return 0.0; }
};

// ---- 音 ---------------------------------------------------------------------

// 種から決まる乱数。どの環境でも同じ並びになる
class Dice {
public:
    explicit Dice(unsigned seed) : rng_(seed) {}
    int below(int n) { return static_cast<int>(rng_() % static_cast<unsigned>(n)); }
    double unit() { return static_cast<double>(rng_()) / 4294967295.0; }  // 0〜1

private:
    std::mt19937 rng_;
};

struct Audio {
    explicit Audio(std::size_t frames = 0) : ch{std::vector<float>(frames), std::vector<float>(frames)} {}
    std::size_t size() const { return ch[0].size(); }
    std::vector<float> ch[2];
};

template <class F>
Audio make(std::size_t frames, F sample) {  // sample(チャンネル, 位置)
    Audio a(frames);
    for (int c : {0, 1})
        for (std::size_t i = 0; i < frames; ++i) a.ch[c][i] = static_cast<float>(sample(c, static_cast<int>(i)));
    return a;
}
inline Audio noise(std::size_t frames, double size = 0.5, unsigned seed = 1) {
    Dice dice(seed);
    return make(frames, [&](int, int) { return (dice.unit() * 2.0 - 1.0) * size; });
}
inline Audio late(const Audio& in, int by) {
    return make(in.size(), [&](int c, int i) { return i < by ? 0.0f : in.ch[c][static_cast<std::size_t>(i - by)]; });
}
Audio gapped(std::size_t sound, std::size_t gap, std::size_t again);  // 音、無音、また音
// 音と無音が、でたらめな長さで入れ替わる
Audio bursts(std::size_t frames, int longestSound, int longestSilence, unsigned seed);

// 1 ビットでも違う、最初の位置。同じなら -1。+0 と −0 は、どちらも無音なので同じとみなす
long differsAt(const Audio& a, const Audio& b, std::size_t from = 0);
double worstDb(const Audio& a, const Audio& b, std::size_t from = 0, std::size_t to = SIZE_MAX);  // いちばん大きな差（dBFS）
double levelDb(const Audio& a, std::size_t from, std::size_t to);  // 二乗平均

// ---- メモリの確保を数える ---------------------------------------------------

extern const bool kCountsMemory;  // この環境で数えられるか
long memoryCalls();               // NoMemory の間に、確保か解放をした回数
struct NoMemory {
    NoMemory();
    ~NoMemory();
};

// ---- ホスト -----------------------------------------------------------------

struct Event {
    std::size_t at;  // 音の先頭から数えた位置
    std::uint32_t param;
    double value;    // ホスト値
};
// でたらめな時刻に、でたらめなつまみを動かす
std::vector<Event> knobs(std::size_t frames, int every, std::initializer_list<std::uint32_t> which, unsigned seed);

class Rig {
public:
    explicit Rig(const std::vector<Event>& settings = {}, double rate = 48000.0, int channels = 2);
    ~Rig();
    Rig(const Rig&) = delete;
    Rig& operator=(const Rig&) = delete;

    bool start(double rate);  // 断られたら false
    void stop();
    void reset() {
        const NoMemory guard;
        plugin->reset(plugin);
    }
    // cut はブロックの長さ。負ならその数を種にした乱数（0〜199）
    Audio run(const Audio& in, const std::vector<Event>& events = {}, int cut = 64);

    double value(std::uint32_t param) const;
    std::vector<Event> settings() const;  // 今の値の全部
    int latency() const { return static_cast<int>(latency_->get(plugin)); }
    template <class T>
    const T* find(const char* id) const { return static_cast<const T*>(plugin->get_extension(plugin, id)); }
    std::uint32_t tail() const { return tail_->get(plugin); }
    // step は、1 回に受け渡しする長さの上限。used には、読まれた長さが入る
    std::string save(std::size_t step = SIZE_MAX) const;
    bool load(const std::string& data, std::size_t step = SIZE_MAX, std::size_t* used = nullptr) const;

    struct Part {  // 1 ブロックの結果
        std::size_t at, frames;
        bool resting, silent;
    };
    std::vector<Part> parts;
    bool everRested() const {
        return std::any_of(parts.begin(), parts.end(), [](const Part& x) { return x.resting; });
    }

    const clap_plugin_t* plugin = nullptr;
    const Audio* side = nullptr;
    int sideChannels = 0;         // 0 なら、主と同じ数
    int room = 1 << 30;           // プラグインからの知らせを、1 ブロックにいくつまで受け取るか
    double tempo = 0.0;           // 0 なら、曲の速さと位置を渡さない
    std::uint32_t tempoAt = 0;    // 0 でなければ、ブロックの頭ではなく、ブロックの中のこの時刻に知らせる
    std::atomic<int> restarts{0}, callbacks{0};
    std::string log;

    struct Told {  // プラグインから届いた知らせ
        std::size_t at;
        std::uint16_t type;
        std::uint32_t param;
        double value;
    };
    std::vector<Told> told;
    int failures() { return std::exchange(failed_, 0); }  // 処理に失敗したブロックの数。読むと 0 に戻る

private:
    void block(const Audio& in, Audio& out, std::size_t at, std::uint32_t frames);

    clap_host_t host_{};
    const clap_plugin_params_t* params_ = nullptr;
    const clap_plugin_state_t* state_ = nullptr;
    const clap_plugin_latency_t* latency_ = nullptr;
    const clap_plugin_tail_t* tail_ = nullptr;
    std::vector<clap_event_param_value_t> events_;
    std::size_t now_ = 0;  // start() からの位置
    int failed_ = 0;       // 音声スレッドで CHECK すると、doctest の数え方がスレッドの順番をそろえてしまい、競合が見えなくなる
    int channels_;
};

}  // namespace lab
