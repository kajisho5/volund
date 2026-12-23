#include "text.hpp"
#include <cmath>
#include <cstdarg>
#include <cstdio>

namespace temper {

static bool english = false;

void speakEnglish(bool on) { english = on; }

std::string say(const char* ja, const char* en, ...) {
    char out[1024];
    va_list values;
    va_start(values, en);
    std::vsnprintf(out, sizeof out, english ? en : ja, values);
    va_end(values);
    return out;
}

std::string pick(const char* ja, const char* en) { return english ? en : ja; }

std::string count(double n) {
    std::string s = std::to_string(std::llround(std::fabs(n)));
    for (int at = static_cast<int>(s.size()) - 3; at > 0; at -= 3) s.insert(static_cast<std::size_t>(at), ",");
    return n < 0.0 ? "-" + s : s;
}

}  // namespace temper
