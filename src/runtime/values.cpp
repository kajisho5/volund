#include "runtime/values.hpp"
#include "runtime/text.hpp"
#include <algorithm>
#include <cmath>
#include <cstring>
#include <string>

namespace volund::detail {

namespace {

constexpr double kFaderOff = -100.0;

bool same(const char* a, const char* b) { return a != nullptr && b != nullptr && std::strcmp(a, b) == 0; }

// 小数点以下 digits 桁の文字。OS の言語設定に左右されない
std::string fixed(double v, int digits) {
    static constexpr double kScale[] = {1.0, 10.0, 100.0, 1000.0};
    const double scaled = std::round(std::abs(v) * kScale[digits]);
    auto n = static_cast<unsigned long long>(std::min(scaled, 9.0e15));
    const bool negative = v < 0.0 && n != 0;
    std::string s;
    for (int i = 0; n != 0 || i <= digits; ++i) {
        if (i == digits && digits > 0) s.push_back('.');
        s.push_back(static_cast<char>('0' + n % 10));
        n /= 10;
    }
    if (negative) s.push_back('-');
    std::reverse(s.begin(), s.end());
    return s;
}

double rounded(double v, int digits) {
    static constexpr double kScale[] = {1.0, 10.0, 100.0, 1000.0};
    return std::round(v * kScale[digits]) / kScale[digits];
}

// 1 回分の表示。shown には、文字が表す値を返す
std::string once(const ParamInfo& info, double v, double& shown) {
    const double a = std::abs(v);
    double scale = 1.0;
    int digits = a >= 100.0 ? 0 : a >= 10.0 ? 1 : 2;
    std::string unit = info.unit;
    if (unit == "Hz") {
        if (a >= 1000.0) {
            scale = 1000.0;
            unit = "kHz";
            digits = a >= 10000.0 ? 1 : 2;
        } else {
            digits = a >= 100.0 ? 0 : 1;
        }
    } else if (unit == "ms" && a >= 1000.0) {
        scale = 1000.0;
        unit = "s";
        digits = 2;
    } else if (unit == "dB") {
        digits = info.max - info.min > 6.0 ? 1 : 2;
    } else if (unit == "%") {
        digits = info.max - info.min >= 50.0 ? 0 : 1;
    }
    shown = rounded(v / scale, digits) * scale;
    std::string s = fixed(v / scale, digits);
    if (!unit.empty()) s += unit == "%" ? "%" : " " + unit;
    return s;
}

// 全角の英数字と記号を半角にし、前後の空白を取って小文字にする
std::string normalized(const char* text) {
    std::string s;
    for (const auto* p = reinterpret_cast<const unsigned char*>(text); *p != 0; ++p) {
        if (p[0] == 0xEF && (p[1] == 0xBC || p[1] == 0xBD) && p[2] != 0) {  // U+FF01〜FF5E
            const int code = ((p[0] & 0x0F) << 12) | ((p[1] & 0x3F) << 6) | (p[2] & 0x3F);
            if (code >= 0xFF01 && code <= 0xFF5E) {
                s.push_back(static_cast<char>(code - 0xFF01 + '!'));
                p += 2;
                continue;
            }
        }
        if (p[0] == 0xE2 && p[1] == 0x88 && p[2] == 0x92) {  // −（U+2212）
            s.push_back('-');
            p += 2;
            continue;
        }
        if (p[0] == 0xE3 && p[1] == 0x80 && p[2] == 0x80) {  // 全角の空白
            s.push_back(' ');
            p += 2;
            continue;
        }
        s.push_back(static_cast<char>(*p));
    }
    const auto from = s.find_first_not_of(" \t\r\n");
    if (from == std::string::npos) return {};
    s = s.substr(from, s.find_last_not_of(" \t\r\n") - from + 1);
    for (char& c : s)
        if (c >= 'A' && c <= 'Z') c = static_cast<char>(c - 'A' + 'a');
    return s;
}

bool number(const std::string& s, double& v, std::string& rest) {
    std::size_t i = 0;
    bool negative = false, any = false;
    if (i < s.size() && (s[i] == '-' || s[i] == '+')) negative = s[i++] == '-';
    double value = 0.0, place = 1.0;
    for (; i < s.size() && s[i] >= '0' && s[i] <= '9'; ++i) {
        value = value * 10.0 + (s[i] - '0');
        any = true;
    }
    if (i < s.size() && s[i] == '.') {
        for (++i; i < s.size() && s[i] >= '0' && s[i] <= '9'; ++i) {
            place *= 10.0;
            value = value * 10.0 + (s[i] - '0');
            any = true;
        }
    }
    if (!any) return false;
    while (i < s.size() && s[i] == ' ') ++i;
    v = (negative ? -1.0 : 1.0) * value / place;
    rest = s.substr(i);
    return std::isfinite(v);
}

}  // namespace

double hostMax(const ParamInfo& info) { return info.curve == Curve::Step ? info.stepCount - 1 : 1.0; }

double cleanHost(const ParamInfo& info, double x) {
    if (!std::isfinite(x)) return defaultHost(info);
    x = std::clamp(x, 0.0, hostMax(info));
    return info.curve == Curve::Step ? std::floor(x + 1.0e-6) : x;  // 段階は切り捨て（CLAP の決まり）。計算の誤差で 1 つ下がらないようにする
}

// 0〜1 を 2^-40 の目盛りにそろえる
static double tidy(double x) { return x + 6144.0 - 6144.0; }

double tidyHost(const ParamInfo& info, double x) {
    x = cleanHost(info, x);
    return info.curve == Curve::Step ? x : tidy(x);
}

// 目盛りにそろえた分だけ 0 からずれた値を、ぴったり 0 に戻す。slope は、0 の所での曲線の傾き
static double exactZero(double v, double slope) { return std::fabs(v) < slope * 4.6e-13 ? 0.0 : v; }

double toPlain(const ParamInfo& info, double x) {
    const double range = info.max - info.min;
    switch (info.curve) {
        case Curve::Step: return x;
        case Curve::Lin: return x >= 1.0 ? info.max : exactZero(info.min + x * range, range);
        case Curve::Log: return x <= 0.0 ? info.min : x >= 1.0 ? info.max : info.min * std::pow(info.max / info.min, x);
        case Curve::Skew: return x >= 1.0 ? info.max : x <= 0.0 ? info.min : exactZero(info.min + range * std::pow(x, info.k), -info.min * info.k / x);
        case Curve::SymLog: {
            const double u = 2.0 * x - 1.0;
            return std::copysign(info.max * (std::pow(1.0 + info.k, std::abs(u)) - 1.0) / info.k, u);
        }
        case Curve::Fader:
            if (x < 0.25) return kFaderOff + 200.0 * x;
            if (x < 0.5) return -50.0 + 120.0 * (x - 0.25);
            if (x < 0.75) return -20.0 + 80.0 * (x - 0.5);
            return 40.0 * (x - 0.75);
    }
    return info.min;
}

double toHost(const ParamInfo& info, double v) {
    if (!std::isfinite(v)) return defaultHost(info);
    double x = 0.0;
    switch (info.curve) {
        case Curve::Step: return cleanHost(info, v);
        case Curve::Lin: x = (v - info.min) / (info.max - info.min); break;
        case Curve::Log: x = v <= info.min ? 0.0 : std::log(v / info.min) / std::log(info.max / info.min); break;
        case Curve::Skew: x = v <= info.min ? 0.0 : std::pow((v - info.min) / (info.max - info.min), 1.0 / info.k); break;
        case Curve::SymLog:
            x = 0.5 + 0.5 * std::copysign(std::log1p(std::min(std::abs(v) / info.max, 1.0) * info.k) / std::log1p(info.k), v);
            break;
        case Curve::Fader:
            x = v < -50.0 ? (v - kFaderOff) / 200.0 : v < -20.0 ? 0.25 + (v + 50.0) / 120.0 : v < 0.0 ? 0.5 + (v + 20.0) / 80.0 : 0.75 + v / 40.0;
            break;
    }
    return tidy(std::clamp(x, 0.0, 1.0));
}

double defaultHost(const ParamInfo& info) { return info.curve == Curve::Step ? info.def : toHost(info, info.def); }

bool isBypass(const ParamInfo& info) { return same(info.id, "volund.bypass"); }

double plainToGain(const ParamInfo& info, double plain) {
    if (info.curve == Curve::Fader && plain <= kFaderOff) return 0.0;
    return std::exp(plain * 0.11512925464970229);  // ln(10) / 20
}

std::size_t formatValue(const ParamInfo& info, double x, char* out, std::size_t capacity) {
    if (capacity == 0) return 0;
    x = cleanHost(info, x);
    std::string s;
    if (info.curve == Curve::Step) {
        s = info.steps[static_cast<int>(x)];
    } else if (info.minLabel != nullptr && x <= 0.0) {
        s = info.minLabel;
    } else if (info.maxLabel != nullptr && x >= 1.0) {
        s = info.maxLabel;
    } else {
        // 丸めた値で単位が切り替わることがある（999.7 Hz → 1.00 kHz）ので、もう 1 回通す
        double shown = 0.0;
        const std::string first = once(info, toPlain(info, x), shown);
        s = once(info, shown, shown);
        if (s.empty()) s = first;
        // 丸めると端と同じ表示になる値は、端の文字で出す（読み戻したときに、同じ文字になるように）
        if (info.minLabel != nullptr && s == once(info, info.min, shown)) s = info.minLabel;
        if (info.maxLabel != nullptr && s == once(info, info.max, shown)) s = info.maxLabel;
    }
    copyText(out, capacity, s.c_str());
    return std::strlen(out);
}

bool parseValue(const ParamInfo& info, const char* text, double& x) {
    if (text == nullptr) return false;
    const std::string s = normalized(text);
    if (s.empty()) return false;
    if (info.curve == Curve::Step) {
        for (int i = 0; i < info.stepCount; ++i)
            if (s == normalized(info.steps[i])) {
                x = i;
                return true;
            }
        return false;
    }
    if (info.minLabel != nullptr && s == normalized(info.minLabel)) {
        x = 0.0;
        return true;
    }
    if (info.maxLabel != nullptr && s == normalized(info.maxLabel)) {
        x = 1.0;
        return true;
    }
    double v = 0.0;
    std::string rest;
    if (!number(s, v, rest)) return false;
    if (!rest.empty() && rest != normalized(info.unit)) {
        if (same(info.unit, "Hz") && (rest == "k" || rest == "khz")) v *= 1000.0;
        else if (same(info.unit, "ms") && rest == "s") v *= 1000.0;
        else if (same(info.unit, "s") && rest == "ms") v /= 1000.0;
        else return false;
    }
    x = toHost(info, v);
    return true;
}

}  // namespace volund::detail
