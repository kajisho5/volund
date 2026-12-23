// 検査（volund temper の S12・S16〜S18）だけが使う口。ホストはこの名前を知らないので、製品の動きは変わらない
#pragma once
#include <cstdint>

namespace volund::detail {

// CLAP では拡張の名前、VST3 では 16 バイトの番号として使う。形を変えるときは、16 文字のまま別の名前にする
inline constexpr char kInspector[] = "volund.inspector";
static_assert(sizeof kInspector == 17);

struct Inspector {
    void* self;
    // 次に始めるときから、記憶を必ず使う。1 格子の間に、pace 格子ぶんまで計算し直す。0 なら使わない
    void (*force)(void* self, int pace);
    double (*memory)(void* self);         // 製品の memory()（秒）
    std::int64_t (*spared)(void* self);   // 始めてから、計算せずに返した格子の数。記憶を使っていなければ −1
    // 次に始めるときから、使わないチャンネル（モノのときの 2 つ目）の入力に NaN を入れておく。読む製品は、音が消えるので分かる
    void (*expose)(void* self, bool on);
};

}  // namespace volund::detail
