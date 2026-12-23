// プラグインのファイルを読み込む。OS ごとの違いはここだけ
#pragma once
#include <filesystem>
#include <string>

namespace temper {

class Library {
public:
    explicit Library(const std::string& path);  // できなければ std::runtime_error
    ~Library();
    Library(const Library&) = delete;
    Library& operator=(const Library&) = delete;

    template <class T>
    T find(const char* name) const {
        return reinterpret_cast<T>(address(name));
    }
    void* native() const { return handle_; }  // macOS の VST3 の入口には、これを渡す

private:
    void* address(const char* name) const;
    void* handle_ = nullptr;
};

}  // namespace temper
