# 音の土台の単体テスト
#   cmake -S tests/unit -B build/tests && cmake --build build/tests -j2 && build/tests/volund-unit
#   -DVOLUND_SANITIZE=address（未定義の動作も見る）か thread で、検査つきのビルドになる
cmake_minimum_required(VERSION 3.21)
project(volund_unit LANGUAGES CXX)

set(VOLUND_SANITIZE "" CACHE STRING "address か thread")
if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
  set(CMAKE_BUILD_TYPE Release)
endif()
find_package(Threads REQUIRED)

set(ROOT ${CMAKE_CURRENT_SOURCE_DIR}/../..)
file(GLOB SOURCES CONFIGURE_DEPENDS *.cpp ${ROOT}/src/runtime/*.cpp ${ROOT}/src/formats/*.cpp)
add_executable(volund-unit ${SOURCES})
set_target_properties(volund-unit PROPERTIES CXX_STANDARD 17 CXX_STANDARD_REQUIRED ON CXX_EXTENSIONS OFF)
target_link_libraries(volund-unit PRIVATE Threads::Threads)
target_include_directories(volund-unit PRIVATE ${ROOT}/include ${ROOT}/src)
target_include_directories(volund-unit SYSTEM PRIVATE ${ROOT}/third_party/clap/include ${ROOT}/third_party/clap-wrapper/include
                                                      ${ROOT}/third_party/vst3 ${ROOT}/third_party/doctest)
if(MSVC)
  target_compile_options(volund-unit PRIVATE /W4 /utf-8)
else()
  target_compile_options(volund-unit PRIVATE -Wall -Wextra -fno-math-errno)
endif()

if(VOLUND_SANITIZE STREQUAL "address")
  set(CHECKS -g -fsanitize=address,undefined -fno-sanitize-recover=all)
elseif(VOLUND_SANITIZE STREQUAL "thread")
  set(CHECKS -g -fsanitize=thread)
elseif(VOLUND_SANITIZE)
  message(FATAL_ERROR "VOLUND_SANITIZE は address か thread：${VOLUND_SANITIZE}")
endif()
target_compile_options(volund-unit PRIVATE ${CHECKS})
target_link_options(volund-unit PRIVATE ${CHECKS})

enable_testing()
add_test(NAME unit COMMAND volund-unit)
