# 土台（音の処理と、形式ごとの口）のアーカイブを lib/ に作る。volund.cmake が呼ぶ。parts に、作るものの名前が入る
cmake_minimum_required(VERSION 3.21)
include("${CMAKE_CURRENT_LIST_DIR}/../volund.cmake")
project(volund_kit LANGUAGES CXX)

set(volund "${CMAKE_CURRENT_SOURCE_DIR}/../..")
set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY_RELEASE "${CMAKE_BINARY_DIR}/lib")

_volund_literal(here "${volund}")
file(GLOB runtime "${here}/src/runtime/*.cpp")
set(clap "${volund}/src/formats/clap.cpp")
set(vst3 "${volund}/src/formats/vst3.cpp")
if("au" IN_LIST parts)
  include(au/sources.cmake)
endif()

foreach(part IN LISTS parts)
  add_library(${part} STATIC ${${part}})
  _volund_compile_options(${part})
  target_include_directories(${part} PRIVATE "${volund}/include" "${volund}/src"
    "${volund}/third_party/clap/include" "${volund}/third_party/clap-wrapper/include")
  target_include_directories(${part} SYSTEM PRIVATE "${volund}/third_party/vst3")
endforeach()

if("au" IN_LIST parts)
  target_include_directories(au PRIVATE au "${wrapper}/include" "${wrapper}/src" "${wrapper}/libs/fmt" "${sdk}/include")
  target_compile_definitions(au PRIVATE MAC=1 MACOS_USE_STD_FILESYSTEM CLAP_WRAPPER_VERSION="0.16.0"
    STATICALLY_LINKED_CLAP_ENTRY=1)  # 変換する CLAP は、同じバイナリの中にある
endif()
