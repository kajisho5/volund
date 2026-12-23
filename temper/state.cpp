// P：パラメータと保存の検査
#include "check.hpp"
#include <algorithm>

namespace temper {

namespace {

Values read(Plugin& p) {
    Values values;
    for (std::size_t i = 0; i < p.params().size(); ++i) values.push_back(p.value(static_cast<int>(i)));
    return values;
}

// 最初に違ったつまみ。全部同じなら -1
int firstChanged(const Values& a, const Values& b) {
    for (std::size_t i = 0; i < a.size(); ++i)
        if (!(std::fabs(a[i] - b[i]) <= 1e-9)) return static_cast<int>(i);
    return -1;
}

// ---- P01 端の値と乱数の設定 -------------------------------------------------

Result extremes(const Bench& b) {
    const double limit = b.limit(24.0);
    const auto& params = b.params();
    std::vector<Setting> cases = b.settings(20);
    const Values start = cases[0].values;
    const auto p = b.ready(start);
    Values low = start, high = start;
    for (std::size_t i = 0; i < params.size(); ++i) {
        if (params[i].readOnly || params[i].bypass) continue;
        low[i] = 0.0, high[i] = 1.0;
        const int marks = params[i].steps > 0 ? params[i].steps : 2;
        for (int k = 0; k < marks; ++k) {
            Values one = start;
            one[i] = static_cast<double>(k) / std::max(1, marks - 1);
            cases.push_back({params[i].name + " = " + p->text(static_cast<int>(i), one[i]), one});
        }
    }
    cases.push_back({say("全部が最小", "everything at its minimum"), low});
    cases.push_back({say("全部が最大", "everything at its maximum"), high});

    Values now = start;
    double top = 0.0;
    for (const Setting& s : cases) {
        Take take = b.take(b.noise(0.3, 1));
        bool restart = false;
        for (std::size_t i = 0; i < now.size(); ++i) {
            if (now[i] == s.values[i]) continue;
            restart = restart || b.restarts(static_cast<int>(i)) || !params[i].automate;
            take.curves.push_back({static_cast<int>(i), {{0, now[i]}, {1, s.values[i]}}});
        }
        if (restart) {
            p->stop();
            p->set(s.values);
            b.start(*p, b.rate(), 4096);
            take.curves.clear();
        }
        now = s.values;
        const Sound y = play(*p, take);
        const double level = y.peak(0, y.frames());
        top = std::max(top, level);
        const bool hidden = p->takeComplaint();
        // 枠の Output は +24 dB まであるので、ちょうど +24 dBFS を出す製品は多い。計算の端数で落とさないように、1/1000 dB で比べる
        if (std::round(decibels(level) * 1000.0) / 1000.0 <= limit && !hidden) continue;
        return failed(std::isfinite(level) && !hidden ? say("音が大きすぎる", "The output is too loud") : say("有限でない値を出した", "The output is not finite"),
                      hidden ? say("壊れた値を出し、枠が無音にした（%s）", "a broken value, muted by the frame (%s)", s.name.c_str())
                             : say("%s（%s、入力は平均 -20 dBFS の雑音）", "%s (%s, with noise at -20 dBFS)", dbfs(level, 3).c_str(), s.name.c_str()),
                      say("有限の値で、%+g dBFS まで", "finite values up to %+g dBFS", limit));
    }
    return passed(say("%d 通りで、最大 %s", "%d settings, at most %s", static_cast<int>(cases.size()), dbfs(top).c_str()));
}

// ---- P02 保存と読み込み -----------------------------------------------------

Result roundTrip(const Bench& b) {
    const auto settings = b.settings(3);
    double top = 0.0;
    for (const Setting& s : settings) {
        const auto original = b.ready(s.values);
        std::vector<unsigned char> data;
        if (!original->save(data)) return failed(say("保存できない", "The state cannot be saved"), s.name, say("保存できる", "a saved state"));
        const Values wanted = read(*original);

        const auto stopped = b.create();         // プロジェクトを開いたとき
        const auto playing = b.ready(settings[0].values);  // 鳴らしながら読み込んだとき
        play(*playing, b.take(b.noise(0.1, 2)));
        for (const auto* p : {&stopped, &playing}) {
            if (!(*p)->load(data, 7)) return failed(say("保存したものを読み込めない", "The saved state cannot be loaded"), s.name, say("読み込める", "a loaded state"));
            const Values got = read(**p);
            const int i = firstChanged(wanted, got);
            if (i < 0) continue;
            const auto k = static_cast<std::size_t>(i);
            const auto text = [&](double value) { return say("%s（つまみの位置 %.12f）", "%s (knob position %.12f)", original->text(i, value).c_str(), value); };
            return failed(say("読み込んだ値が、保存した値と違う", "The loaded value differs from the saved value"),
                          say("%s：%s（%s、%s）", "%s: %s (%s, %s)", b.params()[k].name.c_str(), text(got[k]).c_str(),
                              p == &stopped ? say("新しく作って読み込み", "loaded into a new instance").c_str() : say("鳴らしながら読み込み", "loaded while playing").c_str(), s.name.c_str()),
                          text(wanted[k]));
        }
        b.start(*stopped, b.rate(), 4096);
        const Take take = b.take(b.noise(0.5, 1));
        const Gap gap = difference(play(*original, take), play(*stopped, take));
        top = std::max(top, gap.level);
        if (!quiet(b, gap))
            return failed(say("読み込んだあとの音が違う", "The sound after loading is different"), say("差 %s（%s）", "difference %s (%s)", dbfs(gap.level).c_str(), s.name.c_str()), quietText(b));
    }
    return passed(say("音の差 %s", "sound difference %s", dbfs(top).c_str()));
}

// ---- P03 壊れた保存 ---------------------------------------------------------

Result brokenState(const Bench& b) {
    // 読み込まれたら必ず分かるように、今の設定・保存した設定・初期設定を、できるだけ違う値にする
    const Values initial = b.settings(0)[0].values;
    Values before = initial, after = initial;
    for (std::size_t i = 0; i < initial.size(); ++i) {
        const Param& param = b.params()[i];
        if (param.readOnly) continue;
        const double step = param.steps > 1 ? 1.0 / (param.steps - 1) : 0.3;
        before[i] = initial[i] < 0.5 ? initial[i] + step : initial[i] - step;
        after[i] = before[i] < 0.5 ? 1.0 : 0.0;
    }
    std::vector<unsigned char> good;
    const auto writer = b.create();
    writer->set(after);
    if (!writer->save(good)) return failed(say("保存できない", "The state cannot be saved"), "-", say("保存できる", "a saved state"));
    const auto reader = b.create();
    if (!reader->load(good, 4096)) return failed(say("保存したものを読み込めない", "The saved state cannot be loaded"), "-", say("読み込める", "a loaded state"));
    after = read(*reader);

    const auto p = b.create();
    p->set(before);
    before = read(*p);
    int tried = 0, harmless = 0;
    const auto test = [&](const std::string& name, const std::vector<unsigned char>& data) -> std::optional<Result> {
        const bool loaded = p->load(data, 4096);
        const Values now = read(*p);
        const int i = firstChanged(before, now);
        ++tried;
        if (i < 0) return std::nullopt;
        if (loaded && firstChanged(after, now) < 0) {  // 壊れた所が中身に関係なく、保存した設定がそのまま戻った
            ++harmless;
            p->set(before);
            return std::nullopt;
        }
        const auto k = static_cast<std::size_t>(i);
        return failed(say("壊れた保存を読んで、設定が変わった", "A broken state changed the settings"),
                      say("%s：%s → %s（%s）", "%s: %s -> %s (%s)", b.params()[k].name.c_str(), p->text(i, before[k]).c_str(), p->text(i, now[k]).c_str(), name.c_str()),
                      say("設定が変わらない", "unchanged settings"));
    };

    // 小さな保存では全部のバイトを試す。大きいほど読むのに時間がかかるので、頭のほかを間引く
    const std::size_t head = std::clamp<std::size_t>((std::size_t{1} << 27) / std::max<std::size_t>(good.size(), 1), 50, 2500);
    for (std::size_t at = 0; at < good.size(); at += at < head ? 1 : 1 + good.size() / head) {
        const std::string place = count(static_cast<double>(at));
        if (const auto bad = test(say("%s バイト目で切れた", "cut at byte %s", place.c_str()), {good.begin(), good.begin() + static_cast<std::ptrdiff_t>(at)})) return *bad;
        for (const unsigned char flip : {0x01, 0x80, 0xFF}) {
            auto data = good;
            data[at] ^= flip;
            if (const auto bad = test(say("%s バイト目が壊れた", "broken byte %s", place.c_str()), data)) return *bad;
        }
    }
    Random r(3);
    for (const std::size_t size : {1u, 12u, 100u, 4096u, 100000u})
        for (const std::size_t kept : {0u, 12u, 24u}) {  // 頭だけ正しい、でたらめ
            std::vector<unsigned char> data(size);
            for (auto& v : data) v = static_cast<unsigned char>(r.below(256));
            std::copy_n(good.begin(), std::min({kept, size, good.size()}), data.begin());
            if (const auto bad = test(say("でたらめな %d バイト", "%d random bytes", static_cast<int>(size)), data)) return *bad;
        }

    b.start(*p, b.rate(), 4096);
    const Sound y = play(*p, b.take(b.noise(0.1, 1)));
    if (!std::isfinite(y.peak(0, y.frames()))) return failed(say("壊れた保存のあと、有限でない値を出した", "The output is not finite after a broken state"), "-", say("有限の値", "finite values"));
    return passed(say("%d 通り。うち %d 通りは、壊れていても保存した設定がそのまま戻った", "%d states; %d of them still gave exactly the saved settings", tried, harmless));
}

// ---- P06 値と文字 -----------------------------------------------------------

Result texts(const Bench& b) {
    const auto p = b.create();
    int tried = 0;
    for (std::size_t i = 0; i < b.params().size(); ++i) {
        const Param& param = b.params()[i];
        std::vector<double> values = {param.initial, 0.0, 1.0};
        for (int k = 0; k < param.steps; ++k) values.push_back(static_cast<double>(k) / std::max(1, param.steps - 1));
        Random r(i);
        for (int k = 0; k < 300 && param.steps == 0; ++k) values.push_back(r.unit());
        for (const double value : values) {
            const std::string first = p->text(static_cast<int>(i), value);
            double back = 0.0;
            const bool read = !first.empty() && p->parse(static_cast<int>(i), first, back);
            const std::string second = read ? p->text(static_cast<int>(i), back) : say("値に戻せない", "cannot be read back");
            ++tried;
            if (read && first == second) continue;
            return failed(say("値を文字にして、値に戻すと、表示が変わる", "The text changes after a round trip"), param.name + "：" + first + " → " + second, first);
        }
    }
    return passed(say("%s 通り", "%s values", count(tried).c_str()));
}

}  // namespace

const std::vector<Item> kStateItems = {{"P01", extremes}, {"P02", roundTrip}, {"P03", brokenState}, {"P06", texts}};

}  // namespace temper
