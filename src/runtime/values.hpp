// ホスト値（連続は 0〜1、段階は 0 からの順番）と、人が読む値・文字のあいだの変換（docs/spec.md 5 章）
#pragma once
#include "volund/volund.hpp"
#include <cstddef>

namespace volund::detail {

double hostMax(const ParamInfo& info);                  // ホスト値の上限
double cleanHost(const ParamInfo& info, double x);      // 有限でなければ既定値、範囲の外なら端
double tidyHost(const ParamInfo& info, double x);       // 音と保存に使う値。人が読む値に直して戻しても、同じ数になる
double toPlain(const ParamInfo& info, double x);
double toHost(const ParamInfo& info, double plain);
double defaultHost(const ParamInfo& info);
bool isBypass(const ParamInfo& info);
double plainToGain(const ParamInfo& info, double plain);  // fader の Off は 0

// 表示の文字。書いた長さを返す（終わりの 0 は数えない）
std::size_t formatValue(const ParamInfo& info, double x, char* out, std::size_t capacity);
// 文字をホスト値に戻す。読めなければ false。全角の数字と英字も読む
bool parseValue(const ParamInfo& info, const char* text, double& x);

}  // namespace volund::detail
