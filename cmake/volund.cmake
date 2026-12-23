# VOLUND のプラグインを作る。製品の CMakeLists.txt は、これだけでよい：
#
#   cmake_minimum_required(VERSION 3.21)
#   include("${VOLUND_DIR}/cmake/volund.cmake")  # project() より前に書く。macOS の対象は project() で決まるため
#   project(first_blade LANGUAGES CXX)
#   volund_add_plugin()
#
# VOLUND_DIR は VOLUND のフォルダ。volund forge は自分で渡す。IDE で開くときは -DVOLUND_DIR=… を付ける。

if(APPLE)
  set(CMAKE_OSX_ARCHITECTURES "arm64;x86_64" CACHE STRING "対象の CPU")
  set(CMAKE_OSX_DEPLOYMENT_TARGET 11.0 CACHE STRING "動かす macOS の下限")
endif()

# 製品の src/ の C++ と土台から、形式ごとのプラグインを作る
function(volund_add_plugin)
  cmake_path(GET CMAKE_CURRENT_FUNCTION_LIST_DIR PARENT_PATH volund)

  if(NOT VOLUND_GEN)  # IDE で開いたとき。forge は、ヘッダーを作ってから、その場所を渡してくる
    find_package(Python3 3.11 REQUIRED COMPONENTS Interpreter)
    set(tool "${CMAKE_COMMAND}" -E env "PYTHONPATH=${volund}/tool" "${Python3_EXECUTABLE}" -m volund.forge)
    set(VOLUND_GEN "${CMAKE_CURRENT_BINARY_DIR}/gen")
    execute_process(COMMAND ${tool} prepare "${CMAKE_CURRENT_SOURCE_DIR}" "${VOLUND_GEN}" RESULT_VARIABLE failed)
    if(failed)
      message(FATAL_ERROR "volund.toml からヘッダーを作れなかった")
    endif()
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS
      volund.toml volund.lock "${VOLUND_GEN}/volund.gen.hpp")
  endif()
  include("${VOLUND_GEN}/formats.cmake")  # VOLUND_FORMATS に、この OS で作る形式が入る

  file(GLOB_RECURSE sources CONFIGURE_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/src/*.cpp")
  if(NOT sources)
    message(FATAL_ERROR "src/ に C++ のファイル（.cpp）がない")
  endif()
  add_library(plugin OBJECT ${sources})
  _volund_compile_options(plugin)
  target_include_directories(plugin PRIVATE "${volund}/include" "${VOLUND_GEN}")

  find_package(Threads REQUIRED)  # 土台には、覚える場所を裏で用意するスレッドがある
  _volund_kit(kit)
  list(APPEND kit_au ${kit_clap} "-framework AppKit" "-framework AudioToolbox" "-framework CoreMIDI" "-framework Foundation")
  foreach(format IN LISTS VOLUND_FORMATS)
    set(target plugin_${format})
    add_library(${target} MODULE)
    set_target_properties(${target} PROPERTIES
      LINKER_LANGUAGE CXX PREFIX "" OUTPUT_NAME ${format} MSVC_RUNTIME_LIBRARY MultiThreaded)
    target_link_libraries(${target} PRIVATE plugin ${kit_${format}} ${kit_runtime} Threads::Threads)
    _volund_link_options(${target} ${format})
    if(tool)
      add_custom_command(TARGET ${target} POST_BUILD VERBATIM COMMAND ${tool} place
        "${CMAKE_CURRENT_SOURCE_DIR}" ${format} "$<TARGET_FILE:${target}>" "$<TARGET_FILE_DIR:${target}>")
    endif()
  endforeach()
endfunction()

# 土台と製品で同じ、コンパイルの指定
function(_volund_compile_options target)
  set_target_properties(${target} PROPERTIES
    CXX_STANDARD 17
    CXX_STANDARD_REQUIRED ON
    CXX_EXTENSIONS OFF
    CXX_VISIBILITY_PRESET hidden
    VISIBILITY_INLINES_HIDDEN ON
    POSITION_INDEPENDENT_CODE ON
    MSVC_RUNTIME_LIBRARY MultiThreaded)  # 土台は 1 種類だけ作る。--debug の製品とも混ぜられるように、いつも同じにする
  if(MSVC)
    target_compile_options(${target} PRIVATE /utf-8 /permissive- /Zc:__cplusplus /Gy /Gw)
  else()
    target_compile_options(${target} PRIVATE -ffunction-sections -fdata-sections -fno-math-errno)
  endif()
  if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU")
    target_compile_options(${target} PRIVATE -fno-gnu-unique)  # ないと、ホストがプラグインを外してもメモリに残る
  endif()
endfunction()

# 入口だけを外に見せる。-u と /INCLUDE は、土台のアーカイブから入口を引き出す
function(_volund_link_options target format)
  set(clap clap_entry)
  set(vst3 GetPluginFactory ModuleEntry ModuleExit)
  if(APPLE)
    set(vst3 GetPluginFactory bundleEntry bundleExit)
  endif()
  set(au VolundAUFactory)
  list(GET ${format} 0 entry)
  set(file "${CMAKE_CURRENT_BINARY_DIR}/${format}.exports")

  if(MSVC)  # 外に見せる印（dllexport）は、ソースにある
    target_link_options(${target} PRIVATE "LINKER:/INCLUDE:${entry}")
  elseif(APPLE)
    list(TRANSFORM ${format} REPLACE "(.+)" "_\\1\n")
    list(JOIN ${format} "" names)
    file(CONFIGURE OUTPUT "${file}" CONTENT "${names}" @ONLY)
    target_link_options(${target} PRIVATE "LINKER:-u,_${entry}"
      "SHELL:-Xlinker -exported_symbols_list -Xlinker \"${file}\"" LINKER:-dead_strip "$<$<CONFIG:Release>:LINKER:-x>")
  else()
    list(JOIN ${format} "; " names)
    file(CONFIGURE OUTPUT "${file}" CONTENT "{ global: ${names}; local: *; };\n" @ONLY)
    target_link_options(${target} PRIVATE "LINKER:-u,${entry}" "SHELL:-Xlinker \"--version-script=${file}\""
      LINKER:--gc-sections LINKER:--no-undefined "$<$<CONFIG:Release>:-s>")
  endif()
endfunction()

# 土台（cmake/kit）を用意して、アーカイブの場所を <out>_runtime・<out>_clap などに入れる。
# コンパイラ・フラグ・土台の中身が同じなら、キャッシュにあるものを使う
function(_volund_kit out)
  if(NOT "$ENV{VOLUND_CACHE}" STREQUAL "")
    cmake_path(SET cache "$ENV{VOLUND_CACHE}")
  elseif(WIN32)
    cmake_path(SET cache "$ENV{LOCALAPPDATA}/volund")
  else()
    set(cache "$ENV{HOME}/.cache/volund")
  endif()
  cmake_path(ABSOLUTE_PATH cache NORMALIZE)

  set(parts runtime clap vst3)
  if("au" IN_LIST VOLUND_FORMATS)
    list(APPEND parts au)
  endif()
  separate_arguments(rest NATIVE_COMMAND "${CMAKE_CXX_COMPILER_ARG1}")  # CXX="ccache g++" のときの g++
  set(CMAKE_CXX_COMPILER ${CMAKE_CXX_COMPILER} ${rest})
  set(options)
  foreach(name parts CMAKE_CXX_COMPILER CMAKE_CXX_FLAGS CMAKE_TOOLCHAIN_FILE
               CMAKE_OSX_ARCHITECTURES CMAKE_OSX_DEPLOYMENT_TARGET CMAKE_OSX_SYSROOT)
    list(JOIN ${name} "\\;" value)
    list(APPEND options "-D${name}=${value}")
  endforeach()

  cmake_path(GET CMAKE_CURRENT_FUNCTION_LIST_DIR PARENT_PATH volund)
  file(GLOB_RECURSE inputs CONFIGURE_DEPENDS "${volund}/cmake/*" "${volund}/include/*" "${volund}/src/*"
    "${volund}/third_party/clap/*" "${volund}/third_party/clap-wrapper/*" "${volund}/third_party/vst3/*")
  set(about "${CMAKE_CXX_COMPILER_ID} ${CMAKE_CXX_COMPILER_VERSION}\n${options}")
  _volund_key(key "${about}" ${inputs})
  set(kit "${cache}/kit/${key}")

  set(libraries)
  foreach(part IN LISTS parts)
    set(library "${kit}/${CMAKE_STATIC_LIBRARY_PREFIX}${part}${CMAKE_STATIC_LIBRARY_SUFFIX}")
    list(APPEND libraries "${library}")
    set(${out}_${part} "${library}" PARENT_SCOPE)
  endforeach()
  set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${inputs} ${libraries})

  _volund_missing(missing ${libraries})
  if(NOT missing)
    return()
  endif()
  execute_process(COMMAND "${CMAKE_COMMAND}" -E make_directory "${cache}/kit" RESULT_VARIABLE failed)
  if(NOT failed)
    execute_process(COMMAND "${CMAKE_COMMAND}" -E touch "${kit}.lock" RESULT_VARIABLE failed)
  endif()
  if(failed)
    message(FATAL_ERROR "土台を置く ${cache} に書けない。環境変数 VOLUND_CACHE で、書ける場所に変えられる")
  endif()
  file(LOCK "${kit}.lock" GUARD FUNCTION)
  _volund_missing(missing ${libraries})  # 待っている間に、ほかのビルドが作ったかもしれない
  if(NOT missing)
    return()
  endif()

  # 別のフォルダで作り、できあがってから名前を変える。途中で止められても、作りかけを使うことがない
  file(GLOB leftovers "${kit}-*")
  file(REMOVE_RECURSE "${kit}" ${leftovers})
  string(RANDOM LENGTH 8 suffix)
  set(work "${kit}-${suffix}")
  if("au" IN_LIST parts)
    list(JOIN CMAKE_CXX_COMPILER "\\;" compiler)
    list(APPEND options "-DCMAKE_OBJCXX_COMPILER=${compiler}" "-Ddownloads=${cache}/download")
  endif()
  execute_process(COMMAND "${CMAKE_COMMAND}" -S "${volund}/cmake/kit" -B "${work}" -G "${CMAKE_GENERATOR}"
    "-DCMAKE_MAKE_PROGRAM=${CMAKE_MAKE_PROGRAM}" -DCMAKE_BUILD_TYPE=Release ${options} RESULT_VARIABLE failed)
  if(NOT failed)
    execute_process(COMMAND "${CMAKE_COMMAND}" --build "${work}" --config Release RESULT_VARIABLE failed)
  endif()
  _volund_key(after "${about}" ${inputs})
  if(NOT failed AND after STREQUAL key)
    file(RENAME "${work}/lib" "${kit}")
  endif()
  file(REMOVE_RECURSE "${work}")
  if(failed)
    message(FATAL_ERROR "土台を作れなかった")
  elseif(NOT after STREQUAL key)
    message(FATAL_ERROR "土台を作っている間に、VOLUND のファイルが変わった。もう一度実行する")
  endif()
endfunction()

# 土台の見出し。渡したファイルの中身が 1 バイトでも違えば、別の土台になる
function(_volund_key out about)
  cmake_path(GET CMAKE_CURRENT_FUNCTION_LIST_DIR PARENT_PATH volund)
  foreach(file IN LISTS ARGN)
    file(RELATIVE_PATH name "${volund}" "${file}")
    file(SHA256 "${file}" hash)
    string(APPEND about "\n${name} ${hash}")
  endforeach()
  string(SHA256 key "${about}")
  string(SUBSTRING "${key}" 0 16 key)
  set(${out} ${key} PARENT_SCOPE)
endfunction()

# 渡したファイルのうち、ないものを out に入れる
function(_volund_missing out)
  set(missing)
  foreach(file IN LISTS ARGN)
    if(NOT EXISTS "${file}")
      list(APPEND missing "${file}")
    endif()
  endforeach()
  set(${out} "${missing}" PARENT_SCOPE)
endfunction()
