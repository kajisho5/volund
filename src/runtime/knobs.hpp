// つまみ：届いた変化を格子の頭で効かせ、なめらかにつなぐ（docs/spec.md 7.2）
#pragma once
#include "runtime/access.hpp"
#include <vector>

namespace volund::detail {

// 1 つのつまみに、前の格子の頭から届いた変化
struct Change {
    std::int32_t knob = 0;
    bool jump = false;    // つながずに、すぐその値にする
    double goal = 0.0;    // つまみが指しているホスト値
    double moved = 0.0;   // ホストが線で送ってきた動きのうち、いちばん長い線が動いた量
    double length = 0.0;  // その長さ（サンプル）
};

// 届いた変化を、次の格子の頭まで集めておく
class Inbox {
public:
    void add(const ParamInfo& info);
    void set(int i, double hostValue);
    void along(int i, double moved, double samples);  // set() までの動きのうち、ホストが線で送ってきた区間
    void jump(int i, double hostValue);
    double wanted(int i) const { return seats_[static_cast<std::size_t>(i)].wanted; }  // 最後に指されたホスト値
    const Change* data() const { return changes_.data(); }
    int size() const { return count_; }
    void clear() {
        if (count_ > 0) forget();
    }

private:
    void forget();
    struct Seat {
        const ParamInfo* info = nullptr;
        double wanted = 0.0;
        int at = -1;  // 届いた変化が、changes_ の何番目か
    };
    Change& change(int i);

    std::vector<Seat> seats_;
    std::vector<Change> changes_;
    int count_ = 0;
};

class Knobs {
public:
    void add(const ParamInfo& info, ParamBase& p);
    void prepare(double rate);
    int size() const { return static_cast<int>(slots_.size()); }
    const ParamInfo& info(int i) const { return *slots_[static_cast<std::size_t>(i)].info; }
    ParamBase& param(int i) const { return *slots_[static_cast<std::size_t>(i)].p; }
    double goal(int i) const { return Access::goal(param(i)); }
    bool arrived() const;     // 全部が目標の値に着いていて、つなぐ途中のものがない
    int reach() const;       // 今の値に影響する、いちばん古い変化までの格子の数

    // 格子の頭。どれかの値が前の格子と違うか、まだ動いている途中なら true
    bool advance(Inbox& inbox) {  // 届いた変化は、受け取って空にする
        if (inbox.size() == 0 && movingCount_ == 0) return false;
        move(inbox.data(), inbox.size());
        inbox.clear();
        return true;
    }
    bool advance(const Change* changes, int count) {
        if (count == 0 && movingCount_ == 0) return false;
        move(changes, count);
        return true;
    }
    // 今すぐこの値にする。次の格子の頭で、全部を「変わった」と知らせる
    void settle(const double* hostValues);
    void tellAll(bool atNext);  // 全部を「変わった」と知らせる。今すぐか、次の格子の頭で
    void offset(int k) {        // この区切りが、格子の何番目から始まるか
        for (int m = 0; m < movingCount_; ++m) Access::offset(*slots_[static_cast<std::size_t>(moving_[static_cast<std::size_t>(m)])].p) = k;
    }

private:
    struct Slot {
        const ParamInfo* info = nullptr;
        ParamBase* p = nullptr;
        double width = 0.0;    // 急な変化を、何格子かけてつなぐか（端数もある）。0 なら、すぐ動かす
        int span = 0;          // それを切り上げた数
        std::uint32_t* past = nullptr;  // つないでいる間の、過ぎた span 格子の目標。0〜1 を整数にして入れる
        std::uint64_t sum = 0;          // そのうち、新しいほうから window 個の合計
        int window = 0, at = 0;         // window が 0 なら、つなぐ途中のものはない。at は、次に書く所
        int calm = 0, still = 0;        // 急な変化が最後に来てから、目標が最後に動いてからの、格子の数
        double last = 0.0;              // 前の格子の頭での目標
        double moved = 0.0, length = 0.0;  // この格子の Change にあったもの
        double gainEnd = 1.0;  // 格子の終わりのゲイン（dB のとき）
        double goal = 0.0;     // つまみが指している、人が読む値
        bool moving = false, fresh = true;
    };

    void move(const Change* changes, int count);
    void aim(Slot& s, double hostValue);
    void touch(int i);
    static double approach(Slot& s, double goal);
    static double average(Slot& s, double goal, bool sudden);
    static bool step(Slot& s);
    static void jumpSlot(Slot& s);

    std::vector<Slot> slots_;
    std::vector<int> moving_;
    std::vector<std::uint32_t> past_;
    int movingCount_ = 0;
};

}  // namespace volund::detail
