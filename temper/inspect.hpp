// 検査（S12・S16〜S18）だけが使う、VOLUND の製品の中を見る口。形は src/runtime/inspect.rs と同じ
#pragma once
#include <cstddef>
#include <cstdint>

namespace temper {

inline constexpr char kInspector[] = "volund.inspector";  // CLAP では拡張の名前、VST3 では 16 バイトの番号
static_assert(sizeof kInspector == 17);

struct Inspector {
    void* self;
    // 次に始めるときから、記憶を必ず使う。1 格子の間に、pace 格子ぶんまで計算し直す。0 なら使わない
    void (*force)(void* self, int pace);
    double (*memory)(void* self);        // 製品の memory()（秒）
    std::int64_t (*spared)(void* self);  // 始めてから、計算せずに返した格子の数。記憶を使っていなければ −1
    void (*trouble)(void* self, char* to, std::size_t size);  // いちばん新しい panic の、場所と理由。なければ空
};

}  // namespace temper
