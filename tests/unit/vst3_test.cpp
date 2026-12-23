// VST3 の口。小さな代用のホストから、GetPluginFactory() を直接呼ぶ
#include "lab.hpp"
#include <pluginterfaces/base/ibstream.h>
#include <pluginterfaces/base/ipluginbase.h>
#include <pluginterfaces/vst/ivstaudioprocessor.h>
#include <pluginterfaces/vst/ivstcomponent.h>
#include <pluginterfaces/vst/ivsteditcontroller.h>
#include <pluginterfaces/vst/ivstparameterchanges.h>
#include <pluginterfaces/vst/ivstprocesscontext.h>
#include <atomic>
#include <cstring>
#include <map>
#include <memory>
#include <thread>

using namespace lab;
using namespace Steinberg;
using namespace Steinberg::Vst;

namespace {

// ---- 代用のホスト -----------------------------------------------------------

// ホストの部品。参照は数えるだけで、消えるのは持ち主と一緒
template <class I>
struct Part : I {
    std::atomic<int> refs{1};
    tresult PLUGIN_API queryInterface(const TUID, void** out) override { return *out = nullptr, kNoInterface; }
    uint32 PLUGIN_API addRef() override { return static_cast<uint32>(++refs); }
    uint32 PLUGIN_API release() override { return static_cast<uint32>(--refs); }
};

using Points = std::vector<std::pair<int32, double>>;

struct Queue final : Part<IParamValueQueue> {
    explicit Queue(ParamID id, Points list = {}) : n(id), points(std::move(list)) {}
    ParamID n;
    Points points;
    ParamID PLUGIN_API getParameterId() override { return n; }
    int32 PLUGIN_API getPointCount() override { return static_cast<int32>(points.size()); }
    tresult PLUGIN_API getPoint(int32 i, int32& time, ParamValue& value) override {
        if (i < 0 || i >= getPointCount()) return kInvalidArgument;
        time = points[static_cast<std::size_t>(i)].first;
        value = points[static_cast<std::size_t>(i)].second;
        return kResultOk;
    }
    tresult PLUGIN_API addPoint(int32 time, ParamValue value, int32& i) override {
        i = getPointCount();
        points.emplace_back(time, value);
        return kResultOk;
    }
};

struct Changes final : Part<IParameterChanges> {
    std::vector<std::unique_ptr<Queue>> queues;
    int32 PLUGIN_API getParameterCount() override { return static_cast<int32>(queues.size()); }
    IParamValueQueue* PLUGIN_API getParameterData(int32 i) override { return queues[static_cast<std::size_t>(i)].get(); }
    IParamValueQueue* PLUGIN_API addParameterData(const ParamID& n, int32& i) override {
        for (i = 0; i < getParameterCount(); ++i)
            if (queues[static_cast<std::size_t>(i)]->n == n) return getParameterData(i);
        queues.push_back(std::make_unique<Queue>(n));
        return getParameterData(i);
    }
    void add(ParamID n, Points points) { queues.push_back(std::make_unique<Queue>(n, std::move(points))); }
};

struct Stream final : Part<IBStream> {
    explicit Stream(std::string bytes = "", std::size_t most = SIZE_MAX) : data(std::move(bytes)), step(most) {}
    std::string data;
    std::size_t step, at = 0;  // step は、1 回に受け渡しする長さの上限
    tresult PLUGIN_API read(void* to, int32 n, int32* got) override {
        const std::size_t k = std::min({data.size() - at, step, static_cast<std::size_t>(n)});
        std::memcpy(to, data.data() + at, k);
        at += k;
        *got = static_cast<int32>(k);
        return kResultOk;
    }
    tresult PLUGIN_API write(void* from, int32 n, int32* put) override {
        *put = static_cast<int32>(std::min(step, static_cast<std::size_t>(n)));
        data.append(static_cast<const char*>(from), static_cast<std::size_t>(*put));
        return kResultOk;
    }
    tresult PLUGIN_API seek(int64, int32, int64*) override { return kNotImplemented; }
    tresult PLUGIN_API tell(int64*) override { return kNotImplemented; }
};

struct Handler final : Part<IComponentHandler> {
    std::atomic<int> restarts{0};
    std::vector<int32> flags;                       // 作り直しの頼み方
    std::vector<std::pair<ParamID, double>> edits;  // つまみの知らせ。動かし始めは値を −1、動かし終わりは −2 とする
    std::atomic<bool> processing{false};
    bool tangled = false;                           // process() の途中で頼まれた
    IComponent* obeys = nullptr;                    // あれば、頼まれたら入れ直す
    int32 obeysTo = 0;                              // どの頼み方に応じるか
    tresult PLUGIN_API beginEdit(ParamID n) override { return edits.emplace_back(n, -1.0), kResultOk; }
    tresult PLUGIN_API performEdit(ParamID n, ParamValue v) override { return edits.emplace_back(n, v), kResultOk; }
    tresult PLUGIN_API endEdit(ParamID n) override { return edits.emplace_back(n, -2.0), kResultOk; }
    tresult PLUGIN_API restartComponent(int32 how) override {
        restarts += how == kLatencyChanged;
        flags.push_back(how);
        tangled = tangled || processing;
        if (obeys != nullptr && (how & obeysTo) != 0) obeys->setActive(0), obeys->setActive(1);
        return kResultOk;
    }
};

double normal(std::uint32_t param, double host) {  // ホスト値 → VST3 の 0〜1
    const int steps = kInfo.params[param - 1].stepCount;
    return steps > 0 ? host / (steps - 1) : host;
}

class Host {
public:
    explicit Host(const std::vector<lab::Event>& settings = {}, double rate = 48000.0) {
        PClassInfo info;
        REQUIRE(GetPluginFactory()->getClassInfo(0, &info) == kResultOk);
        REQUIRE(GetPluginFactory()->createInstance(info.cid, IComponent_iid, reinterpret_cast<void**>(&component)) == kResultOk);
        REQUIRE(component->queryInterface(IAudioProcessor_iid, reinterpret_cast<void**>(&audio)) == kResultOk);
        REQUIRE(component->queryInterface(IEditController_iid, reinterpret_cast<void**>(&controller)) == kResultOk);
        component->initialize(nullptr);
        for (BusDirection main : {kInput, Vst::kOutput}) REQUIRE(component->activateBus(kAudio, main, 0, 1) == kResultOk);
        controller->setComponentHandler(&handler);
        for (const lab::Event& e : settings) controller->setParamNormalized(e.param, normal(e.param, e.value));
        for (int i = 0; i < kInfo.paramCount; ++i) now_[kInfo.params[i].n] = controller->getParamNormalized(kInfo.params[i].n);
        start(rate);
    }
    ~Host() {
        CHECK(failed_ == 0);
        stop();
        component->terminate();
        audio->release();
        controller->release();
        component->release();
        CHECK(handler.refs.load() == 1);
    }
    Host(const Host&) = delete;
    Host& operator=(const Host&) = delete;

    void start(double rate) {
        ProcessSetup setup{kRealtime, kSample32, 4096, rate};
        REQUIRE(audio->setupProcessing(setup) == kResultOk);
        REQUIRE(component->setActive(1) == kResultOk);
        REQUIRE(audio->setProcessing(1) == kResultOk);
    }
    void stop() {
        audio->setProcessing(0);
        component->setActive(0);
    }
    // サイドチェーンの口を入れるか切る。side は、切っている間も渡し続ける
    void connect(bool on) {
        stop();
        REQUIRE(component->activateBus(kAudio, kInput, 1, on) == kResultOk);
        start(48000.0);
    }

    // 1 ブロックを、in と out の at から処理して、silenceFlags を返す
    uint64 block(const Audio& in, Audio& out, std::size_t at, int32 frames, IParameterChanges* changes = nullptr) {
        const Audio& key = side != nullptr ? *side : in;
        float* from[] = {const_cast<float*>(in.ch[0].data()) + at, const_cast<float*>(in.ch[1].data()) + at};
        float* second[] = {const_cast<float*>(key.ch[0].data()) + at, const_cast<float*>(key.ch[1].data()) + at};
        float* to[] = {out.ch[0].data() + at, out.ch[1].data() + at};
        AudioBusBuffers input[2], output;
        input[0].numChannels = output.numChannels = 2;
        input[1].numChannels = sideChannels;
        input[0].channelBuffers32 = from;
        input[1].channelBuffers32 = second;
        output.channelBuffers32 = to;
        ProcessData data;
        data.numSamples = frames;
        data.numInputs = side != nullptr ? 2 : 1;
        data.numOutputs = 1;
        data.inputs = input;
        data.outputs = &output;
        data.inputParameterChanges = changes;
        data.outputParameterChanges = told;
        data.processContext = context;
        process(data);
        return output.silenceFlags;
    }
    void process(ProcessData& data) {
        const NoMemory guard;
        handler.processing = true;
        failed_ += audio->process(data) != kResultOk;
        handler.processing = false;
    }

    // lab::Rig::run() と同じ。値は、同じ時刻の 2 点（前の値と新しい値）で跳ばす
    Audio run(const Audio& in, const std::vector<lab::Event>& events = {}, int cut = 64) {
        Dice dice(static_cast<unsigned>(-cut));
        Audio out(in.size());
        auto next = events.begin();
        for (std::size_t at = 0; at < in.size();) {
            const auto frames = std::min(in.size() - at, static_cast<std::size_t>(cut > 0 ? cut : dice.below(200)));
            Changes changes;
            for (; next != events.end() && next->at < at + frames; ++next) {
                int32 i = 0;
                IParamValueQueue* queue = changes.addParameterData(next->param, i);
                double& now = now_[next->param];
                queue->addPoint(static_cast<int32>(next->at - at), now, i);
                queue->addPoint(static_cast<int32>(next->at - at), now = normal(next->param, next->value), i);
            }
            block(in, out, at, static_cast<int32>(frames), &changes);
            at += frames;
        }
        return out;
    }

    IComponent* component = nullptr;
    IAudioProcessor* audio = nullptr;
    IEditController* controller = nullptr;
    Handler handler;
    Changes* told = nullptr;  // 製品が決めた値の受け取り
    ProcessContext* context = nullptr;
    const Audio* side = nullptr;
    int32 sideChannels = 2;

private:
    std::map<ParamID, double> now_;
    int failed_ = 0;
};

std::string stateOf(const Host& host, std::size_t step = SIZE_MAX) {
    Stream s("", step);
    REQUIRE(host.component->getState(&s) == kResultOk);
    return s.data;
}

// ---- 製品 -------------------------------------------------------------------

struct Counted : Gain {
    static inline int alive = 0;
    Counted() { ++alive; }
    ~Counted() override { --alive; }
};

// 音を始めている間に、作り直しが要るつまみを動かされる
struct Slow : Late {
    static inline IEditController* touched = nullptr;
    void prepare(const Setup& s) override {
        Late::prepare(s);
        if (touched != nullptr) touched->setParamNormalized(kSize, 1.0);
    }
};

// 3 番目の格子で、level を 0.75 にする
struct Learner : Effect {
    void reset() override { grid_ = 0; }
    void control() override {
        if (grid_++ == 3) p.level.write(0.75f);
    }
    void process(Block& b) override {
        for (int c = 0; c < b.channels; ++c) std::copy_n(b.in[c], b.frames, b.out[c]);
    }

private:
    int grid_ = 0;
};

constexpr std::initializer_list<std::uint32_t> kAllKnobs = {kBypass, kMix, lab::kOutput, kAuto, kDelta, kGain, kLevel, kMode};

// 自動化の線。折れ目のあいだは直線で、同じ時刻の 2 つの折れ目では跳ぶ。初めと終わりは平ら
struct Drawn {
    std::vector<std::pair<int, double>> bends;
    double at(int x) const {  // 同じ時刻に 2 つあれば、あとのほう
        double x1 = -1.0, y1 = bends.front().second;
        for (const auto& [x2, y2] : bends) {
            if (x < x2) return y1 + (y2 - y1) / (x2 - x1) * (x - x1);
            x1 = x2, y1 = y2;
        }
        return y1;
    }
    bool flatAfter(int x) const { return at(x + 1) == at(x); }
    // from から frames サンプルのブロックに、VST3 の決まりどおりのホストが送る点。全部の折れ目と、動いている間のブロックの最後
    Points points(int from, int frames) const {
        Points out;
        for (const auto& [x, y] : bends)
            if (x >= from && x < from + frames) out.emplace_back(x - from, y);
        const int last = from + frames - 1;
        if ((out.empty() || out.back().first < frames - 1) && !flatAfter(last - 1 < 0 ? 0 : last - 1)) out.emplace_back(frames - 1, at(last));
        // 頭の点は、値が前のままなら省いてよい
        if (out.size() > 1 && out.front().first == 0 && out[1].first > 0 && from > 0 && out.front().second == at(from - 1) && out.back().first == frames - 1) out.erase(out.begin());
        return out;
    }
};

}  // namespace

// ---- つまみの点 -------------------------------------------------------------

TEST_CASE("VST3：点と点のあいだは直線。同じ時刻の 2 点は跳ぶ") {
    use<Scope>();
    Dice dice(61);
    for (int song = 0; song < 40; ++song) {
        Drawn curve{{{0, 0.0}}};
        for (int x = 0; x < 20000;) {
            if (dice.below(4) != 0) x += 1 + dice.below(dice.below(2) == 0 ? 60 : 3000);
            curve.bends.emplace_back(x, dice.below(4) == 0 ? curve.bends.back().second : dice.unit());
            if (curve.bends.size() > 2 && curve.bends[curve.bends.size() - 3].first == x) curve.bends.pop_back();  // 同じ時刻には 2 つまで
        }
        Host host;
        double worst = 0.0, held = 0.0;
        for (int at = 0; at < 20000;) {
            const int frames = 1 + dice.below(dice.below(3) == 0 ? 40 : 700);
            Changes changes;
            changes.add(kLevel, curve.points(at, frames));
            const Audio in(static_cast<std::size_t>(frames));
            Audio out = in;
            host.block(in, out, 0, frames, &changes);
            for (int i = 0; i < frames; ++i) {
                if ((at + i) % kGrid == 0) held = curve.at(at + i);
                worst = std::max(worst, std::fabs(out.ch[1][static_cast<std::size_t>(i)] - held));
            }
            at += frames;
        }
        CAPTURE(song);
        CHECK(worst < 1e-6);
    }
}

TEST_CASE("VST3：折れ目の点しか送らないホストでも、ブロックの長さで音が変わらない") {
    use<Gain>();
    const std::vector<std::pair<int, double>> bends = {{700, 0.2}, {1500, 0.6}, {5000, 0.9}, {5021, 0.7}, {9333, 0.4}, {12288, 0.5}, {12800, 0.3}, {15001, 1.0}, {20481, 0.0}};
    const auto play = [&](int cut) {
        Host host;
        const Audio in = noise(24000, 0.5, 5);
        Audio out = in;
        for (std::size_t at = 0; at < in.size();) {
            const std::size_t frames = std::min(in.size() - at, static_cast<std::size_t>(cut));
            Points points;
            for (const auto& [when, value] : bends)
                if (static_cast<std::size_t>(when) >= at && static_cast<std::size_t>(when) < at + frames) points.emplace_back(static_cast<int32>(static_cast<std::size_t>(when) - at), value);
            Changes changes;
            if (!points.empty()) changes.add(kGain, points);
            host.block(in, out, at, static_cast<int32>(frames), &changes);
            at += frames;
        }
        return out;
    };
    const Audio once = play(32);
    for (int cut : {1, 37, 64, 480, 1024, 2048, 4096}) {
        CAPTURE(cut);
        CHECK(differsAt(play(cut), once) == -1);
    }
}

TEST_CASE("VST3：段階のつまみは、点の時刻で切り替わり、途中の段階を通らない") {
    use<Digits>();
    for (int time : {0, 1, 31, 32, 33, 100, 199}) {
        Host host;
        const Audio in(300);
        Audio out = in;
        Changes changes;
        changes.add(kMode, {{time, 1.0}});
        host.block(in, out, 0, 200, &changes);
        host.block(in, out, 200, 100);
        const int head = (time + kGrid - 1) / kGrid * kGrid;
        CAPTURE(time);
        CHECK(std::vector<float>(out.ch[0]) == make(300, [&](int, int i) { return i >= head ? 2.0f : 0.0f; }).ch[0]);
    }
}

TEST_CASE("VST3：0〜1 と段階の番号の対応は、VST3 の決まりのとおり") {
    use<Digits>();
    const struct {
        double value;
        int step;
    } table[] = {{0, 0}, {0.33, 0}, {0.34, 1}, {0.5, 1}, {0.66, 1}, {0.67, 2}, {1, 2}};
    Host host;
    for (const auto& t : table) {
        CAPTURE(t.value);
        CHECK(host.controller->setParamNormalized(kMode, t.value) == kResultOk);
        CHECK(host.controller->getParamNormalized(kMode) == t.step / 2.0);
        const Audio in(64);
        Audio out = in;
        Changes changes;
        changes.add(kMode, {{0, t.value}});
        host.block(in, out, 0, 64, &changes);
        CHECK(out.ch[0].back() == static_cast<float>(t.step));
    }
}

TEST_CASE("VST3：変な点でも落ちず、範囲の中に収まり、並びの最後の値に落ち着く") {
    use<Scope>();
    const struct {
        const char* what;
        Points points;
        double last;
    } strange[] = {{"順番が逆", {{50, 0.9}, {10, 0.1}}, 0.1},
                   {"ブロックより後ろ", {{20, 0.4}, {5000, 0.8}}, 0.8},
                   {"ブロックより前", {{-7, 0.3}, {-7, 0.6}}, 0.6},
                   {"いちばん端の時刻", {{INT32_MIN, 0.1}, {INT32_MAX, 0.7}}, 0.7},
                   {"範囲の外の値", {{5, -3.0}, {60, 7.0}}, 1.0},
                   {"有限でない値", {{5, INFINITY}, {40, -INFINITY}, {60, std::nan("")}}, 0.0},
                   {"点が 0 個", {}, 0.5}};
    for (const auto& s : strange) {
        Host host({{0, kLevel, 0.5}});
        const Audio in(200);
        Audio out = in;
        Changes changes;
        changes.add(kLevel, s.points);
        host.block(in, out, 0, 100, &changes);
        host.block(in, out, 100, 100);
        CAPTURE(s.what);
        CHECK(std::all_of(out.ch[1].begin(), out.ch[1].end(), [](float x) { return x >= 0.0f && x <= 1.0f; }));
        CHECK(out.ch[1].back() == static_cast<float>(s.last));
        CHECK(host.controller->getParamNormalized(kLevel) == s.last);
    }
}

TEST_CASE("VST3：知らない番号、読めない点、空の列、多すぎる列があっても、ほかのつまみは効く") {
    struct Unreadable final : Part<IParamValueQueue> {
        ParamID PLUGIN_API getParameterId() override { return kLevel; }
        int32 PLUGIN_API getPointCount() override { return 3; }
        tresult PLUGIN_API getPoint(int32, int32&, ParamValue&) override { return kResultFalse; }
        tresult PLUGIN_API addPoint(int32, ParamValue, int32&) override { return kResultFalse; }
    };
    struct Odd final : Part<IParameterChanges> {
        Unreadable unreadable;
        Changes good;
        int32 PLUGIN_API getParameterCount() override { return good.getParameterCount() + 2; }
        IParamValueQueue* PLUGIN_API getParameterData(int32 i) override { return i == 0 ? nullptr : i == 1 ? &unreadable : good.getParameterData(i - 2); }
        IParamValueQueue* PLUGIN_API addParameterData(const ParamID&, int32&) override { return nullptr; }
    } changes;
    for (ParamID unknown : {0u, 999u, 0xFFFFFFFFu}) changes.good.add(unknown, {{0, 1.0}});
    for (int k = 0; k < 40; ++k) changes.good.add(kLevel, {{0, k / 40.0}, {10, 0.75}});
    changes.good.add(kGain, {{0, 1.0}});

    use<Scope>();
    Host host;
    const Audio in(48000);
    Audio out = in;
    host.block(in, out, 0, 100, &changes);
    host.block(in, out, 100, 47900);
    CHECK(out.ch[1].back() == 0.75f);
    CHECK(out.ch[0].back() == 12.0f);
}

// ---- 音 ---------------------------------------------------------------------

TEST_CASE("VST3：どこで切っても、CLAP とビット単位で同じ音") {
    use<Echo>();
    const Audio in = noise(20000);
    const std::vector<lab::Event> events = knobs(20000, 200, kAllKnobs, 62);
    const Audio clap = Rig().run(in, events, 1024);
    for (int cut : {1, 7, 32, 37, 64, 1024, -1, -2}) {
        CAPTURE(cut);
        CHECK(differsAt(Host().run(in, events, cut), clap) == -1);
    }
}

TEST_CASE("VST3：フレームが 0 でも、つまみは変わる") {
    use<Scope>();
    Host host;
    Changes changes;
    changes.add(kLevel, {{0, 0.25}, {0, 0.75}});
    changes.add(kMode, {{0, 1.0}});
    for (int32 frames : {0, -1}) {
        ProcessData data;
        data.numSamples = frames;
        data.inputParameterChanges = &changes;
        host.process(data);
    }
    CHECK(host.controller->getParamNormalized(kLevel) == 0.75);
    CHECK(host.controller->getParamNormalized(kMode) == 1.0);
    CHECK(host.run(Audio(64)).ch[1].front() == 0.75f);
}

TEST_CASE("VST3：入力や出力の場所がなくても落ちず、ある分は正しい") {
    use<Gain>();
    const Audio in = noise(100);
    float *both[] = {const_cast<float*>(in.ch[0].data()), const_cast<float*>(in.ch[1].data())}, *right[] = {nullptr, both[1]}, *none[] = {nullptr, nullptr};
    const auto run = [&](float** from, int32 inputs, bool outputs, float** to, int32 channels = 2) {
        Host host({{0, kGain, 60.0 / 72.0}});  // 0 dB
        AudioBusBuffers input, output;
        input.numChannels = 2;
        output.numChannels = channels;
        input.channelBuffers32 = from;
        output.channelBuffers32 = to;
        ProcessData data;
        data.numSamples = 100;
        data.numInputs = inputs;
        data.inputs = inputs > 0 ? &input : nullptr;
        data.numOutputs = outputs ? 1 : 0;
        data.outputs = outputs ? &output : nullptr;
        host.process(data);
    };
    const auto heard = [&](float** from, int32 inputs) {
        Audio out = noise(100, 1.0, 9);
        float* to[] = {out.ch[0].data(), out.ch[1].data()};
        run(from, inputs, true, to);
        return out;
    };
    CHECK(differsAt(heard(both, 1), in) == -1);
    CHECK(differsAt(heard(both, 0), Audio(100)) == -1);
    CHECK(differsAt(heard(nullptr, 1), Audio(100)) == -1);
    CHECK(differsAt(heard(none, 1), Audio(100)) == -1);
    CHECK(differsAt(heard(right, 1), make(100, [&](int c, int i) { return c == 0 ? 0.0f : in.ch[1][static_cast<std::size_t>(i)]; })) == -1);

    run(both, 1, false, nullptr);
    run(both, 1, true, nullptr);
    run(both, 1, true, none);
    std::vector<float> only(100);
    float* second[] = {nullptr, only.data()};
    run(both, 1, true, second);
    CHECK(only == in.ch[1]);
    float* three[] = {nullptr, nullptr, only.data()};
    run(both, 1, true, three, 3);
    CHECK(only == std::vector<float>(100));  // 決めた数より多いチャンネルは無音
}

TEST_CASE("VST3：入力と出力が同じ場所でも、同じ音") {
    use<Echo>();
    const Audio in = noise(5000);
    const Audio apart = Host().run(in);
    Host host;
    Audio same = in;
    for (std::size_t at = 0; at < 5000; at += 50) host.block(same, same, at, 50);
    CHECK(differsAt(same, apart) == -1);
}

TEST_CASE("VST3：サイドチェーンの音と、曲の速さと位置が、製品に届く") {
    use<Key>(kSideInfo);
    const Audio key = noise(640);
    ProcessContext context{};
    context.tempo = 90.0;
    context.projectTimeMusic = 7.25;
    context.barPositionMusic = 6.0;
    context.timeSigNumerator = 3;
    context.timeSigDenominator = 8;
    Host host;
    host.side = &key;
    host.connect(true);
    host.context = &context;
    CHECK(differsAt(host.run(Audio(640), {}, 32), key) == -1);
    CHECK_FALSE(Key::heard.playing);
    CHECK(Key::heard.tempo == 0.0);  // 「分かる」という印のないものは、使わない
    CHECK(Key::heard.beat == 0.0);
    CHECK(Key::heard.bar == 0.0);
    CHECK(Key::heard.numerator == 4);

    context.state = ProcessContext::kPlaying | ProcessContext::kTempoValid | ProcessContext::kProjectTimeMusicValid | ProcessContext::kBarPositionValid | ProcessContext::kTimeSigValid;
    host.run(Audio(640), {}, 32);
    CHECK(Key::heard.playing);
    CHECK(Key::heard.tempo == 90.0);
    CHECK(Key::heard.beat == 7.25);
    CHECK(Key::heard.bar == 6.0);
    CHECK(Key::heard.numerator == 3);
    CHECK(Key::heard.denominator == 8);

    SpeakerArrangement ins[] = {SpeakerArr::kStereo, SpeakerArr::kMono}, outs[] = {SpeakerArr::kStereo};
    host.stop();
    REQUIRE(host.audio->setBusArrangements(ins, 2, outs, 1) == kResultOk);
    host.start(48000.0);
    host.sideChannels = 1;  // モノラルなら、左右の両方に入る
    CHECK(differsAt(host.run(Audio(640), {}, 32), make(640, [&](int, int i) { return key.ch[0][static_cast<std::size_t>(i)]; })) == -1);
}

TEST_CASE("VST3：つながっていないサイドチェーンは、製品には nullptr で届く（仕様 6.3）") {
    use<Key>(kSideInfo);
    const Audio in = noise(64), silence(64);
    Host host;
    host.side = &silence;
    host.run(in);
    CHECK_FALSE(Key::connected);  // どの口も、ホストが入れるまでは切れている（ivstcomponent.h）
    for (bool on : {true, false}) {
        host.connect(on);
        host.run(in);
        CAPTURE(on);
        CHECK(Key::connected == on);
    }
}

TEST_CASE("VST3：silenceFlags は、音の入ったブロックに付かず、休んでいる間は付く") {
    const Audio in = bursts(60000, 300, 3000, 63);
    int wrong = 0, silent = 0, missed = 0;
    const auto check = [&] {
        Host host;
        Audio out = in;
        const auto quiet = [](const Audio& a, std::size_t from, std::size_t to) {
            return std::all_of(a.ch[0].begin() + static_cast<std::ptrdiff_t>(from), a.ch[0].begin() + static_cast<std::ptrdiff_t>(to), [](float x) { return x == 0.0f; });
        };
        bool before = false;
        for (std::size_t at = 0; at + 40 <= in.size(); at += 40) {
            const uint64 flags = host.block(in, out, at, 40);
            silent += flags == 3;
            wrong += flags != 0 && !quiet(out, at, at + 40);
            missed += before && flags != 3 && quiet(in, at, at + 40);
            before = flags == 3;
        }
    };
    use<Gain>(), check();
    use<Late>(), check();
    use<Echo>(), check();
    CHECK(wrong == 0);
    CHECK(missed == 0);
    CHECK(silent > 100);
}

TEST_CASE("VST3：止めて再開したあとと、入れ直したあとは、新しく作ったときとビット単位で同じ") {
    use<Echo>();
    const Audio in = noise(5000), fresh = Host().run(in);
    Host host;
    host.run(noise(1001));
    host.audio->setProcessing(0);
    host.audio->setProcessing(1);
    CHECK(differsAt(host.run(in), fresh) == -1);
    host.stop();
    host.start(96000.0);
    host.run(noise(1001));
    host.stop();
    host.start(48000.0);
    CHECK(differsAt(host.run(in), fresh) == -1);
}

// ---- つまみの一覧、保存、作り直し -------------------------------------------

TEST_CASE("VST3：つまみの一覧と、表示の文字") {
    use<Gain>();
    Host host;
    REQUIRE(host.controller->getParameterCount() == kInfo.paramCount);
    for (int i = 0; i < kInfo.paramCount; ++i) {
        ParameterInfo info;
        REQUIRE(host.controller->getParameterInfo(i, info) == kResultOk);
        const ParamInfo& p = kInfo.params[i];
        CAPTURE(p.id);
        CHECK(info.id == p.n);
        CHECK(info.stepCount == (p.stepCount > 0 ? p.stepCount - 1 : 0));
        CHECK(((info.flags & ParameterInfo::kIsBypass) != 0) == (i == 0));
        CHECK(host.controller->getParamNormalized(info.id) == info.defaultNormalizedValue);
        for (double value : {0.0, 0.2, 0.5, 0.9, 1.0}) {
            String128 text = {}, again = {};
            double back = -1.0;
            CHECK(host.controller->getParamStringByValue(info.id, value, text) == kResultOk);
            CHECK(host.controller->getParamValueByString(info.id, text, back) == kResultOk);
            CHECK(host.controller->getParamStringByValue(info.id, back, again) == kResultOk);
            CHECK(std::u16string(text) == again);
        }
    }
    String128 text = {};
    CHECK(host.controller->getParamStringByValue(kGain, 0.5, text) == kResultOk);
    CHECK(std::u16string(text) == u"-24.0 dB");
    CHECK(host.controller->normalizedParamToPlain(kGain, 0.5) == -24.0);
    CHECK(host.controller->plainParamToNormalized(kGain, -24.0) == 0.5);
    CHECK(host.controller->getParamStringByValue(999, 0.5, text) != kResultOk);
}

TEST_CASE("VST3：保存は CLAP と同じ中身で、少しずつ渡されても、後ろに別のデータがあってもよい") {
    use<Gain>();
    const std::vector<lab::Event> settings = {{0, kGain, 0.3}, {0, kMix, 0.5}, {0, kMode, 2}, {0, kSize, 1}};
    Host host(settings);
    const std::string saved = Rig(settings).save();
    for (std::size_t step : {std::size_t{1}, std::size_t{13}, SIZE_MAX}) {
        CHECK(stateOf(host, step) == saved);
        Host other;
        Stream from(saved + "別のデータ", step);
        CHECK(other.component->setState(&from) == kResultOk);
        CHECK(from.at == saved.size());
        CHECK(stateOf(other) == saved);
        CHECK(other.controller->getParamNormalized(kMode) == 1.0);
    }
    Stream broken(saved.substr(0, 50));
    CHECK(host.component->setState(&broken) != kResultOk);
    CHECK(host.component->setState(nullptr) != kResultOk);
    CHECK(stateOf(host) == saved);
}

TEST_CASE("VST3：作り直しの頼みは、音声スレッドで起きても、メインスレッドから 1 回だけ伝わる") {
    use<Late>();
    Host host;
    std::thread([&] { host.run(noise(200), {{100, kSize, 1}}); }).join();
    CHECK(host.handler.restarts.load() == 0);
    CHECK(host.audio->getLatencySamples() == 100);
    CHECK(host.controller->getParamNormalized(kSize) == 1.0);
    CHECK(host.handler.restarts.load() == 1);
    host.controller->getParamNormalized(kSize);
    CHECK(host.handler.restarts.load() == 1);
    host.stop();
    host.start(48000.0);
    CHECK(host.audio->getLatencySamples() == 1000);
    CHECK(host.controller->setParamNormalized(kSize, 0.0) == kResultOk);
    CHECK(host.handler.restarts.load() == 2);
}

TEST_CASE("VST3：製品が決めた値は、1 回だけホストに届く") {
    use<Learner>();
    Host host;
    Changes told;
    host.told = &told;
    host.run(noise(1000));
    REQUIRE(told.queues.size() == 1);
    CHECK(told.queues[0]->n == kLevel);
    REQUIRE(told.queues[0]->points.size() == 1);
    CHECK(told.queues[0]->points[0].second == 0.75);
    CHECK(host.controller->getParamNormalized(kLevel) == 0.75);
}

TEST_CASE("VST3：製品が決めた値は、その前にホストが送った値では消えない。あとから送った値では変わる") {
    use<Learner>();  // 97〜128 サンプル目の格子で書く
    for (const auto& turn : std::initializer_list<std::pair<std::vector<lab::Event>, double>>{
             {{{10, kLevel, 0.2}}, 0.75},
             {{{10, kLevel, 0.2}, {900, kGain, 3.0}}, 0.75},  // ほかのつまみの点が、まだ続く
             {{{10, kLevel, 0.2}, {500, kLevel, 0.3}}, 0.3},
         }) {
        Host host;
        host.run(noise(1000), turn.first, 1000);
        CAPTURE(turn.first.size());
        CHECK(host.controller->getParamNormalized(kLevel) == doctest::Approx(turn.second).epsilon(1e-9));
    }
}

TEST_CASE("VST3：参照の数え方。最後の 1 つを放したときに消える") {
    use<Counted>();
    PClassInfo info;
    IPluginFactory* factory = GetPluginFactory();
    REQUIRE(factory->countClasses() == 1);
    REQUIRE(factory->getClassInfo(0, &info) == kResultOk);
    const auto create = [&](const char* cid, const TUID iid) {
        FUnknown* made = nullptr;
        factory->createInstance(cid, iid, reinterpret_cast<void**>(&made));
        return made;
    };
    FUnknown* it = create(info.cid, IComponent_iid);
    REQUIRE(it != nullptr);
    CHECK(Counted::alive == 1);
    for (const TUID* iid : {&FUnknown_iid, &IPluginBase_iid, &IAudioProcessor_iid, &IEditController_iid}) {
        FUnknown* other = nullptr;
        CHECK(it->queryInterface(*iid, reinterpret_cast<void**>(&other)) == kResultOk);
        REQUIRE(other != nullptr);
        CHECK(other->addRef() == 3);
        CHECK(it->release() == 2);
        CHECK(it->release() == 1);
    }
    FUnknown* unknown = it;
    CHECK(it->queryInterface(IBStream_iid, reinterpret_cast<void**>(&unknown)) == kNoInterface);
    CHECK(unknown == nullptr);

    Handler handler, second;
    IEditController* controller = nullptr;
    REQUIRE(it->queryInterface(IEditController_iid, reinterpret_cast<void**>(&controller)) == kResultOk);
    for (Handler* h : {&handler, &handler, &second, &handler}) controller->setComponentHandler(h);
    CHECK(handler.refs.load() == 2);
    CHECK(second.refs.load() == 1);
    CHECK(controller->release() == 1);
    CHECK(Counted::alive == 1);
    CHECK(it->release() == 0);
    CHECK(Counted::alive == 0);
    CHECK(handler.refs.load() == 1);  // terminate() を呼ばれずに捨てられても、返す

    CHECK(create(info.cid, IBStream_iid) == nullptr);
    CHECK(create(IComponent_iid, IComponent_iid) == nullptr);
    CHECK(Counted::alive == 0);
}

TEST_CASE("VST3：音を処理しながら、メインスレッドで保存・読み込み・つまみの操作を続ける") {
    use<Late>();
    Host host;
    const std::string states[] = {stateOf(Host({{0, kGain, 0.2}})), stateOf(Host({{0, kMix, 0.2}, {0, kMode, 2}}))};
    std::atomic<bool> stop{false};
    std::atomic<int> rounds{0};
    std::thread audio([&] {
        const Audio in = bursts(4800, 900, 900, 64);
        const std::vector<lab::Event> events = knobs(4800, 100, {kBypass, kMix, kAuto, kGain, kMode, kSize}, 65);  // 作り直しは、こちらだけが頼む
        for (; !stop; ++rounds) host.run(in, events, -1);
    });
    for (int k = 0; k < 1000 || rounds < 10; ++k) {
        Stream from(states[k % 2]);
        CHECK(host.component->setState(&from) == kResultOk);
        CHECK(stateOf(host).size() == states[0].size());
        const auto n = static_cast<ParamID>(1 + k % (kSize - 1));
        String128 text;
        CHECK(host.controller->getParamStringByValue(n, host.controller->getParamNormalized(n), text) == kResultOk);
        CHECK(host.controller->setParamNormalized(n, k % 11 / 10.0) == kResultOk);
        CHECK(host.audio->getTailSamples() >= host.audio->getLatencySamples());
    }
    stop = true;
    audio.join();
    host.controller->getParamNormalized(kSize);  // 最後に起きた頼みは、次に呼ばれたときに届く
    CHECK(host.handler.restarts.load() > 0);  // 応じないホストなので、変わるたびにまた頼む
}

TEST_CASE("VST3：音声スレッドで、メモリを確保も解放もしない" * doctest::skip(!kCountsMemory)) {
    const long before = memoryCalls();
    use<Echo>();
    Host host;
    host.run(bursts(48000, 900, 3000, 66), knobs(48000, 50, kAllKnobs, 67), -3);
    CHECK(memoryCalls() == before);
}

TEST_CASE("VST3：止めている間に呼ばれたら、無音を出す") {
    use<Gain>();
    Host host;
    host.stop();
    const Audio in = noise(64);
    Audio out = noise(64);
    host.block(in, out, 0, 64);
    CHECK(differsAt(out, Audio(64)) == -1);
    host.start(48000.0);
}

TEST_CASE("VST3：作り直しは、決まりどおりに頼む。応じないホストには、もっと強く頼む") {
    use<Late>();
    const int32 strong = kReloadComponent | kLatencyChanged;
    const auto ask = [&](Host& host) {
        host.handler.flags.clear();
        host.controller->setParamNormalized(kSize, 1.0 - host.controller->getParamNormalized(kSize));
        return host.handler.flags;
    };
    for (const int32 obeys : {int32{kLatencyChanged}, int32{kReloadComponent}}) {
        Host host;
        host.handler.obeys = host.component;
        host.handler.obeysTo = obeys;
        CAPTURE(obeys);
        CHECK(ask(host) == (obeys == kLatencyChanged ? std::vector<int32>{kLatencyChanged} : std::vector<int32>{kLatencyChanged, strong}));
        CHECK(host.audio->getLatencySamples() == 1000);
        ask(host);
        CHECK(host.audio->getLatencySamples() == 100);
        host.handler.obeys = nullptr;
    }
    Host deaf;
    for (int k = 0; k < 3; ++k) CHECK(ask(deaf) == std::vector<int32>{kLatencyChanged, strong});  // 断られても、次に変わったらまた頼む
    CHECK(deaf.audio->getLatencySamples() == 100);
}

TEST_CASE("VST3：音の処理の途中では、作り直しを頼まない。メインスレッドで処理するホストでも") {
    use<Late>();
    Host host;
    host.run(noise(200), {{100, kSize, 1}});
    CHECK(host.handler.flags.empty());
    host.controller->getParamNormalized(kSize);
    CHECK(host.handler.restarts == 1);
    CHECK_FALSE(host.handler.tangled);
}

TEST_CASE("VST3：音を始めている間に、作り直しが要るつまみがまた変わったら、もう一度頼む") {
    use<Slow>();
    Host host;
    host.stop();
    Slow::touched = host.controller;
    host.handler.flags.clear();
    host.start(48000.0);
    Slow::touched = nullptr;
    CHECK(host.audio->getLatencySamples() == 100);
    CHECK(host.handler.restarts == 1);
    host.stop();
    host.start(48000.0);
    CHECK(host.audio->getLatencySamples() == 1000);
}

TEST_CASE("VST3：製品が決めた値は、利用者が動かしたのと同じ形でも 1 回だけ伝わる") {
    use<Learner>();
    Host host;
    host.run(Audio(640));
    CHECK(host.handler.edits.empty());  // 音の処理の途中では呼ばない
    host.controller->getParamNormalized(kLevel);
    host.controller->getParamNormalized(kLevel);
    CHECK(host.handler.edits == std::vector<std::pair<ParamID, double>>{{kLevel, -1.0}, {kLevel, 0.75}, {kLevel, -2.0}});
}

TEST_CASE("VST3：段階のつまみに、1 をわずかに超える値が来ても、いちばん上になる") {
    use<Digits>();
    Host host;
    Changes changes;
    changes.add(kMode, {{0, 1.0000000000000002}});
    const Audio in(64);
    Audio out(64);
    host.block(in, out, 0, 64, &changes);
    CHECK(out.ch[0].back() == 2.0f);
}

TEST_CASE("VST3：サイドチェーンを使わないと言われても、主の並びの頼みは受ける") {
    use<Key>(kSideInfo);
    Host host;
    host.stop();
    SpeakerArrangement ins[] = {SpeakerArr::kMono, SpeakerArr::kEmpty}, outs[] = {SpeakerArr::kMono}, now = 0;
    CHECK(host.audio->setBusArrangements(ins, 2, outs, 1) == kResultOk);
    CHECK(host.audio->getBusArrangement(kInput, 0, now) == kResultOk);
    CHECK(now == SpeakerArr::kMono);
    host.start(48000.0);
}

TEST_CASE("VST3：製品を作る途中で例外が出たら、作れないと答える") {
    struct Refuses : Gain {
        Refuses() { throw 1; }
    };
    use<Refuses>();
    PClassInfo info;
    REQUIRE(GetPluginFactory()->getClassInfo(0, &info) == kResultOk);
    void* made = &info;
    CHECK(GetPluginFactory()->createInstance(info.cid, IComponent_iid, &made) != kResultOk);
    CHECK(made == nullptr);
}
