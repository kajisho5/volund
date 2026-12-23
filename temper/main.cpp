// 使い方：volund-temper <プラグイン> <番号> [--rate 48000] [--mix 2] [--frame 1,2,3] [--limit -100] [--lang ja|en]
//   --mix は Mix の、--frame は共通の枠の、つまみの番号。--limit は、ゆるめた基準
// 1 項目だけを検査し、結果を 1 行の JSON で出す。落ちた項目が分かるように、道具は項目ごとに別のプロセスで呼ぶ
#include "check.hpp"
#include "watch.hpp"
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <mutex>
#include <sstream>
#include <thread>
#if defined(_WIN32)
#include <windows.h>
#endif

namespace temper {

namespace {

constexpr double kStuck = 10.0;  // 1 回の呼び出しが、これより長くかかったら打ち切る

std::string quoted(const std::string& s) {
    std::string out = "\"";
    for (const char c : s) {
        char code[8];
        if (c == '"' || c == '\\') out += '\\', out += c;
        else if (static_cast<unsigned char>(c) < 0x20) std::snprintf(code, sizeof code, "\\u%04x", c), out += code;
        else out += c;
    }
    return out + '"';
}

std::once_flag printed;

void print(const std::string& code, const Result& r) {
    std::call_once(printed, [&] {
        const char* state = r.state == Result::State::Passed ? "passed" : r.state == Result::State::Failed ? "failed" : "skipped";
        std::string line = "{\"code\":" + quoted(code) + ",\"state\":" + quoted(state);
        for (const auto& [name, text] : {std::pair{"title", &r.title}, {"found", &r.found}, {"expected", &r.expected}, {"why", &r.why}, {"measured", &r.measured}})
            if (!text->empty()) line += ",\"" + std::string(name) + "\":" + quoted(*text);
        std::puts((line + "}").c_str());
        std::fflush(stdout);
    });
}

Result open(const Bench& b) {
    return passed(say("つまみ %d 個、%s", "%d parameters, %s", static_cast<int>(b.params().size()), b.channels() == 2 ? pick("ステレオ", "stereo").c_str() : pick("モノ", "mono").c_str()));
}

int run(const std::vector<std::string>& args) {
    std::vector<std::string> plain;
    Options options;
    for (std::size_t i = 0; i < args.size(); ++i) {
        const bool more = i + 1 < args.size();
        if (args[i] == "--rate" && more) options.rate = std::atof(args[++i].c_str());
        else if (args[i] == "--mix" && more) options.mix = static_cast<std::uint32_t>(std::atoi(args[++i].c_str()));
        else if (args[i] == "--limit" && more) options.limit = std::atof(args[++i].c_str());
        else if (args[i] == "--frame" && more) {
            std::istringstream list(args[++i]);
            for (std::string n; std::getline(list, n, ',');) options.frame.push_back(static_cast<std::uint32_t>(std::atoi(n.c_str())));
        }
        else if (args[i] == "--lang" && more) speakEnglish(args[++i] == "en");
        else plain.push_back(args[i]);
    }
    std::vector<Item> items = {{"open", open}};
    for (const auto* list : {&kSoundItems, &kReplayItems, &kStateItems, &kSafetyItems}) items.insert(items.end(), list->begin(), list->end());
    const auto item = plain.size() == 2 ? std::find_if(items.begin(), items.end(), [&](const Item& i) { return plain[1] == i.code; }) : items.end();
    if (item == items.end()) {
        std::fputs("volund-temper <plugin> <open|S01|...> [--rate 48000] [--mix 2] [--frame 1,2,3] [--limit -100] [--lang ja|en]\n", stderr);
        return 2;
    }

    std::thread([code = plain[1]] {
        while (stuckSeconds() < kStuck) std::this_thread::sleep_for(std::chrono::milliseconds(100));
        print(code, failed(say("1 回の呼び出しが終わらない", "One call never returns"), say("%.0f 秒たっても戻らない", "no return after %.0f seconds", kStuck), say("すぐに戻る", "a prompt return")));
        std::_Exit(0);
    }).detach();

    try {
        const bool vst3 = std::filesystem::u8path(plain[0]).extension() == ".vst3";
        const auto module = vst3 ? openVst3(plain[0]) : openClap(plain[0]);
        const Bench bench(*module, options);
        print(plain[1], item->run(bench));
    } catch (const Broken& e) {
        print(plain[1], stopped(e));
    } catch (const std::exception& e) {
        print(plain[1], failed(say("開けない", "The product cannot be opened"), e.what(), say("開いて、音を始められる", "a product that opens and starts")));
    }
    return 0;
}

}  // namespace
}  // namespace temper

#if defined(_WIN32)
int wmain(int argc, wchar_t** argv) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);  // 落ちたときや DLL が足りないときに、知らせの窓で止まらないように
    std::vector<std::string> args;
    for (int i = 1; i < argc; ++i) args.push_back(std::filesystem::path(argv[i]).u8string());
    return temper::run(args);
}
#else
int main(int argc, char** argv) { return temper::run({argv + 1, argv + argc}); }
#endif
