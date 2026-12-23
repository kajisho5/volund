// プラグインを呼んでいる間の見張り：音声スレッドの関数の中でのメモリの確保と、いつまでも終わらない呼び出し
#pragma once
#include <cstdint>

namespace temper {

// プラグインの関数を 1 回呼ぶ間だけ置く
class Call {
public:
    explicit Call(bool audio = false);
    ~Call();
    Call(const Call&) = delete;
    Call& operator=(const Call&) = delete;
};

double stuckSeconds();  // 今の呼び出しが始まってからの秒数。どのスレッドからでも聞ける

struct Heap {
    std::uint64_t taken = 0, freed = 0;  // Call(true) の間の回数
    std::int64_t live = 0;               // 今使っているバイト数（どこで確保したものも）
};
bool heapIsWatched();  // この OS で数えられるか
Heap heap();

std::uint64_t threadTime();  // このスレッドが CPU を使った量。単位は OS ごとに違うので、比だけに使う

}  // namespace temper
