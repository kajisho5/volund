// S16〜S18：記憶（docs/spec.md 8.3）。同じ流れを、記憶を必ず使う 1 個と、計算だけの 1 個に通して比べる
#include "check.hpp"
#include "runtime/inspect.hpp"

namespace temper {

namespace {

constexpr double kLead = 0.5, kPromise = 0.02;  // 何かが変わるまでの秒数と、変わってから新しい音になるまでの約束
constexpr double kLongest = 30.0;               // memory() がこれより長い製品は、記憶を使わない

std::unique_ptr<Plugin> made(const Bench& b, const Values& values, int pace) {
    auto p = b.create();
    p->inspector()->force(p->inspector()->self, pace);
    p->set(values);
    b.start(*p, b.rate(), 4096);
    return p;
}
double memoryOf(Plugin& p) { return p.inspector()->memory(p.inspector()->self); }
std::int64_t sparedBy(Plugin& p) { return p.inspector()->spared(p.inspector()->self); }

// 覚えるのは製品の音だけで、共通の枠は毎回計算する。Output などで音を大きくすると、許した差まで大きくなり、
// Bypass を入れると、覚えた音がそこで途切れる。だから、枠は初めの値のままにして、製品の音を比べる
bool outside(const Bench& b, int param) { return b.framed(param) || b.params()[static_cast<std::size_t>(param)].bypass; }

std::vector<Setting> settingsOf(const Bench& b, int count) {
    auto all = b.settings(count);
    for (Setting& s : all)
        for (std::size_t i = 0; i < s.values.size(); ++i)
            if (outside(b, static_cast<int>(i))) s.values[i] = b.params()[i].initial;
    return all;
}

Take flow(const Bench& b, double seconds, const Setting& s, bool move) {
    Take take = moving(b, b.noise(seconds, 1), s, move);
    auto& all = take.curves;
    all.erase(std::remove_if(all.begin(), all.end(), [&](const Curve& c) { return outside(b, c.param); }), all.end());
    return take;
}

// 今の音に影響する音の、いちばん長い秒数。つまみで変わる製品もあるので、動かしながら聞く
double reach(const Bench& b, const Setting& s, bool move) {
    const auto p = made(b, s.values, 0);
    const Take take = flow(b, 1.0, s, move);
    double longest = memoryOf(*p);
    for (std::size_t at = 0; at < take.in.frames(); at += 2048) {
        play(*p, take.part(at, at + 2048));
        longest = std::max(longest, memoryOf(*p));
    }
    return longest + p->latency() / b.rate();
}

struct Window {
    std::size_t from;
    std::string name;
};

// from から先の差。windows のどれかから約束の時間までは、前の音が鳴っていてよい
Gap beyond(const Bench& b, const Sound& x, const Sound& y, const std::vector<Window>& windows, std::string& after) {
    Gap worst;
    std::size_t at = 0;
    for (std::size_t i = 0; i <= windows.size(); ++i) {
        const std::size_t end = i < windows.size() ? windows[i].from : x.frames();
        const Gap gap = difference(x, y, at, end);
        if (gap.level > worst.level) worst = gap, after = i > 0 ? windows[i - 1].name : say("何も変えていない所", "with nothing changed");
        if (i < windows.size()) at = end + b.samples(kPromise);
    }
    return worst;
}

Result unused() { return skipped(say("この製品は、記憶を使わない", "This product does not use the replay memory")); }

// move なら、製品のつまみを全部動かし、終わりで始めの値に戻す。続けて頭から流しても、同じ動きになる
Take song(const Bench& b, double seconds, const Setting& s, bool move) {
    Take take = flow(b, seconds, s, move);
    const std::size_t end = take.in.frames();  // CLAP では 32 サンプルごとに値を届けるので、それより長く留める
    for (const Curve& c : std::vector<Curve>(take.curves)) take.hold(c.param, c.knots.front().value, end - 66, end, c.knots.front().value);
    return take;
}

// 追いつくのに、格子 12 個ぶん（48 kHz で 8 ミリ秒）かかる速さ
int paceFor(const Bench& b, double seconds) { return static_cast<int>(seconds * b.rate() / 32.0 / 12.0) + 4; }

// ---- S16 記憶から返している途中で変える --------------------------------------

Result changedDuringReplay(const Bench& b) {
    std::vector<int> knobs;  // 動かしてみるつまみ
    for (std::size_t i = 0; i < b.params().size(); ++i)
        if (const int k = static_cast<int>(i); b.params()[i].automate && !b.params()[i].readOnly && !b.framed(k) && !b.restarts(k)) knobs.push_back(k);
    double top = 0.0;
    bool used = false;
    const auto settings = settingsOf(b, 2);
    for (std::size_t n = 0; n < settings.size(); ++n) {
        const Setting& s = settings[n];
        const double seconds = reach(b, s, n > 0);
        if (seconds > kLongest) continue;
        const std::size_t knob1 = b.samples(kLead) + 5, knob2 = knob1 + b.samples(0.3), gap = b.samples(seconds + 0.4);
        const std::size_t input1 = knob2 + gap, input2 = input1 + b.samples(0.2) + 3;
        const Take take = song(b, static_cast<double>(input2 + gap) / b.rate(), s, n > 0);
        Take changed = take;
        std::vector<Window> windows;
        if (!knobs.empty()) {
            const int knob = knobs[n % knobs.size()];
            const double now = s.values[static_cast<std::size_t>(knob)];
            changed.hold(knob, now, knob1, knob2, now < 0.5 ? 1.0 : 0.0);
            const std::string& name = b.params()[static_cast<std::size_t>(knob)].name;
            windows = {{knob1, say("%s を動かしたあと", "after moving %s", name.c_str())}, {knob2, say("%s を戻したあと", "after moving %s back", name.c_str())}};
        }
        for (Sound* sound : {&changed.in, &changed.side})
            for (auto& x : sound->channels)
                for (std::size_t i = input1; i < input2; ++i) x[i] *= -0.5f;
        windows.push_back({input1, say("入力を変えたあと", "after the input changed")});
        windows.push_back({input2, say("入力を戻したあと", "after the input changed back")});

        const auto p = made(b, s.values, paceFor(b, seconds)), plain = made(b, s.values, 0);
        play(*p, take, {480});
        p->reset();
        const Sound y = play(*p, changed, {480}), want = play(*plain, changed, {480});
        used = used || sparedBy(*p) > 0;
        std::string after;
        const Gap worst = beyond(b, y, want, windows, after);
        top = std::max(top, worst.level);
        if (!quiet(b, worst))
            return failed(say("記憶から返している途中で変えると、違う音になる", "A change during replay gives a different sound"), gapText(b, worst, after + say("、", ", ") + s.name), quietText(b));
    }
    return used ? passed(dbfs(top)) : unused();
}

// ---- S17 途中から再生する ---------------------------------------------------

Result startedInTheMiddle(const Bench& b) {
    double top = 0.0, longest = 0.0;
    bool tried = false;
    for (const Setting& s : settingsOf(b, 3)) {
        const double seconds = reach(b, s, false);
        if (seconds > kLongest) continue;
        tried = true;
        longest = std::max(longest, seconds);
        const std::size_t middle = b.samples(kLead) / 32 * 32, settled = middle + b.samples(seconds) + 32;
        const Take take = b.take(b.noise(static_cast<double>(settled) / b.rate() + 0.5, 1));
        const Sound whole = play(*made(b, s.values, 0), take);
        Sound late(b.channels(), middle);
        late.add(play(*made(b, s.values, 0), take.part(middle, take.in.frames())));
        const Gap gap = difference(whole, late, settled);
        top = std::max(top, gap.level);
        if (!quiet(b, gap))
            return failed(say("途中から再生すると、最初から再生した音と違う", "Playing from the middle differs from playing from the start"),
                          gapText(b, gap, say("memory() と遅延の %.3f 秒を過ぎた所、%s", "past the %.3f s of memory() and latency, %s", seconds, s.name.c_str())), quietText(b));
    }
    if (!tried) return skipped(say("memory() が %.0f 秒より長いので、比べられない", "memory() is longer than %.0f s, so there is nothing to compare", kLongest));
    return passed(say("%.3f 秒のあと、%s", "after %.3f s: %s", longest, dbfs(top).c_str()));
}

// ---- S18 記憶から返した音 ---------------------------------------------------

Result replayed(const Bench& b) {
    double top = 0.0, share = 0.0;
    const auto settings = settingsOf(b, 2);
    for (std::size_t n = 0; n < settings.size(); ++n) {
        const Setting& s = settings[n];
        const double seconds = reach(b, s, n > 0);
        if (seconds > kLongest) continue;
        const Take whole = song(b, seconds + 1.5, s, n > 0), rest = whole.part(b.samples(kLead) + 7, whole.in.frames());

        const auto p = made(b, s.values, paceFor(b, seconds)), plain = made(b, s.values, 0);
        const std::vector<int> blocks = {480};
        const Sound first = play(*p, whole, blocks), want = play(*plain, whole, blocks);
        // 覚えた音の終わりの手前では、早めに計算へ移る。2 回目に通る所より、少し先まで覚えさせておく
        play(*p, b.take(b.noise(0.3, 2), whole.from + static_cast<std::int64_t>(whole.in.frames())), blocks);
        const std::int64_t before = sparedBy(*p);
        p->reset(), plain->reset();
        const Sound second = play(*p, whole, blocks), wantAgain = play(*plain, whole, blocks);
        if (sparedBy(*p) > 0) share = std::max(share, static_cast<double>(sparedBy(*p) - before) * 32.0 / static_cast<double>(whole.in.frames()));
        const std::string title = say("記憶から返した音が、計算した音と違う", "Replayed sound differs from computed sound");
        for (const auto& [y, plainly, name] : {std::tuple{&first, &want, say("覚えながら", "while recording")}, {&second, &wantAgain, say("2 回目", "second time")}}) {
            std::size_t at = 0;
            if (!identical(b, *y, *plainly, at)) return failed(title, gapText(b, {difference(*y, *plainly).level, at}, name + say("、", ", ") + s.name), identicalText(b));
        }
        const Sound y = play(*p, rest, blocks), wantRest = play(*plain, rest, blocks);  // 終わりから、途中へ飛ぶ
        const Gap gap = difference(y, wantRest, b.samples(kPromise));
        top = std::max(top, gap.level);
        if (!quiet(b, gap)) return failed(title, gapText(b, gap, say("途中へ飛んだあと、%s", "after a jump, %s", s.name.c_str())), quietText(b));
    }
    if (share <= 0.0) return unused();
    return passed(say("2 回目は %.0f %% を計算せずに返した。途中からの差 %s", "%.0f %% of the second pass was not computed; %s after a jump", share * 100.0, dbfs(top).c_str()));
}

template <Result (*run)(const Bench&)>
Result ours(const Bench& b) {
    if (b.create()->inspector() == nullptr) return skipped(say("VOLUND で作った製品ではない", "Not made with VOLUND"));
    for (std::size_t i = 0; i < b.params().size(); ++i)
        if (b.written()[i]) return skipped(say("%s を製品が自分で動かすので、記憶を使わない", "The product moves %s by itself, so the replay memory is not used", b.params()[i].name.c_str()));
    return run(b);
}

}  // namespace

const std::vector<Item> kReplayItems = {{"S16", ours<changedDuringReplay>}, {"S17", ours<startedInTheMiddle>}, {"S18", ours<replayed>}};

}  // namespace temper
