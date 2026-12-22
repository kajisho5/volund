// VOLUND の中から、API の非公開の部分に触る入口。製品のコードからは使わない
#pragma once
#include "volund/volund.hpp"
#include <cstdlib>
#include <cstring>
#include <new>
#include <vector>

namespace volund::detail {

// 音の記憶の置き場。calloc の大きな領域は、触るまで OS がメモリを割り当てない
class Arena {
public:
    struct Piece {
        void* raw;
        unsigned char* at;
        std::size_t bytes;
    };
    Arena() = default;
    Arena(const Arena&) = delete;
    Arena& operator=(const Arena&) = delete;
    ~Arena() { clear(); }

    void* take(std::size_t count, std::size_t size) {
        const std::size_t bytes = count * size;
        void* raw = count <= (SIZE_MAX - 64) / size ? std::calloc(bytes + 64, 1) : nullptr;
        if (raw == nullptr) throw std::bad_alloc();
        const auto address = reinterpret_cast<std::uintptr_t>(raw);
        auto* at = static_cast<unsigned char*>(raw) + (64 - address % 64) % 64;
        pieces_.push_back({raw, at, bytes});
        return at;
    }
    void clear() {
        for (const Piece& p : pieces_) std::free(p.raw);
        pieces_.clear();
    }
    const std::vector<Piece>& pieces() const { return pieces_; }

private:
    std::vector<Piece> pieces_;
};

struct Access {
    static ParamSet& params(EffectBase& fx) { return fx.params(); }
    static void rate(EffectBase& fx, float value) { fx.rate_ = value; }
    static Transport& transport(EffectBase& fx) { return fx.transport_; }
    static bool asked(const EffectBase& fx) { return fx.asked_; }
    static void arena(Setup& setup, Arena& arena) { setup.arena_ = &arena; }
    static ParamBase* slot(ParamSet& set, int i) { return set.slots_[i]; }
    static int count(const ParamSet& set) { return set.count_; }
    static bool takeRequests(ParamSet& set) {
        const bool r = set.requested_;
        set.requested_ = false;
        return r;
    }

    static const ParamInfo*& info(ParamBase& p) { return p.info_; }
    static double& x(ParamBase& p) { return p.x_; }
    static double& goal(ParamBase& p) { return p.goal_; }
    static double& plain(ParamBase& p) { return p.plain_; }
    static double& end(ParamBase& p) { return p.end_; }
    static double request(const ParamBase& p) { return p.request_; }
    static bool& requested(ParamBase& p) { return p.requested_; }
    static bool& changed(ParamBase& p) { return p.changed_; }
    static std::int32_t& index(ParamBase& p) { return p.index_; }
    static std::int32_t& offset(ParamBase& p) { return p.offset_; }
    static bool ranged(const ParamBase& p) { return p.line_ != nullptr; }       // 連続する値か
    static bool leveled(const ParamBase& p) { return p.gainLine_ != nullptr; }  // 単位が dB か
    static float now(const ParamBase& p) { return asFloat(p.line_[0]); }
    static bool flat(const ParamBase& p) { return p.flat_; }
    static void line(ParamBase& p, double from, double to) {
        p.flat_ = from == to;
        fill(p.line_, from, to);
    }
    static void gainLine(ParamBase& p, double from, double to) { fill(p.gainLine_, from, to); }

private:
    static void fill(std::uint32_t* line, double from, double to) {
        const float start = static_cast<float>(from), step = static_cast<float>((to - from) / kGrid);
        for (int i = 0; i < kGrid; ++i) line[i] = asBits(start + step * static_cast<float>(i));
    }
};

}  // namespace volund::detail
