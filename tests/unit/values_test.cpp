// ホスト値・人が読む値・文字のあいだの変換（docs/spec.md 5 章）
#include "lab.hpp"
#include "runtime/text.hpp"
#include "runtime/values.hpp"

using namespace lab;

namespace {

ParamInfo range(Curve curve, double min, double max, const char* unit = "", double k = 0.0, const char* minLabel = nullptr, const char* maxLabel = nullptr) {
    return {1, "x", "X", "", unit, min, max, min, k, 0.0f, curve, true, false, minLabel, maxLabel, nullptr, 0, 0};
}
const ParamInfo kDb = range(Curve::Lin, -60, 12, "dB"), kHz = range(Curve::Log, 20, 20000, "Hz"), kMs = range(Curve::Log, 0.05, 5000, "ms"),
                kSec = range(Curve::Skew, 0, 10, "s", 3), kFader = range(Curve::Fader, -100, 10, "dB", 0, "Off"),
                kRatio = range(Curve::Skew, 1, 20, "", 2, nullptr, "∞");
const ParamInfo kAll[] = {kDb, kHz, kMs, kSec, kFader, kRatio, range(Curve::Lin, 0, 100, "%"), range(Curve::Lin, 0, 10, "%"), range(Curve::Lin, -3, 3, "dB"),
                          range(Curve::Lin, -0.1, 0.3), range(Curve::Skew, 0, 1, "", 0.3), range(Curve::SymLog, -24, 24, "dB", 2000),
                          range(Curve::SymLog, -1, 1, "", 0.1), range(Curve::SymLog, -100, 100, "%", 12.3)};

// 端、真ん中、曲線の折れ目、乱数 1 万個
std::vector<double> manyHosts() {
    std::vector<double> xs = {0.0, 1e-300, 1e-6, 0.25, 0.5, 0.75, 1.0 - 1e-6, 1.0};
    Dice dice(41);
    for (int k = 0; k < 10000; ++k) xs.push_back(dice.unit());
    std::sort(xs.begin(), xs.end());
    return xs;
}

std::string show(const ParamInfo& info, double x) {
    char text[256];
    const std::size_t n = formatValue(info, x, text, sizeof text);
    REQUIRE(std::string(text).size() == n);
    return text;
}
double read(const ParamInfo& info, const std::string& text) {  // 読めなければ -1
    double x = -1.0;
    return parseValue(info, text.c_str(), x) ? x : -1.0;
}
// 値 → 文字 → 値 → 文字 で、文字が変わったら、その 2 つを返す
std::string wobble(const ParamInfo& info, double x) {
    const std::string first = show(info, x), second = show(info, read(info, first));
    return first == second && read(info, first) >= 0.0 ? "" : first + " → " + second;
}

}  // namespace

TEST_CASE("値：曲線は、仕様の表のとおり") {
    const struct {
        ParamInfo info;
        double x, plain;
    } known[] = {{kDb, 0.5, -24},
                 {kHz, 0.5, 632.45553203367587},
                 {kSec, 0.5, 1.25},
                 {range(Curve::SymLog, -24, 24, "dB", 2000), 0.75, 24 * (std::sqrt(2001.0) - 1) / 2000},
                 {range(Curve::SymLog, -24, 24, "dB", 2000), 0.25, -24 * (std::sqrt(2001.0) - 1) / 2000},
                 {kFader, 1e-9, -100},
                 {kFader, 0.125, -75},
                 {kFader, 0.25, -50},
                 {kFader, 0.5, -20},
                 {kFader, 0.75, 0},
                 {kFader, 1, 10}};
    for (const auto& k : known) {
        CAPTURE(k.x);
        CHECK(std::fabs(toPlain(k.info, k.x) - k.plain) < 1e-6);
    }
    CHECK(plainToGain(kFader, toPlain(kFader, 0.0)) == 0.0);  // Off は無音
    CHECK(plainToGain(kDb, -60.0) == doctest::Approx(0.001));
}

TEST_CASE("値：ホスト値 → 人が読む値 → ホスト値 が元に戻り、範囲を出ず、右へ回すと必ず増える") {
    for (const ParamInfo& info : kAll) {
        double worst = 0.0, before = -kEndless;
        int outside = 0, backwards = 0;
        for (double x : manyHosts()) {
            const double v = toPlain(info, x);
            worst = std::max(worst, std::fabs(toHost(info, v) - x));
            outside += !(static_cast<float>(v) >= static_cast<float>(info.min) && static_cast<float>(v) <= static_cast<float>(info.max));
            backwards += v < before;
            before = v;
        }
        CAPTURE(static_cast<int>(info.curve));
        CAPTURE(info.max);
        CHECK(worst < 1e-11);
        CHECK(outside == 0);
        CHECK(backwards == 0);
        CHECK(static_cast<float>(toPlain(info, 0.0)) == static_cast<float>(info.min));
        CHECK(static_cast<float>(toPlain(info, 1.0)) == static_cast<float>(info.max));
    }
    const ParamInfo& mode = kInfo.params[kMode - 1];
    for (double step : {0.0, 1.0, 2.0}) CHECK(toHost(mode, toPlain(mode, step)) == step);
}

TEST_CASE("値：有限でない数は既定値、範囲の外は端になる") {
    ParamInfo info = kDb;
    info.def = -24;
    const ParamInfo& mode = kInfo.params[kMode - 1];
    for (double broken : {std::nan(""), kEndless, -kEndless}) {
        CHECK(cleanHost(info, broken) == 0.5);
        CHECK(toHost(info, broken) == 0.5);
        CHECK(cleanHost(mode, broken) == 0.0);
        CHECK(show(info, broken) == "-24.0 dB");
    }
    for (const ParamInfo& any : kAll) {
        CHECK(cleanHost(any, -0.1) == 0.0);
        CHECK(cleanHost(any, 1e300) == 1.0);
        CHECK(toHost(any, -1e300) == 0.0);
        CHECK(toHost(any, 1e300) == 1.0);
    }
    CHECK(cleanHost(mode, 1.4) == 1.0);
    CHECK(cleanHost(mode, 1.9) == 1.0);  // 段階は切り捨て（clap/ext/params.h）
    CHECK(cleanHost(mode, 1.9999999999) == 2.0);  // ただし、計算の誤差では下がらない
    CHECK(cleanHost(mode, 99.0) == 2.0);
}

TEST_CASE("文字：値 → 文字 → 値 → 文字 が同じ（P06）") {
    for (const ParamInfo& info : kAll) {
        std::vector<double> xs = manyHosts();
        for (double edge : {0.05, 0.5, 1.0, 10.0, 100.0, 1000.0, 10000.0})  // 桁と単位の切り替わり目
            for (double off : {-0.006, -0.0051, -0.005, -0.0049, -0.0006, -0.0005, 0.0, 0.0004, 0.0005, 0.005})
                for (double v : {edge * (1.0 + off), -edge * (1.0 + off)})
                    if (v > info.min && v < info.max) xs.push_back(toHost(info, v));
        if (info.minLabel != nullptr || info.maxLabel != nullptr)  // 札のすぐ隣は、次のテストで見る
            xs.erase(std::remove_if(xs.begin(), xs.end(), [](double x) { return (x > 0.0 && x < 0.01) || (x > 0.99 && x < 1.0); }), xs.end());
        std::string wrong;
        for (double x : xs)
            if (wrong.empty()) wrong = wobble(info, x);
        CHECK(wrong == "");
    }
    for (int i = 0; i < kInfo.paramCount; ++i)
        for (int step = 0; step < kInfo.params[i].stepCount; ++step) CHECK(read(kInfo.params[i], show(kInfo.params[i], step)) == step);
}

TEST_CASE("文字：端の札（Off・∞）のすぐ隣でも、値 → 文字 → 値 → 文字 が同じ（P06）") {
    for (double x : {1e-6, 1e-4, 1e-3}) CHECK(wobble(kFader, x) == "");
    for (double x : {1.0 - 1e-3, 1.0 - 1e-4, 1.0 - 1e-6}) CHECK(wobble(kRatio, x) == "");
}

TEST_CASE("文字：見え方") {
    CHECK(show(kHz, toHost(kHz, 999.4)) == "999 Hz");
    CHECK(show(kHz, toHost(kHz, 999.7)) == "1.00 kHz");
    CHECK(show(kHz, toHost(kHz, 9996)) == "10.0 kHz");
    CHECK(show(kMs, toHost(kMs, 999.7)) == "1.00 s");
    CHECK(show(kDb, toHost(kDb, -0.04)) == "0.0 dB");  // 「-0.0」とは書かない
    CHECK(show(kDb, toHost(kDb, -12.34)) == "-12.3 dB");
    CHECK(show(kFader, 0.0) == "Off");
    CHECK(show(kRatio, 1.0) == "∞");
}

TEST_CASE("文字：打ち込まれた文字を読む") {
    const struct {
        const ParamInfo& info;
        const char* text;
        double plain;
    } good[] = {{kHz, "440", 440},          {kHz, "440hz", 440},       {kHz, "1k", 1000},          {kHz, "1.5 kHz", 1500}, {kHz, "１．５ｋＨｚ", 1500},
                {kHz, "\t 440　Hz \n", 440}, {kHz, "99999999", 20000}, {kHz, "-5", 20},            {kDb, "-3", -3},        {kDb, "−3 dB", -3},
                {kDb, "－３　ｄＢ", -3},     {kDb, "+3DB", 3},          {kDb, "-.5", -0.5},         {kDb, "00003.", 3},     {kMs, "1.5s", 1500},
                {kMs, "500 ms", 500},       {kSec, "500ms", 0.5},      {kFader, "off", -100},      {kFader, "ＯＦＦ", -100}, {kRatio, "∞", 20}};
    for (const auto& g : good) {
        CAPTURE(g.text);
        REQUIRE(read(g.info, g.text) >= 0.0);
        CHECK(toPlain(g.info, read(g.info, g.text)) == doctest::Approx(g.plain));
    }
    CHECK(read(kInfo.params[kSize - 1], " ＬＡＲＧＥ ") == 1.0);

    for (const char* bad : {"", " ", "　", "abc", "dB", "-", ".", "+.", "--3", "1.2.3", "1e3", "0x10", "1 2", "1,000", "0,5", "３，０", "3 Hz", "3 dBx",
                            "NaN", "inf", "∞", "\xEF", "\xEF\xBC", "\xE2\x88", "\xFF\xFE"}) {
        double x = 0.125;
        CAPTURE(bad);
        CHECK_FALSE(parseValue(kDb, std::string(bad).c_str(), x));
        CHECK(x == 0.125);  // だめなときは、元の値を変えない
    }
    double x = 0.0;
    CHECK_FALSE(parseValue(kDb, nullptr, x));
    CHECK_FALSE(parseValue(kInfo.params[kMode - 1], "D", x));
}

TEST_CASE("文字：極端に長い文字でも、落ちず、違う値にならない") {
    for (std::size_t length : {20, 100, 300, 320, 100000}) {
        const std::string nines(length, '9'), zeros(length, '0'), spaces(length, ' ');
        const struct {
            std::string text;
            double plain;
        } texts[] = {{nines, 12},  {"-" + nines, -60}, {zeros + "3", 3}, {"0." + nines, 1}, {"3." + zeros + "dB", 3}, {spaces + "3", 3}, {"3" + spaces, 3}, {"3 " + spaces + "dB", 3}};
        for (const auto& t : texts) {
            const double x = read(kDb, t.text);
            CAPTURE(length);
            CAPTURE(t.plain);
            CHECK(((length > 300 && x == -1.0) || toPlain(kDb, x) == doctest::Approx(t.plain)));  // 長すぎるものは、断ってもよい
        }
        CHECK(read(kDb, std::string(length, 'x')) == -1.0);
    }
}

TEST_CASE("文字：UTF-8 と UTF-16 の行き来。壊れた文字は「�」になり、文字の途中で切らない") {
    char16_t wide[16];
    toUtf16(wide, "aé音∞𝄞");
    CHECK(std::u16string(wide) == u"aé音∞𝄞");
    CHECK(toUtf8(wide, 16) == "aé音∞𝄞");
    toUtf16(wide, "\xE9\x9F" "a\xFF\xC3");
    CHECK(std::u16string(wide) == u"\uFFFDa\uFFFD\uFFFD");
    const char16_t half[] = {0xD834, u'a', 0xDD1E, 0};
    CHECK(toUtf8(half, 16) == "�a�");
    char16_t few[4];
    toUtf16(few, "ab𝄞");
    CHECK(std::u16string(few) == u"ab");
    char small[6];
    copyText(small, "a音楽");
    CHECK(std::string(small) == "a音");
}

TEST_CASE("文字：入りきらないときも必ず終わりがあり、文字の途中で切らない") {
    const ParamInfo long_ = range(Curve::Lin, 0, 1, "", 0, "無音");
    for (std::size_t capacity = 0; capacity <= 8; ++capacity) {
        std::vector<char> text(capacity + 1, '#');
        const std::size_t n = formatValue(long_, 0.0, text.data(), capacity);
        CAPTURE(capacity);
        CHECK(text[capacity] == '#');
        if (capacity > 0) CHECK(text[n] == '\0');
        CHECK(n == std::min<std::size_t>(capacity == 0 ? 0 : (capacity - 1) / 3 * 3, 6));  // 1 文字は 3 バイト
    }
}

TEST_CASE("volund::gain()：誤差は、−120〜+60 dB で 1/100 万未満") {
    double worst = 0.0;
    for (int i = -1200000; i <= 600000; ++i) {
        const float db = static_cast<float>(i) * 1e-4f;
        worst = std::max(worst, std::fabs(volund::gain(db) / std::pow(10.0, static_cast<double>(db) / 20.0) - 1.0));
    }
    CHECK(worst < 1e-6);
    CHECK(volund::gain(0.0f) == 1.0f);
    CHECK(volund::gain(-INFINITY) < 1e-37f);
    CHECK(std::isfinite(volund::gain(INFINITY)));
}
