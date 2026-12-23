// 検査から見たプラグイン。.clap と .vst3 の違いは、ここより下に隠す
#pragma once
#include <cstdint>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

namespace temper {

struct Inspector;

constexpr int kChannels = 2;                     // モノかステレオだけ
constexpr std::uint32_t kEndless = 0xFFFFFFFFu;  // ずっと続く残響

// つまみの値は、どの形式でも 0〜1 で扱う。段階のあるものは「何番目 / (段階の数 - 1)」
struct Param {
    std::uint32_t id = 0;
    std::string name;
    int steps = 0;  // 段階の数。連続した値なら 0
    double initial = 0.0;
    bool automate = false, bypass = false, readOnly = false;
};

struct Point {
    std::uint32_t time = 0;  // ブロックの先頭から
    int param = 0;
    double value = 0.0;
};

struct Transport {
    bool playing = true;
    std::int64_t sample = 0;  // 曲の頭からのサンプル数
    double tempo = 120.0, beat = 0.0, bar = 0.0;
    int numerator = 4, denominator = 4;
};

struct Block {
    std::uint32_t frames = 0;
    const float* const* in = nullptr;
    const float* const* side = nullptr;  // つながっていなければ nullptr
    float* const* out = nullptr;
    const std::vector<Point>* points = nullptr;  // 時刻の順
    Transport transport;
};

class Plugin {
public:
    virtual ~Plugin() = default;

    const std::vector<Param>& params() const { return params_; }
    int channels() const { return channels_; }
    int sideChannels() const { return sideChannels_; }  // サイドチェーンの口がなければ 0
    virtual bool drawsLines() const = 0;                // 届いた点のあいだを、直線でつなぐ形式か

    virtual bool layout(int channels, int sideChannels, bool connected) = 0;  // connected はサイドチェーンをつなぐか
    virtual void set(const std::vector<double>& values) = 0;  // 止まっているときに、全部のつまみを入れる
    virtual bool start(double rate, std::uint32_t maxFrames, bool offline) = 0;
    virtual void stop() = 0;
    virtual void reset() = 0;
    virtual void process(const Block& block) = 0;
    virtual std::uint32_t latency() = 0;
    virtual std::uint32_t tail() = 0;

    virtual double value(int param) = 0;
    virtual std::string text(int param, double value) = 0;                       // できなければ空
    virtual bool parse(int param, const std::string& text, double& value) = 0;

    virtual bool save(std::vector<unsigned char>& data) = 0;
    virtual bool load(const std::vector<unsigned char>& data, std::size_t piece) = 0;  // 1 回に piece バイトずつ読ませる

    virtual bool takeRestart() = 0;    // 前に聞いてから、作り直しを頼まれたか
    virtual bool takeComplaint() = 0;  // 前に聞いてから、エラーを知らせてきたか（知らせる口のない形式では、いつも false）
    bool wrote(int param) const { return wrote_[static_cast<std::size_t>(param)]; }  // 作ってから今までに、このつまみの値を自分で決めて知らせてきたか

    const Inspector* inspector() const { return inspector_; }  // VOLUND で作っていなければ nullptr

protected:
    [[noreturn]] void broke() const;  // process() がエラーを返した
    void note(std::uint32_t id) {  // process() の途中で呼ばれるので、メモリを確保しない
        for (std::size_t i = 0; i < wrote_.size(); ++i)
            if (params_[i].id == id) wrote_[i] = true;
    }

    const Inspector* inspector_ = nullptr;
    std::vector<Param> params_;
    std::vector<bool> wrote_;  // params_ と同じ並び
    int channels_ = 0, sideChannels_ = 0;
};

// 音の計算の途中で止まった。what() は、分かれば、その場所と理由
struct Broken : std::runtime_error {
    using std::runtime_error::runtime_error;
};

class Module {
public:
    virtual ~Module() = default;
    virtual std::unique_ptr<Plugin> create() = 0;
};

// どれも、できなければ std::runtime_error を投げる
std::unique_ptr<Module> openClap(const std::string& path);
std::unique_ptr<Module> openVst3(const std::string& path);

}  // namespace temper
