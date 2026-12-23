#include "inspect.hpp"
#include "library.hpp"
#include "plugin.hpp"
#include "watch.hpp"
#include <clap/clap.h>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstring>
#include <stdexcept>

namespace temper {

namespace {

// 数でない値と、広すぎる値も、そのまま端の値として送る（S11）
std::int64_t fixedPoint(double x) {
    constexpr double kLimit = 9.2e18;
    return std::isnan(x) ? INT64_MIN : static_cast<std::int64_t>(std::clamp(x * CLAP_BEATTIME_FACTOR, -kLimit, kLimit));
}

class ClapPlugin final : public Plugin {
public:
    explicit ClapPlugin(const clap_plugin_factory_t& factory) {
        host_.clap_version = CLAP_VERSION;
        host_.host_data = this;
        host_.name = "volund-temper";
        host_.vendor = "VOLUND";
        host_.url = "";
        host_.version = "1";
        host_.get_extension = [](const clap_host_t*, const char* id) { return extension(id); };
        host_.request_restart = [](const clap_host_t* h) { self(h).restart_ = true; };
        host_.request_process = [](const clap_host_t*) {};
        host_.request_callback = [](const clap_host_t* h) { self(h).callback_ = true; };

        const Call call;
        const clap_plugin_descriptor_t* about = factory.get_plugin_descriptor(&factory, 0);
        plugin_ = about != nullptr ? factory.create_plugin(&factory, &host_, about->id) : nullptr;
        if (plugin_ == nullptr) throw std::runtime_error("create_plugin");
        if (!plugin_->init(plugin_)) {
            plugin_->destroy(plugin_);
            throw std::runtime_error("init");
        }
        find(ports_, CLAP_EXT_AUDIO_PORTS);
        find(layouts_, CLAP_EXT_CONFIGURABLE_AUDIO_PORTS);
        find(control_, CLAP_EXT_PARAMS);
        find(state_, CLAP_EXT_STATE);
        find(latency_, CLAP_EXT_LATENCY);
        find(tail_, CLAP_EXT_TAIL);
        find(render_, CLAP_EXT_RENDER);
        find(inspector_, kInspector);
        readPorts();
        readParams();
    }
    ~ClapPlugin() override {
        stop();
        const Call call;
        plugin_->destroy(plugin_);
    }

    bool drawsLines() const override { return false; }

    bool layout(int channels, int sideChannels, bool) override {
        if (channels != channels_ || sideChannels != sideChannels_) {
            const auto port = [](bool input, std::uint32_t i, int n) {
                return clap_audio_port_configuration_request_t{input, i, static_cast<std::uint32_t>(n), n == 2 ? CLAP_PORT_STEREO : CLAP_PORT_MONO, nullptr};
            };
            const clap_audio_port_configuration_request_t wanted[] = {port(true, 0, channels), port(false, 0, channels), port(true, 1, sideChannels)};
            const Call call;
            if (layouts_ == nullptr || !layouts_->apply_configuration(plugin_, wanted, sideChannels_ > 0 ? 3 : 2)) return false;
        }
        readPorts();
        return channels == channels_ && sideChannels == sideChannels_;
    }

    void set(const std::vector<double>& values) override {
        std::vector<Point> points;
        for (std::size_t i = 0; i < values.size(); ++i)
            if (!params_[i].readOnly) points.push_back({0, static_cast<int>(i), values[i]});
        fill(points);
        const Call call;
        if (control_ != nullptr) control_->flush(plugin_, &in_, &out_);
    }

    bool start(double rate, std::uint32_t maxFrames, bool offline) override {
        rate_ = rate;
        {
            const Call call;
            if (render_ != nullptr) render_->set(plugin_, offline ? CLAP_RENDER_OFFLINE : CLAP_RENDER_REALTIME);
            active_ = plugin_->activate(plugin_, rate, 1, maxFrames);
        }
        const Call call(true);
        return active_ && plugin_->start_processing(plugin_);
    }
    void stop() override {
        if (!active_) return;
        {
            const Call call(true);
            plugin_->stop_processing(plugin_);
        }
        const Call call;
        plugin_->deactivate(plugin_);
        active_ = false;
    }
    void reset() override {
        const Call call(true);
        plugin_->reset(plugin_);
    }

    void process(const Block& b) override {
        clap_event_transport_t time{};
        const Transport& t = b.transport;
        time.header = {sizeof time, 0, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_TRANSPORT, 0};
        time.flags = CLAP_TRANSPORT_HAS_TEMPO | CLAP_TRANSPORT_HAS_BEATS_TIMELINE | CLAP_TRANSPORT_HAS_SECONDS_TIMELINE | CLAP_TRANSPORT_HAS_TIME_SIGNATURE;
        if (t.playing) time.flags |= CLAP_TRANSPORT_IS_PLAYING;
        time.tempo = t.tempo;
        time.song_pos_beats = fixedPoint(t.beat);
        time.song_pos_seconds = fixedPoint(static_cast<double>(t.sample) / rate_);
        time.bar_start = fixedPoint(t.bar);
        time.tsig_num = static_cast<std::uint16_t>(t.numerator);
        time.tsig_denom = static_cast<std::uint16_t>(t.denominator);

        clap_audio_buffer_t in[2]{}, out{};
        in[0].data32 = const_cast<float**>(b.in);
        in[0].channel_count = out.channel_count = static_cast<std::uint32_t>(channels_);
        out.data32 = const_cast<float**>(b.out);
        if (b.side != nullptr) {
            in[1].data32 = const_cast<float**>(b.side);
            in[1].channel_count = static_cast<std::uint32_t>(sideChannels_);
        }
        fill(*b.points);
        clap_process_t p{};
        p.steady_time = -1;
        p.frames_count = b.frames;
        p.transport = &time;
        p.audio_inputs = in;
        p.audio_outputs = &out;
        p.audio_inputs_count = sideChannels_ > 0 ? 2 : 1;
        p.audio_outputs_count = 1;
        p.in_events = &in_;
        p.out_events = &out_;
        const Call call(true);
        if (plugin_->process(plugin_, &p) == CLAP_PROCESS_ERROR) broke();
    }

    std::uint32_t latency() override {
        const Call call;
        return latency_ != nullptr ? latency_->get(plugin_) : 0;
    }
    std::uint32_t tail() override {
        const Call call;
        const std::uint32_t samples = tail_ != nullptr ? tail_->get(plugin_) : 0;
        return samples < 0x7FFFFFFFu ? samples : kEndless;
    }

    double value(int i) override {
        double x = ranges_[static_cast<std::size_t>(i)].min;
        const Call call;
        control_->get_value(plugin_, id(i), &x);
        return fromHost(i, x);
    }
    std::string text(int i, double value) override {
        char out[256] = "";
        const Call call;
        return control_->value_to_text(plugin_, id(i), toHost(i, value), out, sizeof out) ? out : "";
    }
    bool parse(int i, const std::string& text, double& value) override {
        double x = 0.0;
        const Call call;
        if (!control_->text_to_value(plugin_, id(i), text.c_str(), &x)) return false;
        value = fromHost(i, x);
        return true;
    }

    bool save(std::vector<unsigned char>& data) override {
        data.clear();
        const clap_ostream_t stream{&data, [](const clap_ostream_t* s, const void* from, std::uint64_t size) {
            auto& to = *static_cast<std::vector<unsigned char>*>(s->ctx);
            const auto* bytes = static_cast<const unsigned char*>(from);
            to.insert(to.end(), bytes, bytes + size);
            return static_cast<std::int64_t>(size);
        }};
        const Call call;
        return state_ != nullptr && state_->save(plugin_, &stream);
    }
    bool load(const std::vector<unsigned char>& data, std::size_t piece) override {
        struct Reader {
            const std::vector<unsigned char>& data;
            std::size_t piece, at;
        } reader{data, piece, 0};
        const clap_istream_t stream{&reader, [](const clap_istream_t* s, void* to, std::uint64_t size) {
            auto& r = *static_cast<Reader*>(s->ctx);
            const std::size_t n = std::min<std::size_t>({static_cast<std::size_t>(size), r.piece, r.data.size() - r.at});
            if (n > 0) std::memcpy(to, r.data.data() + r.at, n);
            r.at += n;
            return static_cast<std::int64_t>(n);
        }};
        const Call call;
        return state_ != nullptr && state_->load(plugin_, &stream);
    }

    bool takeRestart() override { return restart_.exchange(false); }
    bool takeComplaint() override {
        if (callback_.exchange(false)) {
            const Call call;
            plugin_->on_main_thread(plugin_);
        }
        return complaint_.exchange(false);
    }

private:
    struct Range {
        double min = 0.0, max = 1.0;
        void* cookie = nullptr;
    };

    static ClapPlugin& self(const clap_host_t* h) { return *static_cast<ClapPlugin*>(h->host_data); }

    static const void* extension(const char* id) {
        static const clap_host_latency_t latency{[](const clap_host_t*) {}};
        static const clap_host_tail_t tail{[](const clap_host_t*) {}};
        static const clap_host_params_t params{[](const clap_host_t*, clap_param_rescan_flags) {}, [](const clap_host_t*, clap_id, clap_param_clear_flags) {},
                                               [](const clap_host_t*) {}};
        static const clap_host_log_t log{[](const clap_host_t* h, clap_log_severity severity, const char*) {
            if (severity == CLAP_LOG_ERROR || severity == CLAP_LOG_FATAL) self(h).complaint_ = true;
        }};
        if (std::strcmp(id, CLAP_EXT_LATENCY) == 0) return &latency;
        if (std::strcmp(id, CLAP_EXT_TAIL) == 0) return &tail;
        if (std::strcmp(id, CLAP_EXT_PARAMS) == 0) return &params;
        if (std::strcmp(id, CLAP_EXT_LOG) == 0) return &log;
        return nullptr;
    }
    template <class T>
    void find(const T*& to, const char* id) {
        to = static_cast<const T*>(plugin_->get_extension(plugin_, id));
    }

    void readPorts() {
        const Call call;
        const auto channels = [this](std::uint32_t i, bool input) {
            clap_audio_port_info_t info{};
            const bool found = ports_ != nullptr && i < ports_->count(plugin_, input) && ports_->get(plugin_, i, input, &info);
            return found ? static_cast<int>(info.channel_count) : 0;
        };
        channels_ = channels(0, false);
        sideChannels_ = channels(1, true);
        if (channels_ < 1 || channels_ > kChannels || channels(0, true) != channels_ || sideChannels_ > kChannels) throw std::runtime_error("audio-ports");
    }
    void readParams() {
        const Call call;
        const std::uint32_t count = control_ != nullptr ? control_->count(plugin_) : 0;
        for (std::uint32_t i = 0; i < count; ++i) {
            clap_param_info_t info{};
            if (!control_->get_info(plugin_, i, &info)) throw std::runtime_error("params.get_info");
            Param p;
            p.id = info.id;
            p.name = info.name;
            p.automate = (info.flags & CLAP_PARAM_IS_AUTOMATABLE) != 0;
            p.bypass = (info.flags & CLAP_PARAM_IS_BYPASS) != 0;
            p.readOnly = (info.flags & CLAP_PARAM_IS_READONLY) != 0;
            if ((info.flags & CLAP_PARAM_IS_STEPPED) != 0) p.steps = static_cast<int>(info.max_value - info.min_value) + 1;
            ranges_.push_back({info.min_value, info.max_value, info.cookie});
            params_.push_back(p);
            params_.back().initial = fromHost(static_cast<int>(i), info.default_value);
        }
        wrote_.resize(params_.size());
    }

    clap_id id(int i) const { return params_[static_cast<std::size_t>(i)].id; }
    double toHost(int i, double value) const {
        const Range& r = ranges_[static_cast<std::size_t>(i)];
        const double x = r.min + value * (r.max - r.min);
        return params_[static_cast<std::size_t>(i)].steps > 0 ? std::round(x) : x;
    }
    double fromHost(int i, double x) const {
        const Range& r = ranges_[static_cast<std::size_t>(i)];
        return r.max > r.min ? (x - r.min) / (r.max - r.min) : 0.0;
    }

    void fill(const std::vector<Point>& points) {
        events_.clear();
        for (const Point& p : points) {
            clap_event_param_value_t e{};
            e.header = {sizeof e, p.time, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, 0};
            e.param_id = id(p.param);
            e.cookie = ranges_[static_cast<std::size_t>(p.param)].cookie;
            e.note_id = e.port_index = e.channel = e.key = -1;
            e.value = toHost(p.param, p.value);
            events_.push_back(e);
        }
    }

    clap_host_t host_{};
    const clap_plugin_t* plugin_ = nullptr;
    const clap_plugin_audio_ports_t* ports_ = nullptr;
    const clap_plugin_configurable_audio_ports_t* layouts_ = nullptr;
    const clap_plugin_params_t* control_ = nullptr;
    const clap_plugin_state_t* state_ = nullptr;
    const clap_plugin_latency_t* latency_ = nullptr;
    const clap_plugin_tail_t* tail_ = nullptr;
    const clap_plugin_render_t* render_ = nullptr;

    std::vector<Range> ranges_;
    std::vector<clap_event_param_value_t> events_;
    clap_input_events_t in_{this,
                            [](const clap_input_events_t* l) { return static_cast<std::uint32_t>(static_cast<ClapPlugin*>(l->ctx)->events_.size()); },
                            [](const clap_input_events_t* l, std::uint32_t i) -> const clap_event_header_t* { return &static_cast<ClapPlugin*>(l->ctx)->events_[i].header; }};
    clap_output_events_t out_{this, [](const clap_output_events_t* l, const clap_event_header_t* e) {
        if (e->space_id == CLAP_CORE_EVENT_SPACE_ID && e->type == CLAP_EVENT_PARAM_VALUE)
            static_cast<ClapPlugin*>(l->ctx)->note(reinterpret_cast<const clap_event_param_value_t*>(e)->param_id);
        return true;
    }};
    bool active_ = false;
    double rate_ = 48000.0;
    std::atomic<bool> restart_{false}, callback_{false}, complaint_{false};
};

class ClapModule final : public Module {
public:
    explicit ClapModule(const std::string& path) : library_(path), entry_(library_.find<const clap_plugin_entry_t*>("clap_entry")) {
        if (entry_ == nullptr || !entry_->init(path.c_str())) throw std::runtime_error("clap_entry");
        factory_ = static_cast<const clap_plugin_factory_t*>(entry_->get_factory(CLAP_PLUGIN_FACTORY_ID));
        if (factory_ == nullptr) throw std::runtime_error("get_factory");
    }
    ~ClapModule() override { entry_->deinit(); }
    std::unique_ptr<Plugin> create() override { return std::make_unique<ClapPlugin>(*factory_); }

private:
    Library library_;
    const clap_plugin_entry_t* entry_;
    const clap_plugin_factory_t* factory_ = nullptr;
};

}  // namespace

std::unique_ptr<Module> openClap(const std::string& path) { return std::make_unique<ClapModule>(path); }

}  // namespace temper
