#include "inspect.hpp"
#include "library.hpp"
#include "plugin.hpp"
#include "watch.hpp"
#include <pluginterfaces/base/ibstream.h>
#include <pluginterfaces/base/ipluginbase.h>
#include <pluginterfaces/vst/ivstaudioprocessor.h>
#include <pluginterfaces/vst/ivstcomponent.h>
#include <pluginterfaces/vst/ivsteditcontroller.h>
#include <pluginterfaces/vst/ivsthostapplication.h>
#include <pluginterfaces/vst/ivstparameterchanges.h>
#include <pluginterfaces/vst/ivstprocesscontext.h>
#include <algorithm>
#include <atomic>
#include <cstring>
#include <functional>
#include <stdexcept>

namespace temper {

// 製品の側にある口。番号は kInspector。名前のない名前空間に入れると、実体がないとみなされて、呼べなくなる
struct IInspect : Steinberg::FUnknown {
    virtual const Inspector* PLUGIN_API inspector() = 0;
};

namespace {

using namespace Steinberg;
using namespace Steinberg::Vst;

bool same(const char* a, const TUID b) { return std::memcmp(a, b, sizeof(TUID)) == 0; }

std::string toUtf8(const TChar* s, std::size_t size) {
    std::string out;
    for (std::size_t i = 0; i < size && s[i] != 0; ++i) {
        std::uint32_t c = static_cast<std::uint16_t>(s[i]);
        if (c >= 0xD800 && c < 0xDC00 && i + 1 < size) c = 0x10000 + ((c - 0xD800) << 10) + (static_cast<std::uint16_t>(s[++i]) - 0xDC00);
        const int more = c < 0x80 ? 0 : c < 0x800 ? 1 : c < 0x10000 ? 2 : 3;
        static constexpr unsigned kLead[] = {0x00, 0xC0, 0xE0, 0xF0};
        out.push_back(static_cast<char>(kLead[more] | (c >> (6 * more))));
        for (int k = more - 1; k >= 0; --k) out.push_back(static_cast<char>(0x80 | ((c >> (6 * k)) & 0x3F)));
    }
    return out;
}

// 正しい UTF-8 だけを受け取る（toUtf8 が作った文字を、そのまま戻すため）
void toUtf16(const std::string& s, String128 out) {
    std::size_t n = 0;
    for (std::size_t i = 0; i < s.size() && n < 126;) {
        const auto lead = static_cast<unsigned char>(s[i++]);
        const int more = lead < 0x80 ? 0 : lead < 0xE0 ? 1 : lead < 0xF0 ? 2 : 3;
        std::uint32_t c = more == 0 ? lead : lead & (0x3Fu >> more);
        for (int k = 0; k < more && i < s.size(); ++k) c = (c << 6) | (static_cast<unsigned char>(s[i++]) & 0x3Fu);
        if (c >= 0x10000) {
            out[n++] = static_cast<TChar>(0xD800 + ((c - 0x10000) >> 10));
            c = 0xDC00 + ((c - 0x10000) & 0x3FF);
        }
        out[n++] = static_cast<TChar>(c);
    }
    out[n] = 0;
}

// ---- ホストの部品 -----------------------------------------------------------
// どれもプラグインより長く残るので、数えない

template <class Interface>
class Object : public Interface {
public:
    explicit Object(const TUID id) : id_(id) {}
    tresult PLUGIN_API queryInterface(const TUID id, void** out) override {
        const bool known = same(id, id_) || same(id, FUnknown_iid);
        *out = known ? static_cast<Interface*>(this) : nullptr;
        return known ? kResultOk : kNoInterface;
    }
    uint32 PLUGIN_API addRef() override { return 1; }
    uint32 PLUGIN_API release() override { return 1; }

private:
    const char* id_;
};

class Host final : public Object<IHostApplication> {
public:
    Host() : Object(IHostApplication_iid) {}
    tresult PLUGIN_API getName(String128 name) override {
        toUtf16("volund-temper", name);
        return kResultOk;
    }
    tresult PLUGIN_API createInstance(TUID, TUID, void**) override { return kNotImplemented; }
};

class Handler final : public Object<IComponentHandler> {
public:
    Handler() : Object(IComponentHandler_iid) {}
    tresult PLUGIN_API beginEdit(ParamID) override { return kResultOk; }
    tresult PLUGIN_API performEdit(ParamID, ParamValue) override { return kResultOk; }
    tresult PLUGIN_API endEdit(ParamID) override { return kResultOk; }
    tresult PLUGIN_API restartComponent(int32 flags) override {
        if ((flags & (kLatencyChanged | kReloadComponent | kIoChanged)) != 0) restart = true;
        return kResultOk;
    }
    std::atomic<bool> restart{false};
};

class Stream final : public Object<IBStream> {
public:
    Stream(std::vector<unsigned char>& bytes, std::size_t piece) : Object(IBStream_iid), bytes_(bytes), piece_(piece) {}
    tresult PLUGIN_API read(void* to, int32 size, int32* done) override {
        const std::size_t n = std::min<std::size_t>({static_cast<std::size_t>(std::max(0, size)), piece_, bytes_.size() - at_});
        if (n > 0) std::memcpy(to, bytes_.data() + at_, n);
        at_ += n;
        if (done != nullptr) *done = static_cast<int32>(n);
        return kResultOk;
    }
    tresult PLUGIN_API write(void* from, int32 size, int32* done) override {
        const auto* p = static_cast<const unsigned char*>(from);
        bytes_.insert(bytes_.end(), p, p + size);
        at_ = bytes_.size();
        if (done != nullptr) *done = size;
        return kResultOk;
    }
    tresult PLUGIN_API seek(int64 to, int32 mode, int64* result) override {
        const int64 base = mode == kIBSeekSet ? 0 : static_cast<int64>(mode == kIBSeekCur ? at_ : bytes_.size());
        at_ = static_cast<std::size_t>(std::clamp<int64>(base + to, 0, static_cast<int64>(bytes_.size())));
        return tell(result);
    }
    tresult PLUGIN_API tell(int64* at) override {
        if (at != nullptr) *at = static_cast<int64>(at_);
        return kResultOk;
    }

private:
    std::vector<unsigned char>& bytes_;
    std::size_t piece_, at_ = 0;
};

class Queue final : public Object<IParamValueQueue> {
public:
    explicit Queue(ParamID n) : Object(IParamValueQueue_iid), id_(n) {}
    ParamID PLUGIN_API getParameterId() override { return id_; }
    int32 PLUGIN_API getPointCount() override { return static_cast<int32>(points.size()); }
    tresult PLUGIN_API getPoint(int32 i, int32& offset, ParamValue& value) override {
        if (i < 0 || i >= getPointCount()) return kInvalidArgument;
        offset = static_cast<int32>(points[static_cast<std::size_t>(i)].time);
        value = points[static_cast<std::size_t>(i)].value;
        return kResultOk;
    }
    tresult PLUGIN_API addPoint(int32, ParamValue, int32& index) override {  // プラグインから届く値。検査では使わない
        index = 0;
        return kResultOk;
    }
    std::vector<Point> points;

private:
    ParamID id_;
};

class Changes final : public Object<IParameterChanges> {
public:
    Changes() : Object(IParameterChanges_iid) {}
    int32 PLUGIN_API getParameterCount() override { return static_cast<int32>(used.size()); }
    IParamValueQueue* PLUGIN_API getParameterData(int32 i) override { return i >= 0 && i < getParameterCount() ? used[static_cast<std::size_t>(i)] : nullptr; }
    IParamValueQueue* PLUGIN_API addParameterData(const ParamID& id, int32& index) override {
        written(id);
        index = 0;
        return &sink_;
    }
    std::vector<Queue*> used;
    std::function<void(ParamID)> written;  // プラグインが、自分で決めた値を知らせてきた

private:
    Queue sink_{0};
};

// ---- プラグイン -------------------------------------------------------------

class Vst3Plugin final : public Plugin {
public:
    Vst3Plugin(IPluginFactory& factory, const TUID id) {
        const Call call;
        if (factory.createInstance(id, IComponent_iid, reinterpret_cast<void**>(&component_)) != kResultOk || component_ == nullptr)
            throw std::runtime_error("createInstance");
        if (component_->initialize(&host_) != kResultOk) throw std::runtime_error("initialize");
        component_->queryInterface(IAudioProcessor_iid, reinterpret_cast<void**>(&processor_));
        component_->queryInterface(IEditController_iid, reinterpret_cast<void**>(&control_));  // 音と設定が 1 個になったものだけを見る
        if (processor_ == nullptr || control_ == nullptr) throw std::runtime_error("IAudioProcessor / IEditController");
        IInspect* ours = nullptr;
        if (component_->queryInterface(kInspector, reinterpret_cast<void**>(&ours)) == kResultOk) {
            inspector_ = ours->inspector();
            ours->release();  // component_ が生きている間は使える
        }
        control_->setComponentHandler(&handler_);
        connect(true);
        readBuses();
        readParams();
    }
    ~Vst3Plugin() override {
        stop();
        const Call call;
        control_->setComponentHandler(nullptr);
        component_->terminate();
        control_->release();
        processor_->release();
        component_->release();
    }

    bool drawsLines() const override { return true; }

    bool layout(int channels, int sideChannels, bool connected) override {
        const auto speakers = [](int n) { return n == 2 ? SpeakerArr::kStereo : SpeakerArr::kMono; };
        SpeakerArrangement in[2] = {speakers(channels), speakers(sideChannels)}, out = speakers(channels);
        const Call call;
        if (processor_->setBusArrangements(in, sideChannels_ > 0 ? 2 : 1, &out, 1) != kResultOk) return false;
        connect(connected);
        readBuses();
        return channels == channels_ && sideChannels == sideChannels_;
    }

    void set(const std::vector<double>& values) override {
        waiting_.clear();
        const Call call;
        for (std::size_t i = 0; i < values.size(); ++i) {
            if (params_[i].readOnly) continue;
            control_->setParamNormalized(params_[i].id, values[i]);
            waiting_.push_back({0, static_cast<int>(i), values[i]});
        }
    }

    bool start(double rate, std::uint32_t maxFrames, bool offline) override {
        mode_ = offline ? kOffline : kRealtime;
        ProcessSetup setup{mode_, kSample32, static_cast<int32>(maxFrames), rate};
        {
            const Call call;
            active_ = processor_->setupProcessing(setup) == kResultOk && component_->setActive(true) == kResultOk;
        }
        const Call call(true);
        if (active_) processor_->setProcessing(true);
        return active_;
    }
    void stop() override {
        if (!active_) return;
        {
            const Call call(true);
            processor_->setProcessing(false);
        }
        const Call call;
        component_->setActive(false);
        active_ = false;
    }
    void reset() override {  // VST3 では、止めて、もう一度始めることが「前の音を忘れる」の合図
        const Call call(true);
        processor_->setProcessing(false);
        processor_->setProcessing(true);
    }

    void process(const Block& b) override {
        const Transport& t = b.transport;
        ProcessContext time{};
        time.state = ProcessContext::kTempoValid | ProcessContext::kProjectTimeMusicValid | ProcessContext::kBarPositionValid | ProcessContext::kTimeSigValid;
        if (t.playing) time.state |= ProcessContext::kPlaying;
        time.projectTimeSamples = t.sample;
        time.tempo = t.tempo;
        time.projectTimeMusic = t.beat;
        time.barPositionMusic = t.bar;
        time.timeSigNumerator = t.numerator;
        time.timeSigDenominator = t.denominator;

        float* nowhere[kChannels] = {};  // つながっていない口には、場所のない並びを渡す決まり
        AudioBusBuffers in[2], out;
        in[0].numChannels = out.numChannels = channels_;
        in[0].channelBuffers32 = const_cast<float**>(b.in);
        out.channelBuffers32 = const_cast<float**>(b.out);
        in[1].numChannels = sideChannels_;
        in[1].channelBuffers32 = b.side != nullptr ? const_cast<float**>(b.side) : nowhere;

        for (Queue* q : changes_.used) q->points.clear();
        changes_.used.clear();
        for (const Point& p : waiting_) add(p);
        for (const Point& p : *b.points) add(p);
        waiting_.clear();

        ProcessData d;
        d.processMode = mode_;
        d.symbolicSampleSize = kSample32;
        d.numSamples = static_cast<int32>(b.frames);
        d.numInputs = sideChannels_ > 0 ? 2 : 1;
        d.numOutputs = 1;
        d.inputs = in;
        d.outputs = &out;
        d.inputParameterChanges = d.outputParameterChanges = &changes_;
        d.processContext = &time;
        const Call call(true);
        if (processor_->process(d) != kResultOk) broke();
    }

    std::uint32_t latency() override {
        const Call call;
        return processor_->getLatencySamples();
    }
    std::uint32_t tail() override {
        const Call call;
        return processor_->getTailSamples();
    }

    double value(int i) override {
        const Call call;
        return control_->getParamNormalized(id(i));
    }
    std::string text(int i, double value) override {
        String128 out = {};
        const Call call;
        return control_->getParamStringByValue(id(i), value, out) == kResultOk ? toUtf8(out, 128) : "";
    }
    bool parse(int i, const std::string& text, double& value) override {
        String128 in = {};
        toUtf16(text, in);
        const Call call;
        return control_->getParamValueByString(id(i), in, value) == kResultOk;
    }

    bool save(std::vector<unsigned char>& data) override {
        data.clear();
        Stream stream(data, SIZE_MAX);
        const Call call;
        return component_->getState(&stream) == kResultOk;
    }
    bool load(const std::vector<unsigned char>& data, std::size_t piece) override {
        std::vector<unsigned char> copy = data;
        Stream stream(copy, piece);
        const Call call;
        if (component_->setState(&stream) != kResultOk) return false;
        stream.seek(0, IBStream::kIBSeekSet, nullptr);
        control_->setComponentState(&stream);
        return true;
    }

    bool takeRestart() override {
        if (!params_.empty()) value(0);  // 音声スレッドで決まったことは、メインスレッドで次に呼ばれたときに頼んでくる
        return handler_.restart.exchange(false);
    }
    bool takeComplaint() override { return false; }

private:
    ParamID id(int i) const { return params_[static_cast<std::size_t>(i)].id; }

    void connect(bool side) {
        component_->activateBus(kAudio, kInput, 0, true);
        component_->activateBus(kAudio, kOutput, 0, true);
        if (component_->getBusCount(kAudio, kInput) > 1) component_->activateBus(kAudio, kInput, 1, side);
    }
    void readBuses() {
        const auto channels = [this](BusDirection direction, int32 i) {
            BusInfo bus{};
            return i < component_->getBusCount(kAudio, direction) && component_->getBusInfo(kAudio, direction, i, bus) == kResultOk ? bus.channelCount : 0;
        };
        channels_ = channels(kOutput, 0);
        sideChannels_ = channels(kInput, 1);
        if (channels_ < 1 || channels_ > kChannels || channels(kInput, 0) != channels_ || sideChannels_ > kChannels) throw std::runtime_error("getBusInfo");
    }
    void readParams() {
        const int32 count = control_->getParameterCount();
        for (int32 i = 0; i < count; ++i) {
            ParameterInfo info{};
            if (control_->getParameterInfo(i, info) != kResultOk) throw std::runtime_error("getParameterInfo");
            Param p;
            p.id = info.id;
            p.name = toUtf8(info.title, 128);
            p.steps = info.stepCount > 0 ? info.stepCount + 1 : 0;
            p.initial = info.defaultNormalizedValue;
            p.automate = (info.flags & ParameterInfo::kCanAutomate) != 0;
            p.bypass = (info.flags & ParameterInfo::kIsBypass) != 0;
            p.readOnly = (info.flags & ParameterInfo::kIsReadOnly) != 0;
            params_.push_back(p);
            queues_.push_back(std::make_unique<Queue>(info.id));
        }
        wrote_.resize(params_.size());
        changes_.written = [this](ParamID id) { note(id); };
    }

    void add(const Point& p) {
        Queue* q = queues_[static_cast<std::size_t>(p.param)].get();
        if (q->points.empty()) changes_.used.push_back(q);
        q->points.push_back(p);
    }

    Host host_;
    Handler handler_;
    Changes changes_;
    std::vector<std::unique_ptr<Queue>> queues_;
    std::vector<Point> waiting_;  // set() で入れた値。音の側には、次の process() で届ける
    IComponent* component_ = nullptr;
    IAudioProcessor* processor_ = nullptr;
    IEditController* control_ = nullptr;
    int32 mode_ = kRealtime;
    bool active_ = false;
};

class Vst3Module final : public Module {
public:
    explicit Vst3Module(const std::string& path) : library_(path) {
#if defined(_WIN32)
        const auto enter = library_.find<bool(PLUGIN_API*)()>("InitDll");
        const bool ready = enter == nullptr || enter();
#elif defined(__APPLE__)
        const auto enter = library_.find<bool (*)(void*)>("bundleEntry");
        const bool ready = enter != nullptr && enter(library_.native());
#else
        const auto enter = library_.find<bool (*)(void*)>("ModuleEntry");
        const bool ready = enter != nullptr && enter(library_.native());
#endif
        if (!ready) throw std::runtime_error("ModuleEntry");
        const auto get = library_.find<IPluginFactory*(PLUGIN_API*)()>("GetPluginFactory");
        factory_ = get != nullptr ? get() : nullptr;
        if (factory_ == nullptr) throw std::runtime_error("GetPluginFactory");
        for (int32 i = 0; i < factory_->countClasses() && !found_; ++i) {
            PClassInfo info;
            if (factory_->getClassInfo(i, &info) != kResultOk || std::strcmp(info.category, kVstAudioEffectClass) != 0) continue;
            std::memcpy(id_, info.cid, sizeof id_);
            found_ = true;
        }
        if (!found_) throw std::runtime_error(kVstAudioEffectClass);
    }
    ~Vst3Module() override {
        factory_->release();
#if defined(_WIN32)
        if (const auto leave = library_.find<bool(PLUGIN_API*)()>("ExitDll")) leave();
#elif defined(__APPLE__)
        if (const auto leave = library_.find<bool (*)()>("bundleExit")) leave();
#else
        if (const auto leave = library_.find<bool (*)()>("ModuleExit")) leave();
#endif
    }
    std::unique_ptr<Plugin> create() override { return std::make_unique<Vst3Plugin>(*factory_, id_); }

private:
    Library library_;
    IPluginFactory* factory_ = nullptr;
    TUID id_ = {};
    bool found_ = false;
};

}  // namespace

std::unique_ptr<Module> openVst3(const std::string& path) { return std::make_unique<Vst3Module>(path); }

}  // namespace temper
