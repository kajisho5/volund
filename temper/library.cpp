#include "library.hpp"
#include <stdexcept>
#if defined(_WIN32)
#include <windows.h>
#elif defined(__APPLE__)
#include <CoreFoundation/CoreFoundation.h>
#else
#include <dlfcn.h>
#include <sys/utsname.h>
#endif

namespace temper {

namespace fs = std::filesystem;

#if defined(__APPLE__)

Library::Library(const std::string& path) {
    CFURLRef url = CFURLCreateFromFileSystemRepresentation(nullptr, reinterpret_cast<const UInt8*>(path.data()), static_cast<CFIndex>(path.size()), true);
    CFBundleRef bundle = url != nullptr ? CFBundleCreate(nullptr, url) : nullptr;
    if (url != nullptr) CFRelease(url);
    if (bundle != nullptr && !CFBundleLoadExecutable(bundle)) {
        CFRelease(bundle);
        bundle = nullptr;
    }
    if (bundle == nullptr) throw std::runtime_error("CFBundleLoadExecutable");
    handle_ = bundle;
}
Library::~Library() {
    CFBundleUnloadExecutable(static_cast<CFBundleRef>(handle_));
    CFRelease(static_cast<CFBundleRef>(handle_));
}
void* Library::address(const char* name) const {
    CFStringRef text = CFStringCreateWithCString(nullptr, name, kCFStringEncodingUTF8);
    void* at = CFBundleGetFunctionPointerForName(static_cast<CFBundleRef>(handle_), text);
    if (at == nullptr) at = CFBundleGetDataPointerForName(static_cast<CFBundleRef>(handle_), text);
    CFRelease(text);
    return at;
}

#else

// .vst3 はフォルダのことがある。中の、この OS と CPU 用のファイルを返す
static fs::path binary(const fs::path& path) {
    if (!fs::is_directory(path)) return path;
#if defined(_WIN32)
#if defined(_M_ARM64)
    return path / "Contents" / "arm64-win" / path.filename();
#else
    return path / "Contents" / "x86_64-win" / path.filename();
#endif
#else
    utsname system{};
    uname(&system);
    return path / "Contents" / (std::string(system.machine) + "-linux") / (path.stem().string() + ".so");
#endif
}

#if defined(_WIN32)

Library::Library(const std::string& path) {
    handle_ = LoadLibraryW(binary(fs::u8path(path)).c_str());
    if (handle_ == nullptr) throw std::runtime_error("LoadLibrary: " + std::to_string(GetLastError()));
}
Library::~Library() { FreeLibrary(static_cast<HMODULE>(handle_)); }
void* Library::address(const char* name) const { return reinterpret_cast<void*>(GetProcAddress(static_cast<HMODULE>(handle_), name)); }

#else

Library::Library(const std::string& path) {
    handle_ = dlopen(binary(path).c_str(), RTLD_NOW | RTLD_LOCAL);
    if (handle_ == nullptr) throw std::runtime_error(dlerror());
}
Library::~Library() { dlclose(handle_); }
void* Library::address(const char* name) const { return dlsym(handle_, name); }

#endif
#endif

}  // namespace temper
