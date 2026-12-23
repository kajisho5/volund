#include "bench.hpp"
#include "inspect.hpp"
#include "text.hpp"
#include "watch.hpp"
#include <limits>
#include <stdexcept>

namespace temper {

void Plugin::broke() const {
    char text[1000] = "";
    if (inspector_ != nullptr) inspector_->trouble(inspector_->self, text, sizeof text);
    throw Broken(text);
}

double Random::unit() {  // splitmix64
    state_ += 0x9E3779B97F4A7C15u;
    std::uint64_t z = state_;
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9u;
    z = (z ^ (z >> 27)) * 0x94D049BB133111EBu;
    return static_cast<double>((z ^ (z >> 31)) >> 11) * 0x1.0p-53;
}

void Sound::add(const Sound& next) {
    for (std::size_t c = 0; c < channels.size(); ++c) channels[c].insert(channels[c].end(), next.channels[c].begin(), next.channels[c].end());
}

float Sound::peak(std::size_t from, std::size_t to) const {
    float top = 0.0f;
    for (const auto& x : channels)
        for (std::size_t i = from; i < std::min(to, x.size()); ++i) {
            if (!std::isfinite(x[i])) return std::numeric_limits<float>::infinity();
            top = std::max(top, std::fabs(x[i]));
        }
    return top;
}

// ---- つまみの動きを、形式ごとの決まりで届ける -------------------------------

namespace {

constexpr std::size_t kGrid = 32;

// next は、time より後の、最初の折れ目
double between(const Curve& c, std::size_t next, std::size_t time) {
    if (next == 0) return c.knots.front().value;
    const Curve::Knot& a = c.knots[next - 1];
    if (next == c.knots.size()) return a.value;
    const Curve::Knot& b = c.knots[next];
    return a.value + (b.value - a.value) * static_cast<double>(time - a.time) / static_cast<double>(b.time - a.time);
}
std::size_t after(const Curve& c, std::size_t time) {
    return static_cast<std::size_t>(std::upper_bound(c.knots.begin(), c.knots.end(), time, [](std::size_t t, const Curve::Knot& k) { return t < k.time; }) - c.knots.begin());
}
double valueAt(const Curve& c, std::size_t time) { return between(c, after(c, time), time); }

class Automation {
public:
    // from は、曲の中の位置。CLAP の値は、曲の決まった位置に届ける。途中から流しても、同じ所で同じ動きになる
    Automation(const std::vector<Curve>& curves, bool lines, std::int64_t from) : lines_(lines), shift_(static_cast<std::size_t>(from - kPhase) % kGrid) {
        for (const Curve& c : curves) tracks_.push_back({&c, 0, c.knots.front().value});
    }

    void collect(std::size_t at, std::size_t frames, std::vector<Point>& out) {
        out.clear();
        const std::size_t end = at + frames;
        for (Track& t : tracks_) {
            const auto send = [&](std::size_t time, double value) {
                out.push_back({static_cast<std::uint32_t>(time - at), t.curve->param, value});
                t.sent = value;
            };
            if (lines_) {  // VST3：折れ目の点と、ブロックの最後のサンプルでの値
                for (; t.next < t.curve->knots.size() && t.curve->knots[t.next].time < end; ++t.next) send(t.curve->knots[t.next].time, t.curve->knots[t.next].value);
                if (frames == 0) continue;
                const double last = at_(t, end - 1);
                if (last != t.sent) send(end - 1, last);
            } else {  // CLAP：32 サンプルごとの値。長さ 0 のブロックでも、ちょうどその時刻なら届ける
                for (std::size_t grid = (at + shift_ + kGrid - 1) / kGrid * kGrid - shift_; grid < end || grid == at; grid += kGrid) {
                    while (t.next < t.curve->knots.size() && t.curve->knots[t.next].time <= grid) ++t.next;
                    const double now = at_(t, grid);
                    if (now != t.sent) send(grid, now);
                }
            }
        }
        std::stable_sort(out.begin(), out.end(), [](const Point& a, const Point& b) { return a.time < b.time; });
    }

private:
    struct Track {
        const Curve* curve;
        std::size_t next;  // まだ過ぎていない、最初の折れ目
        double sent;
    };
    static double at_(const Track& t, std::size_t time) { return between(*t.curve, t.next, time); }

    static constexpr int kPhase = 3;  // 製品の格子の頭とは、わざとずらす
    bool lines_;
    std::size_t shift_;
    std::vector<Track> tracks_;
};

}  // namespace

Take Take::part(std::size_t start, std::size_t end) const {
    end = std::min(end, in.frames());
    Take t = *this;
    for (Sound* s : {&t.in, &t.side})
        for (auto& x : s->channels) x = std::vector<float>(x.begin() + static_cast<std::ptrdiff_t>(start), x.begin() + static_cast<std::ptrdiff_t>(end));
    for (Curve& c : t.curves) {
        const Curve& whole = curves[static_cast<std::size_t>(&c - t.curves.data())];
        c.knots = {{0, whole.knots.front().value}, {1, valueAt(whole, start + 1)}};
        for (const Curve::Knot& k : whole.knots)
            if (k.time > start + 1) c.knots.push_back({k.time - start, k.value});
    }
    t.from += static_cast<std::int64_t>(start);
    return t;
}

void Take::hold(int param, double normal, std::size_t start, std::size_t end, double value) {
    auto c = std::find_if(curves.begin(), curves.end(), [param](const Curve& x) { return x.param == param; });
    if (c == curves.end()) c = curves.insert(curves.end(), {param, {{0, normal}}});
    const Curve old = *c;
    c->knots.clear();
    for (const Curve::Knot& k : old.knots)
        if (k.time < start) c->knots.push_back(k);
    c->knots.push_back({start, valueAt(old, start)});
    c->knots.push_back({start + 1, value});
    if (end <= start + 1) end = start + 2;
    c->knots.push_back({end, value});
    c->knots.push_back({end + 1, valueAt(old, end + 1)});
    for (const Curve::Knot& k : old.knots)
        if (k.time > end + 1) c->knots.push_back(k);
}

Sound noise(int channels, std::size_t frames, std::uint64_t seed) {
    Random r(seed);
    Sound s(channels, frames);
    for (auto& x : s.channels)
        for (float& v : x) v = static_cast<float>((r.unit() * 2.0 - 1.0) * 0.17320508);
    return s;
}

Sound play(Plugin& p, const Take& take, const std::vector<int>& blocks, std::uint64_t* spent) {
    const std::size_t total = take.in.frames();
    Sound out(p.channels(), total);
    Automation automation(take.curves, p.drawsLines(), take.from);
    std::vector<Point> points;
    const float *in[kChannels] = {}, *side[kChannels] = {};
    float* to[kChannels] = {};
    for (std::size_t at = 0, k = 0; at < total; ++k) {
        Block b;
        b.frames = static_cast<std::uint32_t>(std::min(static_cast<std::size_t>(blocks[k % blocks.size()]), total - at));
        for (std::size_t c = 0; c < out.channels.size(); ++c) {
            in[c] = take.in.channels[c].data() + at;
            to[c] = out.channels[c].data() + at;
        }
        for (std::size_t c = 0; c < take.side.channels.size(); ++c) side[c] = take.side.channels[c].data() + at;
        automation.collect(at, b.frames, points);
        b.in = in;
        b.side = take.side.channels.empty() ? nullptr : side;
        b.out = to;
        b.points = &points;
        b.transport = take.transport(take.from + static_cast<std::int64_t>(at));
        const std::uint64_t from = spent != nullptr ? threadTime() : 0;
        p.process(b);
        if (spent != nullptr) *spent += threadTime() - from;
        at += b.frames;
    }
    return out;
}

// ---- 作業台 -----------------------------------------------------------------

Bench::Bench(Module& module, Options options) : module_(module), options_(std::move(options)) {
    const auto p = create();
    params_ = p->params();
    channels_ = p->channels();
    sideChannels_ = p->sideChannels();
    Values values;
    for (std::size_t i = 0; i < params_.size(); ++i) {
        values.push_back(params_[i].initial);
        if (params_[i].bypass) bypass_ = static_cast<int>(i);
        if (params_[i].id == options_.mix) mix_ = static_cast<int>(i);
        framed_.push_back(std::find(options_.frame.begin(), options_.frame.end(), params_[i].id) != options_.frame.end());
    }

    // 1 つずつ動かして、作り直しを頼まれるつまみを探す
    restarts_.resize(params_.size());
    p->set(values);
    start(*p, rate(), 64);
    for (std::size_t i = 0; i < params_.size(); ++i) {
        if (params_[i].readOnly) continue;
        Take t = take(Sound(channels_, 64));
        t.curves = {{static_cast<int>(i), {{0, values[i]}, {1, values[i]}, {2, values[i] < 0.5 ? 1.0 : 0.0}}}};
        play(*p, t);
        if (!p->takeRestart()) continue;
        restarts_[i] = true;
        p->stop();
        p->set(values);
        start(*p, rate(), 64);
    }
}

void Bench::start(Plugin& p, double rate, std::uint32_t maxFrames, bool offline) const {
    if (!p.start(rate, maxFrames, offline)) throw std::runtime_error("start(" + std::to_string(rate) + ")");
    p.takeRestart();
    p.takeComplaint();
}

std::unique_ptr<Plugin> Bench::ready(const Values& values, std::uint32_t maxFrames, bool offline) const {
    auto p = create();
    p->set(values);
    start(*p, rate(), maxFrames, offline);
    return p;
}

Values Bench::random(Random& r) const {
    Values values;
    for (const Param& p : params_) {
        const double dice = r.unit(), x = r.unit();
        if (p.readOnly || p.bypass) values.push_back(p.initial);
        else if (p.steps > 1) values.push_back(static_cast<double>(static_cast<int>(x * p.steps)) / (p.steps - 1));
        else values.push_back(dice < 0.1 ? 0.0 : dice < 0.2 ? 1.0 : x);  // 端の値も混ぜる
    }
    return values;
}

std::vector<Setting> Bench::settings(int count) const {
    Setting first{say("初期設定", "default settings"), {}};
    for (const Param& p : params_) first.values.push_back(p.initial);
    std::vector<Setting> all{first};
    for (int i = 1; i <= count && !params_.empty(); ++i) {
        Random r(static_cast<std::uint64_t>(i));
        all.push_back({say("乱数の設定 %d", "random settings %d", i), random(r)});
    }
    return all;
}

Take Bench::take(Sound in, std::int64_t from) const {
    Take t;
    if (sideChannels_ > 0) {
        t.side = temper::noise(sideChannels_, in.frames(), 1000);
        for (std::size_t i = 0; i < in.frames(); ++i)
            if (std::all_of(in.channels.begin(), in.channels.end(), [i](const auto& x) { return x[i] == 0.0f; }))
                for (auto& x : t.side.channels) x[i] = 0.0f;
    }
    t.in = std::move(in);
    t.from = from;
    t.transport = [rate = rate()](std::int64_t at) {
        Transport now;
        now.sample = at;
        now.beat = static_cast<double>(at) / rate * now.tempo / 60.0;
        now.bar = std::floor(now.beat / now.numerator) * now.numerator;
        return now;
    };
    return t;
}

Bench Bench::at(double rate) const {
    Bench other = *this;
    other.options_.rate = rate;
    return other;
}

const std::vector<bool>& Bench::written() const {
    if (!written_.empty() || params_.empty()) return written_;
    written_.resize(params_.size());
    std::vector<bool> found = written_;
    for (const Setting& s : settings(3)) {
        Take t = take(noise(0.5, 1));
        Random r(7);
        t.curves = moves(r, s.values, t.in.frames());
        const auto p = ready(s.values);
        play(*p, t);
        for (std::size_t i = 0; i < found.size(); ++i) found[i] = found[i] || (p->wrote(static_cast<int>(i)) && !params_[i].readOnly);
    }
    return written_ = found;
}

std::vector<Curve> Bench::moves(Random& r, const Values& from, std::size_t frames) const {
    constexpr int kLegs = 6;
    const std::vector<bool>& mine = written();
    std::vector<Curve> all;
    for (std::size_t i = 0; i < params_.size(); ++i) {
        if (params_[i].readOnly || !params_[i].automate || restarts_[i] || mine[i]) continue;
        Curve c{static_cast<int>(i), {{0, from[i]}}};
        for (int leg = 0; leg < kLegs; ++leg) {
            const std::size_t start = frames * static_cast<std::size_t>(leg) / kLegs + 2 + static_cast<std::size_t>(r.below(static_cast<int>(frames / kLegs / 2)));
            const std::size_t end = start + 1 + static_cast<std::size_t>(r.below(static_cast<int>(frames / kLegs / 2 - 2)));
            const double old = c.knots.back().value;
            const bool stepped = params_[i].steps > 0;
            const double next = params_[i].bypass ? (leg == 3 ? 1.0 : 0.0) : stepped ? static_cast<double>(r.below(params_[i].steps)) / std::max(1, params_[i].steps - 1) : r.unit();
            c.knots.push_back({start, old});
            c.knots.push_back({stepped || leg % 2 == 1 ? start + 1 : end, next});  // 飛ぶ動きと、直線の動きを交互に
        }
        all.push_back(std::move(c));
    }
    return all;
}

}  // namespace temper
