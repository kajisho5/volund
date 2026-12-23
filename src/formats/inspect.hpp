// 検査の道具が、VST3 の製品から runtime/inspect.hpp の口をもらうときの形
#pragma once
#include "runtime/inspect.hpp"
#include <pluginterfaces/base/funknown.h>

namespace volund::detail {

struct IInspect : Steinberg::FUnknown {  // 番号は kInspector
    virtual const Inspector* PLUGIN_API inspector() = 0;
};

}  // namespace volund::detail
