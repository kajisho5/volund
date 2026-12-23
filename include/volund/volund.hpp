// VOLUND — 製品が使う C++ の API。約束するのはこのフォルダの中だけ（docs/spec.md 6 章）
#pragma once
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <type_traits>

#if defined(__FAST_MATH__) || defined(_M_FP_FAST)
#error "VOLUND は -ffast-math（/fp:fast）では使えない。計算の順を入れ替えられると、gain() の答えも、壊れた値（NaN）の見分けも狂う"
#endif

namespace volund {

// 格子：32 サンプルごとの区切り。再生中は曲の頭から数える。つまみの値と係数は、格子の頭でだけ変わる
inline constexpr int kGrid = 32;
inline constexpr int kMaxChannels = 2;

namespace detail {
struct Access;
class Arena;
struct ParamInfo;
struct Product;

// 値を整数の形で持ち、読むときに小数へ戻す。
// 出力（float）への書き込みと重ならないとコンパイラに伝わり、普通に書いたループがまとめて計算される
inline float asFloat(std::uint32_t bits) noexcept { return __builtin_bit_cast(float, bits); }
inline std::uint32_t asBits(float value) noexcept { return __builtin_bit_cast(std::uint32_t, value); }
}  // namespace detail

// dB をゲインにする：10^(db / 20)。-120〜+60 dB で誤差は 1/100 万未満。ループの中でまとめて計算できる
inline float gain(float db) noexcept {
    float x = db * 0.166096404744368f;
    x = x < -125.0f ? -125.0f : x;
    x = x > 125.0f ? 125.0f : x;
    const float shifted = x + 12582912.0f;  // 1.5 * 2^23：足すと、いちばん近い整数が下の桁に残る
    const std::uint32_t whole = detail::asBits(shifted) - 0x4B400000u;
    const float f = x - (shifted - 12582912.0f);
    float y = 1.5403530e-4f;  // 2^f（-0.5 <= f <= 0.5）
    y = y * f + 1.3333558e-3f;
    y = y * f + 9.6181291e-3f;
    y = y * f + 5.5504109e-2f;
    y = y * f + 2.4022651e-1f;
    y = y * f + 6.9314718e-1f;
    y = y * f + 1.0f;
    return y * detail::asFloat((whole + 127u) << 23);
}

// ---- パラメータ -------------------------------------------------------------

class ParamSet;

namespace detail {
class ParamBase {
public:
    ParamBase(const ParamBase&) = delete;
    ParamBase& operator=(const ParamBase&) = delete;

protected:
    ParamBase(ParamSet& set, int slot, std::uint32_t* values = nullptr, std::uint32_t* gains = nullptr);
    ~ParamBase() = default;
    void ask(double value) noexcept;

    friend struct Access;
    ParamSet* set_;
    std::uint32_t* line_;      // 格子 1 つぶんの値の置き場（下の Range と Level が持つ）
    std::uint32_t* gainLine_;  // 同じものをゲインに直した値の置き場
    const ParamInfo* info_ = nullptr;
    double x_ = 0.0;        // 今のホスト値（なめらかにつないだ途中）
    double goal_ = 0.0;     // つまみが指しているホスト値
    double plain_ = 0.0;    // 上を、人が読む単位に直した値
    double end_ = 0.0;      // この格子の終わりの値
    double request_ = 0.0;  // write() で頼まれた値
    std::int32_t index_ = 0;   // 段階の番号
    std::int32_t offset_ = 0;  // この区切りが、格子の何番目から始まるか
    bool changed_ = true, flat_ = true, requested_ = false;
};
}  // namespace detail

// 連続する値
class Range : public detail::ParamBase {
public:
    Range(ParamSet& set, int slot) : Range(set, slot, nullptr) {}

    // この区切りの i 番目の値。なめらかにつないだ途中の値
    float operator[](int i) const noexcept { return detail::asFloat(values_[offset_ + i]); }
    float now() const noexcept { return detail::asFloat(values_[0]); }      // この格子の頭での値
    float target() const noexcept { return static_cast<float>(plain_); }    // つまみが指している値
    bool changed() const noexcept { return changed_; }                      // 前の control() から変わったか
    // 製品が自分で値を決め、ホストに記録させる（学習ボタンなど）。次の格子から効く
    void write(float value) noexcept { ask(value); }

protected:
    Range(ParamSet& set, int slot, std::uint32_t* gains) : ParamBase(set, slot, values_, gains) {}

private:
    std::uint32_t values_[kGrid] = {};  // 格子 1 つぶん。つまみが動いたときだけ書き直す
};

// 連続する値のうち、単位が dB のもの
class Level final : public Range {
public:
    Level(ParamSet& set, int slot) : Range(set, slot, gains_) {}

    // この区切りの i 番目の値を、ゲインに直したもの。volund::gain(p.drive[i]) より速い
    float gain(int i) const noexcept { return detail::asFloat(gains_[offset_ + i]); }

private:
    std::uint32_t gains_[kGrid] = {};
};

// 段階のある値。格子の途中では変わらない
template <class E>
class Choice final : public detail::ParamBase {
public:
    Choice(ParamSet& set, int slot) : ParamBase(set, slot) {}
    operator E() const noexcept { return static_cast<E>(index_); }
    E value() const noexcept { return static_cast<E>(index_); }
    bool changed() const noexcept { return changed_; }
    void write(E value) noexcept { ask(static_cast<double>(static_cast<int>(value))); }
};

// volund.toml から作るヘッダーが継承する
class ParamSet {
public:
    ParamSet(const ParamSet&) = delete;
    ParamSet& operator=(const ParamSet&) = delete;

protected:
    explicit ParamSet(detail::ParamBase** slots) : slots_(slots) {}
    ~ParamSet() = default;

private:
    friend class detail::ParamBase;
    friend struct detail::Access;
    detail::ParamBase** slots_;
    bool requested_ = false;
};

namespace detail {
inline ParamBase::ParamBase(ParamSet& set, int slot, std::uint32_t* values, std::uint32_t* gains)
    : set_(&set), line_(values), gainLine_(gains) {
    set.slots_[slot] = this;
}
inline void ParamBase::ask(double value) noexcept {
    request_ = value;
    requested_ = set_->requested_ = true;
}

template <int N>
struct Slots {
    ParamBase* slot[N > 0 ? N : 1] = {};
};
template <int N>
struct ParamSetOf : private Slots<N>, public ParamSet {
    ParamSetOf() : ParamSet(Slots<N>::slot) {}
};
}  // namespace detail

// ---- 音の処理 ---------------------------------------------------------------

struct Setup {
    double rate = 48000.0;
    int channels = 2;
    bool offline = false;  // 書き出し中
    bool live = false;     // 録音スイッチが入っている。latency() は 0 を返す（設計書の段階 4。今はいつも false）

    // 音の記憶の置き場。0 で始まり、触るまでメモリを使わない。次の prepare() まで使える。
    // メモリが足りなければ std::bad_alloc を投げる（ホストには「始められない」と伝わる）
    template <class T>
    T* buffer(std::size_t count) const {
        static_assert(std::is_trivially_copyable_v<T> && alignof(T) <= 64, "数と、数だけの構造体に使う");
        return static_cast<T*>(take(count, sizeof(T)));
    }

private:
    friend struct detail::Access;
    void* take(std::size_t count, std::size_t size) const;
    detail::Arena* arena_ = nullptr;
};

struct Block {
    int frames = 0;    // 1〜32
    int channels = 0;  // 1 か 2
    const float* const* in = nullptr;
    float* const* out = nullptr;          // in とは必ず別の場所
    const float* const* side = nullptr;   // サイドチェーン。つながっていなければ nullptr
    int offset = 0;                       // 格子の何番目から始まるか（0〜31）。1 つの格子が、分かれて届くことがある
};

// 曲の速さと位置。格子の頭での値。ホストが教えないものは 0（拍子は 4/4）
struct Transport {
    bool playing = false;
    double tempo = 0.0;  // 1 分あたりの拍（4 分音符）
    double beat = 0.0;   // 曲の頭からの拍
    double bar = 0.0;    // 今の小節の頭の拍
    int numerator = 4, denominator = 4;
};

class EffectBase {
public:
    EffectBase() = default;
    EffectBase(const EffectBase&) = delete;
    EffectBase& operator=(const EffectBase&) = delete;
    virtual ~EffectBase() = default;

    virtual void prepare(const Setup&) {}  // このあと、必ず reset() が呼ばれる
    virtual void reset() {}
    virtual void control() {}
    virtual void process(Block& block) = 0;
    virtual int latency() const { return 0; }                    // サンプル数
    virtual double tail() const { return 0.1; }                  // 入力が止まってから 80 dB 下がるまでの秒数
    virtual double memory() const { return tail() * 1.5; }       // 今の音に影響する、いちばん古い音までの秒数

protected:
    float rate() const noexcept { return rate_; }
    const Transport& transport() const noexcept {
        asked_ = true;
        return transport_;
    }

private:
    friend struct detail::Access;
    virtual ParamSet& params() = 0;
    float rate_ = 48000.0f;
    mutable bool asked_ = false;  // transport() を読んだか
    Transport transport_;
};

template <class P>
class Effect : public EffectBase {
protected:
    P p;

private:
    ParamSet& params() override { return p; }
};

// ---- プラグインの口 ---------------------------------------------------------

namespace detail {

enum class Curve : std::uint8_t { Lin, Log, Skew, SymLog, Fader, Step };

struct ParamInfo {
    std::uint32_t n;  // volund.lock の番号
    const char* id;
    const char* name;
    const char* help;
    const char* unit;
    double min, max, def, k;
    float smoothMs;
    Curve curve;
    bool automate, restart;
    const char* minLabel;
    const char* maxLabel;
    const char* const* steps;
    int stepCount;
    int slot;  // 製品のパラメータなら、何番目か。共通の枠のものは -1
};

struct PageInfo {
    const char* name;
    std::uint32_t n[8];
};

struct PluginInfo {
    const char *id, *name, *version, *summary, *vendor, *url;
    const char* const* features;
    const char* vst3Features;
    const char *auType, *auSubtype, *auMaker, *auMakerName;
    unsigned char vst3Id[16];
    const ParamInfo* params;
    int paramCount;
    const PageInfo* pages;
    int pageCount;
    bool mono, stereo, sidechain;
    bool liveBypass;      // 録音スイッチが入っている間、Bypass にする（設計書の段階 4。まだ使っていない）
    bool replay = true;  // 2 回目の再生は計算しない（audio.replay）
};

struct Product {
    const PluginInfo& info;
    EffectBase* (*create)();
};
const Product& product();

}  // namespace detail
}  // namespace volund

namespace volund::detail {
// 2 つのクラス名が同じか。given の名前空間は見ない
constexpr bool sameClass(const char* given, const char* wanted) {
    const char* name = given;
    for (const char* c = given; *c != '\0'; ++c)
        if (*c == ':' || *c == ' ') name = c + 1;
    while (*name != '\0' && *name == *wanted) ++name, ++wanted;
    return *name == *wanted;
}
}  // namespace volund::detail

// 製品の C++ に 1 行だけ書く
#define VOLUND_PLUGIN(Class)                                                                              \
    static_assert(::volund::detail::sameClass(#Class, ::volund_gen::className),                           \
                  "volund.toml の plugin.class と、VOLUND_PLUGIN に渡したクラスの名前が違う");            \
    const ::volund::detail::Product& volund::detail::product() {                                          \
        static const Product it{::volund_gen::plugin, []() -> ::volund::EffectBase* { return new ::Class; }}; \
        return it;                                                                                        \
    }
