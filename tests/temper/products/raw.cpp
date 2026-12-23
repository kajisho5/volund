// VOLUND を使わずに、CLAP を直接書いた見本。VOLUND の枠が防いでしまう間違いを、BROKEN で選んで 1 つだけ入れる。
// none は正しい製品で、全部の検査に通る。中身：64 サンプルの先読み、軽い丸め、Gain と Bypass
#include <clap/clap.h>
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace {

enum class Fault {
    none,
    stays_nan,        // S06：壊れた入力が記憶に残り、ずっと NaN を出す
    long_block,       // S08：約束より長いブロックの、後ろを処理しない
    early_bypass,     // S13：Bypass の原音を、遅延にそろえない
    lost_value,       // P02：Gain を保存し忘れる
    unchecked_state,  // P03：保存が壊れていても読み込む
    rough_text,       // P06：文字を値に戻すとき、小数点から後ろを捨てる
    crashes,          // S11：テンポが NaN だと落ちる
};
constexpr Fault kFault = Fault::BROKEN;

constexpr std::uint32_t kLatency = 64, kTail = 32;  // 丸めは 1 サンプルで半分になる
constexpr clap_id kGain = 1, kBypass = 2;

struct Saved {
    double gain, bypass;
    std::uint64_t check;
};
std::uint64_t sum(const Saved& s) {
    unsigned char bytes[offsetof(Saved, check)];
    std::memcpy(bytes, &s, sizeof bytes);
    std::uint64_t total = 1;
    for (const unsigned char b : bytes) total = total * 31 + b;
    return total;
}

struct Raw {
    clap_plugin_t plugin;
    const clap_host_t* host;
    double gain = 0.0, bypass = 0.0;
    float line[2][kLatency] = {}, low[2] = {};
    std::uint32_t at = 0, most = 0;

    void take(const clap_event_header_t* e) {
        if (e->space_id != CLAP_CORE_EVENT_SPACE_ID || e->type != CLAP_EVENT_PARAM_VALUE) return;
        const auto* v = reinterpret_cast<const clap_event_param_value_t*>(e);
        (v->param_id == kGain ? gain : bypass) = v->value;
    }
    void reset() {
        std::memset(line, 0, sizeof line);
        low[0] = low[1] = 0.0f;
        at = 0;
    }
    void process(const clap_process_t& p) {
        if (kFault == Fault::crashes && p.transport != nullptr && std::isnan(p.transport->tempo)) std::abort();
        const std::uint32_t frames = kFault == Fault::long_block ? std::min(p.frames_count, most) : p.frames_count;
        const std::uint32_t events = p.in_events->size(p.in_events);
        std::uint32_t next = 0;
        for (std::uint32_t i = 0; i < frames; ++i) {
            for (; next < events && p.in_events->get(p.in_events, next)->time <= i; ++next) take(p.in_events->get(p.in_events, next));
            const auto level = static_cast<float>(std::pow(10.0, gain / 20.0));
            for (std::uint32_t c = 0; c < p.audio_outputs[0].channel_count; ++c) {
                const float in = p.audio_inputs[0].data32[c][i];
                const bool fine = !(std::fabs(in) < 1e-20f) && (kFault == Fault::stays_nan || std::fabs(in) < 1e6f);
                const float dry = line[c][at];
                line[c][at] = fine ? in : 0.0f;
                low[c] += (dry - low[c]) * 0.5f;
                if (std::fabs(low[c]) < 1e-20f) low[c] = 0.0f;  // ごく小さい数を残すと、計算が遅くなる
                p.audio_outputs[0].data32[c][i] = bypass >= 0.5 ? (kFault == Fault::early_bypass ? in : dry) : low[c] * level;
            }
            at = (at + 1) % kLatency;
        }
        for (; next < events; ++next) take(p.in_events->get(p.in_events, next));
    }
};
Raw& self(const clap_plugin_t* p) { return *static_cast<Raw*>(p->plugin_data); }

const clap_plugin_audio_ports_t ports{
    [](const clap_plugin_t*, bool) { return 1u; },
    [](const clap_plugin_t*, std::uint32_t, bool, clap_audio_port_info_t* info) {
        *info = {0, "Main", CLAP_AUDIO_PORT_IS_MAIN, 2, CLAP_PORT_STEREO, CLAP_INVALID_ID};
        return true;
    }};

const clap_plugin_params_t params{
    [](const clap_plugin_t*) { return 2u; },
    [](const clap_plugin_t*, std::uint32_t i, clap_param_info_t* info) {
        *info = {};
        info->id = i == 0 ? kGain : kBypass;
        info->flags = CLAP_PARAM_IS_AUTOMATABLE | (i == 0 ? 0u : CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_BYPASS);
        std::strcpy(info->name, i == 0 ? "Gain" : "Bypass");
        info->min_value = i == 0 ? -12.0 : 0.0;
        info->max_value = i == 0 ? 12.0 : 1.0;
        return true;
    },
    [](const clap_plugin_t* p, clap_id id, double* value) {
        *value = id == kGain ? self(p).gain : self(p).bypass;
        return true;
    },
    [](const clap_plugin_t*, clap_id id, double value, char* out, std::uint32_t size) {
        std::snprintf(out, size, id == kGain ? "%.2f dB" : "%.0f", value);
        return true;
    },
    [](const clap_plugin_t*, clap_id, const char* text, double* value) {
        *value = kFault == Fault::rough_text ? std::atoi(text) : std::strtod(text, nullptr);
        return true;
    },
    [](const clap_plugin_t* p, const clap_input_events_t* in, const clap_output_events_t*) {
        for (std::uint32_t i = 0; i < in->size(in); ++i) self(p).take(in->get(in, i));
    }};

const clap_plugin_latency_t latency{[](const clap_plugin_t*) { return kLatency; }};
const clap_plugin_tail_t tail{[](const clap_plugin_t*) { return kLatency + kTail; }};

const clap_plugin_state_t state{
    [](const clap_plugin_t* p, const clap_ostream_t* stream) {
        Saved s{kFault == Fault::lost_value ? 0.0 : self(p).gain, self(p).bypass, 0};
        s.check = sum(s);
        std::size_t done = 0;
        while (done < sizeof s) {
            const std::int64_t n = stream->write(stream, reinterpret_cast<const char*>(&s) + done, sizeof s - done);
            if (n <= 0) return false;
            done += static_cast<std::size_t>(n);
        }
        return true;
    },
    [](const clap_plugin_t* p, const clap_istream_t* stream) {
        Saved s{};
        std::size_t have = 0;
        while (have < sizeof s) {
            const std::int64_t n = stream->read(stream, reinterpret_cast<char*>(&s) + have, sizeof s - have);
            if (n <= 0) break;
            have += static_cast<std::size_t>(n);
        }
        if (kFault != Fault::unchecked_state && (have != sizeof s || s.check != sum(s))) return false;
        self(p).gain = s.gain;
        self(p).bypass = s.bypass;
        const clap_host_t* host = self(p).host;
        const auto* told = static_cast<const clap_host_params_t*>(host->get_extension(host, CLAP_EXT_PARAMS));
        if (told != nullptr) told->rescan(host, CLAP_PARAM_RESCAN_VALUES);
        return true;
    }};

const void* extension(const clap_plugin_t*, const char* id) {
    if (std::strcmp(id, CLAP_EXT_AUDIO_PORTS) == 0) return &ports;
    if (std::strcmp(id, CLAP_EXT_PARAMS) == 0) return &params;
    if (std::strcmp(id, CLAP_EXT_LATENCY) == 0) return &latency;
    if (std::strcmp(id, CLAP_EXT_TAIL) == 0) return &tail;
    if (std::strcmp(id, CLAP_EXT_STATE) == 0) return &state;
    return nullptr;
}

const char* const features[] = {CLAP_PLUGIN_FEATURE_AUDIO_EFFECT, CLAP_PLUGIN_FEATURE_STEREO, nullptr};
const clap_plugin_descriptor_t about{CLAP_VERSION, "com.example.temper-raw", "Temper Raw", "Example Audio", "", "", "", "0.1.0", "", features};

const clap_plugin_factory_t factory{
    [](const clap_plugin_factory_t*) { return 1u; },
    [](const clap_plugin_factory_t*, std::uint32_t) { return &about; },
    [](const clap_plugin_factory_t*, const clap_host_t* host, const char* id) -> const clap_plugin_t* {
        if (std::strcmp(id, about.id) != 0) return nullptr;
        auto* raw = new Raw{};
        raw->host = host;
        raw->plugin = {&about,
                       raw,
                       [](const clap_plugin_t*) { return true; },
                       [](const clap_plugin_t* p) { delete &self(p); },
                       [](const clap_plugin_t* p, double, std::uint32_t, std::uint32_t most) {
                           self(p).most = most;
                           self(p).reset();
                           return true;
                       },
                       [](const clap_plugin_t*) {},
                       [](const clap_plugin_t*) { return true; },
                       [](const clap_plugin_t*) {},
                       [](const clap_plugin_t* p) { self(p).reset(); },
                       [](const clap_plugin_t* p, const clap_process_t* process) -> clap_process_status {
                           self(p).process(*process);
                           return CLAP_PROCESS_CONTINUE;
                       },
                       extension,
                       [](const clap_plugin_t*) {}};
        return &raw->plugin;
    }};

}  // namespace

extern "C" CLAP_EXPORT const clap_plugin_entry_t clap_entry{
    CLAP_VERSION, [](const char*) { return true; }, [] {},
    [](const char* id) -> const void* { return std::strcmp(id, CLAP_PLUGIN_FACTORY_ID) == 0 ? &factory : nullptr; }};
