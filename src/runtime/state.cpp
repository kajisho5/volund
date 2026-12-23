#include "runtime/state.hpp"
#include "runtime/values.hpp"
#include <array>
#include <cmath>
#include <cstring>

namespace volund::detail {

namespace {

constexpr std::size_t kChunkHead = 12;
constexpr std::uint16_t kFormat = 1;

// before には、前の部分までの結果を渡す
std::uint32_t crc32(const unsigned char* data, std::size_t size, std::uint32_t before = 0) {
    static const auto table = [] {
        std::array<std::uint32_t, 256> t{};
        for (std::uint32_t i = 0; i < 256; ++i) {
            std::uint32_t c = i;
            for (int k = 0; k < 8; ++k) c = (c & 1u) != 0 ? 0xEDB88320u ^ (c >> 1) : c >> 1;
            t[i] = c;
        }
        return t;
    }();
    std::uint32_t c = ~before;
    for (std::size_t i = 0; i < size; ++i) c = table[(c ^ data[i]) & 0xFFu] ^ (c >> 8);
    return ~c;
}

void put(std::vector<unsigned char>& out, std::uint64_t value, int bytes) {
    for (int i = 0; i < bytes; ++i) out.push_back(static_cast<unsigned char>(value >> (8 * i)));
}
std::uint64_t get(const unsigned char* at, int bytes) {
    std::uint64_t v = 0;
    for (int i = 0; i < bytes; ++i) v |= static_cast<std::uint64_t>(at[i]) << (8 * i);
    return v;
}
void chunk(std::vector<unsigned char>& out, const char* type, const std::vector<unsigned char>& body) {
    out.insert(out.end(), type, type + 4);
    put(out, body.size(), 4);
    put(out, crc32(body.data(), body.size(), crc32(out.data() + out.size() - 8, 8)), 4);  // 種類と長さも確かめる
    out.insert(out.end(), body.begin(), body.end());
}

}  // namespace

std::size_t stateSize(const unsigned char* head) {
    if (std::memcmp(head, "VOLUND", 6) != 0 || get(head + 6, 2) != kFormat) return 0;
    return kStateHead + static_cast<std::size_t>(get(head + 8, 4));
}

// 保存する、人が読む値。読み込むと同じホスト値に戻る数のうち、端数のないものを選ぶ（-12.500000000016 でなく -12.5）
static double savedPlain(const ParamInfo& info, double hostValue) {
    const double x = tidyHost(info, hostValue), plain = toPlain(info, x);
    if (plain == 0.0) return plain;
    const double scale = std::pow(10.0, 12.0 - std::ceil(std::log10(std::fabs(plain))));  // 12 桁
    const double round = std::round(plain * scale) / scale;
    return toHost(info, round) == x ? round : plain;
}

std::vector<unsigned char> saveState(const PluginInfo& info, const double* hostValues) {
    std::vector<unsigned char> chunks, about, params;
    for (const char* text : {info.id, info.version}) about.insert(about.end(), text, text + std::strlen(text) + 1);
    chunk(chunks, "INFO", about);

    put(params, static_cast<std::uint64_t>(info.paramCount), 4);
    for (int i = 0; i < info.paramCount; ++i) {
        put(params, info.params[i].n, 4);
        const double plain = savedPlain(info.params[i], hostValues[i]);
        std::uint64_t bits = 0;
        std::memcpy(&bits, &plain, sizeof bits);
        put(params, bits, 8);
    }
    chunk(chunks, "PARM", params);

    std::vector<unsigned char> out;
    out.reserve(kStateHead + chunks.size());
    const char* mark = "VOLUND";
    out.insert(out.end(), mark, mark + 6);
    put(out, kFormat, 2);
    put(out, chunks.size(), 4);
    out.insert(out.end(), chunks.begin(), chunks.end());
    return out;
}

bool loadState(const PluginInfo& info, const unsigned char* data, std::size_t size, double* hostValues) {
    if (size < kStateHead || stateSize(data) != size) return false;

    std::vector<double> values(static_cast<std::size_t>(info.paramCount));
    for (int i = 0; i < info.paramCount; ++i) values[static_cast<std::size_t>(i)] = defaultHost(info.params[i]);

    bool found = false;
    for (std::size_t at = kStateHead; at < size;) {
        if (size - at < kChunkHead) return false;
        const std::size_t bytes = get(data + at + 4, 4);
        const unsigned char* body = data + at + kChunkHead;
        if (bytes > size - at - kChunkHead || crc32(body, bytes, crc32(data + at, 8)) != get(data + at + 8, 4)) return false;
        // ほかの製品の保存データは読まない
        if (std::memcmp(data + at, "INFO", 4) == 0 && (bytes <= std::strlen(info.id) || std::memcmp(body, info.id, std::strlen(info.id) + 1) != 0)) return false;
        if (std::memcmp(data + at, "PARM", 4) == 0) {
            if (bytes < 4 || (bytes - 4) / 12 != get(body, 4) || (bytes - 4) % 12 != 0) return false;
            found = true;
            for (const unsigned char* p = body + 4; p < body + bytes; p += 12) {
                const std::uint64_t bits = get(p + 4, 8);
                double plain = 0.0;
                std::memcpy(&plain, &bits, sizeof plain);
                for (int i = 0; i < info.paramCount; ++i)
                    if (info.params[i].n == get(p, 4)) values[static_cast<std::size_t>(i)] = toHost(info.params[i], plain);
            }
        }
        at += kChunkHead + bytes;
    }
    if (!found) return false;
    for (int i = 0; i < info.paramCount; ++i) hostValues[i] = values[static_cast<std::size_t>(i)];
    return true;
}

}  // namespace volund::detail
