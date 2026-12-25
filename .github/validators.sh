#!/bin/bash
# Builds the official CLAP and VST3 validators from their published source and puts them in ~/validators
set -euo pipefail
to=$HOME/validators work=${RUNNER_TEMP:-/tmp}/validators
mkdir -p "$to" "$work"
cd "$work"
exe=; [ "${RUNNER_OS:-}" = Windows ] && exe=.exe

cargo install --git https://github.com/free-audio/clap-validator --tag "$CLAP_VALIDATOR" --locked --root clap
cp "clap/bin/clap-validator$exe" "$to/"

git clone --quiet --depth 1 --branch "$VST3_SDK" https://github.com/steinbergmedia/vst3sdk
git -C vst3sdk submodule --quiet update --init --depth 1 base cmake pluginterfaces public.sdk
rm -rf vst3sdk/public.sdk/samples/vst-hosting/{editorhost,audiohost,inspectorapp} # these open windows; the checks do not need them
cmake -S vst3sdk -B vst3 -DCMAKE_BUILD_TYPE=Release -DSMTG_ENABLE_VSTGUI_SUPPORT=OFF -DSMTG_ENABLE_VST3_PLUGIN_EXAMPLES=OFF -DSMTG_RUN_VST_VALIDATOR=OFF -DSMTG_CREATE_PLUGIN_LINK=OFF
cmake --build vst3 --config Release --target validator --parallel
cp "$(find vst3 -type f -name "validator$exe" | head -1)" "$to/vst3-validator$exe"
