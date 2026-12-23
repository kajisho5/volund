// S：音の検査
#include "check.hpp"
#include "runtime/inspect.hpp"
#include "watch.hpp"
#include <cfloat>
#include <chrono>
#include <cstring>
#include <limits>
#include <optional>

namespace temper {

Gap difference(const Sound& a, const Sound& b, std::size_t from, std::size_t to) {
    Gap worst;
    for (std::size_t c = 0; c < a.channels.size(); ++c)
        for (std::size_t i = from; i < std::min(to, a.frames()); ++i) {
            const double d = std::fabs(static_cast<double>(a.channels[c][i]) - b.channels[c][i]);
            if (std::isnan(d)) return {std::numeric_limits<double>::infinity(), i};
            if (d > worst.level) worst = {d, i};
        }
    return worst;
}

static double quietLevel(const Bench& b) { return b.limit(-120.0); }
bool quiet(const Bench& b, const Gap& gap) { return gap.level < std::pow(10.0, quietLevel(b) / 20.0); }
std::string quietText(const Bench& b) { return say("%g dBFS 未満", "below %g dBFS", quietLevel(b)); }

std::string dbfs(double level, int digits) {
    return std::isfinite(level) ? say("%.*f dBFS", "%.*f dBFS", digits, decibels(level)) : say("有限でない値", "a value that is not finite");
}

bool identical(const Bench& b, const Sound& x, const Sound& y, std::size_t& at) {
    at = x.frames();
    for (std::size_t c = 0; c < x.channels.size(); ++c)
        for (std::size_t i = 0; i < at; ++i)
            if (std::memcmp(&x.channels[c][i], &y.channels[c][i], sizeof(float)) != 0) at = i;
    return at == x.frames() || (b.relaxed() && quiet(b, difference(x, y)));
}
std::string identicalText(const Bench& b) { return b.relaxed() ? quietText(b) : say("ビット単位で同じ", "bit-identical"); }

static double seconds(const Bench& b, std::size_t frames) { return static_cast<double>(frames) / b.rate(); }

std::string gapText(const Bench& b, const Gap& gap, const std::string& where) {
    return say("差 %s（%s、%.3f 秒の所）", "difference %s (%s, at %.3f s)", dbfs(gap.level).c_str(), where.c_str(), seconds(b, gap.at));
}

// 初期設定ではつまみを動かさず、乱数の設定では全部を動かす
Take moving(const Bench& b, const Sound& in, const Setting& s, bool move) {
    Take take = b.take(in, move ? 1000003 : 0);  // 動かすときは、曲の途中の、32 の倍数でない所から始める
    Random r(7);
    if (move) take.curves = b.moves(r, s.values, in.frames());
    return take;
}

namespace {

// ---- S01 ブロックの長さ -----------------------------------------------------

Result blockLengths(const Bench& b) {
    const std::vector<int> lengths = {1, 7, 32, 64, 480, 1024, 4096};
    Sound in = b.noise(0.6, 1);
    in.add(b.silence(0.4));  // 無音で計算を休む製品もあるので、休みに入る所と戻る所も比べる
    in.add(b.noise(0.5, 2));
    const auto settings = b.settings(2);
    double top = 0.0;
    for (std::size_t n = 0; n < settings.size(); ++n) {
        const Take take = moving(b, in, settings[n], n > 0);
        std::vector<Sound> runs;
        for (const int length : lengths) runs.push_back(play(*b.ready(settings[n].values), take, {length}));
        for (std::size_t i = 0; i < runs.size(); ++i)
            for (std::size_t k = 0; k < i; ++k) {
                const Gap gap = difference(runs[k], runs[i]);
                top = std::max(top, gap.level);
                if (quiet(b, gap)) continue;
                const std::string where = say("%d と %d サンプル、%s", "%d and %d samples, %s", lengths[k], lengths[i], settings[n].name.c_str());
                return failed(say("ブロックの長さで音が変わる", "The sound depends on the block length"), gapText(b, gap, where), quietText(b));
            }
    }
    return passed(dbfs(top));
}

// ---- S02 サンプルレート -----------------------------------------------------

// 高さごとの大きさと、時間ごとの大きさ（どちらもエネルギー。入れた音を 1 とする）
struct Portrait {
    std::vector<double> pitches, moments;
};
constexpr int kLowest = -13, kPitches = 23;  // 1 kHz の 2^(k/3) 倍の高さ（50 Hz〜8 kHz）
constexpr double kEdges[] = {0.0, 0.005, 0.01, 0.02, 0.04, 0.08, 0.16, 0.32, 0.64};  // 音が始まってからと、止まってからの区切り（秒）
constexpr double kPeriod = 0.1, kSounding = 0.8;  // 入れる音が繰り返す長さと、鳴らす長さ（秒）
constexpr int kFirstTone = 4, kLastTone = 1000;   // 入れる音は、10 Hz の倍数の正弦波を重ねたもの（40 Hz〜10 kHz）

double pitchOf(int band) { return 1000.0 * std::pow(2.0, (band + kLowest) / 3.0); }

// step ずつ回る点。sin と cos を毎回計算するより速い
struct Turning {
    double x, y, dx, dy;
    Turning(double start, double step) : x(std::cos(start)), y(std::sin(start)), dx(std::cos(step)), dy(std::sin(step)) {}
    void turn() {
        const double next = x * dx - y * dy;
        y = x * dy + y * dx;
        x = next;
    }
};

// どのレートでも同じ波になる音。平均 −15 dBFS
Sound chord(const Bench& b, std::size_t period, std::size_t frames) {
    constexpr double kTau = 6.283185307179586;
    const double level = std::pow(10.0, -15.0 / 20.0) * std::sqrt(2.0 / (kLastTone - kFirstTone + 1));
    Sound y(b.channels(), frames);
    Random r(11);
    for (auto& channel : y.channels) {
        std::vector<double> wave(period);
        for (int k = kFirstTone; k <= kLastTone; ++k) {
            Turning t(kTau * r.unit(), kTau * k / static_cast<double>(period));
            for (double& x : wave) x += t.x, t.turn();
        }
        for (std::size_t i = 0; i < std::min(frames, b.samples(kSounding)); ++i) channel[i] = static_cast<float>(level * wave[i % period]);
    }
    return y;
}

Portrait portrait(const Bench& b, const Values& values) {
    constexpr double kTau = 6.283185307179586;
    const std::size_t period = b.samples(kPeriod), stop = b.samples(kSounding);
    const auto p = b.ready(values);
    const std::size_t late = p->latency();
    const Sound x = chord(b, period, stop + b.samples(kEdges[8]) + late + 1);
    Take take = b.take(x);
    for (auto& side : take.side.channels) side = x.channels[0];
    const Sound y = play(*p, take);

    Portrait out;
    const double full = std::pow(10.0, -15.0 / 10.0) * static_cast<double>(y.channels.size());
    for (const std::size_t from : {std::size_t{0}, stop})
        for (int k = 0; k < 8; ++k) {
            const std::size_t start = late + from + b.samples(kEdges[k]), end = late + from + b.samples(kEdges[k + 1]);
            double sum = 0.0;
            for (const auto& channel : y.channels)
                for (std::size_t i = start; i < end; ++i) sum += static_cast<double>(channel[i]) * channel[i];
            out.moments.push_back(sum / static_cast<double>(end - start) / full);
        }
    std::vector<double> sum(kPitches);
    std::vector<int> tones(kPitches);
    const std::size_t steady = late + stop - 2 * period;
    for (int k = kFirstTone; k <= kLastTone; ++k) {
        const int band = static_cast<int>(std::lround(3.0 * std::log2(k * 10.0 / 1000.0))) - kLowest;
        if (band < 0 || band >= kPitches) continue;
        ++tones[static_cast<std::size_t>(band)];
        for (const auto& channel : y.channels) {
            Turning t(0.0, kTau * k / static_cast<double>(period));
            double re = 0.0, im = 0.0;
            for (std::size_t i = 0; i < 2 * period; ++i) re += channel[steady + i] * t.x, im += channel[steady + i] * t.y, t.turn();
            sum[static_cast<std::size_t>(band)] += (re * re + im * im) / std::pow(static_cast<double>(period), 2.0) * 0.5;
        }
    }
    for (std::size_t k = 0; k < sum.size(); ++k) out.pitches.push_back(sum[k] / tones[k] * (kLastTone - kFirstTone + 1) / full);
    return out;
}

// 192 kHz の音を、96 kHz の音と比べる。正しい作りなら、レートを上げるほど差は縮む。48 kHz のつもりの係数や長さなら、倍ずれたままになる
Result sameAtAnyRate(const Bench& b) {
    const Bench half = b.at(b.rate() / 2.0);
    const double limit = b.limit(3.0);
    double top = 0.0;
    for (const Setting& s : b.settings(2)) {
        const Portrait x = portrait(half, s.values), y = portrait(b, s.values);
        const auto worst = [](const std::vector<double>& from, const std::vector<double>& to, std::size_t& at) {
            const double floor = 1e-3 * std::max({1.0, *std::max_element(from.begin(), from.end()), *std::max_element(to.begin(), to.end())});
            double most = 0.0;
            for (std::size_t i = 0; i < from.size(); ++i) {
                const double change = 10.0 * std::log10(std::max(to[i], floor) / std::max(from[i], floor));
                if (std::fabs(change) > std::fabs(most)) most = change, at = i;
            }
            return most;
        };
        std::size_t pitch = 0, moment = 0;
        const double tone = worst(x.pitches, y.pitches, pitch), time = worst(x.moments, y.moments, moment);
        top = std::max({top, std::fabs(tone), std::fabs(time)});
        if (top <= limit) continue;
        const bool timing = std::fabs(time) > std::fabs(tone);
        const std::string where =
            timing ? say("音が%sから %g〜%g ミリ秒", "%s, %g to %g ms in", moment < 8 ? say("始まって", "after the sound starts").c_str() : say("止まって", "after the sound stops").c_str(),
                         kEdges[moment % 8] * 1000.0, kEdges[moment % 8 + 1] * 1000.0)
                   : say("%.0f Hz の高さ", "at %.0f Hz", pitchOf(static_cast<int>(pitch)));
        return failed(say("サンプルレートを変えると、違う音になる", "The sound changes with the sample rate"),
                      say("%s の大きさが %+.1f dB 変わる（%g Hz と %g Hz、%s）", "%s: %+.1f dB (%g Hz against %g Hz, %s)", where.c_str(), timing ? time : tone, half.rate(), b.rate(), s.name.c_str()),
                      say("差が %g dB まで", "at most %g dB apart", limit));
    }
    return passed(say("差は最大 %.1f dB", "at most %.1f dB apart", top));
}

// ---- S03 遅延 ---------------------------------------------------------------

// 報告した遅延より、何サンプル遅れて（負なら早く）出てきたか。読み取れない音なら空
std::optional<long> lateness(const Bench& b, const Values& values, std::uint32_t& told, bool& heard) {
    const auto p = b.ready(values);
    told = p->latency();
    const std::size_t hit = b.samples(0.25) + 5, due = hit + told, frames = due + b.samples(0.5);
    Sound still(b.channels(), frames), click = still;
    for (auto& x : click.channels) x[hit] = 0.5f;
    const Sound without = play(*p, b.take(still)), with = play(*b.ready(values), b.take(click));
    heard = heard || with.peak(0, frames) > 0.0f;

    // 雑音を足す製品でも読めるように、1 サンプルの音を入れたときと入れないときの差を見る
    std::vector<double> energy(frames), sum(frames);
    double total = 0.0;
    for (std::size_t i = 0; i < frames; ++i) {
        for (std::size_t c = 0; c < with.channels.size(); ++c) energy[i] += std::pow(static_cast<double>(with.channels[c][i]) - without.channels[c][i], 2.0);
        sum[i] = total += energy[i];
    }
    if (!(total > 1e-12)) return std::nullopt;
    const auto when = [&](double share) { return static_cast<std::size_t>(std::lower_bound(sum.begin(), sum.end(), share * total) - sum.begin()); };
    const auto after = [due](std::size_t at) { return static_cast<long>(at) - static_cast<long>(due); };

    const auto peak = static_cast<std::size_t>(std::max_element(energy.begin(), energy.end()) - energy.begin());
    if (energy[peak] >= 0.5 * total) return after(peak);
    if (when(0.95) - when(0.05) > b.samples(0.005)) return std::nullopt;  // 残響のように広がった音からは、遅延を読み取れない
    const auto first = static_cast<std::size_t>(std::find_if(energy.begin(), energy.end(), [&](double e) { return e > energy[peak] * 1e-12; }) - energy.begin());
    if (first > due) return after(first);
    return sum[due - 1] > 0.5 * total ? after(when(0.5)) : 0;
}

Result latency(const Bench& b) {
    auto settings = b.settings(3);
    for (Setting& s : settings)  // 枠の Mix と Delta は、報告した遅延どおりに遅らせた原音を足す。それを測っても意味がないので、初めの値にしておく
        for (std::size_t i = 0; i < s.values.size(); ++i)
            if (b.framed(static_cast<int>(i))) s.values[i] = b.params()[i].initial;
    const auto restarting = [&b](std::size_t i) { return b.restarts(static_cast<int>(i)); };
    const double limit = b.limit(0.0);
    int measured = 0;
    bool heard = false;  // どれかの設定で、音が出たか
    std::string note;
    for (std::size_t group = 0; group < settings.size(); ++group) {  // 遅延が変わりうるのは、作り直しになるつまみだけ
        bool any = group == 0;
        for (std::size_t i = 0; i < b.params().size(); ++i) any = any || (restarting(i) && settings[group].values[i] != settings[0].values[i]);
        if (!any) continue;

        std::vector<long> offsets;
        std::uint32_t told = 0;
        for (const Setting& s : settings) {
            Values values = s.values;
            for (std::size_t i = 0; i < values.size(); ++i)
                if (restarting(i)) values[i] = settings[group].values[i];
            if (const auto late = lateness(b, values, told, heard)) offsets.push_back(*late);
        }
        if (offsets.empty()) continue;
        // 効果として遅らせる製品もある。1 つの設定でも合えば正しい。どの設定でも同じだけずれるか、早すぎるなら、報告が間違い
        const auto [low, high] = std::minmax_element(offsets.begin(), offsets.end());
        if (std::any_of(offsets.begin(), offsets.end(), [limit](long offset) { return std::fabs(static_cast<double>(offset)) <= limit; })) {
            ++measured;
            if (note.empty()) note = say("%s サンプル", "%s samples", count(told).c_str());
        } else if (*low == *high || *high < 0) {
            return failed(say("報告した遅延が、実際と違う", "The reported latency is wrong"),
                          say("報告 %s、測定 %s サンプル（%s）", "reported %s, measured %s samples (%s)", count(told).c_str(), count(static_cast<double>(told) + *high).c_str(),
                              settings[group].name.c_str()),
                          say("差が %g サンプル%s", "a difference of %g samples%s", limit, limit > 0.0 ? pick("まで", " at most").c_str() : ""));
        }
    }
    if (!heard && play(*b.ready(settings[0].values), b.take(b.noise(1.0, 1))).peak(0, SIZE_MAX) == 0.0f)
        return failed(say("音がまったく出ない", "There is no sound at all"), say("雑音を 1 秒入れても、出力は全部 0（%s）", "one second of noise gives only zeros (%s)", settings[0].name.c_str()),
                      say("入れた音が、出力に現れる", "the input reaches the output"));
    if (measured == 0) return skipped(say("どの設定でも、遅延を読み取れる音が出なかった", "No setting gave a sound from which the latency can be read"));
    return passed(note);
}

// ---- S04 残響の長さ ---------------------------------------------------------

Result tail(const Bench& b) {
    std::string note;
    for (const Setting& s : b.settings(3)) {
        const auto p = b.ready(s.values);
        const std::size_t step = b.samples(0.1);
        const Sound idle = play(*p, b.take(b.silence(0.5))), loud = play(*p, b.take(b.noise(1.0, 1), idle.frames()));
        const std::uint32_t told = p->tail();
        const double top = loud.peak(loud.frames() - step, loud.frames());
        if (told == kEndless || top == 0.0) continue;
        // いつも雑音を足している製品では、その雑音は残響に数えない
        const double limit = std::max(top * 1e-4, 2.0 * idle.peak(idle.frames() - step, idle.frames()));

        const std::size_t enough = b.samples(120.0);
        std::size_t last = 0, at = 0;  // 入力が止まってから、最後に limit を超えた所まで
        while (at < std::max<std::size_t>(told, last) + b.samples(3.0) && at < enough) {
            const Sound y = play(*p, b.take(b.silence(0.1), idle.frames() + loud.frames() + at));  // 位置が飛ぶと音を消す製品もあるので、曲は続ける
            for (const auto& x : y.channels)
                for (std::size_t i = 0; i < x.size(); ++i)
                    if (!(std::fabs(x[i]) <= limit)) last = std::max(last, at + i + 1);
            at += y.frames();
        }
        if (seconds(b, last) > seconds(b, told) + b.limit(0.0))
            return failed(say("報告した残響が、実際より短い", "The reported tail is too short"),
                          say("報告 %.3f 秒、測定 %.3f 秒%s（%s）", "reported %.3f s, measured %.3f s%s (%s)", seconds(b, told), seconds(b, last),
                              at >= enough ? say("以上", " or more").c_str() : "", s.name.c_str()),
                          b.relaxed() ? say("不足が %g 秒まで", "at most %g s too short", b.limit(0.0)) : say("測った長さ以上を報告する", "report at least the measured length"));
        if (note.empty()) note = say("報告 %.3f 秒、測定 %.3f 秒", "reported %.3f s, measured %.3f s", seconds(b, told), seconds(b, last));
    }
    return passed(note);
}

// ---- S05 reset() ------------------------------------------------------------

Result afterReset(const Bench& b) {
    const auto settings = b.settings(3);
    for (std::size_t n = 0; n < settings.size(); ++n) {
        const Values& before = settings[n].values;
        Values after = settings[(n + 1) % settings.size()].values;
        Take dirty = b.take(b.noise(0.5, 1));
        const std::size_t jump = dirty.in.frames() - 64;
        for (std::size_t i = 0; i < after.size(); ++i) {
            if (b.restarts(static_cast<int>(i)) || !b.params()[i].automate) after[i] = before[i];
            if (after[i] != before[i]) dirty.curves.push_back({static_cast<int>(i), {{0, before[i]}, {jump, before[i]}, {jump + 1, after[i]}}});  // つまみが動いている途中で止める
        }
        const auto p = b.ready(before);
        for (const bool still : {true, false}) {
            const Take next = b.take(still ? b.silence(0.5) : b.noise(0.5, 2));
            play(*p, dirty);
            p->reset();
            Values now = after;
            for (std::size_t i = 0; i < now.size(); ++i)
                if (b.written()[i]) now[i] = p->value(static_cast<int>(i));  // 製品が自分で決めた値は、reset() のあとも残る
            const Sound y = play(*p, next), fresh = play(*b.ready(now), next);
            std::size_t at = 0;
            if (identical(b, y, fresh, at)) continue;
            return failed(still ? say("reset() のあとに、前の音が残る", "Old sound remains after reset()") : say("reset() のあとの音が、新しく作ったときと違う", "The sound after reset() differs from a new instance"),
                          gapText(b, {difference(y, fresh).level, at}, settings[n].name), identicalText(b));
        }
    }
    return passed();
}

// ---- S06 壊れた入力 ---------------------------------------------------------

Result brokenInput(const Bench& b) {
    constexpr std::size_t kBlock = 64, kBad = 8 * kBlock;
    const float infinity = std::numeric_limits<float>::infinity();
    const struct {
        const char* name;
        float value;
    } bads[] = {{"NaN", std::numeric_limits<float>::quiet_NaN()}, {"∞", infinity}, {"-∞", -infinity}, {"3.4e38", FLT_MAX}};
    for (const Setting& s : b.settings(2)) {
        const auto p = b.ready(s.values, kBlock);
        for (const auto& bad : bads)
            for (const std::size_t many : {std::size_t{1}, kBlock})
                for (const bool side : {false, true}) {
                    if (side && b.sideChannels() == 0) continue;
                    Take take = b.take(noise(b.channels(), 2 * kBad, 1));
                    for (auto& x : (side ? take.side : take.in).channels)
                        for (std::size_t i = 0; i < many; ++i) x[kBad + (many == 1 ? 5 : i)] = i % 2 == 0 ? bad.value : -bad.value;
                    if (std::isfinite(play(*p, take, {kBlock}).peak(kBad + kBlock, 2 * kBad))) continue;
                    return failed(say("壊れた入力のあと、壊れた値を出し続ける", "Broken input leaves a broken output"),
                                  say("次のブロックにも有限でない値（入力 %s を %s に %d サンプル、%s）", "values that are not finite in the next block (input %s on %s for %d samples, %s)", bad.name,
                                      side ? say("サイドチェーン", "the sidechain").c_str() : say("原音", "the main input").c_str(), static_cast<int>(many), s.name.c_str()),
                                  say("次のブロックまでに有限の値へ戻る", "finite values by the next block"));
                }
        // 枠が無音にして隠していても、いつまでも立ち直らないなら不合格
        play(*p, b.take(b.noise(1.0, 2)));
        p->takeComplaint();
        play(*p, b.take(b.noise(0.1, 3)));
        if (p->takeComplaint())
            return failed(say("壊れた入力のあと、立ち直らない", "Broken input breaks the product for good"),
                          say("1 秒たっても壊れた値を出し、枠が無音にしている（%s）", "still broken after 1 second, so the frame mutes it (%s)", s.name.c_str()),
                          say("次のブロックまでに有限の値へ戻る", "finite values by the next block"),
                          say("製品の reset() で、壊れた値の入った記憶が消えていない", "reset() does not clear the memory that holds the broken value"));
    }
    return passed();
}

// ---- 重さ（S07・S11） -------------------------------------------------------

// 区間の並びを何度も通し、区間ごとに、いちばん短かった時間だけを残す。
// ほかのプログラムに邪魔された回は長くなるだけなので、通すほど本当の重さに近づく
class Laps {
public:
    Laps(Plugin& p, int block) : p_(p), block_(block) {}

    // take は、測り終わるまで残しておく
    void usual(Take& take) { laps_.push_back({&take, true, {}}); }
    void unusual(Take& take, std::string name) { laps_.push_back({&take, false, std::move(name)}); }
    void warm(Take& take) { laps_.push_back({&take, false, {}}); }  // 比べない区間
    bool round() {  // 出てきた音が全部、有限なら true
        bool finite = true;
        for (Lap& lap : laps_) {
            std::uint64_t spent = 0;
            lap.take->from = song_;
            song_ += static_cast<std::int64_t>(lap.take->in.frames());
            const Sound y = play(p_, *lap.take, {block_}, &spent);
            finite = finite && std::isfinite(y.peak(0, y.frames()));
            lap.best = std::min(lap.best, static_cast<double>(spent));
        }
        return finite;
    }
    // いちばん重い区間が、ふつうの区間の何倍か。時計が進まない所では空
    std::optional<double> worst(std::string& name) const {
        double normal = 0.0, count = 0.0, top = 0.0;
        for (const Lap& lap : laps_)
            if (lap.usual) normal += lap.best, count += 1.0;
        for (const Lap& lap : laps_)
            if (!lap.name.empty() && lap.best > top) top = lap.best, name = lap.name;
        if (normal == 0.0) return std::nullopt;
        return top / (normal / count);
    }

private:
    struct Lap {
        Take* take;
        bool usual;
        std::string name;
        double best = std::numeric_limits<double>::infinity();
    };
    Plugin& p_;
    int block_;
    std::int64_t song_ = 0;
    std::vector<Lap> laps_;
};

Result weight(Laps& laps, double limit, const std::string& setting, const std::string& title, double& top) {
    // 基準を超えていたら、混んでいるせいかもしれないので、20 秒までは通し直して確かめる
    constexpr int kRounds = 5, kPatience = 60;
    const auto until = std::chrono::steady_clock::now() + std::chrono::seconds(20);
    std::string name;
    double ratio = 0.0;
    for (int round = 1; round <= kPatience; ++round) {
        if (!laps.round())
            return failed(say("有限でない値を出した", "The output is not finite"), setting, say("有限の値", "finite values"));
        const auto now = laps.worst(name);
        if (!now) return skipped(say("ここでは、CPU を使った時間を測れない", "CPU time cannot be measured here"));
        ratio = *now;
        if (round >= kRounds && (ratio <= limit || std::chrono::steady_clock::now() > until)) break;
    }
    top = std::max(top, ratio);
    if (ratio <= limit) return passed();
    return failed(title, say("普段の %.1f 倍（%s、%s）", "%.1f times the usual (%s, %s)", ratio, name.c_str(), setting.c_str()), say("%g 倍以内", "at most %g times", limit));
}

Result silenceCost(const Bench& b) {
    double top = 0.0;
    for (const Setting& s : b.settings(1)) {
        const auto p = b.ready(s.values);
        Take usual = b.take(b.noise(0.25, 1)), still = b.take(b.silence(0.25));
        const auto from = std::chrono::steady_clock::now();
        play(*p, usual, {4096});
        const double lap = std::chrono::duration<double>(std::chrono::steady_clock::now() - from).count();

        Laps laps(*p, 4096);
        laps.warm(usual);
        for (int i = 0; i < 4; ++i) laps.usual(usual);
        const float levels[] = {1e-39f, 1e-36f, 1e-20f};  // 記憶や 2 乗の途中で、特別に小さい数になる大きさ
        Take tiny[] = {usual, usual, usual};
        for (int i = 0; i < 3; ++i) {
            for (Sound* sound : {&tiny[i].in, &tiny[i].side})
                for (auto& x : sound->channels)
                    for (float& v : x) v = v * 5.0f * levels[i];
            laps.warm(tiny[i]);
            for (int k = 0; k < 2; ++k) laps.unusual(tiny[i], say("入力の大きさ %.0e", "input level %.0e", static_cast<double>(levels[i])));
            laps.warm(usual);
        }
        // 残響がごく小さい値になるまで、長く無音を入れる（軽い製品で 30 秒ぶん）
        const int count = static_cast<int>(std::clamp(0.5 / lap, 4.0, 120.0));
        for (int i = 0; i < count; ++i) laps.unusual(still, say("無音にして %.2f 秒後", "after %.2f s of silence", 0.25 * i));

        const Result r = weight(laps, b.limit(2.0), s.name, say("無音か、ごく小さい音のときに重い", "Silence or tiny levels cost too much"), top);
        if (r.state != Result::State::Passed) return r;
    }
    return passed(say("普段の %.2f 倍", "%.2f times the usual", top));
}

constexpr double kNan = std::numeric_limits<double>::quiet_NaN(), kInfinity = std::numeric_limits<double>::infinity();

Result transport(const Bench& b) {
    // ふつうに進む値の、一部だけをおかしくする
    const struct {
        const char *ja, *en;
        void (*spoil)(Transport&, Random&);
    } cases[] = {
        {"テンポ 0", "tempo 0", [](Transport& t, Random&) { t.tempo = 0.0; }},
        {"テンポ -120", "tempo -120", [](Transport& t, Random&) { t.tempo = -120.0; }},
        {"テンポ NaN", "tempo NaN", [](Transport& t, Random&) { t.tempo = kNan; }},
        {"テンポ ∞", "tempo infinity", [](Transport& t, Random&) { t.tempo = kInfinity; }},
        {"テンポ 1e-300", "tempo 1e-300", [](Transport& t, Random&) { t.tempo = 1e-300; }},
        {"テンポ 1e300", "tempo 1e300", [](Transport& t, Random&) { t.tempo = 1e300; }},
        {"テンポが毎回変わる", "tempo jumping", [](Transport& t, Random& r) { t.tempo = 1.0 + r.unit() * 999.0; }},
        {"拍子 0/0", "meter 0/0", [](Transport& t, Random&) { t.numerator = t.denominator = 0; }},
        {"拍子 -3/-4", "meter -3/-4", [](Transport& t, Random&) { t.numerator = -3, t.denominator = -4; }},
        {"拍子 65535/1", "meter 65535/1", [](Transport& t, Random&) { t.numerator = 65535, t.denominator = 1; }},
        {"位置 NaN", "position NaN", [](Transport& t, Random&) { t.sample = INT64_MIN, t.beat = t.bar = kNan; }},
        {"位置 1e300", "position 1e300", [](Transport& t, Random&) { t.sample = INT64_MAX, t.beat = 1e300, t.bar = -1e300; }},
        {"位置が進まない", "position standing still", [](Transport& t, Random&) { t.sample = 0, t.beat = t.bar = 0.0; }},
        {"位置が戻っていく", "position running backwards", [](Transport& t, Random&) { t.sample = -t.sample, t.beat = -t.beat, t.bar = -t.bar; }},
        {"位置が毎回飛ぶ", "position jumping",
         [](Transport& t, Random& r) {
             t.playing = r.unit() < 0.5;
             t.beat = r.unit() * 2e6 - 1e6, t.bar = r.unit() * 2e6 - 1e6;
             t.sample = static_cast<std::int64_t>(t.beat * 24000.0);
         }},
    };
    double top = 0.0;
    for (const Setting& s : b.settings(1)) {
        const auto p = b.ready(s.values);
        Take usual = b.take(b.noise(0.1, 1));
        Laps laps(*p, 512);
        laps.warm(usual);
        for (int i = 0; i < 4; ++i) laps.usual(usual);
        Random r(1);
        std::vector<Take> odd(std::size(cases), usual);
        for (std::size_t i = 0; i < odd.size(); ++i) {
            odd[i].transport = [spoil = cases[i].spoil, &usual, &r](std::int64_t at) {
                Transport t = usual.transport(at);
                spoil(t, r);
                return t;
            };
            laps.unusual(odd[i], pick(cases[i].ja, cases[i].en));
        }
        const Result result = weight(laps, b.limit(5.0), s.name, say("テンポや位置が異常なときに重い", "An abnormal transport costs too much"), top);
        if (result.state != Result::State::Passed) return result;
    }
    return passed(say("普段の %.2f 倍", "%.2f times the usual", top));
}

// ---- S08・S09・S10 始め方と区切り方 ----------------------------------------

Result oddBlocks(const Bench& b) {
    double top = 0.0;
    const auto settings = b.settings(2);
    for (std::size_t n = 0; n < settings.size(); ++n) {
        const Take take = moving(b, b.noise(0.5, 1), settings[n], n > 0);
        const Sound regular = play(*b.ready(settings[n].values, 64), take, {64});
        const Sound odd = play(*b.ready(settings[n].values, 64), take, {0, 1, 64, 0, 1, 1, 4096, 333, 0, 8192});
        const Gap gap = difference(regular, odd);
        top = std::max(top, gap.level);
        if (!quiet(b, gap))
            return failed(say("0・1 フレームか、約束より長いブロックで音が変わる", "Blocks of 0 or 1 frames, or longer than promised, change the sound"), gapText(b, gap, settings[n].name), quietText(b));
    }
    return passed(dbfs(top));
}

Result restarted(const Bench& b) {
    double top = 0.0;
    for (const Setting& s : b.settings(1)) {
        const Take take = b.take(b.noise(0.5, 1));
        const Sound fresh = play(*b.ready(s.values), take);
        const auto p = b.create();
        p->set(s.values);
        const struct {
            double rate;
            std::uint32_t frames;
        } before[] = {{b.rate() == 96000.0 ? 44100.0 : 96000.0, 64}, {b.rate(), 1024}};
        for (const auto& old : before) {
            b.start(*p, old.rate, old.frames);
            play(*p, take, {static_cast<int>(old.frames)});
            p->stop();
            if (const auto& mine = b.written(); std::find(mine.begin(), mine.end(), true) != mine.end()) p->set(s.values);  // 製品が自分で決めた値を、元に戻す
            b.start(*p, b.rate(), 4096);
            const Gap gap = difference(fresh, play(*p, take));
            p->stop();
            top = std::max(top, gap.level);
            if (quiet(b, gap)) continue;
            return failed(say("入れ直すと、新しく作ったときと音が違う", "Restarting gives a different sound from a new instance"),
                          gapText(b, gap, say("%.0f Hz から入れ直し、%s", "restarted from %.0f Hz, %s", old.rate, s.name.c_str())), quietText(b));
        }
    }
    return passed(dbfs(top));
}

Result bounceTwice(const Bench& b) {
    const auto settings = b.settings(2);
    for (std::size_t n = 0; n < settings.size(); ++n) {
        const Take take = moving(b, b.noise(1.0, 1), settings[n], n > 0);
        const auto p = b.ready(settings[n].values, 1024, true);
        const Sound first = play(*p, take, {1024});
        p->stop();
        p->set(settings[n].values);
        b.start(*p, b.rate(), 1024, true);
        for (const Sound& again : {play(*p, take, {1024}), play(*b.ready(settings[n].values, 1024, true), take, {1024})}) {
            std::size_t at = 0;
            if (identical(b, first, again, at)) continue;
            return failed(say("同じ書き出しなのに、2 回目の音が違う", "Two identical bounces differ"), gapText(b, {difference(first, again).level, at}, settings[n].name), identicalText(b));
        }
    }
    return passed();
}

// ---- S12・S13 つなぎ方と素通し ----------------------------------------------

Result layouts(const Bench& b) {
    std::string note;
    for (const Setting& s : b.settings(1))
        for (int channels = 1; channels <= kChannels; ++channels)
            for (int side = b.sideChannels() > 0 ? 1 : 0; side <= (b.sideChannels() > 0 ? kChannels : 0); ++side)
                for (const bool connected : {true, false}) {
                    if (side == 0 && connected) continue;
                    Take take = b.take(noise(channels, b.samples(0.3), 1));
                    take.side = connected ? noise(side, take.in.frames(), 2) : Sound();
                    const auto run = [&](bool exposed) -> std::optional<Sound> {
                        const auto p = b.create();
                        if (!p->layout(channels, side, connected)) return std::nullopt;
                        if (exposed) p->inspector()->expose(p->inspector()->self, true);
                        p->set(s.values);
                        b.start(*p, b.rate(), 512);
                        return play(*p, take);
                    };
                    const std::optional<Sound> y = run(false);
                    if (!y) continue;
                    const std::string name = say("%s、サイドチェーン%s", "%s, sidechain %s", channels == 2 ? say("ステレオ", "stereo").c_str() : say("モノ", "mono").c_str(),
                                                 !connected ? say("なし", "off").c_str() : side == 2 ? say("ステレオ", "stereo").c_str() : say("モノ", "mono").c_str());
                    if (note.find(name) == std::string::npos) note += (note.empty() ? "" : " / ") + name;
                    if (!std::isfinite(y->peak(0, y->frames())))
                        return failed(say("有限でない値を出した", "The output is not finite"), name + say("、", ", ") + s.name, say("有限の値", "finite values"));
                    if (channels > 1 || b.create()->inspector() == nullptr) continue;
                    if (const Gap gap = difference(*y, *run(true)); gap.level > 0.0)
                        return failed(say("モノのときに、2 つ目のチャンネルを読んでいる", "It reads a second channel although the layout is mono"), gapText(b, gap, name + say("、", ", ") + s.name),
                                      say("b.channels より後ろを読まない", "nothing past b.channels is read"));
                }
    if (note.empty()) return failed(say("モノもステレオも受け付けない", "Neither mono nor stereo is accepted"), say("0 通り", "none"), say("どちらかを受け付ける", "at least one of them"));
    return passed(note);
}

Result untouched(const Bench& b) {
    if (b.bypass() < 0 && b.mix() < 0) return skipped(say("Bypass も Mix もない", "There is no Bypass and no Mix"));
    const Take take = b.take(b.noise(0.5, 1));
    double top = 0.0;
    const auto settings = b.settings(2);
    const auto test = [&](const Values& values, const std::vector<Curve>& curves, std::size_t from, const std::string& name) -> std::optional<Result> {
        const auto p = b.ready(values);
        Take moved = take;
        moved.curves = curves;
        const Sound y = play(*p, moved);
        Sound dry(b.channels(), take.in.frames());
        const std::size_t late = p->latency();
        for (std::size_t c = 0; c < dry.channels.size(); ++c)
            for (std::size_t i = late; i < dry.frames(); ++i) dry.channels[c][i] = take.in.channels[c][i - late];
        const Gap gap = difference(y, dry, from);
        top = std::max(top, gap.level);
        if (quiet(b, gap)) return std::nullopt;
        return failed(say("原音のままにならない", "The dry sound is not left untouched"), gapText(b, gap, name), quietText(b));
    };
    if (b.bypass() >= 0) {
        const auto bypass = static_cast<std::size_t>(b.bypass());
        const std::size_t pressed = b.samples(0.2) + 5;
        for (const Setting& s : settings) {
            Values values = s.values;
            const std::vector<Curve> press = {{b.bypass(), {{0, 0.0}, {pressed, 0.0}, {pressed + 1, 1.0}}}};
            const auto during = test(values, press, pressed + b.samples(0.02), say("途中で Bypass、%s", "Bypass pressed while playing, %s", s.name.c_str()));
            if (during) return *during;
            values[bypass] = 1.0;
            const auto always = test(values, {}, 0, say("Bypass、%s", "Bypass, %s", s.name.c_str()));
            if (always) return *always;
        }
    }
    if (b.mix() >= 0) {
        Values values = settings[0].values;
        values[static_cast<std::size_t>(b.mix())] = 0.0;
        if (const auto mixed = test(values, {}, 0, "Mix 0 %")) return *mixed;
    }
    return passed(dbfs(top));
}

}  // namespace

const std::vector<Item> kSoundItems = {
    {"S01", blockLengths}, {"S02", sameAtAnyRate}, {"S03", latency},   {"S04", tail},      {"S05", afterReset},  {"S06", brokenInput}, {"S07", silenceCost},
    {"S08", oddBlocks},    {"S09", restarted}, {"S10", bounceTwice}, {"S11", transport}, {"S12", layouts},     {"S13", untouched},
};

}  // namespace temper
