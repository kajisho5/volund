// 2 回目から計算しない（docs/spec.md 8.3）。
// 曲の同じ所で、直前の音と設定が前と同じなら、製品を呼ばずに、覚えた音を返す。その間、製品は停めておく。
// 違ったら、停めた所の続きか、直前の音を計算して今の位置に追いつき、なめらかに移る
#pragma once
#include "runtime/core.hpp"
#include "runtime/reels.hpp"

namespace volund::detail {

struct ReplayPlan {
    enum class Use { Never, WhenHeavy, Always } use = Use::WhenHeavy;
    double cost = 0.0;    // 1 格子の計算にかかる秒数。Engine::weigh() で量っておく
    int pace = 0;         // 1 格子の間に、何格子ぶん計算し直してよいか。0 なら、時間を計って決める
    int reels = 0;        // 何巻きまで持ってよいか。0 なら、倉庫番が決める（direct のときだけ効く）
    bool direct = false;  // 倉庫番のスレッドを使わず、その場でメモリを用意する（試験用）
};

class Replay {
public:
    static constexpr double kWorth = 0.8e-6;  // 1 格子の計算がこの秒数より短い製品は、覚えても得が少ない

    // メインスレッド。製品の prepare() と reset() が済んでから作る
    Replay(Core& core, double rate, int channels, bool sidechain, const ReplayPlan& plan);
    ~Replay();

    // ここから下は音声スレッド
    void beginBlock(std::uint32_t frames);
    void turn();                                                 // 次の音から、新しい格子。このあと in() と side() に、届いた音を入れる
    float* in(int channel) { return lanes_[channel]; }
    float* side(int channel) { return lanes_[channels_ + channel]; }
    bool head(int from, std::int64_t grid, const Transport& t);  // 格子の頭。つまみが動いたら true
    void wake(int from, std::int64_t grid, const Transport& t, bool sideOn);  // 格子の途中で、休みから戻る。restart() のあとに呼ぶ
    void process(float* const* out, int from, int frames, bool sideOn);
    void restart();                                              // 製品を reset() した。それより前の音は、もう関係ない
    void leave(bool rests);                                      // 計算を休むか、Bypass になった
    void stop();                                                 // もう使わない
    void quit() { fade_ = 0, stop(); }                           // 同じく。つなぎの途中でも、すぐにやめる
    enum class Rest { Ask, Wait, Now };
    // 入力が無音のとき、計算を休んでよいか。Ask なら、製品の memory() で決める
    Rest rest() const {
        if (!active_) return Rest::Ask;
        if (source_ == Source::Core) return fade_ > 0 ? Rest::Wait : Rest::Ask;
        return source_ == Source::Tape && last_ && last_.trail().grid == kRest ? Rest::Now : Rest::Wait;  // 前に通ったとき、ここで休んだか
    }
    double tail() const { return source_ == Source::Tape && slot_ ? slot_.tail() : core_.tail(); }

    // 試験と検査のため
    std::uint64_t spared() const { return spared_; }  // 計算せずに返した格子の数
    bool working() const { return on_; }
    bool misled() const { return misled_; }           // memory() の秒数より前の音が、まだ残っていた

private:
    static constexpr int kTooFar = 1 << 24;  // 音の記憶が長すぎて、追いつけない
    enum class Source { Core, Tape, Old };   // 今の音の出どころ：計算、覚えた音、追いつくまでの前の音
    struct Trail {                           // 覚えた道の続き
        std::int64_t grid = kNowhere;
        Stamp stamp;
        std::uint32_t id = 0;
    };
    struct Slot {  // 覚えた 1 格子
        Reel* reel = nullptr;
        int at = 0;
        explicit operator bool() const { return reel != nullptr; }
        Note& note() const { return reel->notes[at]; }
        const float* sound(int channel) const { return reel->at(channel, at); }
        Trail trail() const { return {note().next, note().after, note().nextId}; }
        void lead(std::int64_t grid, std::uint32_t id) const { note().next = grid, note().nextId = id; }  // ここから、どこへ行ったか
        std::int64_t grid() const { return reel->place * kReel + at; }
        int from() const { return note().from; }
        int to() const { return note().to; }
        double tail() const { return note().tail; }
    };
    struct Park {  // 製品が止まっている所
        Stamp before, after;
        std::uint64_t print = 0;
        std::int64_t n = 0;  // 格子の通し番号
        int to = 0;          // 格子の何番目か
    };

    // 過ぎた格子
    int indexOf(std::int64_t n) const;
    Past& past(std::int64_t n) const { return history_->pasts[static_cast<std::size_t>(indexOf(n))]; }
    const Moment& moment(std::int64_t n) const { return n == n_ ? now_ : history_->moments[static_cast<std::size_t>(indexOf(n))]; }  // 製品を停めてからの格子だけ
    const Change* changesOf(const Past& p) const { return &history_->changes[p.changes % history_->changeSize]; }
    int window() const { return static_cast<int>(n_ - oldest_) + 1; }
    void open(int from, std::int64_t grid, const Transport& t, int count);  // count は、輪に写すつまみの変化の数
    void seal();
    void keep();
    void drop();
    std::uint64_t printOf(const Moment& m) const;
    void trim();
    void makeRoom(std::uint32_t changes);
    int needed(double seconds, int latency) const;
    int work() const { return need_ - reach_; }  // 追いつくために、音を計算し直す格子の数
    void measure();
    void learn(double secondsPerGrid);
    bool ready();

    // 覚えた音
    Slot find(const Trail& t) const;
    Slot exact(const Moment& m, Slot* room = nullptr) const;
    Slot any(std::int64_t grid) const;
    Slot longer(const Slot& s, int end) const;
    Slot store(Slot room, const Moment& m, const Stamp& after, const float* const* sound);
    void write(const Slot& s, const Moment& m, const float* const* sound);
    Reel* blank(std::int64_t place);
    void use(const Slot& s);
    Slot parkedIn(int from, int end) const;
    void visit(std::int64_t place);
    void forget(const Reel* r);
    bool near(const Slot& s, const Moment& m, const float* const* sound, float tolerance) const;
    bool covered(const Slot& s) const;
    void scout(int steps);
    void scoutFrom(const Slot& s);

    // 音の流れ
    bool follow();
    void record(const float* const* sound);
    bool leap(int from);
    void resume();
    void stray();
    void startChase();
    void rewind(std::int64_t n);
    void chase(bool now);
    void again(std::int64_t n);
    void arrive(int from);
    void followOld();
    void play(const Slot& s, float* const* out, int from, int frames) const;
    void compute(const float* lanes, float* const* out, int from, int frames, bool sideOn);
    void blend(float* const* out, int from, int frames);
    int pace() const;

    Core& core_;
    const double rate_;
    const int channels_, laneCount_;
    const ReplayPlan plan_;
    double cost_;      // 1 格子の計算にかかる秒数
    const int reach_;  // つまみの今の値に影響する、いちばん古い変化までの格子の数
    bool on_ = true, active_ = false, misled_ = false;
    std::uint64_t spared_ = 0;

    // 倉庫番との受け渡し
    Supply supply_;
    std::shared_ptr<Warehouse> keeper_;

    // 過ぎた格子の輪。n_ が今の格子の通し番号で、oldest_ から今までが、今の音に影響する
    std::unique_ptr<History> history_;
    std::int64_t n_ = 0, oldest_ = 0;
    int index_ = 0;
    std::uint32_t changed_ = 0;
    Moment now_{};  // 今の格子
    Chain chain_;
    double seconds_ = -1.0;      // 製品が最後に答えた、音の記憶と遅延と、それに要る格子の数
    int latency_ = -1, asks_ = 0;
    int need_ = 0;               // 何格子前までを見るか。古いほうの reach_ 個は、つまみの動きにしか影響しない
    int recent_ = 0, calm_ = 0;  // need_ より短くて済むようになってからの、いちばん長い長さと、過ぎた格子の数
    bool usable_ = false;        // 追いつく計算が、約束の時間に収まるか
    bool begins_ = false, marked_ = false;  // 次に開く格子が、始まりになるか
    bool thin_ = true;           // 範囲が、まだ足りない
    bool open_ = false, sealed_ = false;
    std::uint64_t targets_ = 0;  // つまみの目標の指紋
    std::vector<double> goals_, before_, then_;  // つまみの今の目標、oldest_ の直前の目標、さかのぼった所の目標

    // 覚えた音
    std::unique_ptr<Cabinet> cabinet_;
    struct Visit {
        std::int64_t place = kNowhere, time = 0;
    };
    std::vector<Visit> visits_;  // 曲のどこを、いつ通ったか
    std::int64_t place_ = kNowhere, since_ = -1;  // 今の場所と、前に通ってからの時間。初めてなら −1
    Slot last_;                  // 1 つ前の格子
    std::uint64_t timed_ = 0;    // 時間を量る番を数える。64 格子に 1 回

    // 音の流れ
    Source source_ = Source::Core;
    Slot slot_, found_;          // 今の格子の音。前に通った道から見当を付けたものと、届いたものを確かめて見つけたもの
    Slot old_;
    Trail scout_, trail_;        // 見通した先と、間に鳴らす音の続き
    int ahead_ = 0;              // この先、同じ音が来れば覚えた音で行ける格子の数
    bool endless_ = false;       // 休みに入るところまで続いている
    int agree_ = 0, strange_ = 0;
    Park here_, park_;           // 終わった格子と、製品を停めた所。停めた所にまた来たら、計算し直さずに続きを計算できる
    bool chasing_ = false, told_ = false, doubt_ = false;
    bool short_ = false;         // 追いついている間に、見る長さが伸びた
    bool played_ = false;        // 間に鳴らす音を、もう出した
    std::int64_t at_ = 0, right_ = 0;  // 追いつきで次に計算する格子、正しい音になる最初の格子
    int allow_ = 0, near_ = 1;
    double budget_ = 0.0;
    int fade_ = 0, fadeLength_ = 1;

    alignas(kLine) float lanes_[kMaxChannels * 2][kGrid] = {};  // 今の格子に届いた音。入力とサイドチェーン
    alignas(kLine) float fresh_[kMaxChannels][kGrid] = {};      // 計算した音
};

}  // namespace volund::detail
