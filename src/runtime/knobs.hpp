// つまみ：届いた変化を格子の頭で効かせ、なめらかにつなぐ（docs/spec.md 7.2）
#pragma once
#include "runtime/access.hpp"
#include <vector>

namespace volund::detail {

class Knobs {
public:
    // 1 つのつまみに、前の格子の頭から届いた変化
    struct Change {
        std::int32_t knob = 0;
        bool jump = false;     // つながずに、すぐその値にする
        double goal = 0.0;     // つまみが指しているホスト値
        double moved = 0.0;    // ホストが線で送ってきた動きのうち、いちばん長い線が動いた量
        double length = 0.0;   // その長さ（サンプル）
    };

    void add(const ParamInfo& info, ParamBase& p);
    void prepare(double rate);
    int size() const { return static_cast<int>(slots_.size()); }
    const ParamInfo& info(int i) const { return *slots_[static_cast<std::size_t>(i)].info; }
    ParamBase& param(int i) const { return *slots_[static_cast<std::size_t>(i)].p; }

    // どれも、次の格子の頭から効く
    void set(int i, double hostValue);
    void along(int i, double moved, double samples);  // set() までの動きのうち、ホストが線で送ってきた区間
    void jump(int i, double hostValue);
    double wanted(int i) const { return slots_[static_cast<std::size_t>(i)].wanted; }  // 最後に指されたホスト値

    void settle();   // 届いた変化も途中の動きも、今すぐ目標の値にする。次の格子の頭で、全部を「変わった」と知らせる
    bool advance();  // 格子の頭。どれかの値が前の格子と違うか、まだ動いている途中なら true
    void tellAll(bool atNext);  // 全部を「変わった」と知らせる。今すぐか、次の格子の頭で
    void offset(int k);         // この区切りが、格子の何番目から始まるか

private:
    struct Slot {
        const ParamInfo* info = nullptr;
        ParamBase* p = nullptr;
        double wanted = 0.0;
        double span = 0.0;     // 急な変化を、何格子かけてつなぐか。0 なら、すぐ動かす
        double last = 0.0;     // 前の格子の頭での目標
        double rest = 0.0;     // つないでいる途中の残り
        double pace = 0.0;     // 残りを 1 格子で縮める量
        double left = 0.0;     // あと何格子で着くか
        double moved = 0.0, length = 0.0;  // この格子の Change にあったもの
        double gainEnd = 1.0;  // 格子の終わりのゲイン（dB のとき）
        double goal = 0.0;     // つまみが指している、人が読む値
        int change = -1;       // 届いた変化が、changes_ の何番目か
        bool moving = false, fresh = true;
    };

    Change& change(int i);
    void apply(const Change& c);
    void applyAll();
    void touch(int i);
    static double approach(Slot& s, double goal);
    static bool step(Slot& s);
    static void jumpSlot(Slot& s);

    std::vector<Slot> slots_;
    std::vector<Change> changes_;
    std::vector<int> moving_;
    int changeCount_ = 0, movingCount_ = 0;
};

}  // namespace volund::detail
