// CLAP の口。AU と AAX は、これを clap-wrapper が変換する
#include "runtime/denormals.hpp"
#include "runtime/instance.hpp"
#include "runtime/state.hpp"
#include "runtime/text.hpp"
#include "runtime/values.hpp"
#include <clap/clap.h>
#include <clapwrapper/auv2.h>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstring>

namespace volund::detail {

namespace {

constexpr clap_id kInputPort = 0, kSidePort = 1, kOutputPort = 10;

class Plugin final : HostCalls {
public:
    Plugin(const Product& product, const clap_plugin_descriptor_t& descriptor, const clap_host_t* host) : host_(host), it_(product, *this) {
        clap_.desc = &descriptor;
        clap_.plugin_data = this;
        clap_.init = [](const clap_plugin_t* p) { return self(p).init(); };
        clap_.destroy = [](const clap_plugin_t* p) { delete &self(p); };
        clap_.activate = [](const clap_plugin_t* p, double rate, std::uint32_t, std::uint32_t) { return self(p).activate(rate); };
        clap_.deactivate = [](const clap_plugin_t* p) { self(p).it_.deactivate(); };
        clap_.start_processing = [](const clap_plugin_t*) { return true; };
        clap_.stop_processing = [](const clap_plugin_t*) {};
        clap_.reset = [](const clap_plugin_t* p) { self(p).it_.reset(); };
        clap_.process = [](const clap_plugin_t* p, const clap_process_t* b) { return self(p).process(*b); };
        clap_.get_extension = [](const clap_plugin_t* p, const char* id) { return self(p).extension(id); };
        clap_.on_main_thread = [](const clap_plugin_t* p) { self(p).onMain(); };
    }
    const clap_plugin_t* clap() const { return &clap_; }

private:
    static Plugin& self(const clap_plugin_t* p) { return *static_cast<Plugin*>(p->plugin_data); }

    template <class T>
    void find(const T*& to, const char* id) {
        to = static_cast<const T*>(host_->get_extension(host_, id));
    }
    bool init() {
        find(hostLatency_, CLAP_EXT_LATENCY);
        find(hostTail_, CLAP_EXT_TAIL);
        find(hostParams_, CLAP_EXT_PARAMS);
        find(hostLog_, CLAP_EXT_LOG);
        return true;
    }

    // ---- ホストへの頼みごと -------------------------------------------------

    void askRestart() override { host_->request_restart(host_); }
    void askMain() override { host_->request_callback(host_); }

    bool activate(double rate) {
        const int before = it_.latency();
        if (!it_.activate(rate)) return false;
        rate_ = rate;
        if (it_.latency() != before && hostLatency_ != nullptr) hostLatency_->changed(host_);
        return true;
    }
    void onMain() {
        const std::string text = it_.report();
        if (!text.empty() && hostLog_ != nullptr) hostLog_->log(host_, CLAP_LOG_ERROR, text.c_str());
    }

    // ---- 音 -----------------------------------------------------------------

    // late は、知らせの時刻から何サンプル遅れて伝えるか
    void place(const clap_event_transport_t& t, std::uint32_t late) {
        Place p;
        Transport& out = p.transport;
        out.playing = (t.flags & CLAP_TRANSPORT_IS_PLAYING) != 0;
        if ((t.flags & CLAP_TRANSPORT_HAS_TEMPO) != 0) out.tempo = t.tempo;
        if ((t.flags & CLAP_TRANSPORT_HAS_BEATS_TIMELINE) != 0) {
            out.beat = static_cast<double>(t.song_pos_beats) / CLAP_BEATTIME_FACTOR;
            out.bar = static_cast<double>(t.bar_start) / CLAP_BEATTIME_FACTOR;
            p.hasBar = true;
        }
        if ((t.flags & CLAP_TRANSPORT_HAS_TIME_SIGNATURE) != 0) {
            out.numerator = t.tsig_num;
            out.denominator = t.tsig_denom;
        }
        if ((t.flags & CLAP_TRANSPORT_HAS_SECONDS_TIMELINE) != 0) {
            p.known = true;
            p.sample = std::llround(static_cast<double>(t.song_pos_seconds) / CLAP_SECTIME_FACTOR * rate_) + late;
        }
        if (out.playing) out.beat += out.tempo / 60.0 * late / rate_;
        it_.place(p);
    }

    void take(const clap_event_header_t& e) {
        if (e.space_id != CLAP_CORE_EVENT_SPACE_ID) return;
        if (e.type == CLAP_EVENT_PARAM_VALUE) {
            const auto& v = reinterpret_cast<const clap_event_param_value_t&>(e);
            const int i = it_.indexOf(v.param_id);
            if (i >= 0) it_.change(i, v.value);
        }
    }

    // 製品が自分で決めた値を、ホストに記録してもらう
    void sendWrites(const clap_output_events_t* out, std::uint32_t time) {
        if (!it_.hasWrites()) return;
        it_.sendWrites(3, [&](int i, int step) {  // 動かし始め、値、動かし終わり
            if (out == nullptr) return true;
            if (step == 2) {
                clap_event_param_value_t v{};
                v.header = {sizeof v, time, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, 0};
                v.param_id = it_.param(i).n;
                v.note_id = v.port_index = v.channel = v.key = -1;
                v.value = it_.value(i);
                return out->try_push(out, &v.header);
            }
            clap_event_param_gesture_t g{};
            const auto type = static_cast<std::uint16_t>(step == 1 ? CLAP_EVENT_PARAM_GESTURE_BEGIN : CLAP_EVENT_PARAM_GESTURE_END);
            g.header = {sizeof g, time, CLAP_CORE_EVENT_SPACE_ID, type, 0};
            g.param_id = it_.param(i).n;
            return out->try_push(out, &g.header);
        });
    }

    void run(const Io& io, std::uint32_t from, std::uint32_t to, const clap_process_t& b) {
        while (from < to) {
            from = it_.run(io, from, to);
            sendWrites(b.out_events, std::min(from, b.frames_count - 1));
        }
    }

    clap_process_status process(const clap_process_t& b) {
        if (!it_.active()) return CLAP_PROCESS_ERROR;
        try {
            return render(b);
        } catch (...) {  // 製品が投げた例外。ホストへ漏らすと、DAW ごと落ちる
            it_.fail();
            for (std::uint32_t k = 0; k < b.audio_outputs_count; ++k)
                for (std::uint32_t c = 0; b.audio_outputs[k].data32 != nullptr && c < b.audio_outputs[k].channel_count; ++c)
                    std::fill_n(b.audio_outputs[k].data32[c], b.frames_count, 0.0f);
            return CLAP_PROCESS_ERROR;
        }
    }

    clap_process_status render(const clap_process_t& b) {
        const NoDenormals guard;
        it_.begin(b.frames_count);
        if (b.transport != nullptr) place(*b.transport, 0);
        else it_.place({});  // 位置を教えないホスト

        Io io;
        const auto usable = [](const clap_audio_buffer_t& a) { return a.data32 != nullptr ? static_cast<int>(a.channel_count) : 0; };
        if (b.audio_inputs_count > 0) {
            io.in = b.audio_inputs[0].data32;
            io.inChannels = usable(b.audio_inputs[0]);
        }
        if (it_.sideChannels() > 0 && b.audio_inputs_count > 1 && sideOn_.load(std::memory_order_relaxed)) {
            io.side = b.audio_inputs[1].data32;
            io.sideChannels = usable(b.audio_inputs[1]);
        }
        if (b.audio_outputs_count > 0) {
            io.out = b.audio_outputs[0].data32;
            io.outChannels = usable(b.audio_outputs[0]);
        }

        // つまみの変化は、その時刻以降の最初の格子で効かせる。曲の位置は、その時刻ちょうどで変える
        std::uint32_t at = 0;
        const std::uint32_t count = b.in_events != nullptr ? b.in_events->size(b.in_events) : 0;
        for (std::uint32_t k = 0; k < count; ++k) {
            const clap_event_header_t* e = b.in_events->get(b.in_events, k);
            if (e == nullptr) continue;
            const bool moves = e->space_id == CLAP_CORE_EVENT_SPACE_ID && e->type == CLAP_EVENT_TRANSPORT;
            const std::uint32_t time = std::min(e->time, b.frames_count);
            const std::uint32_t to = moves ? time : std::min(b.frames_count, it_.nextHead(at, time));
            run(io, at, to, b);
            at = std::max(at, to);
            if (moves) place(reinterpret_cast<const clap_event_transport_t&>(*e), at - time);
            else take(*e);
        }
        run(io, at, b.frames_count, b);
        it_.end();

        if (b.audio_outputs_count > 0) b.audio_outputs[0].constant_mask = it_.sounded() ? 0u : (std::uint64_t{1} << b.audio_outputs[0].channel_count) - 1u;
        const std::uint32_t tail = it_.tail();
        if (tail != told_) {
            told_ = tail;
            if (hostTail_ != nullptr) hostTail_->changed(host_);
        }
        return it_.resting() ? CLAP_PROCESS_SLEEP : CLAP_PROCESS_CONTINUE;
    }

    // ---- 拡張 ---------------------------------------------------------------

    const void* extension(const char* id) const {
        static const clap_plugin_audio_ports_t ports{
            [](const clap_plugin_t* p, bool input) -> std::uint32_t { return input && self(p).it_.sideChannels() > 0 ? 2 : 1; },
            [](const clap_plugin_t* p, std::uint32_t i, bool input, clap_audio_port_info_t* out) { return self(p).port(i, input, *out); }};
        static const clap_plugin_configurable_audio_ports_t layouts{
            [](const clap_plugin_t* p, const clap_audio_port_configuration_request_t* r, std::uint32_t n) {
                int main = 0, side = 0;
                return self(p).wanted(r, n, main, side);
            },
            [](const clap_plugin_t* p, const clap_audio_port_configuration_request_t* r, std::uint32_t n) {
                int main = 0, side = 0;
                return self(p).wanted(r, n, main, side) && self(p).it_.layout(main, side);
            }};
        static const clap_plugin_audio_ports_activation_t activation{
            [](const clap_plugin_t*) { return true; },
            [](const clap_plugin_t* p, bool input, std::uint32_t i, bool on, std::uint32_t size) {
                clap_audio_port_info_t info;
                if (!self(p).port(i, input, info) || size == 64) return false;
                if (info.id == kSidePort) self(p).sideOn_.store(on, std::memory_order_relaxed);
                return true;
            }};
        static const clap_plugin_params_t params{
            [](const clap_plugin_t* p) { return static_cast<std::uint32_t>(self(p).it_.info().paramCount); },
            [](const clap_plugin_t* p, std::uint32_t i, clap_param_info_t* out) { return self(p).param(i, *out); },
            [](const clap_plugin_t* p, clap_id n, double* out) {
                const int i = self(p).it_.indexOf(n);
                if (i >= 0) *out = self(p).it_.value(i);
                return i >= 0;
            },
            [](const clap_plugin_t* p, clap_id n, double x, char* out, std::uint32_t size) {
                const int i = self(p).it_.indexOf(n);
                return i >= 0 && formatValue(self(p).it_.param(i), x, out, size) > 0;
            },
            [](const clap_plugin_t* p, clap_id n, const char* text, double* out) {
                const int i = self(p).it_.indexOf(n);
                return i >= 0 && parseValue(self(p).it_.param(i), text, *out);
            },
            [](const clap_plugin_t* p, const clap_input_events_t* in, const clap_output_events_t* out) {
                const std::uint32_t count = in != nullptr ? in->size(in) : 0;
                for (std::uint32_t i = 0; i < count; ++i)
                    if (const clap_event_header_t* e = in->get(in, i)) self(p).take(*e);
                self(p).sendWrites(out, 0);
            }};
        static const clap_plugin_state_t state{
            [](const clap_plugin_t* p, const clap_ostream_t* out) { return self(p).save(*out); },
            [](const clap_plugin_t* p, const clap_istream_t* in) { return self(p).load(*in); }};
        static const clap_plugin_latency_t latency{[](const clap_plugin_t* p) { return static_cast<std::uint32_t>(self(p).it_.latency()); }};
        static const clap_plugin_tail_t tail{[](const clap_plugin_t* p) { return self(p).it_.tail(); }};
        static const clap_plugin_render_t render{
            [](const clap_plugin_t*) { return false; },
            [](const clap_plugin_t* p, clap_plugin_render_mode mode) {
                self(p).it_.offline(mode == CLAP_RENDER_OFFLINE);
                return true;
            }};
        static const clap_plugin_remote_controls_t pages{
            [](const clap_plugin_t* p) { return static_cast<std::uint32_t>(self(p).it_.info().pageCount); },
            [](const clap_plugin_t* p, std::uint32_t i, clap_remote_controls_page_t* out) { return self(p).page(i, *out); }};

        const struct {
            const char* id;
            const void* table;
        } all[] = {{kInspector, &it_.inspector()},
                   {CLAP_EXT_AUDIO_PORTS, &ports},
                   {CLAP_EXT_CONFIGURABLE_AUDIO_PORTS, &layouts},
                   {CLAP_EXT_CONFIGURABLE_AUDIO_PORTS_COMPAT, &layouts},
                   {CLAP_EXT_AUDIO_PORTS_ACTIVATION, &activation},
                   {CLAP_EXT_AUDIO_PORTS_ACTIVATION_COMPAT, &activation},
                   {CLAP_EXT_PARAMS, &params},
                   {CLAP_EXT_STATE, &state},
                   {CLAP_EXT_LATENCY, &latency},
                   {CLAP_EXT_TAIL, &tail},
                   {CLAP_EXT_RENDER, &render},
                   {CLAP_EXT_REMOTE_CONTROLS, &pages},
                   {CLAP_EXT_REMOTE_CONTROLS_COMPAT, &pages}};
        for (const auto& e : all)
            if (std::strcmp(id, e.id) == 0) return e.table;
        return nullptr;
    }

    bool port(std::uint32_t i, bool input, clap_audio_port_info_t& out) const {
        const bool side = input && i == 1 && it_.sideChannels() > 0;
        if (i > 0 && !side) return false;
        const int channels = side ? it_.sideChannels() : it_.mainChannels();
        out = {};
        out.id = side ? kSidePort : input ? kInputPort : kOutputPort;
        copyText(out.name, side ? "Sidechain" : input ? "Input" : "Output");
        out.flags = side ? 0 : CLAP_AUDIO_PORT_IS_MAIN;
        out.channel_count = static_cast<std::uint32_t>(channels);
        out.port_type = channels == 2 ? CLAP_PORT_STEREO : CLAP_PORT_MONO;
        out.in_place_pair = side ? CLAP_INVALID_ID : input ? kOutputPort : kInputPort;
        return true;
    }

    // ホストが頼んだ構成を読み取る。頼まれなかった口は、今のまま
    bool wanted(const clap_audio_port_configuration_request_t* requests, std::uint32_t count, int& main, int& side) const {
        int in = it_.mainChannels(), out = in;
        side = it_.sideChannels();
        for (std::uint32_t i = 0; i < count; ++i) {
            const auto& r = requests[i];
            const int channels = static_cast<int>(std::min(r.channel_count, 99u));
            if (r.port_type != nullptr && std::strcmp(r.port_type, channels == 2 ? CLAP_PORT_STEREO : CLAP_PORT_MONO) != 0) return false;
            if (r.port_index == 0) (r.is_input ? in : out) = channels;
            else if (r.port_index == 1 && r.is_input && it_.sideChannels() > 0) side = channels;
            else return false;
        }
        main = in;
        return in == out && it_.canLayout(main, side);
    }

    bool param(std::uint32_t i, clap_param_info_t& out) const {
        if (i >= static_cast<std::uint32_t>(it_.info().paramCount)) return false;
        const ParamInfo& p = it_.param(static_cast<int>(i));
        out = {};
        out.id = p.n;
        if (p.automate) out.flags |= CLAP_PARAM_IS_AUTOMATABLE;
        if (p.curve == Curve::Step) out.flags |= CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_ENUM;
        if (isBypass(p)) out.flags |= CLAP_PARAM_IS_BYPASS;
        copyText(out.name, p.name);
        out.max_value = hostMax(p);
        out.default_value = defaultHost(p);
        return true;
    }

    bool page(std::uint32_t i, clap_remote_controls_page_t& out) const {
        if (i >= static_cast<std::uint32_t>(it_.info().pageCount)) return false;
        const PageInfo& page = it_.info().pages[i];
        out = {};
        copyText(out.section_name, it_.info().name);
        out.page_id = i;
        copyText(out.page_name, page.name);
        for (int k = 0; k < CLAP_REMOTE_CONTROLS_COUNT; ++k) out.param_ids[k] = page.n[k] != 0 ? page.n[k] : CLAP_INVALID_ID;
        return true;
    }

    bool save(const clap_ostream_t& out) const {
        const std::vector<unsigned char> data = it_.save();
        for (std::size_t at = 0; at < data.size();) {
            const std::int64_t n = out.write(&out, data.data() + at, data.size() - at);
            if (n <= 0) return false;
            at += static_cast<std::size_t>(n);
        }
        return true;
    }

    bool load(const clap_istream_t& in) {
        const std::vector<unsigned char> data = readState([&in](void* to, std::size_t size) { return in.read(&in, to, size); });
        if (!it_.load(data.data(), data.size())) return false;
        if (hostParams_ != nullptr) hostParams_->rescan(host_, CLAP_PARAM_RESCAN_VALUES);
        return true;
    }

    clap_plugin_t clap_{};
    const clap_host_t* host_;
    const clap_host_latency_t* hostLatency_ = nullptr;
    const clap_host_tail_t* hostTail_ = nullptr;
    const clap_host_params_t* hostParams_ = nullptr;
    const clap_host_log_t* hostLog_ = nullptr;
    Instance it_;
    std::atomic<bool> sideOn_{true};  // サイドチェーンがつながっているか。CLAP の口は、はじめは全部つながっている
    double rate_ = 48000.0;
    std::uint32_t told_ = 0;
};

// ---- 入口 -------------------------------------------------------------------

const clap_plugin_descriptor_t& descriptor() {
    static const PluginInfo& i = product().info;
    static const clap_plugin_descriptor_t d{CLAP_VERSION_INIT, i.id, i.name, i.vendor, i.url, "", "", i.version, i.summary, i.features};
    return d;
}

const void* CLAP_ABI factory(const char* id) {
    static const clap_plugin_factory_t plugins{
        [](const clap_plugin_factory_t*) -> std::uint32_t { return 1; },
        [](const clap_plugin_factory_t*, std::uint32_t i) { return i == 0 ? &descriptor() : nullptr; },
        [](const clap_plugin_factory_t*, const clap_host_t* host, const char* wanted) -> const clap_plugin_t* {
            if (host == nullptr || !clap_version_is_compatible(host->clap_version) || std::strcmp(wanted, descriptor().id) != 0) return nullptr;
            try {
                return (new Plugin(product(), descriptor(), host))->clap();
            } catch (...) {  // 製品を作る途中の例外。ホストへ漏らさない
                std::fprintf(stderr, "%s: 作れなかった\n", descriptor().name);
                return nullptr;
            }
        }};
    static const clap_plugin_factory_as_auv2_t au{
        product().info.auMaker, product().info.auMakerName,
        [](const clap_plugin_factory_as_auv2_t*, std::uint32_t i, clap_plugin_info_as_auv2_t* out) {
            if (i != 0) return false;
            *out = {};
            std::memcpy(out->au_type, product().info.auType, 4);
            std::memcpy(out->au_subt, product().info.auSubtype, 4);
            return true;
        }};
    if (std::strcmp(id, CLAP_PLUGIN_FACTORY_ID) == 0) return &plugins;
    if (std::strcmp(id, CLAP_PLUGIN_FACTORY_INFO_AUV2) == 0) return &au;
    return nullptr;
}

}  // namespace
}  // namespace volund::detail

extern "C" CLAP_EXPORT const clap_plugin_entry_t clap_entry = {CLAP_VERSION_INIT, [](const char*) { return true; }, []() {}, volund::detail::factory};
