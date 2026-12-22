// VST3 の口。変換の部品を通さず、VST3 の決まりに直接つなぐ
#include "runtime/denormals.hpp"
#include "runtime/instance.hpp"
#include "runtime/state.hpp"
#include "runtime/text.hpp"
#include "runtime/values.hpp"
#include <pluginterfaces/base/ibstream.h>
#include <pluginterfaces/base/ipluginbase.h>
#include <pluginterfaces/vst/ivstaudioprocessor.h>
#include <pluginterfaces/vst/ivstcomponent.h>
#include <pluginterfaces/vst/ivsteditcontroller.h>
#include <pluginterfaces/vst/ivstparameterchanges.h>
#include <pluginterfaces/vst/ivstprocesscontext.h>
#include <algorithm>
#include <cstdio>
#include <cstring>
#include <thread>

namespace volund::detail {

namespace {

using namespace Steinberg;
using namespace Steinberg::Vst;

bool equal(const char* a, const TUID b) { return std::memcmp(a, b, sizeof(TUID)) == 0; }

SpeakerArrangement speakers(int channels) { return channels == 2 ? SpeakerArr::kStereo : SpeakerArr::kMono; }
int channelsOf(SpeakerArrangement a) { return a == SpeakerArr::kStereo ? 2 : a == SpeakerArr::kMono ? 1 : 0; }

// VST3 の値（いつも 0〜1）とホスト値。段階のあるものは、VST3 の決まりの式で番号にする
double toNormal(const ParamInfo& p, double x) { return p.curve == Curve::Step ? x / std::max(1.0, hostMax(p)) : x; }
double fromNormal(const ParamInfo& p, double v) {
    if (p.curve != Curve::Step || !(v >= 0.0 && v <= 1.0)) return cleanHost(p, v);
    return std::min(hostMax(p), std::floor(v * (hostMax(p) + 1.0)));
}

// 1 つのつまみに、この 1 ブロックで届いた変化。VST3 では点と点のあいだを直線でつなぐ。
// 最初の点の前は、「前のブロックの最後のサンプルに、今の値がある」と決まっている
struct Feed {
    IParamValueQueue* queue = nullptr;
    int param = 0, next = 0, count = 0;
    bool step = false;
    double x1 = -1.0, y1 = 0.0, x2 = 0.0, y2 = 0.0, now = -1.0;

    bool read() {
        int32 offset = 0;
        ParamValue value = 0.0;
        while (next < count)
            if (queue->getPoint(next++, offset, value) == kResultOk) {
                x1 = x2, y1 = y2;
                x2 = offset, y2 = value;
                return true;
            }
        return false;
    }
    double between(double x) const { return y1 + (y2 - y1) * (x - x1) / (x2 - x1); }  // x1 <= x < x2
    // x まで進む。通った線は engine に伝える
    void walk(double x, Instance& it) {
        if (!step && x > now && x2 > x1) it.along(param, (y2 - y1) * (x - now) / (x2 - x1), x - now);
        now = std::max(now, x);
    }
    double at(double x, Instance& it) {
        while (x2 <= x) {
            walk(x2, it);
            if (!read()) return y2;
        }
        walk(x, it);
        return step ? y1 : between(x);
    }
    double last(Instance& it) {
        do walk(x2, it);
        while (read());
        return y2;
    }
};

class Component final : public IComponent, public IAudioProcessor, public IEditController, public IProcessContextRequirements, HostCalls {
public:
    explicit Component(const Product& product) : it_(product, *this), feeds_(static_cast<std::size_t>(product.info.paramCount)) {}

    // ---- 数え方と口の一覧 ---------------------------------------------------

    tresult PLUGIN_API queryInterface(const TUID id, void** out) override {
        *out = nullptr;
        if (equal(id, FUnknown_iid) || equal(id, IPluginBase_iid) || equal(id, IComponent_iid)) *out = static_cast<IComponent*>(this);
        else if (equal(id, IAudioProcessor_iid)) *out = static_cast<IAudioProcessor*>(this);
        else if (equal(id, IEditController_iid)) *out = static_cast<IEditController*>(this);
        else if (equal(id, IProcessContextRequirements_iid)) *out = static_cast<IProcessContextRequirements*>(this);
        else return kNoInterface;
        addRef();
        return kResultOk;
    }
    uint32 PLUGIN_API addRef() override { return ++references_; }
    uint32 PLUGIN_API release() override {
        const uint32 left = --references_;
        if (left == 0) delete this;
        return left;
    }

    tresult PLUGIN_API initialize(FUnknown*) override {
        main_ = std::this_thread::get_id();
        return kResultOk;
    }
    tresult PLUGIN_API terminate() override {
        it_.deactivate();
        setComponentHandler(nullptr);
        return kResultOk;
    }

    // ---- 入出力の口 ---------------------------------------------------------

    tresult PLUGIN_API getControllerClassId(TUID) override { return kNotImplemented; }  // 音と設定は同じ 1 個が受け持つ
    tresult PLUGIN_API setIoMode(IoMode) override { return kNotImplemented; }
    tresult PLUGIN_API getRoutingInfo(RoutingInfo&, RoutingInfo&) override { return kNotImplemented; }

    int32 PLUGIN_API getBusCount(MediaType type, BusDirection direction) override {
        if (type != kAudio) return 0;
        return direction == kInput && it_.info().sidechain ? 2 : 1;
    }
    tresult PLUGIN_API getBusInfo(MediaType type, BusDirection direction, int32 index, BusInfo& bus) override {
        if (index < 0 || index >= getBusCount(type, direction)) return kInvalidArgument;
        bus.mediaType = type;
        bus.direction = direction;
        bus.channelCount = index == 0 ? it_.mainChannels() : it_.sideChannels();
        toUtf16(bus.name, index == 1 ? "Sidechain" : direction == kInput ? "Input" : "Output");
        bus.busType = index == 0 ? kMain : kAux;
        bus.flags = index == 0 ? BusInfo::kDefaultActive : 0;
        return kResultOk;
    }
    tresult PLUGIN_API activateBus(MediaType type, BusDirection direction, int32 index, TBool on) override {
        if (index < 0 || index >= getBusCount(type, direction)) return kInvalidArgument;
        if (index == 1) sideOn_ = on != 0;
        return kResultOk;
    }
    tresult PLUGIN_API setBusArrangements(SpeakerArrangement* in, int32 ins, SpeakerArrangement* out, int32 outs) override {
        if (ins < 0 || outs < 0 || (ins > 0 && in == nullptr) || (outs > 0 && out == nullptr)) return kInvalidArgument;
        if (ins != getBusCount(kAudio, kInput) || outs != 1 || in[0] != out[0]) return kResultFalse;
        return it_.layout(channelsOf(out[0]), ins > 1 ? channelsOf(in[1]) : 0) ? kResultOk : kResultFalse;
    }
    tresult PLUGIN_API getBusArrangement(BusDirection direction, int32 index, SpeakerArrangement& arrangement) override {
        if (index < 0 || index >= getBusCount(kAudio, direction)) return kInvalidArgument;
        arrangement = speakers(index == 0 ? it_.mainChannels() : it_.sideChannels());
        return kResultOk;
    }

    // ---- 始まりと終わり -----------------------------------------------------

    tresult PLUGIN_API canProcessSampleSize(int32 size) override { return size == kSample32 ? kResultOk : kResultFalse; }
    tresult PLUGIN_API setupProcessing(ProcessSetup& setup) override {
        if (it_.active() || setup.symbolicSampleSize != kSample32) return kResultFalse;
        rate_ = setup.sampleRate;
        it_.offline(setup.processMode == kOffline);
        return kResultOk;
    }
    tresult PLUGIN_API setActive(TBool on) override {
        used_ = false;
        if (on == 0) it_.deactivate();
        else if (!it_.active() && !it_.activate(rate_)) return kResultFalse;
        return kResultOk;
    }
    tresult PLUGIN_API setProcessing(TBool on) override {
        if (on != 0 && used_) {  // 止まったあとの再開。前の音を残さない
            it_.reset();
            used_ = false;
        }
        return kResultOk;
    }
    uint32 PLUGIN_API getLatencySamples() override { return static_cast<uint32>(it_.latency()); }
    uint32 PLUGIN_API getTailSamples() override { return it_.tail(); }
    uint32 PLUGIN_API getProcessContextRequirements() override {
        return kNeedTransportState | kNeedTempo | kNeedTimeSignature | kNeedProjectTimeMusic | kNeedBarPositionMusic;
    }

    // ---- 音 -----------------------------------------------------------------

    tresult PLUGIN_API process(ProcessData& d) override {
        const NoDenormals guard;
        used_ = true;
        it_.begin(static_cast<std::uint32_t>(std::max(0, d.numSamples)));
        if (d.processContext != nullptr && d.numSamples > 0) place(*d.processContext);
        takeQueues(d.inputParameterChanges);
        const auto frames = static_cast<std::uint32_t>(std::max(0, d.numSamples));
        if (frames > 0 && d.symbolicSampleSize == kSample32) it_.active() ? run(d, frames) : hush(d, frames);
        for (int k = 0; k < feedCount_; ++k) {
            Feed& f = feeds_[static_cast<std::size_t>(k)];
            change(f, f.last(it_));
        }
        it_.end();
        return kResultOk;
    }

    // ---- 保存 ---------------------------------------------------------------

    tresult PLUGIN_API getState(IBStream* to) override {
        if (to == nullptr) return kInvalidArgument;
        std::vector<unsigned char> data = it_.save();
        for (std::size_t at = 0; at < data.size();) {
            int32 n = 0;
            if (to->write(data.data() + at, static_cast<int32>(data.size() - at), &n) != kResultOk || n <= 0) return kResultFalse;
            at += static_cast<std::size_t>(n);
        }
        return kResultOk;
    }
    tresult PLUGIN_API setState(IBStream* from) override {
        if (from == nullptr) return kInvalidArgument;
        const std::vector<unsigned char> data = readState([from](void* to, std::size_t size) -> long long {
            int32 n = 0;
            const tresult r = from->read(to, static_cast<int32>(std::min<std::size_t>(size, 1u << 20)), &n);
            return r == kResultOk || n > 0 ? n : -1;
        });
        return it_.load(data.data(), data.size()) ? kResultOk : kResultFalse;
    }
    tresult PLUGIN_API setComponentState(IBStream*) override { return kResultOk; }  // 同じ 1 個なので、setState() で済んでいる

    // ---- つまみ -------------------------------------------------------------

    int32 PLUGIN_API getParameterCount() override { return it_.info().paramCount; }
    tresult PLUGIN_API getParameterInfo(int32 i, ParameterInfo& out) override {
        if (i < 0 || i >= it_.info().paramCount) return kInvalidArgument;
        const ParamInfo& p = it_.param(i);
        out = {};
        out.id = p.n;
        toUtf16(out.title, p.name);
        toUtf16(out.shortTitle, p.name);
        out.stepCount = p.curve == Curve::Step ? p.stepCount - 1 : 0;
        out.defaultNormalizedValue = toNormal(p, defaultHost(p));
        out.unitId = 0;
        if (p.automate) out.flags |= ParameterInfo::kCanAutomate;
        if (p.stepCount > 2) out.flags |= ParameterInfo::kIsList;
        if (isBypass(p)) out.flags |= ParameterInfo::kIsBypass;
        return kResultOk;
    }
    tresult PLUGIN_API getParamStringByValue(ParamID n, ParamValue v, String128 out) override {
        const int i = it_.indexOf(n);
        char text[256];
        if (i < 0 || formatValue(it_.param(i), fromNormal(it_.param(i), v), text, sizeof text) == 0) return kResultFalse;
        toUtf16(out, 128, text);
        return kResultOk;
    }
    tresult PLUGIN_API getParamValueByString(ParamID n, TChar* text, ParamValue& v) override {
        const int i = it_.indexOf(n);
        double x = 0.0;
        if (i < 0 || text == nullptr || !parseValue(it_.param(i), toUtf8(text, 128).c_str(), x)) return kResultFalse;
        v = toNormal(it_.param(i), x);
        return kResultOk;
    }
    ParamValue PLUGIN_API normalizedParamToPlain(ParamID n, ParamValue v) override {
        const int i = it_.indexOf(n);
        return i >= 0 ? toPlain(it_.param(i), fromNormal(it_.param(i), v)) : v;
    }
    ParamValue PLUGIN_API plainParamToNormalized(ParamID n, ParamValue plain) override {
        const int i = it_.indexOf(n);
        return i >= 0 ? toNormal(it_.param(i), toHost(it_.param(i), plain)) : plain;
    }
    ParamValue PLUGIN_API getParamNormalized(ParamID n) override {
        serve();
        const int i = it_.indexOf(n);
        return i >= 0 ? toNormal(it_.param(i), it_.value(i)) : 0.0;
    }
    tresult PLUGIN_API setParamNormalized(ParamID n, ParamValue v) override {
        const int i = it_.indexOf(n);
        if (i < 0) return kInvalidArgument;
        it_.show(i, fromNormal(it_.param(i), v));
        serve();
        return kResultOk;
    }
    tresult PLUGIN_API setComponentHandler(IComponentHandler* handler) override {
        if (handler != nullptr) handler->addRef();
        if (handler_ != nullptr) handler_->release();
        handler_ = handler;
        return kResultOk;
    }
    IPlugView* PLUGIN_API createView(FIDString) override { return nullptr; }

private:
    ~Component() { setComponentHandler(nullptr); }

    // ---- ホストへの頼みごと -------------------------------------------------
    // VST3 では、頼めるのはメインスレッドだけ。音声スレッドで起きたことは、次に呼ばれたときに伝える

    void askRestart() override {
        restart_.store(true, std::memory_order_relaxed);
        if (std::this_thread::get_id() == main_) serve();
    }
    void askMain() override { report_.store(true, std::memory_order_relaxed); }
    void serve() {
        if (report_.load(std::memory_order_relaxed) && report_.exchange(false, std::memory_order_relaxed)) std::fprintf(stderr, "%s\n", it_.report().c_str());
        if (restart_.load(std::memory_order_relaxed) && handler_ != nullptr && restart_.exchange(false, std::memory_order_relaxed))
            handler_->restartComponent(kLatencyChanged);
    }

    // ---- 音 -----------------------------------------------------------------

    void place(const ProcessContext& c) {
        Place p;
        p.known = true;
        p.sample = c.projectTimeSamples;
        Transport& t = p.transport;
        t.playing = (c.state & ProcessContext::kPlaying) != 0;
        if ((c.state & ProcessContext::kTempoValid) != 0) t.tempo = c.tempo;
        if ((c.state & ProcessContext::kProjectTimeMusicValid) != 0) t.beat = c.projectTimeMusic;
        if ((c.state & ProcessContext::kBarPositionValid) != 0) t.bar = c.barPositionMusic;
        if ((c.state & ProcessContext::kTimeSigValid) != 0) {
            t.numerator = c.timeSigNumerator;
            t.denominator = c.timeSigDenominator;
        }
        it_.place(p);
    }

    void takeQueues(IParameterChanges* changes) {
        feedCount_ = 0;
        const int32 queues = changes != nullptr ? changes->getParameterCount() : 0;
        for (int32 q = 0; q < queues; ++q) {
            IParamValueQueue* queue = changes->getParameterData(q);
            const int i = queue != nullptr ? it_.indexOf(queue->getParameterId()) : -1;
            if (i < 0) continue;
            Feed f;
            f.queue = queue;
            f.param = i;
            f.count = queue->getPointCount();
            f.step = it_.param(i).curve == Curve::Step;
            f.x2 = -1.0;
            f.y2 = toNormal(it_.param(i), it_.heard(i));
            if (!f.read()) continue;
            if (feedCount_ < static_cast<int>(feeds_.size())) feeds_[static_cast<std::size_t>(feedCount_++)] = f;
            else change(f, f.last(it_));
        }
    }
    void change(const Feed& f, double normal) { it_.change(f.param, fromNormal(it_.param(f.param), normal)); }

    // 音を始められなかったのに呼ばれた。無音を出す
    static void hush(ProcessData& d, std::uint32_t frames) {
        for (int32 b = 0; d.outputs != nullptr && b < d.numOutputs; ++b) {
            float** const to = d.outputs[b].channelBuffers32;
            for (int32 c = 0; to != nullptr && c < d.outputs[b].numChannels; ++c)
                if (to[c] != nullptr) std::fill_n(to[c], frames, 0.0f);
        }
    }

    void run(ProcessData& d, std::uint32_t frames) {
        Io io;
        const auto usable = [](const AudioBusBuffers& b) { return b.channelBuffers32 != nullptr ? static_cast<int>(b.numChannels) : 0; };
        if (d.numInputs > 0 && d.inputs != nullptr) {
            io.in = d.inputs[0].channelBuffers32;
            io.inChannels = usable(d.inputs[0]);
            if (d.numInputs > 1 && sideOn_) {
                io.side = d.inputs[1].channelBuffers32;
                io.sideChannels = usable(d.inputs[1]);
            }
        }
        if (d.numOutputs > 0 && d.outputs != nullptr) {
            io.out = d.outputs[0].channelBuffers32;
            io.outChannels = usable(d.outputs[0]);
        }
        std::uint32_t at = 0;
        for (std::uint32_t head = it_.nextHead(0, 0); feedCount_ > 0 && head < frames; head = it_.nextHead(at, head + 1)) {
            if (head > at) {
                it_.run(io, at, head);
                sendWrites(d.outputParameterChanges, at);
                at = head;
            }
            bool more = false;
            for (int k = 0; k < feedCount_; ++k) {
                Feed& f = feeds_[static_cast<std::size_t>(k)];
                change(f, f.at(head, it_));
                more = more || f.next < f.count || f.x2 > head;
            }
            if (!more) break;
        }
        it_.run(io, at, frames);
        sendWrites(d.outputParameterChanges, at);
        if (d.numOutputs > 0 && d.outputs != nullptr)
            d.outputs[0].silenceFlags = it_.sounded() ? 0u : (uint64{1} << std::clamp(d.outputs[0].numChannels, 0, 63)) - 1u;
    }

    // 製品が自分で決めた値を、ホストに伝える
    void sendWrites(IParameterChanges* out, std::uint32_t time) {
        if (!it_.hasWrites()) return;
        int i = 0;
        double x = 0.0;
        while (it_.nextWrite(i, x)) {
            int32 index = 0;
            const ParamID n = it_.param(i).n;
            IParamValueQueue* queue = out != nullptr ? out->addParameterData(n, index) : nullptr;
            if (queue != nullptr) queue->addPoint(static_cast<int32>(time), toNormal(it_.param(i), x), index);
        }
    }

    Instance it_;
    std::vector<Feed> feeds_;
    int feedCount_ = 0;
    double rate_ = 48000.0;
    IComponentHandler* handler_ = nullptr;
    std::thread::id main_ = std::this_thread::get_id();
    std::atomic<uint32> references_{1};
    std::atomic<bool> restart_{false}, report_{false};
    bool used_ = false;
    bool sideOn_ = false;  // サイドチェーンがつながっているか
};

// ---- 入口 -------------------------------------------------------------------

// volund.lock の 32 桁が、どの OS でも同じ ID に見えるように並べる
void classId(TUID out) {
#if COM_COMPATIBLE
    static constexpr int kOrder[16] = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
#else
    static constexpr int kOrder[16] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15};
#endif
    for (int i = 0; i < 16; ++i) out[i] = static_cast<char>(product().info.vst3Id[kOrder[i]]);
}

class Factory final : public IPluginFactory3 {
public:
    tresult PLUGIN_API queryInterface(const TUID id, void** out) override {
        const bool known = equal(id, FUnknown_iid) || equal(id, IPluginFactory_iid) || equal(id, IPluginFactory2_iid) || equal(id, IPluginFactory3_iid);
        *out = known ? static_cast<IPluginFactory3*>(this) : nullptr;
        return known ? kResultOk : kNoInterface;
    }
    uint32 PLUGIN_API addRef() override { return 1; }  // ファイルが読み込まれている間、ずっとある
    uint32 PLUGIN_API release() override { return 1; }

    tresult PLUGIN_API getFactoryInfo(PFactoryInfo* out) override {
        if (out == nullptr) return kInvalidArgument;
        std::memset(static_cast<void*>(out), 0, sizeof *out);
        copyText(out->vendor, info().vendor);
        copyText(out->url, info().url);
        out->flags = PFactoryInfo::kUnicode;
        return kResultOk;
    }
    int32 PLUGIN_API countClasses() override { return 1; }
    tresult PLUGIN_API getClassInfo(int32 i, PClassInfo* out) override {
        if (i != 0 || out == nullptr) return kInvalidArgument;
        std::memset(static_cast<void*>(out), 0, sizeof *out);
        common(*out);
        copyText(out->name, info().name);
        return kResultOk;
    }
    tresult PLUGIN_API getClassInfo2(int32 i, PClassInfo2* out) override {
        if (i != 0 || out == nullptr) return kInvalidArgument;
        std::memset(static_cast<void*>(out), 0, sizeof *out);
        common(*out);
        copyText(out->name, info().name);
        copyText(out->subCategories, info().vst3Features);
        copyText(out->vendor, info().vendor);
        copyText(out->version, info().version);
        copyText(out->sdkVersion, kVstVersionString);
        return kResultOk;
    }
    tresult PLUGIN_API getClassInfoUnicode(int32 i, PClassInfoW* out) override {
        if (i != 0 || out == nullptr) return kInvalidArgument;
        std::memset(static_cast<void*>(out), 0, sizeof *out);
        common(*out);
        toUtf16(out->name, info().name);
        copyText(out->subCategories, info().vst3Features);
        toUtf16(out->vendor, info().vendor);
        toUtf16(out->version, info().version);
        toUtf16(out->sdkVersion, kVstVersionString);
        return kResultOk;
    }
    tresult PLUGIN_API setHostContext(FUnknown*) override { return kResultOk; }
    tresult PLUGIN_API createInstance(FIDString classWanted, FIDString id, void** out) override {
        TUID mine;
        classId(mine);
        *out = nullptr;
        if (!equal(classWanted, mine)) return kNoInterface;
        auto* component = new Component(product());
        const tresult result = component->queryInterface(id, out);
        component->release();
        return result;
    }

private:
    static const PluginInfo& info() { return product().info; }
    template <class Info>
    static void common(Info& out) {
        classId(out.cid);
        out.cardinality = PClassInfo::kManyInstances;
        copyText(out.category, kVstAudioEffectClass);
    }
};

}  // namespace
}  // namespace volund::detail

extern "C" {

SMTG_EXPORT_SYMBOL Steinberg::IPluginFactory* PLUGIN_API GetPluginFactory() {
    static volund::detail::Factory factory;
    return &factory;
}

#if defined(_WIN32)
SMTG_EXPORT_SYMBOL bool InitDll() { return true; }
SMTG_EXPORT_SYMBOL bool ExitDll() { return true; }
#elif defined(__APPLE__)
SMTG_EXPORT_SYMBOL bool bundleEntry(void*) { return true; }
SMTG_EXPORT_SYMBOL bool bundleExit() { return true; }
#else
SMTG_EXPORT_SYMBOL bool ModuleEntry(void*) { return true; }
SMTG_EXPORT_SYMBOL bool ModuleExit() { return true; }
#endif

}
