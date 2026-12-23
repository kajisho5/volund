// 検査を試すための見本が、みんなで使う設定。形は、道具が volund.toml から作るヘッダーと同じ
#pragma once
#include <volund/volund.hpp>
#ifndef SIDECHAIN
#define SIDECHAIN false
#endif
#ifndef SIZE_NUMBER
#define SIZE_NUMBER 5
#endif
#ifndef PARAMS
#define PARAMS 6
#endif

enum class Shape { Soft, Hard };

#if PARAMS > 1
struct Params : volund::detail::ParamSetOf<3> {
    volund::Level drive{*this, 0};
    volund::Range size{*this, 1};
    volund::Choice<Shape> shape{*this, 2};
};
#else
struct Params : volund::detail::ParamSetOf<0> {};
#endif

namespace volund_gen {
using namespace volund::detail;
inline constexpr char className[] = "Sample";
inline constexpr const char* off_on[] = {"Off", "On"};
inline constexpr const char* shapes[] = {"Soft", "Hard"};
inline constexpr const char* features[] = {"audio-effect", "stereo", "mono", nullptr};
inline constexpr ParamInfo params[] = {
    {1, "volund.bypass", "Bypass", "", "", 0, 1, 0, 1, 0.0f, Curve::Step, true, false, nullptr, nullptr, off_on, 2, -1},
    {2, "volund.mix", "Mix", "", "%", 0, 100, 100, 1, 20.0f, Curve::Lin, true, false, nullptr, nullptr, nullptr, 0, -1},
    {3, "volund.output", "Output", "", "dB", -24, 24, 0, 1, 20.0f, Curve::Lin, true, false, nullptr, nullptr, nullptr, 0, -1},
    {4, "drive", "Drive", "", "dB", -12, 12, 0, 1, 20.0f, Curve::Lin, true, false, nullptr, nullptr, nullptr, 0, 0},
    {SIZE_NUMBER, "size", "Size", "", "ms", 1, 20, 10, 1, 20.0f, Curve::Log, false, true, nullptr, nullptr, nullptr, 0, 1},
    {6, "shape", "Shape", "", "", 0, 1, 0, 1, 0.0f, Curve::Step, true, false, nullptr, nullptr, shapes, 2, 2},
};
inline constexpr PluginInfo plugin{
    "com.example.temper", "Temper Test", "0.1.0", "test", "Example Audio", "", features, "Fx", "aufx", "TmTs", "Exmp", "Example Audio",
    {0x1c, 0x2a, 0x9d, 0x8f, 0x7e, 0x9b, 0x55, 0x4c, 0xa3, 0xd0, 0xe6, 0xb1, 0xf4, 0x72, 0x0c, 0x9e},
    params, PARAMS, nullptr, 0, true, true, SIDECHAIN, false};
}  // namespace volund_gen
