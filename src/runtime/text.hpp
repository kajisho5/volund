// 文字の受け渡し。入りきらないときは、文字の途中で切らない
#pragma once
#include <cstddef>
#include <cstring>
#include <string>

namespace volund::detail {

inline void copyText(char* to, std::size_t capacity, const char* from) {
    std::size_t n = from != nullptr ? std::strlen(from) : 0;
    if (n >= capacity) {
        n = capacity - 1;
        while (n > 0 && (static_cast<unsigned char>(from[n]) & 0xC0u) == 0x80u) --n;
    }
    if (n > 0) std::memcpy(to, from, n);
    to[n] = '\0';
}
template <std::size_t N>
void copyText(char (&to)[N], const char* from) {
    copyText(to, N, from);
}

inline void toUtf16(char16_t* to, std::size_t capacity, const char* from) {
    std::size_t n = 0;
    const auto* p = reinterpret_cast<const unsigned char*>(from != nullptr ? from : "");
    while (*p != 0) {
        const int more = *p < 0x80 ? 0 : (*p >> 5) == 6 ? 1 : (*p >> 4) == 14 ? 2 : (*p >> 3) == 30 ? 3 : -1;
        char32_t code = more == 0 ? *p : more > 0 ? *p & (0x3Fu >> more) : 0xFFFDu;
        ++p;
        for (int i = 0; i < more; ++i) {
            if ((*p & 0xC0u) != 0x80u) {
                code = 0xFFFDu;
                break;
            }
            code = code << 6 | (*p++ & 0x3Fu);
        }
        if (code > 0x10FFFFu || (code >= 0xD800u && code < 0xE000u)) code = 0xFFFDu;
        const std::size_t units = code >= 0x10000u ? 2 : 1;
        if (n + units >= capacity) break;
        if (units == 2) {
            to[n++] = static_cast<char16_t>(0xD800u + ((code - 0x10000u) >> 10));
            to[n++] = static_cast<char16_t>(0xDC00u + ((code - 0x10000u) & 0x3FFu));
        } else {
            to[n++] = static_cast<char16_t>(code);
        }
    }
    to[n] = 0;
}
template <std::size_t N>
void toUtf16(char16_t (&to)[N], const char* from) {
    toUtf16(to, N, from);
}

inline std::string toUtf8(const char16_t* from, std::size_t limit) {
    std::string s;
    for (std::size_t i = 0; i < limit && from[i] != 0; ++i) {
        char32_t code = from[i];
        if (code >= 0xD800u && code < 0xDC00u && i + 1 < limit && from[i + 1] >= 0xDC00u && from[i + 1] < 0xE000u)
            code = 0x10000u + ((code - 0xD800u) << 10) + (from[++i] - 0xDC00u);
        else if (code >= 0xD800u && code < 0xE000u)
            code = 0xFFFDu;
        const int more = code < 0x80u ? 0 : code < 0x800u ? 1 : code < 0x10000u ? 2 : 3;
        static constexpr unsigned kLead[] = {0x00u, 0xC0u, 0xE0u, 0xF0u};
        s.push_back(static_cast<char>(kLead[more] | code >> (6 * more)));
        for (int k = more - 1; k >= 0; --k) s.push_back(static_cast<char>(0x80u | (code >> (6 * k) & 0x3Fu)));
    }
    return s;
}

}  // namespace volund::detail
