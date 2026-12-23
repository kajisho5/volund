#define DOCTEST_CONFIG_IMPLEMENT_WITH_MAIN
#include "lab.hpp"
#include <cstdlib>
#include <cstring>
#include <memory>

// ---- 製品 -------------------------------------------------------------------

namespace lab {

namespace {
constexpr const char* kOffOn[] = {"Off", "On"};
constexpr const char* kModes[] = {"A", "B", "C"};
constexpr const char* kSizes[] = {"Small", "Large"};
constexpr const char* kFeatures[] = {"audio-effect", "stereo", "mono", nullptr};
constexpr ParamInfo kParams[] = {
    {kBypass, "volund.bypass", "Bypass", "", "", 0, 1, 0, 0, 0.0f, Curve::Step, true, false, nullptr, nullptr, kOffOn, 2, -1},
    {kMix, "volund.mix", "Mix", "", "%", 0, 100, 100, 0, 20.0f, Curve::Lin, true, false, nullptr, nullptr, nullptr, 0, -1},
    {kOutput, "volund.output", "Output", "", "dB", -24, 24, 0, 0, 20.0f, Curve::Lin, true, false, nullptr, nullptr, nullptr, 0, -1},
    {kAuto, "volund.autogain", "Auto Gain", "", "", 0, 1, 0, 0, 0.0f, Curve::Step, true, false, nullptr, nullptr, kOffOn, 2, -1},
    {kDelta, "volund.delta", "Delta", "", "", 0, 1, 0, 0, 0.0f, Curve::Step, true, false, nullptr, nullptr, kOffOn, 2, -1},
    {kGain, "gain", "Gain", "", "dB", -60, 12, 0, 0, 20.0f, Curve::Lin, true, false, nullptr, nullptr, nullptr, 0, 0},
    {kLevel, "level", "Level", "", "", 0, 1, 0, 0, 0.0f, Curve::Lin, true, false, nullptr, nullptr, nullptr, 0, 1},
    {kMode, "mode", "Mode", "", "", 0, 2, 0, 0, 0.0f, Curve::Step, true, false, nullptr, nullptr, kModes, 3, 2},
    {kSize, "size", "Size", "", "", 0, 1, 0, 0, 0.0f, Curve::Step, true, true, nullptr, nullptr, kSizes, 2, 3},
};
constexpr PluginInfo info(bool side) {
    return {"com.example.unit", "Unit", "1.2.3", "テスト用", "Example Audio", "https://example.com", kFeatures, "Fx", "aufx", "Unit", "Exmp", "Example Audio",
            {0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe, 1, 2, 3, 4, 5, 6, 7, 8}, kParams, 9, nullptr, 0, true, true, side, false};
}
std::unique_ptr<const Product> current;
}  // namespace

const PluginInfo kInfo = info(false), kSideInfo = info(true);

void use(const PluginInfo& info, EffectBase* (*create)()) { current.reset(new Product{info, create}); }

}  // namespace lab

const volund::detail::Product& volund::detail::product() { return *lab::current; }

// ---- メモリの確保を数える ---------------------------------------------------

namespace {
thread_local bool counting = false;
std::atomic<long> calls{0};
[[maybe_unused]] void count() {
    if (counting) calls.fetch_add(1, std::memory_order_relaxed);
}
}  // namespace

#if defined(__has_feature)
#if __has_feature(address_sanitizer) || __has_feature(thread_sanitizer)
#define LAB_SANITIZED 1
#endif
#endif
#if defined(__GLIBC__) && !defined(__SANITIZE_ADDRESS__) && !defined(__SANITIZE_THREAD__) && !defined(LAB_SANITIZED)
const bool lab::kCountsMemory = true;
extern "C" {
void* __libc_malloc(std::size_t);
void* __libc_calloc(std::size_t, std::size_t);
void* __libc_realloc(void*, std::size_t);
void* __libc_memalign(std::size_t, std::size_t);
void __libc_free(void*);

void* malloc(std::size_t n) { return count(), __libc_malloc(n); }
void* calloc(std::size_t n, std::size_t size) { return count(), __libc_calloc(n, size); }
void* realloc(void* p, std::size_t n) { return count(), __libc_realloc(p, n); }
void* aligned_alloc(std::size_t align, std::size_t n) { return count(), __libc_memalign(align, n); }
void free(void* p) {
    if (p != nullptr) count();
    __libc_free(p);
}
}
#else
const bool lab::kCountsMemory = false;
#endif

lab::NoMemory::NoMemory() { counting = true; }
lab::NoMemory::~NoMemory() { counting = false; }
long lab::memoryCalls() { return calls.load(); }

// ---- 音 ---------------------------------------------------------------------

namespace lab {

Audio gapped(std::size_t sound, std::size_t gap, std::size_t again) {
    Audio a = noise(sound + gap + again);
    for (auto& ch : a.ch) std::fill_n(ch.begin() + static_cast<std::ptrdiff_t>(sound), gap, 0.0f);
    return a;
}

Audio bursts(std::size_t frames, int longestSound, int longestSilence, unsigned seed) {
    Dice dice(seed);
    Audio a(frames);
    for (std::size_t at = 0; at < frames;) {
        const auto sound = static_cast<std::size_t>(1 + dice.below(longestSound));
        for (std::size_t i = at; i < std::min(frames, at + sound); ++i)
            for (auto& ch : a.ch) ch[i] = static_cast<float>(dice.unit() - 0.5);
        at += sound + static_cast<std::size_t>(dice.below(longestSilence));
    }
    return a;
}

long differsAt(const Audio& a, const Audio& b, std::size_t from) {
    REQUIRE(a.size() == b.size());
    for (std::size_t i = from; i < a.size(); ++i)
        for (int c : {0, 1})
            if (!(a.ch[c][i] == b.ch[c][i])) return static_cast<long>(i);
    return -1;
}

double worstDb(const Audio& a, const Audio& b, std::size_t from, std::size_t to) {
    REQUIRE(a.size() == b.size());
    double worst = 0.0;
    for (std::size_t i = from; i < std::min(to, a.size()); ++i)
        for (int c : {0, 1}) {
            const double d = std::fabs(static_cast<double>(a.ch[c][i]) - b.ch[c][i]);
            worst = d <= worst ? worst : d;  // NaN は、いちばん大きな差として残る
        }
    return 20.0 * std::log10(worst + 1e-30);
}

double levelDb(const Audio& a, std::size_t from, std::size_t to) {
    double sum = 0.0;
    for (std::size_t i = from; i < to; ++i)
        for (const auto& ch : a.ch) sum += static_cast<double>(ch[i]) * ch[i];
    return 10.0 * std::log10(sum / static_cast<double>(2 * (to - from)) + 1e-30);
}

// ---- ホスト -----------------------------------------------------------------

std::vector<Event> knobs(std::size_t frames, int every, std::initializer_list<std::uint32_t> which, unsigned seed) {
    Dice dice(seed);
    std::vector<Event> events;
    for (std::size_t at = 0; (at += static_cast<std::size_t>(dice.below(2 * every))) < frames;) {
        const std::uint32_t param = which.begin()[dice.below(static_cast<int>(which.size()))];
        const int steps = kInfo.params[param - 1].stepCount;
        events.push_back({at, param, steps > 0 ? dice.below(steps) : dice.unit()});
    }
    return events;
}

namespace {

Rig& rig(const clap_host_t* host) { return *static_cast<Rig*>(host->host_data); }

clap_event_param_value_t valueEvent(const Event& e, std::size_t from) {
    clap_event_param_value_t v{};
    v.header = {sizeof v, static_cast<std::uint32_t>(e.at - from), CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, 0};
    v.param_id = e.param;
    v.note_id = v.port_index = v.channel = v.key = -1;
    v.value = e.value;
    return v;
}
struct Events {
    const std::vector<clap_event_param_value_t>& values;
    const clap_event_transport_t* transport;  // なければ nullptr
};
clap_input_events_t listOf(Events& events) {
    return {&events, [](const clap_input_events_t* l) {
                const Events& e = *static_cast<Events*>(l->ctx);
                return static_cast<std::uint32_t>(e.values.size()) + (e.transport != nullptr ? 1u : 0u);
            },
            [](const clap_input_events_t* l, std::uint32_t i) {
                const Events& e = *static_cast<Events*>(l->ctx);
                return i < e.values.size() ? &e.values[i].header : &e.transport->header;
            }};
}

}  // namespace

Rig::Rig(const std::vector<Event>& settings, double rate, int channels) : channels_(channels) {
    host_ = {CLAP_VERSION_INIT, this, "Unit", "", "", "1",
             [](const clap_host_t*, const char* id) -> const void* {
                 static const clap_host_log_t log{[](const clap_host_t* h, clap_log_severity, const char* text) { rig(h).log += text; }};
                 return std::strcmp(id, CLAP_EXT_LOG) == 0 ? &log : nullptr;
             },
             [](const clap_host_t* h) { ++rig(h).restarts; }, [](const clap_host_t*) {}, [](const clap_host_t* h) { ++rig(h).callbacks; }};
    const auto* factory = static_cast<const clap_plugin_factory_t*>(clap_entry.get_factory(CLAP_PLUGIN_FACTORY_ID));
    plugin = factory->create_plugin(factory, &host_, kInfo.id);
    REQUIRE(plugin != nullptr);
    REQUIRE(plugin->init(plugin));
    params_ = find<clap_plugin_params_t>(CLAP_EXT_PARAMS);
    state_ = find<clap_plugin_state_t>(CLAP_EXT_STATE);
    latency_ = find<clap_plugin_latency_t>(CLAP_EXT_LATENCY);
    tail_ = find<clap_plugin_tail_t>(CLAP_EXT_TAIL);
    told.reserve(1 << 16);  // 音の処理の間に、ホストの側で確保しない

    if (channels == 1) {
        const clap_audio_port_configuration_request_t mono[] = {{true, 0, 1, CLAP_PORT_MONO, nullptr}, {false, 0, 1, CLAP_PORT_MONO, nullptr}};
        REQUIRE(find<clap_plugin_configurable_audio_ports_t>(CLAP_EXT_CONFIGURABLE_AUDIO_PORTS)->apply_configuration(plugin, mono, 2));
    }
    for (const Event& e : settings) events_.push_back(valueEvent(e, e.at));
    Events all{events_, nullptr};
    const clap_input_events_t in = listOf(all);
    params_->flush(plugin, &in, nullptr);
    REQUIRE(start(rate));
}

Rig::~Rig() {
    CHECK(failed_ == 0);
    stop();
    plugin->destroy(plugin);
}

bool Rig::start(double rate) {
    now_ = 0;
    return plugin->activate(plugin, rate, 1, 4096) && plugin->start_processing(plugin);
}
void Rig::stop() {
    plugin->stop_processing(plugin);
    plugin->deactivate(plugin);
}

Audio Rig::run(const Audio& in, const std::vector<Event>& events, int cut) {
    Dice dice(static_cast<unsigned>(-cut));
    Audio out(in.size());
    auto next = events.begin();
    for (std::size_t at = 0; at < in.size();) {
        const auto frames = std::min(in.size() - at, static_cast<std::size_t>(cut > 0 ? cut : dice.below(200)));
        for (events_.clear(); next != events.end() && next->at < at + frames; ++next) events_.push_back(valueEvent(*next, at));
        block(in, out, at, static_cast<std::uint32_t>(frames));
        at += frames;
    }
    return out;
}

void Rig::block(const Audio& in, Audio& out, std::size_t at, std::uint32_t frames) {
    float* from[2] = {const_cast<float*>(&in.ch[0][at]), const_cast<float*>(&in.ch[1][at])};
    float* key[2] = {side != nullptr ? const_cast<float*>(&side->ch[0][at]) : nullptr, side != nullptr ? const_cast<float*>(&side->ch[1][at]) : nullptr};
    float* to[2] = {&out.ch[0][at], &out.ch[1][at]};
    const auto channels = static_cast<std::uint32_t>(channels_);
    const clap_audio_buffer_t inputs[] = {{from, nullptr, channels, 0, 0}, {key, nullptr, sideChannels > 0 ? static_cast<std::uint32_t>(sideChannels) : channels, 0, 0}};
    clap_audio_buffer_t output{to, nullptr, channels, 0, 0};

    clap_event_transport_t transport{};
    transport.header = {sizeof transport, tempoAt, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_TRANSPORT, 0};
    transport.flags = CLAP_TRANSPORT_IS_PLAYING | CLAP_TRANSPORT_HAS_TEMPO | CLAP_TRANSPORT_HAS_BEATS_TIMELINE;
    transport.tempo = tempo;
    transport.song_pos_beats = std::llround(static_cast<double>(now_ + tempoAt) * tempo / 60.0 / 48000.0 * static_cast<double>(CLAP_BEATTIME_FACTOR));
    const bool inside = tempoAt > 0 && tempoAt < frames;

    struct Out {
        Rig& rig;
        std::size_t at;
        int room;
    } ctx{*this, at, room};
    const clap_output_events_t outEvents{&ctx, [](const clap_output_events_t* l, const clap_event_header_t* e) {
        Out& o = *static_cast<Out*>(l->ctx);
        if (o.room-- <= 0) return false;
        // つまみの知らせは、どれも頭の次に番号がある
        const auto& v = *reinterpret_cast<const clap_event_param_value_t*>(e);
        o.rig.told.push_back({o.at + e->time, e->type, v.param_id, e->type == CLAP_EVENT_PARAM_VALUE ? v.value : 0.0});
        return true;
    }};
    Events all{events_, inside ? &transport : nullptr};
    const clap_input_events_t inEvents = listOf(all);
    const clap_process_t process{static_cast<std::int64_t>(now_), frames, tempo > 0.0 && tempoAt == 0 ? &transport : nullptr, inputs, &output, side != nullptr ? 2u : 1u, 1, &inEvents, &outEvents};

    clap_process_status status = CLAP_PROCESS_ERROR;
    {
        const NoMemory guard;
        status = plugin->process(plugin, &process);
    }
    failed_ += status == CLAP_PROCESS_ERROR;
    parts.push_back({at, frames, status == CLAP_PROCESS_SLEEP, output.constant_mask == (1u << channels) - 1u});
    now_ += frames;
}

double Rig::value(std::uint32_t param) const {
    double x = -1.0;
    REQUIRE(params_->get_value(plugin, param, &x));
    return x;
}

std::vector<Event> Rig::settings() const {
    std::vector<Event> now;
    for (int i = 0; i < kInfo.paramCount; ++i) now.push_back({0, kInfo.params[i].n, value(kInfo.params[i].n)});
    return now;
}

std::string Rig::save(std::size_t step) const {
    struct Out {
        std::string data;
        std::size_t step;
    } ctx{{}, step};
    const clap_ostream_t out{&ctx, [](const clap_ostream_t* s, const void* from, std::uint64_t n) {
        Out& to = *static_cast<Out*>(s->ctx);
        const std::size_t k = std::min(to.step, static_cast<std::size_t>(n));
        to.data.append(static_cast<const char*>(from), k);
        return static_cast<std::int64_t>(k);
    }};
    REQUIRE(state_->save(plugin, &out));
    return ctx.data;
}

bool Rig::load(const std::string& data, std::size_t step, std::size_t* used) const {
    struct In {
        const std::string& data;
        std::size_t step, at;
    } ctx{data, step, 0};
    const clap_istream_t in{&ctx, [](const clap_istream_t* s, void* to, std::uint64_t n) {
        In& from = *static_cast<In*>(s->ctx);
        const std::size_t k = std::min({from.data.size() - from.at, from.step, static_cast<std::size_t>(n)});
        std::memcpy(to, from.data.data() + from.at, k);
        from.at += k;
        return static_cast<std::int64_t>(k);
    }};
    const bool loaded = state_->load(plugin, &in);
    if (used != nullptr) *used = ctx.at;
    return loaded;
}

}  // namespace lab
