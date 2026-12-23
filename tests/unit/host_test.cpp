// ホストとのやり取り：困ったホスト、困った製品、サイドチェーン、曲の位置
#include "lab.hpp"
#include "runtime/state.hpp"
#include "runtime/values.hpp"
#include <clap/clap.h>
#include <cmath>
#include <functional>

using namespace lab;

namespace {

// mode が B の間、壊れた値を出す。level は、変わったときだけ読む
struct Crack : Effect {
    static inline int blind = 0;  // reset() のあと、control() なしで process() が呼ばれた回数
    void reset() override { size_ = 0.0f, ready_ = false; }
    void control() override {
        if (p.level.changed()) size_ = p.level.now();
        ready_ = true;
    }
    void process(Block& b) override {
        blind += !ready_;
        for (int c = 0; c < b.channels; ++c)
            for (int i = 0; i < b.frames; ++i) b.out[c][i] = p.mode == 1 ? std::nanf("") : b.in[c][i] * size_;
    }
    double tail() const override { return 0.0; }

private:
    float size_ = 0.0f;
    bool ready_ = false;
};

// 曲の位置を音にする。左が今の小節の頭、右が格子の何番目か
struct Clock : Effect {
    void process(Block& b) override {
        for (int i = 0; i < b.frames; ++i) b.out[0][i] = static_cast<float>(transport().bar), b.out[1][i] = static_cast<float>(b.offset + i);
    }
    double tail() const override { return kEndless; }
};

// 8 拍ぶん残る
struct Beats : Effect {
    void process(Block& b) override {
        for (int c = 0; c < b.channels; ++c) std::copy_n(b.in[c], b.frames, b.out[c]);
    }
    double tail() const override { return transport().tempo > 0.0 ? 480.0 / transport().tempo : 1.0; }
};

// 始めるときに、決めたことをする
struct Hooked : Gain {
    static inline std::function<void()> hook;
    static inline int late = 0;
    void prepare(const Setup&) override {
        if (hook) hook();
    }
    int latency() const override { return late; }
};

// 言われたときに、言われた値を write() する
struct Pen : Effect {
    static inline std::vector<std::pair<int, float>> plan;  // 何番目の格子で、いくつに
    void reset() override { grid_ = 0; }
    void control() override {
        for (const auto& [at, value] : plan)
            if (grid_ == at) p.level.write(value), p.mode.write(2);
        ++grid_;
    }
    void process(Block& b) override {
        for (int c = 0; c < b.channels; ++c) std::copy_n(b.in[c], b.frames, b.out[c]);
    }
    double tail() const override { return kEndless; }

private:
    int grid_ = 0;
};

}  // namespace

TEST_CASE("ホスト：製品が壊れた値を出したら、その格子の残りを無音にし、次の格子の頭からやり直す") {
    use<Crack>();
    const Audio in = noise(640);
    const Audio good = make(640, [&](int c, int i) { return i >= 128 && i < 320 ? 0.0f : in.ch[c][static_cast<std::size_t>(i)] * 0.5f; });
    for (int cut : {1, 7, 32, 37, 640, -3}) {
        Crack::blind = 0;
        Rig rig({{0, kLevel, 0.5}});
        CAPTURE(cut);
        CHECK(differsAt(rig.run(in, {{100, kMode, 1}, {300, kMode, 0}}, cut), good) == -1);
        CHECK(Crack::blind == 0);
        CHECK(rig.callbacks > 0);
        rig.plugin->on_main_thread(rig.plugin);
        CHECK(rig.log.find("壊れた値") != std::string::npos);
    }
}

TEST_CASE("ホスト：製品を作る途中、始める途中で例外が出ても、ホストへは漏らさない") {
    struct Refuses : Gain {
        Refuses() { throw 1; }
    };
    use<Hooked>();
    Rig rig;
    rig.stop();
    Hooked::hook = [] { throw 1; };
    CHECK_FALSE(rig.start(48000.0));
    rig.plugin->on_main_thread(rig.plugin);
    CHECK(rig.log.find("音を始められなかった") != std::string::npos);
    Hooked::hook = nullptr;
    Hooked::late = 480001;
    rig.log.clear();
    CHECK_FALSE(rig.start(48000.0));
    rig.plugin->on_main_thread(rig.plugin);
    CHECK(rig.log.find("10 秒") != std::string::npos);
    Hooked::late = 0;
    CHECK(rig.start(48000.0));

    use<Refuses>();
    const auto* factory = static_cast<const clap_plugin_factory_t*>(clap_entry.get_factory(CLAP_PLUGIN_FACTORY_ID));
    clap_host_t host{};
    host.clap_version = CLAP_VERSION;
    CHECK(factory->create_plugin(factory, &host, kInfo.id) == nullptr);
}

TEST_CASE("ホスト：音の計算の途中で例外が出たら、無音にして止め、理由を残す。入れ直すとまた鳴る") {
    struct Trips : Gain {
        void process(Block& b) override {
            if (p.mode == 1) throw 1;
            Gain::process(b);
        }
    };
    use<Trips>();
    const Audio in = noise(64);
    Rig rig;
    CHECK(differsAt(rig.run(in), in) == -1);
    CHECK(differsAt(rig.run(in, {{0, kMode, 1}}), Audio(64)) == -1);
    CHECK(rig.failures() == 1);
    CHECK(differsAt(rig.run(in), Audio(64)) == -1);
    CHECK(rig.failures() == 1);
    rig.plugin->on_main_thread(rig.plugin);
    CHECK(rig.log.find("例外") != std::string::npos);
    rig.stop();
    REQUIRE(rig.start(48000.0));
    CHECK(differsAt(rig.run(in, {{0, kMode, 0}}), in) == -1);
}

TEST_CASE("ホスト：曲の位置を教えなくなったら、止まっているものとして扱う") {
    use<Key>();
    Rig rig;
    rig.tempo = 120.0;
    rig.run(noise(64));
    CHECK(Key::heard.playing);
    rig.tempo = 0.0;
    rig.run(noise(64));
    CHECK_FALSE(Key::heard.playing);
    CHECK(Key::heard.tempo == 0.0);
}

TEST_CASE("ホスト：ほかの製品の保存データは、読み込まない") {
    use<Gain>();
    Rig rig;
    std::string other = kInfo.id;
    other.back() = 'x';
    PluginInfo named = kInfo;
    named.id = other.c_str();
    std::vector<double> values(static_cast<std::size_t>(kInfo.paramCount));
    for (int i = 0; i < kInfo.paramCount; ++i) values[static_cast<std::size_t>(i)] = defaultHost(kInfo.params[i]);
    values[kGain - 1] = 0.25;
    const auto state = [&](const PluginInfo& info) {
        const std::vector<unsigned char> data = saveState(info, values.data());
        return std::string(data.begin(), data.end());
    };
    const double before = rig.value(kGain);
    CHECK_FALSE(rig.load(state(named)));
    CHECK(rig.value(kGain) == before);
    named.id = "com";  // 途中まで同じ
    CHECK_FALSE(rig.load(state(named)));
    CHECK(rig.load(state(kInfo)));
    CHECK(rig.value(kGain) == 0.25);
}

TEST_CASE("ホスト：知らせの置き場が足りなければ、残りを次のブロックで続きから送る（P05）") {
    use<Pen>();
    Pen::plan = {{1, 0.25f}, {9, 0.5f}, {20, 0.75f}};
    for (int room : {1, 2, 3, 5}) {
        Rig rig;
        rig.room = room;
        rig.run(Audio(6400), {}, 64);
        CAPTURE(room);
        CHECK(rig.value(kLevel) == 0.75);  // 伝え終わっていなくても、値はもう変わっている
        int open[16] = {};
        double last[16] = {};
        for (const Rig::Told& t : rig.told) {
            if (t.type == CLAP_EVENT_PARAM_GESTURE_BEGIN) CHECK(open[t.param]++ == 0);
            if (t.type == CLAP_EVENT_PARAM_GESTURE_END) CHECK(--open[t.param] == 0);
            if (t.type == CLAP_EVENT_PARAM_VALUE) {
                CHECK(open[t.param] == 1);
                last[t.param] = t.value;
            }
        }
        CHECK(open[kLevel] == 0);
        CHECK(open[kMode] == 0);
        CHECK(last[kLevel] == 0.75);
        CHECK(last[kMode] == 2.0);
    }
}

TEST_CASE("ホスト：止める直前に製品が決めた値も、失わない") {
    use<Pen>();
    Pen::plan = {{1, 0.25f}};
    Rig rig;
    rig.run(Audio(40), {}, 40);  // 効くのは 64 サンプル目なので、まだ伝えていない
    CHECK(rig.told.empty());
    rig.stop();
    CHECK(rig.value(kLevel) == 0.25);
    REQUIRE(rig.start(48000.0));
    Pen::plan.clear();
    rig.run(Audio(64));
    CHECK(rig.told.size() == 6);
}

TEST_CASE("ホスト：同じ値を write() し続けても、伝えるのは 1 回だけ") {
    use<Pen>();
    Pen::plan.clear();
    for (int grid = 0; grid < 100; ++grid) Pen::plan.emplace_back(grid, 0.5f);
    Rig rig;
    rig.run(Audio(3200), {}, 100);
    CHECK(rig.told.size() == 6);  // level と mode が、3 つずつ
}

TEST_CASE("ホスト：CLAP のサイドチェーンは、切られている間は nullptr になる") {
    use<Key>(kSideInfo);
    const Audio in = noise(64), key = noise(64, 0.5, 2);
    Rig rig;
    const auto* ports = rig.find<clap_plugin_audio_ports_activation_t>(CLAP_EXT_AUDIO_PORTS_ACTIVATION);
    REQUIRE(ports != nullptr);
    CHECK(ports->can_activate_while_processing(rig.plugin));
    rig.side = &key;
    rig.run(in);
    CHECK(Key::connected);  // CLAP の口は、はじめは全部つながっている
    CHECK(ports->set_active(rig.plugin, true, 1, false, 32));
    CHECK(differsAt(rig.run(in), in) == -1);
    CHECK_FALSE(Key::connected);
    CHECK(ports->set_active(rig.plugin, true, 1, true, 0));
    rig.run(in);
    CHECK(Key::connected);
    CHECK_FALSE(ports->set_active(rig.plugin, true, 2, true, 32));   // ない口
    CHECK_FALSE(ports->set_active(rig.plugin, false, 1, true, 32));
    CHECK_FALSE(ports->set_active(rig.plugin, true, 0, true, 64));   // 64 ビットの音は受け取れない
}

TEST_CASE("ホスト：主がモノでサイドチェーンがステレオなら、左右の平均が届く。壊れた値は 0 になる") {
    use<Key>(kSideInfo);
    Audio key = noise(640, 0.5, 2);
    key.ch[1][100] = std::nanf("");
    Rig rig({}, 48000.0, 1);
    rig.side = &key;
    rig.sideChannels = 2;
    const Audio out = rig.run(Audio(640), {}, 37);
    double worst = 0.0;
    for (std::size_t i = 0; i < 640; ++i) worst = std::max(worst, std::fabs(out.ch[0][i] - 0.5 * (key.ch[0][i] + (i == 100 ? 0.0 : key.ch[1][i]))));
    CHECK(worst < 1e-7);
}

TEST_CASE("ホスト：できない並びを「できる」と答えない") {
    use<Gain>();
    Rig rig;
    rig.stop();
    const auto* layouts = rig.find<clap_plugin_configurable_audio_ports_t>(CLAP_EXT_CONFIGURABLE_AUDIO_PORTS);
    using Request = clap_audio_port_configuration_request_t;
    const auto can = [&](std::vector<Request> r) { return layouts->can_apply_configuration(rig.plugin, r.data(), static_cast<std::uint32_t>(r.size())); };
    CHECK(can({{true, 0, 1, CLAP_PORT_MONO, nullptr}, {false, 0, 1, CLAP_PORT_MONO, nullptr}}));
    CHECK(can({{true, 0, 2, nullptr, nullptr}}));
    CHECK_FALSE(can({{true, 0, 1, CLAP_PORT_MONO, nullptr}}));   // 出力は 2 のまま
    CHECK_FALSE(can({{true, 0, 0, nullptr, nullptr}, {false, 0, 2, CLAP_PORT_STEREO, nullptr}}));
    CHECK_FALSE(can({{true, 0, 2, CLAP_PORT_AMBISONIC, nullptr}, {false, 0, 2, CLAP_PORT_AMBISONIC, nullptr}}));
    CHECK_FALSE(can({{true, 1, 2, CLAP_PORT_STEREO, nullptr}}));  // サイドチェーンはない
    CHECK(rig.start(48000.0));
}

TEST_CASE("ホスト：ブロックの途中で小節が替わると、bar も進む。格子の何番目からかも分かる") {
    use<Clock>();
    const Audio expected = make(48000, [](int c, int i) { return c == 0 ? i / 12000 * 4 : i % kGrid; });
    for (int cut : {32, 64, 37, 4096, -3}) {
        Rig rig;
        rig.tempo = 960.0;  // 12,000 サンプルで 4 拍。小節の頭が、ちょうど格子の頭になる
        CAPTURE(cut);
        CHECK(differsAt(rig.run(Audio(48000), {}, cut), expected) == -1);
    }
}

TEST_CASE("ホスト：テンポだけが変わっても、残響の長さを読み直す") {
    use<Beats>();
    Rig rig;
    rig.tempo = 120.0;
    rig.run(Audio(64));
    CHECK(rig.tail() == 4 * 48000);
    rig.tempo = 60.0;
    rig.run(Audio(64));
    CHECK(rig.tail() == 8 * 48000);
}
