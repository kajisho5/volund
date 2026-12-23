#include "runtime/instance.hpp"
#include "runtime/denormals.hpp"
#include "runtime/state.hpp"
#include "runtime/values.hpp"
#include <algorithm>
#include <cmath>
#include <exception>
#include <map>
#include <mutex>
#include <utility>

namespace volund::detail {

// 音に出ない、計算の端数だけの差か
static bool same(const ParamInfo& info, double a, double b) { return tidyHost(info, a) == tidyHost(info, b); }

// 製品の 1 格子の計算にかかる秒数。動いている 1 個に試しの音を通すと、学習した値などを壊すことがあるので、
// 別に作った 1 個で量る。軽いと分かった製品でも、設定しだいで重くなることがあるので、3 回までは量り直す
static double weigh(const Product& product, double rate, int channels, const double* hostValues) {
    struct Weight {
        double seconds = 0.0;
        int times = 0;
    };
    static std::mutex lock;
    static std::map<EffectBase* (*)(), Weight> known;
    const std::lock_guard<std::mutex> hold(lock);
    Weight& w = known[product.create];
    if (w.seconds < Replay::kWorth && w.times < 3) {
        ++w.times;
        try {
            const std::unique_ptr<EffectBase> fx(product.create());
            Engine engine(product.info, *fx);
            engine.prepare(rate, channels, false, hostValues);
            w.seconds = engine.weigh(Replay::kWorth);
        } catch (...) {  // 量れなければ、軽いものとして扱う。本当の例外なら、このあとの本番でも起きて、そこで知らせる
        }
    }
    return w.seconds;
}

Instance::Instance(const Product& product, HostCalls& host)
    : product_(product), info_(product.info), host_(host), fx_(product.create()), engine_(product.info, *fx_),
      inspector_{this, [](void* self, int pace) { static_cast<Instance*>(self)->force(pace); },
                 [](void* self) { return static_cast<Instance*>(self)->engine_.memory(); },
                 [](void* self) {
                     const Replay* const replay = static_cast<Instance*>(self)->engine_.replay();
                     return replay != nullptr && replay->working() ? static_cast<std::int64_t>(replay->spared()) : -1;
                 },
                 [](void* self, bool on) { static_cast<Instance*>(self)->engine_.expose(on); }},
      values_(std::make_unique<std::atomic<double>[]>(static_cast<std::size_t>(product.info.paramCount))),
      scratch_(static_cast<std::size_t>(product.info.paramCount)), incoming_(scratch_.size()), steps_(scratch_.size()) {
    std::uint32_t last = 0;
    for (int i = 0; i < info_.paramCount; ++i) {
        scratch_[static_cast<std::size_t>(i)] = defaultHost(param(i));
        values_[static_cast<std::size_t>(i)].store(defaultHost(param(i)), std::memory_order_relaxed);
        last = std::max(last, param(i).n);
    }
    indexOf_.assign(last + 1u, -1);
    for (int i = 0; i < info_.paramCount; ++i) indexOf_[param(i).n] = i;
    main_ = info_.stereo ? 2 : 1;
    side_ = info_.sidechain ? main_ : 0;
}

// ---- メインスレッド ---------------------------------------------------------

bool Instance::canLayout(int main, int side) const {
    if (!((main == 1 && info_.mono) || (main == 2 && info_.stereo))) return false;
    return info_.sidechain ? side == 1 || side == 2 : side == 0;
}

bool Instance::layout(int main, int side) {
    if (active_ || !canLayout(main, side)) return false;
    main_ = main;
    side_ = side;
    return true;
}

void Instance::offline(bool on) {
    if (offline_ == on) return;
    offline_ = on;
    if (active_) host_.askRestart();
}

bool Instance::activate(double rate) {
    if (!(rate >= 1000.0 && rate <= 1.0e7)) return false;
    const NoDenormals guard;
    rate_.store(rate, std::memory_order_relaxed);
    seenLoads_ = loads_.load(std::memory_order_acquire);
    for (int i = 0; i < info_.paramCount; ++i) scratch_[static_cast<std::size_t>(i)] = value(i);
    std::string why;
    try {
        ReplayPlan plan = plan_;
        if (!info_.replay) plan.use = ReplayPlan::Use::Never;
        else if (!offline_ && plan.use == ReplayPlan::Use::WhenHeavy) plan.cost = weigh(product_, rate, main_, scratch_.data());
        engine_.plan(plan);
        engine_.prepare(rate, main_, offline_, scratch_.data());
    } catch (const std::exception& e) {  // メモリが足りないなど。例外をホストへ漏らさず、「始められない」と伝える
        why = e.what();
    } catch (...) {
        why = "理由の分からない例外";
    }
    if (!why.empty()) {
        trouble_ = std::string(info_.name) + ": 音を始められなかった（" + why + "）";
        host_.askMain();
        return false;
    }
    active_ = true;
    ++starts_;
    restarting_.store(false, std::memory_order_relaxed);
    latency_.store(engine_.latency(), std::memory_order_relaxed);
    for (int i = 0; i < info_.paramCount; ++i)  // 始めている間に、別のスレッドからまた変わっていたら、もう一度頼む
        if (param(i).restart && !same(param(i), value(i), heard(i))) askRestart();
    return true;
}

// 検査のとき。倉庫番を待たずに動くので、どの PC でも、何度やっても同じ結果になる
void Instance::force(int pace) {
    plan_.use = pace > 0 ? ReplayPlan::Use::Always : ReplayPlan::Use::Never;
    plan_.pace = pace;
    plan_.direct = true;
}

void Instance::deactivate() {
    if (active_) collectWrites();  // 最後に製品が決めた値も、残しておく
    active_ = false;
}

std::string Instance::report() {
    if (!trouble_.empty()) return std::exchange(trouble_, {});
    if (failed_.exchange(false, std::memory_order_relaxed)) return std::string(info_.name) + ": 音の計算の途中で例外が出たので、音を止めた。ホストで入れ直すと、また鳴る";
    const std::uint32_t faults = engine_.takeFaults();
    if (faults == 0) return {};
    return std::string(info_.name) + ": 音の計算で壊れた値（NaN か ∞）が " + std::to_string(faults) + " 回出たので、その区切りを無音にした";
}

void Instance::show(int i, double x) {
    x = cleanHost(param(i), x);
    const double before = values_[static_cast<std::size_t>(i)].exchange(x, std::memory_order_relaxed);
    if (param(i).restart && active_ && !same(param(i), before, x)) askRestart();
}

std::vector<unsigned char> Instance::save() const {
    std::vector<double> values(static_cast<std::size_t>(info_.paramCount));
    for (int i = 0; i < info_.paramCount; ++i) values[static_cast<std::size_t>(i)] = value(i);
    return saveState(info_, values.data());
}

bool Instance::load(const unsigned char* data, std::size_t size) {
    std::vector<double> values(static_cast<std::size_t>(info_.paramCount));
    if (!loadState(info_, data, size, values.data())) return false;
    bool restart = false;
    loads_.fetch_add(1, std::memory_order_relaxed);  // 奇数の間は書いている途中
    for (int i = 0; i < info_.paramCount; ++i) {
        const double x = values[static_cast<std::size_t>(i)];
        const double before = values_[static_cast<std::size_t>(i)].exchange(x, std::memory_order_release);
        if (param(i).restart && !same(param(i), before, x)) restart = true;
    }
    loads_.fetch_add(1, std::memory_order_release);
    if (restart && active_) askRestart();
    return true;
}

std::uint32_t Instance::tail() const {
    const double samples = std::ceil(engine_.tail() * rate_.load(std::memory_order_relaxed)) + latency();
    return samples < 2147483647.0 ? static_cast<std::uint32_t>(samples) : 0xFFFFFFFFu;
}

// ---- 音声スレッド -----------------------------------------------------------

// メインスレッドで読み込んだ設定を受け取る。写している間に次の読み込みが始まったら、2 つの設定が混ざっているので使わず、次のブロックで受け取る
void Instance::begin(std::uint32_t frames) {
    engine_.beginBlock(frames);
    const std::uint32_t now = loads_.load(std::memory_order_acquire);
    if (now == seenLoads_ || now % 2 != 0) return;
    for (int i = 0; i < info_.paramCount; ++i) {
        const auto k = static_cast<std::size_t>(i);
        incoming_[k] = param(i).restart ? scratch_[k] : values_[k].load(std::memory_order_acquire);  // 作り直しが要る設定は、作り直すまで前のまま鳴らす
    }
    if (loads_.load(std::memory_order_relaxed) != now) return;
    seenLoads_ = now;
    scratch_.swap(incoming_);
    engine_.jump(scratch_.data());
}

void Instance::end() {
    if (engine_.hasFaults()) host_.askMain();
}

void Instance::fail() {
    active_ = false;
    failed_.store(true, std::memory_order_relaxed);
    host_.askMain();
}

void Instance::reset() {
    const NoDenormals guard;
    begin(0);
    engine_.reset();
}

void Instance::change(int i, double x) {
    x = cleanHost(param(i), x);
    if (param(i).restart && active_) {
        show(i, x);
        return;
    }
    values_[static_cast<std::size_t>(i)].store(x, std::memory_order_relaxed);
    scratch_[static_cast<std::size_t>(i)] = x;
    engine_.set(i, x);
}

void Instance::along(int i, double moved, double samples) {
    if (!param(i).restart) engine_.along(i, moved, samples);
}

void Instance::collectWrites() {
    int i = 0;
    double x = 0.0;
    while (engine_.nextWrite(i, x)) {
        if (same(param(i), value(i), x)) continue;  // もう、その値になっている
        if (param(i).restart) {
            show(i, x);
        } else {
            values_[static_cast<std::size_t>(i)].store(x, std::memory_order_relaxed);
            scratch_[static_cast<std::size_t>(i)] = x;
        }
        unsigned char& step = steps_[static_cast<std::size_t>(i)];
        if (step == 0) step = 1, ++waiting_;
        else if (step > 2) step = 2;  // 値のあと「終わり」がまだなら、新しい値をもう一度
    }
}

}  // namespace volund::detail
