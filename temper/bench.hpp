// 検査の作業台：同じ音、同じつまみの動きを、いろいろな条件でプラグインに通す
#pragma once
#include "plugin.hpp"
#include <algorithm>
#include <cmath>
#include <functional>
#include <optional>

namespace temper {

// 同じ種からは、どの OS でも同じ数が出る
class Random {
public:
    explicit Random(std::uint64_t seed) : state_(seed) {}
    double unit();  // 0 以上 1 未満
    int below(int n) { return static_cast<int>(unit() * n); }

private:
    std::uint64_t state_;
};

struct Sound {
    std::vector<std::vector<float>> channels;

    Sound() = default;
    Sound(int count, std::size_t frames) : channels(static_cast<std::size_t>(count), std::vector<float>(frames)) {}
    std::size_t frames() const { return channels.empty() ? 0 : channels[0].size(); }
    void add(const Sound& next);  // 後ろにつなぐ
    float peak(std::size_t from, std::size_t to) const;  // 有限でない値があれば ∞
};

Sound noise(int channels, std::size_t frames, std::uint64_t seed);  // 平均 −20 dBFS（最大 −15 dBFS）の雑音

inline double decibels(double x) { return 20.0 * std::log10(std::max(x, 1e-12)); }

// つまみの動き。点のあいだは直線。飛ぶ所は、隣り合う 2 サンプルに点を置く
struct Curve {
    struct Knot {
        std::size_t time;
        double value;
    };
    int param;
    std::vector<Knot> knots;
};

using Values = std::vector<double>;

struct Take {
    Sound in, side;  // side が空なら、サイドチェーンはつながっていない
    std::vector<Curve> curves;
    std::int64_t from = 0;                             // 曲の中の、始める所（サンプル）
    std::function<Transport(std::int64_t)> transport;  // 曲の中の位置 → ホストが教える値

    Take part(std::size_t start, std::size_t end) const;  // 一部分。つまみは、全体の始めの値から、その場所の値へ飛ぶ
    // from から to まで、つまみを value に留める。normal は、動きのないつまみの、ふだんの値
    void hold(int param, double normal, std::size_t from, std::size_t to, double value);
};

struct Setting {
    std::string name;
    Values values;
};

struct Options {
    double rate = 48000.0;
    std::optional<std::uint32_t> mix;   // Mix のつまみの番号
    std::vector<std::uint32_t> frame;   // 共通の枠のつまみの番号
    std::optional<double> limit;        // ゆるめた基準（temper.allow）
};

class Bench {
public:
    Bench(Module& module, Options options);

    double rate() const { return options_.rate; }
    double limit(double normal) const { return options_.limit.value_or(normal); }  // この項目の基準
    bool relaxed() const { return options_.limit.has_value(); }
    std::size_t samples(double seconds) const { return static_cast<std::size_t>(seconds * rate()); }
    const std::vector<Param>& params() const { return params_; }
    bool restarts(int param) const { return restarts_[static_cast<std::size_t>(param)]; }  // 変えると作り直しになる
    bool framed(int param) const { return framed_[static_cast<std::size_t>(param)]; }      // 共通の枠のつまみか
    int mix() const { return mix_; }        // Mix のつまみ。なければ -1
    int bypass() const { return bypass_; }  // Bypass のつまみ。なければ -1
    int channels() const { return channels_; }
    int sideChannels() const { return sideChannels_; }

    // 初期設定と、乱数の設定を count 個。Bypass は切っておく
    std::vector<Setting> settings(int count) const;
    Values random(Random& r) const;

    Bench at(double rate) const;  // 同じ製品を、別のレートで見る
    std::unique_ptr<Plugin> create() const { return module_.create(); }
    std::unique_ptr<Plugin> ready(const Values& values, std::uint32_t maxFrames = 4096, bool offline = false) const;  // 新しく作り、設定を入れて始める
    void start(Plugin& p, double rate, std::uint32_t maxFrames, bool offline = false) const;

    Sound noise(double seconds, std::uint64_t seed) const { return temper::noise(channels_, samples(seconds), seed); }
    Sound silence(double seconds) const { return Sound(channels_, samples(seconds)); }
    // 曲の from サンプル目から、テンポ 120 で流す。サイドチェーンの口があれば、別の雑音をつなぐ（in が無音の所は、そちらも無音）
    Take take(Sound in, std::int64_t from = 0) const;
    // 全部のつまみを、少しずつ動かす。製品が自分で決めるつまみは動かさない（ホストと製品のどちらが勝つかが、ブロックの長さで変わるため）
    std::vector<Curve> moves(Random& r, const Values& from, std::size_t frames) const;
    const std::vector<bool>& written() const;  // 製品が自分で値を決めるつまみ。初めに聞いたときに、試しに鳴らして調べる

private:
    Module& module_;
    Options options_;
    int mix_ = -1, bypass_ = -1, channels_ = 0, sideChannels_ = 0;
    std::vector<Param> params_;
    std::vector<bool> restarts_, framed_;
    mutable std::vector<bool> written_;  // 空なら、まだ調べていない
};

// blocks の長さを順に繰り返して流す。spent を渡すと、process() だけにかかった時間を足す
Sound play(Plugin& p, const Take& take, const std::vector<int>& blocks = {512}, std::uint64_t* spent = nullptr);

}  // namespace temper
