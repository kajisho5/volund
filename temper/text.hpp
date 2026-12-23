// 表示の言葉
#pragma once
#include <string>

namespace temper {

void speakEnglish(bool on);

// 選ばれている言葉のほうを、printf と同じ書き方で組み立てる。ja と en には、同じ順の値を入れる
#if defined(__GNUC__)
__attribute__((format(printf, 1, 3), format(printf, 2, 3)))
#endif
std::string say(const char* ja, const char* en, ...);

std::string pick(const char* ja, const char* en);
std::string count(double n);  // 3 桁ごとに区切った整数

}  // namespace temper
