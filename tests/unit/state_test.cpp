// 保存の形式と読み込み（docs/spec.md 9 章）
#include "lab.hpp"
#include "runtime/values.hpp"
#include <cstring>

using namespace lab;

namespace {

// ---- 仕様だけを見て書いた、保存の組み立て -----------------------------------

std::string number(std::uint64_t v, int bytes) {
    std::string s;
    for (int i = 0; i < bytes; ++i) s.push_back(static_cast<char>(v >> (8 * i)));
    return s;
}
std::uint64_t numberAt(const std::string& s, std::size_t at, int bytes) {
    std::uint64_t v = 0;
    for (int i = 0; i < bytes; ++i) v |= static_cast<std::uint64_t>(static_cast<unsigned char>(s.at(at + static_cast<std::size_t>(i)))) << (8 * i);
    return v;
}
std::uint32_t crc(const std::string& s) {
    std::uint32_t c = 0xFFFFFFFFu;
    for (char byte : s) {
        c ^= static_cast<unsigned char>(byte);
        for (int k = 0; k < 8; ++k) c = c >> 1 ^ (0xEDB88320u & (0u - (c & 1u)));
    }
    return ~c;
}
// size は、嘘の長さを書くときだけ渡す
std::string chunk(const std::string& type, const std::string& body, std::uint64_t size) {
    const std::string head = type + number(size, 4);
    return head + number(crc(head + body), 4) + body;
}
std::string chunk(const std::string& type, const std::string& body) { return chunk(type, body, body.size()); }
std::string file(const std::string& chunks, int format = 1) {
    return "VOLUND" + number(static_cast<std::uint64_t>(format), 2) + number(chunks.size(), 4) + chunks;
}
using Pairs = std::vector<std::pair<std::uint32_t, double>>;
std::string body(const Pairs& values) {
    std::string s = number(values.size(), 4);
    for (const auto& [n, plain] : values) {
        std::uint64_t bits = 0;
        std::memcpy(&bits, &plain, sizeof bits);
        s += number(n, 4) + number(bits, 8);
    }
    return s;
}
std::string parm(const Pairs& values) { return chunk("PARM", body(values)); }

const Pairs kValues = {{kBypass, 1}, {kMix, 25}, {kOutput, -6}, {kAuto, 1}, {kDelta, 1}, {kGain, -12.5}, {kLevel, 0.75}, {kMode, 2}, {kSize, 1}};

double plainOf(const Rig& rig, std::uint32_t param) { return toPlain(kInfo.params[param - 1], rig.value(param)); }
bool has(const Rig& rig, const Pairs& values) {
    return std::all_of(values.begin(), values.end(), [&](const auto& v) { return std::fabs(plainOf(rig, v.first) - v.second) < 1e-9; });
}

// 設定を決めてあるプラグイン
struct Picky {
    Rig rig{{{0, kGain, 0.3}, {0, kLevel, 0.6}, {0, kMode, 1}}};
    const std::string before = rig.save();

    // 読み込みを断り、設定が 1 つも変わらないか
    bool refuses(const std::string& data) {
        const bool refused = !rig.load(data) && rig.save() == before;
        if (!refused) REQUIRE(rig.load(before));
        return refused;
    }
};

}  // namespace

TEST_CASE("保存：書いたものは、仕様のとおりの並び") {
    REQUIRE(crc("123456789") == 0xCBF43926u);
    use<Gain>();
    Rig rig;
    REQUIRE(rig.load(file(parm(kValues))));
    const std::string saved = rig.save();
    REQUIRE(saved.substr(0, 8) == "VOLUND" + number(1, 2));
    CHECK(numberAt(saved, 8, 4) == saved.size() - 12);

    std::string types;
    for (std::size_t at = 12; at < saved.size();) {
        const std::string type = saved.substr(at, 4), inside = saved.substr(at + 12, numberAt(saved, at + 4, 4));
        CHECK(saved.substr(at, 12 + inside.size()) == chunk(type, inside));
        if (type == "PARM") CHECK(inside == body(kValues));
        if (type == "INFO") CHECK(inside == std::string("com.example.unit\0" "1.2.3\0", 23));
        types += type;
        at += 12 + inside.size();
    }
    CHECK(types == "INFOPARM");
}

TEST_CASE("保存：往復で値が変わらず、何度くり返してもずれない") {
    use<Gain>();
    Dice dice(51);
    for (int k = 0; k < 200; ++k) {
        std::vector<Event> settings;
        for (std::uint32_t param = kBypass; param <= kSize; ++param) {
            const int steps = kInfo.params[param - 1].stepCount;
            settings.push_back({0, param, steps > 0 ? dice.below(steps) : dice.unit()});
        }
        const Rig from(settings);
        const std::string saved = from.save();
        Rig to;
        REQUIRE(to.load(saved));
        for (int again = 0; again < 100; ++again) REQUIRE(to.load(to.save()));
        for (const Event& s : settings) CHECK(std::fabs(to.value(s.param) - s.value) < 1e-12);
    }
}

TEST_CASE("保存：途中で切れたものは、どの長さでも断る") {
    use<Gain>();
    Picky picky;
    const std::string saved = Rig().save();
    std::size_t taken = 0;
    for (std::size_t n = 0; n < saved.size(); ++n) taken += !picky.refuses(saved.substr(0, n));
    CHECK(taken == 0);
    CHECK(picky.rig.load(saved));
}

TEST_CASE("保存：1 ビットでも壊れたものは断る") {
    use<Gain>();
    Picky picky;
    const std::string saved = Rig().save();
    std::string inType, elsewhere;
    for (std::size_t at = 0; at < saved.size(); ++at)
        for (int bit = 0; bit < 8; ++bit) {
            std::string broken = saved;
            broken[at] = static_cast<char>(broken[at] ^ (1 << bit));
            if (picky.refuses(broken)) continue;
            std::string& where = at >= 12 && at < 16 ? inType : elsewhere;
            if (where.size() < 100) where += std::to_string(at) + "." + std::to_string(bit) + " ";
        }
    CHECK(elsewhere == "");
    CHECK(inType == "");  // 1 つ目の塊（INFO）の、種類の名前
}

TEST_CASE("保存：でたらめなものは断る") {
    use<Gain>();
    Picky picky;
    Dice dice(52);
    const auto junk = [&](int n) {
        std::string s;
        for (int i = 0; i < n; ++i) s.push_back(static_cast<char>(dice.below(256)));
        return s;
    };
    int taken = 0;
    for (int k = 0; k < 3000; ++k) {
        const std::string some = junk(dice.below(200));
        taken += !picky.refuses(some);
        taken += !picky.refuses(file(some));
        taken += !picky.refuses(file(chunk("PARM", some.size() % 12 == 4 ? some + "x" : some)));
        taken += !picky.refuses(file(parm(kValues) + junk(1 + dice.below(40))));
    }
    CHECK(taken == 0);
}

TEST_CASE("保存：大きさの数字が嘘のものは断る") {
    use<Gain>();
    Picky picky;
    const std::string good = parm(kValues), inside = body(kValues);
    const auto head = [](std::uint64_t size) { return "VOLUND" + number(1, 2) + number(size, 4); };
    for (std::uint64_t size : {std::uint64_t{0}, std::uint64_t{1}, std::uint64_t{11}, good.size() - 1, good.size() + 1, std::uint64_t{64u << 20}, std::uint64_t{0xFFFFFFFFu}}) {
        CAPTURE(size);
        CHECK(picky.refuses(head(size) + good));
    }
    std::size_t used = 0;
    CHECK_FALSE(picky.rig.load(head((64u << 20) - 11) + good, SIZE_MAX, &used));
    CHECK(used == 12);  // 上限の 64 MB を超えると言うものは、中身を読まない
    for (std::uint64_t size : {std::uint64_t{0}, inside.size() - 12, inside.size() + 1, std::uint64_t{0xFFFFFFFFu}}) {
        CAPTURE(size);
        CHECK(picky.refuses(file(chunk("PARM", inside, size))));
    }
    for (std::uint64_t count : {std::uint64_t{0}, kValues.size() - 1, kValues.size() + 1, std::uint64_t{0xFFFFFFFFu}, std::uint64_t{0x15555555u + kValues.size()}}) {
        CAPTURE(count);
        CHECK(picky.refuses(file(chunk("PARM", number(count, 4) + inside.substr(4)))));
    }
    for (std::size_t extra = 1; extra < 12; ++extra) CHECK(picky.refuses(file(chunk("PARM", inside + std::string(extra, 'x')))));
}

TEST_CASE("保存：知らない塊と知らない番号は読み飛ばし、足りない番号は既定値になる") {
    use<Gain>();
    Rig rig;
    CHECK(rig.load(file(chunk("WHAT", "中身") + parm(kValues) + chunk("LAST", ""))));
    CHECK(has(rig, kValues));

    Pairs more = kValues;
    more.insert(more.begin(), {{0, 1}, {10, 2}, {4000000000u, 3}});
    std::reverse(more.begin(), more.end());
    Rig other;
    CHECK(other.load(file(parm(more))));
    CHECK(has(other, kValues));

    CHECK(other.load(file(parm({{kGain, 6}}))));
    CHECK(has(other, {{kBypass, 0}, {kMix, 100}, {kOutput, 0}, {kAuto, 0}, {kDelta, 0}, {kGain, 6}, {kLevel, 0}, {kMode, 0}, {kSize, 0}}));
}

TEST_CASE("保存：形は正しくても値が変なら、有限でない数は既定値、範囲の外は端になる") {
    use<Gain>();
    Rig rig;
    CHECK(rig.load(file(parm({{kMix, std::nan("")}, {kOutput, -kEndless}, {kGain, 1e300}, {kLevel, -5}, {kMode, 99}, {kSize, -1}}))));
    CHECK(has(rig, {{kMix, 100}, {kOutput, 0}, {kGain, 12}, {kLevel, 0}, {kMode, 2}, {kSize, 0}}));
}

TEST_CASE("保存：新しい形式のバージョンは断る") {
    use<Gain>();
    Picky picky;
    for (int format : {0, 2, 256, 65535}) CHECK(picky.refuses(file(parm(kValues), format)));
}

TEST_CASE("保存：後ろに別のデータが続いても、自分の分だけを読む。少しずつ渡されてもよい") {
    use<Gain>();
    Rig rig;
    REQUIRE(rig.load(file(parm(kValues))));
    const std::string saved = rig.save();
    for (std::size_t step : {std::size_t{1}, std::size_t{5}, std::size_t{13}, SIZE_MAX}) {
        CHECK(rig.save(step) == saved);
        Rig other;
        std::size_t used = 0;
        CHECK(other.load(saved + saved + "別のデータ", step, &used));
        CHECK(used == saved.size());
        CHECK(other.save() == saved);
    }
}
