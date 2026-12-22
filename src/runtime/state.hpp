// 保存の形式（docs/spec.md 9 章）
#pragma once
#include "volund/volund.hpp"
#include <vector>

namespace volund::detail {

inline constexpr std::size_t kStateHead = 12;
inline constexpr std::size_t kStateLimit = 64u << 20;

// 頭の 12 バイトから、全部の長さを返す。VOLUND の保存でなければ 0
std::size_t stateSize(const unsigned char* head);

// read(場所, 長さ) は読めた長さを返す。終わりは 0、失敗は負。
// 自分の分だけを読むので、ホストが後ろに別のデータを続けていてもよい。だめなら空を返す
template <class Read>
std::vector<unsigned char> readState(Read read) {
    std::vector<unsigned char> data(kStateHead);
    for (std::size_t have = 0; have < data.size();) {
        const long long n = read(data.data() + have, data.size() - have);
        if (n <= 0 || static_cast<unsigned long long>(n) > data.size() - have) return {};
        have += static_cast<std::size_t>(n);
        if (have != kStateHead) continue;
        const std::size_t whole = stateSize(data.data());
        if (whole <= kStateHead || whole > kStateLimit) return {};
        data.resize(whole);
    }
    return data;
}

std::vector<unsigned char> saveState(const PluginInfo& info, const double* hostValues);
// 全部を確かめてから hostValues に書く。だめなら何も変えずに false
bool loadState(const PluginInfo& info, const unsigned char* data, std::size_t size, double* hostValues);

}  // namespace volund::detail
