# AU は、CLAP を clap-wrapper（MIT）が変換する。使う部品はここで取ってくる。中身がハッシュと違えば止まる
enable_language(OBJCXX)

file(LOCK "${downloads}" DIRECTORY GUARD FILE)  # 取ってきたものは、ほかの土台と共用する
foreach(source
    "clap-wrapper=a82aaa537aec88a25f48c1733567bfd000663a7a6e921ced3bd2faa040e159ea=https://github.com/free-audio/clap-wrapper/archive/refs/tags/v0.16.0.tar.gz"
    "AudioUnitSDK=32ab1f612f53c5c97148c83cb4efe4b303c51940e7aedb34f50a14745c87535f=https://github.com/apple/AudioUnitSDK/archive/refs/tags/AudioUnitSDK-1.1.0.tar.gz")
  string(REPLACE "=" ";" source "${source}")
  list(GET source 0 name)
  list(GET source 1 hash)
  list(GET source 2 url)
  file(DOWNLOAD "${url}" "${downloads}/${name}.tar.gz" EXPECTED_HASH SHA256=${hash} TLS_VERIFY ON)
  file(ARCHIVE_EXTRACT INPUT "${downloads}/${name}.tar.gz" DESTINATION "${CMAKE_BINARY_DIR}/${name}")
endforeach()
set(wrapper "${CMAKE_BINARY_DIR}/clap-wrapper/clap-wrapper-0.16.0")
set(sdk "${CMAKE_BINARY_DIR}/AudioUnitSDK/AudioUnitSDK-AudioUnitSDK-1.1.0")

# 画面をつなぐ wrappedview.mm は入れない。画面がまだなく、製品ごとに違う名前のクラスも要るため
file(GLOB au "${sdk}/src/AudioUnitSDK/*.cpp")
foreach(file wrapasauv2.cpp clap_proxy.cpp
             detail/auv2/auv2_shared.mm detail/auv2/parameter.cpp detail/auv2/process.cpp
             detail/clap/fsutil.cpp detail/clap/mac_helpers.mm detail/os/macos.mm
             detail/shared/sha1.cpp detail/shared/util.cpp)
  list(APPEND au "${wrapper}/src/${file}")
endforeach()
