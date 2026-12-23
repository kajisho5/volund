// clap-wrapper の wrapasauv2.cpp が読む、AU の入口。名前は向こうが決めている
#pragma once
#include "detail/auv2/auv2_base_classes.h"

struct VolundAU : free_audio::auv2_wrapper::WrapAsAUV2 {
    explicit VolundAU(AudioComponentInstance ci) : WrapAsAUV2(AUV2_Type::aufx_effect, "", "", 0, ci) {}
};
AUSDK_COMPONENT_ENTRY(ausdk::AUMusicDeviceFactory, VolundAU)  // VolundAUFactory ができる

// 画面はまだない
bool fillAudioUnitCocoaView(AudioUnitCocoaViewInfo*, std::shared_ptr<Clap::Plugin>) { return false; }
