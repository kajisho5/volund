//! ボタンの見た目。どれも絵や途中の形を持たず、押してからの秒数・離してからの秒数・進み具合だけで決まる式。
//! 押した所を中心に動くので、同じボタンでも、押す場所で違う動きになる

use crate::view::font::Type;
use crate::view::line::{Area, Point, at};
use crate::view::motion::{ease, mix, span};
use crate::view::sheet::{self, FAINT, GROUND, NAME, Shade, Sheet, Side, THIN, fit, wide};
use std::f32::consts::{PI, TAU};

/// 見た目。`volund.toml` の `[[action]]` に `look = "lap"` のように書いて選ぶ。製品に入るのは、使ったものだけ
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// `look` に書く名前
    pub name: &'static str,
    /// 離してから止まるまでの秒数
    pub life: f32,
    pub(crate) draw: fn(&Beat, &str, &mut Sheet),
}

/// 枠に乗った太い線が、指の下へ集まり、離すと 1 周して戻る
pub const LAP: Look = Look { name: "lap", life: 0.7, draw: lap };
/// 指の所から墨が広がり、離すと落ちる
pub const INK: Look = Look { name: "ink", life: 0.4, draw: ink };
/// 斜めに切れて、ずれて、また合わさる
pub const CUT: Look = Look { name: "cut", life: 0.8, draw: cut };
/// 鎚で打ったようにつぶれて、火花が出る
pub const STRIKE: Look = Look { name: "strike", life: 0.6, draw: strike };
/// 重なった線が、1 本の太い線に集まる
pub const STACK: Look = Look { name: "stack", life: 0.8, draw: stack };
/// 下の線が曲がりながら伸びて、文字を囲む
pub const CURL: Look = Look { name: "curl", life: 0.7, draw: curl };
/// 上下の弦を、指ではじく
pub const TWANG: Look = Look { name: "twang", life: 1.0, draw: twang };
/// 1 文字ずつが鍵。指の所から波が渡る
pub const KEYS: Look = Look { name: "keys", life: 0.7, draw: keys };
/// 影が横切る。重なったとき、光が漏れる
pub const ECLIPSE: Look = Look { name: "eclipse", life: 0.7, draw: eclipse };
/// 線の野原が、指をよけて、離すと波が広がる
pub const RIPPLE: Look = Look { name: "ripple", life: 1.4, draw: ripple };
/// 上下の太い線が、文字の所で閉じる
pub const SHUT: Look = Look { name: "shut", life: 0.6, draw: shut };
/// 点の大きさが、波になって渡る
pub const HALFTONE: Look = Look { name: "halftone", life: 1.0, draw: halftone };
/// 枠の中の枠が、奥へ沈む
pub const WELL: Look = Look { name: "well", life: 0.8, draw: well };

/// 全部。はじめが既定
pub const ALL: &[&Look] = &[&LAP, &INK, &CUT, &STRIKE, &STACK, &CURL, &TWANG, &KEYS, &ECLIPSE, &RIPPLE, &SHUT, &HALFTONE, &WELL];

/// 名前だけ。はじめが既定
pub const NAMES: &[&str] = &{
    let (mut names, mut i) = ([""; ALL.len()], 0);
    while i < names.len() {
        names[i] = ALL[i].name;
        i += 1;
    }
    names
};

/// 名前から
pub fn find(name: &str) -> Option<&'static Look> {
    ALL.iter().find(|look| look.name == name).copied()
}

/// ある時刻のボタン。描くのに要る数は、これで全部
#[derive(Clone, Copy, Debug)]
pub struct Beat {
    pub area: Area,
    /// 押した所。ボタンの中に収めてある
    pub from: Point,
    /// 押していた秒数。0 なら、押していない
    pub held: f32,
    /// 押し始めたときに、まだ残っていた沈み具合
    pub start: f32,
    /// 離してからの秒数。押している間は負
    pub gone: f32,
    /// 決まって離したか。取りやめたなら false
    pub fired: bool,
    /// 進み具合（0〜1）
    pub way: f32,
    /// 進み具合は、指が押し続けている長さか。false なら、製品が見せたもの
    pub hold: bool,
    /// 進み具合が終わりまで来てからの秒数。来ていなければ負
    pub full: f32,
}

/// 押す速さ（秒）
const PACE: f32 = 0.016;

impl Beat {
    pub const fn still(area: Area) -> Self {
        Beat { area, from: at((area.x0 + area.x1) * 0.5, (area.y0 + area.y1) * 0.5), held: 0.0, start: 0.0, gone: -1.0, fired: false, way: 0.0, hold: false, full: -1.0 }
    }
    fn mid(&self) -> Point {
        at((self.area.x0 + self.area.x1) * 0.5, (self.area.y0 + self.area.y1) * 0.5)
    }
    fn size(&self) -> (f32, f32) {
        (self.area.x1 - self.area.x0, self.area.y1 - self.area.y0)
    }
    /// 押し始めて `t` 秒の沈み具合
    fn sunk(&self, t: f32) -> f32 {
        let x = t.max(0.0) / PACE;
        if self.held <= 0.0 { 0.0 } else { mix(self.start, 1.0, 1.0 - (-x).exp() * (1.0 + x)) }
    }
    /// 離したときの沈み具合
    fn top(&self) -> f32 {
        self.sunk(self.held)
    }
    /// 沈み具合。0 が元、1 が底。離すと `hertz` で揺れて、`fade` 秒で 1/e になる。`late` 秒おくれて動く
    pub fn push(&self, late: f32, hertz: f32, fade: f32) -> f32 {
        if self.gone < 0.0 {
            return self.sunk(self.held - late);
        }
        let t = self.gone - late;
        if t <= 0.0 {
            self.sunk(self.held + t)
        } else if self.fired {
            self.top() * (-t / fade).exp() * (TAU * hertz * t).cos()
        } else {
            self.top() * (-t / 0.04).exp() * (1.0 + t / 0.04)
        }
    }
    /// 決まって離してからの秒数
    fn run(&self) -> Option<f32> {
        (self.fired && self.gone >= 0.0).then_some(self.gone)
    }
    /// 終わったあとの山。すぐ立ち上がり、少し止まって、戻る
    fn flash(&self) -> f32 {
        if self.full < 0.0 { 0.0 } else { ease(span(self.full, 0.0, 0.11)) * (1.0 - ease(span(self.full, 0.3, 0.52))) }
    }
    /// 終わったときの、沈んだ所から戻る揺れ
    fn after(&self, late: f32, hertz: f32, fade: f32) -> f32 {
        let t = (self.full - late).max(0.0);
        if self.full < 0.0 { 0.0 } else { (-t / fade).exp() * (TAU * hertz * t).cos() }
    }
    /// 進んでいる間だけの絵へ、なめらかに移る割合
    fn busy(&self) -> f32 {
        ease(self.way * 14.0)
    }
}

/// 0〜1 の間だけの、1 つの山
fn bump(x: f32) -> f32 {
    if (0.0..=1.0).contains(&x) { (PI * x).sin().powi(2) } else { 0.0 }
}
fn bell(x: f32, wide: f32) -> f32 {
    (-(x / wide).powi(2)).exp()
}
/// 速く出て、静かに着く
fn land(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let y = 1.0 - (1.0 - x).powi(3);
    mix(x * x * (3.0 - 2.0 * x), y, 0.65)
}

fn word(to: &mut Sheet, b: &Beat, name: &str, dy: f32, shade: Shade) {
    let mid = b.mid();
    to.fitted(name, at(mid.x, mid.y + 5.0 + dy), NAME, shade, Side::Middle, b.size().0 - 14.0);
}

/// 四角。`block` と違って、境目を画素にそろえない。動いている辺が、1 画素ずつ跳ばない
fn slab(to: &mut Sheet, a: Area, shade: Shade) {
    to.fill([at(a.x0, a.y0), at(a.x1, a.y0), at(a.x1, a.y1), at(a.x0, a.y1)], shade);
}
/// 墨の四角と、その中だけ地の色になる文字
fn flood(to: &mut Sheet, b: &Beat, name: &str, ink: Area) {
    if ink.x1 > ink.x0 && ink.y1 > ink.y0 {
        slab(to, ink, sheet::INK);
        to.within(ink, |to| word(to, b, name, 0.0, GROUND));
    }
}

/// 枠の内側に沿う帯。上のまんなかから時計回りに、1 周を 1 として `from`〜`end`。1 辺ずつ四角で塗るので、角が欠けない
fn along(to: &mut Sheet, area: Area, from: f32, end: f32, thick: f32, shade: Shade) {
    let (w, h) = (area.x1 - area.x0, area.y1 - area.y0);
    let long = 2.0 * (w + h);
    let (from, end) = (from * long + w * 0.5, end.min(from + 1.0) * long + w * 0.5); // 左上の角から測った長さ
    if end - from < 0.01 {
        return;
    }
    let mut start = (from / long).floor() * long;
    while start < end {
        for (side, (at_, far)) in [(0.0, w), (w, h), (w + h, w), (2.0 * w + h, h)].into_iter().enumerate() {
            let (a, b) = ((from - start - at_).max(0.0), (end - start - at_).min(far));
            if b - a > 0.0 {
                let part = match side {
                    0 => Area { x0: area.x0 + a, x1: area.x0 + b, y0: area.y0, y1: area.y0 + thick },
                    1 => Area { x0: area.x1 - thick, x1: area.x1, y0: area.y0 + a, y1: area.y0 + b },
                    2 => Area { x0: area.x1 - b, x1: area.x1 - a, y0: area.y1 - thick, y1: area.y1 },
                    _ => Area { x0: area.x0, x1: area.x0 + thick, y0: area.y1 - b, y1: area.y1 - a },
                };
                slab(to, part, shade);
            }
        }
        start += long;
    }
}

fn ink(b: &Beat, name: &str, to: &mut Sheet) {
    let area = b.area;
    to.frame(area, THIN, FAINT);
    word(to, b, name, 0.0, sheet::INK);
    let wide = if b.fired && b.gone >= 0.0 { 1.0 } else { b.push(0.0, 0.0, 1.0) } * (1.0 - b.busy());
    let fall = b.run().map_or(0.0, |t| ease(t / 0.3));
    let ends = (mix(b.from.x, area.x0, wide), mix(b.from.x, area.x1, wide));
    if b.held > 0.0 && b.full < 0.0 {
        flood(to, b, name, Area { x0: ends.0, x1: ends.1, y0: mix(area.y0, area.y1, fall), y1: area.y1 });
    }
    flood(to, b, name, Area { y0: mix(area.y1, area.y0, b.flash()), ..area });
    along(to, area, 0.0, b.way, 5.0, sheet::INK);
}

fn lap(b: &Beat, name: &str, to: &mut Sheet) {
    let (w, h) = b.size();
    let area = b.area;
    to.frame(area, THIN, FAINT);
    word(to, b, name, 0.0, sheet::INK);
    const HOME: f32 = 0.5;
    const HALF: f32 = 0.1;
    // 指にいちばん近い、下の辺の場所
    let under = (w * 0.5 + h + (area.x1 - b.from.x)) / (2.0 * (w + h));
    let place = |p: f32| (mix(HOME, under, p), mix(HALF, 0.045, p), mix(5.0, 10.0, p));
    if b.full >= 0.0 {
        let back = land(span(b.full, 0.3, 0.62));
        flood(to, b, name, Area { y0: mix(area.y1, area.y0, b.flash()), ..area });
        let half = mix(0.5, HALF, back);
        return along(to, area, HOME - half, HOME + half, 5.0, sheet::INK);
    }
    if let Some(t) = b.run() {
        let (mid, half, thick) = place(b.top());
        let (head, tail) = (land(t / 0.46), land((t - 0.08) / 0.52));
        let (from, end) = (mix(mid - half, HOME + 1.0 - HALF, tail), mix(mid + half, mix(HOME + 1.0 + HALF, HOME + 2.0 - HALF, b.way), head));
        return along(to, area, from, end, mix(thick, 5.0, head), sheet::INK);
    }
    let (mid, half, thick) = place(b.push(0.0, 0.0, 1.0));
    along(to, area, mid - half, mix(mid + half, mid - half + 1.0, b.way), mix(thick, 5.0, b.way), sheet::INK);
}

fn cut(b: &Beat, name: &str, to: &mut Sheet) {
    const LEAN: f32 = 0.6; // 1 下がると、これだけ左へ寄る
    let area = b.area;
    let mid = b.mid();
    let (w, _) = b.size();
    let near = b.from.x.clamp(area.x0 + w * 0.2, area.x1 - w * 0.2);
    let push = b.run().map_or(b.push(0.0, 0.0, 1.0), |t| b.top() * (1.0 - land(t / 0.1)));
    let apart = |t: f32| if t < 0.0 { 0.0 } else { let x = t / 0.075; x * (1.0 - x).exp() };
    let open = b.run().map_or(0.0, apart).max(apart(b.full));
    let busy = b.busy();
    // 進み具合は、刃が左から右へ通り抜ける場所
    let seam = if b.way > 0.0 { mix(mix(near, area.x0 - 14.0, busy), area.x1 + 14.0, b.way) } else { near };
    let x_at = |y: f32| (seam + (mid.y - y) * LEAN).clamp(area.x0, area.x1);
    let (slip, gap) = (open * 6.5 + busy * 2.0, open * 2.2 + push * 0.9 + busy * 0.6);
    if slip + gap < 0.02 {
        return flood(to, b, name, area);
    }
    let long = (1.0 + LEAN * LEAN).sqrt();
    let step = 2.0;
    let word_at = (mid.y - 9.0, mid.y + 10.0);
    for side in [-1.0_f32, 1.0] {
        // 左は下へ、右は上へ。切り口に沿ってすべり、少し離れる
        let (dx, dy) = ((slip * LEAN + gap) * side / long, (gap * LEAN - slip) * side / long);
        let edge = if side < 0.0 { area.x0 } else { area.x1 };
        to.shifted(dx, dy, |to| {
            // 切り口が角を通るときも形が崩れないように、縦に細かく分けた帯で塗る
            to.band((0..=22).map(|i| mix(area.y0, area.y1, i as f32 / 22.0)).map(|y| [at(edge, y), at(x_at(y), y)]), sheet::INK);
            let mut y = word_at.0;
            while y < word_at.1 {
                let x = x_at(y + step * 0.5);
                let part = if side < 0.0 { Area { x0: area.x0, x1: x, y0: y, y1: y + step } } else { Area { x0: x, x1: area.x1, y0: y, y1: y + step } };
                to.within(part, |to| word(to, b, name, 0.0, GROUND));
                y += step;
            }
        });
    }
    // 刃の通った跡
    let sharp = push * (1.0 - busy);
    if sharp > 0.0 && open <= 0.0 {
        let (y0, y1) = (area.y0 - 8.0, area.y1 + 8.0);
        let line = |y: f32| at(seam + (mid.y - y) * LEAN, y);
        to.line(line(y0), line(mix(y0, y1, sharp)), 1.2, sheet::INK);
        to.within(area, |to| to.line(line(y0), line(mix(y0, y1, sharp)), 1.8, GROUND));
    }
}

fn strike(b: &Beat, name: &str, to: &mut Sheet) {
    let area = b.area;
    let mid = b.mid();
    let (w, _) = b.size();
    let floor = area.y1 - 6.0;
    let tall = floor - area.y0;
    let push = b.push(0.0, 6.0, 0.085) + b.after(0.0, 6.0, 0.085);
    // 高さが減った分だけ、横へ広がる。面積はほとんど変わらない
    let now = tall * (1.0 - 0.32 * push);
    let half = ((w - 14.0) * 0.5 * (tall / now).powf(0.42)).min(w * 0.5 + 4.0);
    let top = floor - now;
    let belly = 5.0 * push;
    let side = |s: f32| (0..=8).map(move |i| i as f32 / 8.0).map(move |u| at(mid.x + s * (half - belly * 0.5 + belly * (PI * u).sin()), mix(top, floor, u)));
    if push.abs() < 0.002 {
        slab(to, Area { x0: mid.x - half, x1: mid.x + half, y0: area.y0, y1: floor }, sheet::INK);
    } else {
        to.fill(side(1.0).chain(side(-1.0).collect::<Vec<_>>().into_iter().rev()), sheet::INK);
    }
    to.fitted(name, at(mid.x, (top + floor) * 0.5 + 5.0), NAME, GROUND, Side::Middle, w - 28.0);
    to.line(at(area.x0, area.y1 - 1.5), at(area.x1, area.y1 - 1.5), THIN, FAINT);
    if b.way > 0.0 {
        to.line(at(area.x0, area.y1 - 1.5), at(mix(area.x0, area.x1, b.way), area.y1 - 1.5), 3.0, sheet::INK);
    }
    let since = b.run().or((b.full >= 0.0).then_some(b.full));
    if let Some(t) = since {
        // 床との角から、放射に飛ぶ。根元があとから追いつき、消える
        let (head, tail) = (land(t / 0.24), land((t - 0.07) / 0.25));
        if tail < 0.98 {
            for i in 0..8 {
                let (s, k) = (if i % 2 == 0 { -1.0 } else { 1.0 }, (i / 2) as f32);
                let ((sin, cos), far) = ((0.1 + 0.4 * k).sin_cos(), 15.0 - 1.5 * k);
                let spark = |x: f32| at(mid.x + s * (half + 2.5 + cos * far * x), floor - 1.0 - sin * far * x);
                to.line(spark(tail), spark(head), 1.4, sheet::INK);
            }
        }
    }
}

fn stack(b: &Beat, name: &str, to: &mut Sheet) {
    const LINES: usize = 5;
    let area = b.area;
    let mid = b.mid();
    let busy = b.busy();
    let first = area.y0 + 23.0_f32.min(b.size().1 * 0.6);
    let pushed = |x: f32, i: usize| {
        let late = (LINES - 1 - i) as f32 * 0.02 + (x - b.from.x).abs() * 0.0007;
        b.push(late, 3.8, 0.1) * (1.0 - busy) + b.after(late, 3.8, 0.1)
    };
    let drop = pushed(mid.x, 0);
    to.fitted(name, at(mid.x, area.y0 + 14.0 + 5.0 * drop), NAME, sheet::INK, Side::Middle, b.size().0 - 6.0);
    // 下の線より下には行かない。隣と、これだけは空ける
    let height = |x: f32, i: usize| {
        (i..LINES).rev().fold(area.y1 + 0.65, |below, k| {
            let (rest, down) = (mix(first, area.y1 - 0.6, k as f32 / (LINES - 1) as f32), area.y1 - 0.6 - (LINES - 1 - k) as f32 * 1.25);
            mix(rest, down, pushed(x, k)).min(below - 1.25)
        })
    };
    for i in 0..LINES {
        let path: Vec<_> = (0..=20).map(|k| mix(area.x0, area.x1, k as f32 / 20.0)).map(|x| at(x, height(x, i))).collect();
        // 下の線ほど濃い。奥へ重なって見える
        let shade = Shade(sheet::INK.0, mix(mix(0.34, 1.0, i as f32 / (LINES - 1) as f32), 1.0, drop.clamp(0.0, 1.0)));
        to.path(path.iter().copied(), 1.5, shade);
        let part = (b.way * LINES as f32 - (LINES - 1 - i) as f32).clamp(0.0, 1.0);
        if part > 0.0 {
            let end = mix(area.x0, area.x1, part);
            let rest = path.iter().copied().filter(|p| p.x < end).chain([at(end, height(end, i))]);
            to.path(rest, 3.4, sheet::INK);
        }
    }
}

fn curl(b: &Beat, name: &str, to: &mut Sheet) {
    let mid = b.mid();
    let (w, h) = b.size();
    let r = h * 0.5 - 2.0;
    let flat = (w - 4.0 - 2.0 * r).max(0.0) * 0.5;
    let whole = 2.0 * flat + PI * r;
    let rest = w * 0.17;
    let busy = b.busy();
    let bend = if b.full >= 0.0 { 1.0 - land(span(b.full, 0.3, 0.6)) } else { (b.push(0.0, 3.6, 0.1) * 1.03).min(1.0) };
    let bend = mix(bend, mix(bend.min(0.32), 1.0, b.way), busy);
    // 曲がり具合は長さより先に立ち上がる。伸びきる前から、もう巻き始めている
    let turn = if bend > 0.0 { bend.min(1.0).powf(0.55) } else { bend * 0.4 } / r;
    let long = mix(rest, whole, bend).max(rest * 0.4);
    let fly = (4.0 * bend * (1.0 - bend)).clamp(0.0, 1.0);
    let thick = mix(5.0, 2.4, bend.clamp(0.0, 1.0));
    let arm = |side: f32| {
        const N: usize = 44;
        let ds = long / N as f32;
        let (mut p, mut way) = (at(mid.x, b.area.y1 - 2.0), 0.0_f32);
        (0..=N)
            .map(|i| {
                let here = p;
                let s = (i as f32 + 0.5) * ds;
                // 曲がるのは、下の平らな所を過ぎて、上の平らな所に着くまで
                let on = ((s - flat) / ds + 0.5).clamp(0.0, 1.0) - ((s - flat - PI * r) / ds + 0.5).clamp(0.0, 1.0);
                let next = way + on * turn * ds;
                let half = (way + next) * 0.5;
                p = at(p.x + side * half.cos() * ds, p.y - half.sin() * ds);
                way = next;
                (here, thick * mix(1.0, 1.0 - 0.9 * i as f32 / N as f32, fly))
            })
            .collect::<Vec<_>>()
    };
    word(to, b, name, -1.0, sheet::INK);
    to.taper(arm(-1.0).into_iter().rev().chain(arm(1.0).into_iter().skip(1)), sheet::INK);
    let flash = b.flash();
    if flash > 0.0 {
        let ink = Area { y0: mix(b.area.y1, b.area.y0, flash), ..b.area };
        let cap = |x: f32, from: f32| (0..=20).map(move |i| (from + PI * i as f32 / 20.0).sin_cos()).map(move |(sin, cos)| at(x + sin * (r + 1.0), mid.y - cos * (r + 1.0)));
        to.within(ink, |to| {
            to.fill(cap(mid.x + flat, 0.0).chain(cap(mid.x - flat, PI)), sheet::INK);
            word(to, b, name, -1.0, GROUND);
        });
    }
}

fn twang(b: &Beat, name: &str, to: &mut Sheet) {
    let area = b.area;
    let (w, h) = b.size();
    let deep = h * 0.18; // 太い線になっても、文字に触れない
    let near = ((b.from.x - area.x0) / w).clamp(0.12, 0.88);
    let tent = |s: f32| if s < near { s / near } else { (1.0 - s) / (1.0 - near) };
    // はじいた弦。三角の形を、倍音に分けて、高いものほど早く消す。倍音ごとの今の大きさは、先に 1 度だけ計算する
    let rings = |near: f32, t: f32, size: f32| {
        [0.0; 24].iter().enumerate().map(|(i, _)| {
            let n = (i + 1) as f32;
            let a = 2.0 * (n * PI * near).sin() / (n * n * PI * PI * near * (1.0 - near));
            size * a * (TAU * 6.5 * n * t).cos() * (-t * (1.6 + 1.6 * n)).exp() * (1.0 - ease(span(t, 0.6, 1.0)))
        }).collect::<Vec<_>>()
    };
    let tones = match b.run() {
        Some(t) => rings(near, t, b.top()),
        None if b.full >= 0.0 => rings(0.5, b.full, 1.0),
        None => Vec::new(),
    };
    let push = if b.run().is_some() { 0.0 } else { b.push(0.0, 0.0, 1.0) };
    let shape = |s: f32| tent(s) * push + tones.iter().enumerate().map(|(i, size)| size * ((i + 1) as f32 * PI * s).sin()).sum::<f32>();
    word(to, b, name, 0.0, sheet::INK);
    for (y, way) in [(area.y0 + 2.0, 1.0), (area.y1 - 2.0, -1.0)] {
        let line = |end: f32| (0..=64).map(move |i| i as f32 / 64.0 * end).map(move |s| at(mix(area.x0, area.x1, s), y + way * deep * shape(s))).collect::<Vec<_>>();
        to.path(line(1.0), 2.4, sheet::INK);
        if b.way > 0.0 {
            to.path(line(b.way), mix(2.4, 6.0, ease(b.way / 0.06)), sheet::INK);
        }
    }
}

fn keys(b: &Beat, name: &str, to: &mut Sheet) {
    const SPACE: f32 = 2.4; // 鍵と鍵の間
    let mid = b.mid();
    // どの鍵も同じ幅。隣の字とぶつからない、いちばん狭い間隔にそろえる。入らなければ字ごと小さくし、それでも入らなければ … で切る
    let mut name: Vec<char> = name.chars().collect();
    let (count, need, pitch) = loop {
        let sizes: Vec<f32> = name.iter().map(|letter| wide(letter.encode_utf8(&mut [0; 4]), NAME)).collect();
        let need = sizes.windows(2).map(|two| (two[0] + two[1]) * 0.5 + 1.4).fold(10.0, f32::max);
        let count = name.len().max(1);
        let pitch = need.min((b.size().0 + SPACE) / count as f32);
        if pitch >= need * 0.78 || count < 3 {
            break (count, need, pitch);
        }
        name.truncate(count - 2);
        while name.last() == Some(&' ') {
            name.pop();
        }
        name.push('…');
    };
    let how = Type { size: NAME.size * pitch / need, ..NAME };
    let left = mid.x - (pitch * count as f32 - SPACE) * 0.5;
    let busy = b.busy();
    for (i, letter) in name.into_iter().enumerate().filter(|one| one.1 != ' ') {
        let (x0, x1) = (left + pitch * i as f32, left + pitch * (i + 1) as f32 - SPACE);
        let x = (x0 + x1) * 0.5;
        let far = (x - b.from.x).abs();
        let near = bell(far, 17.0);
        let mut drop = 6.5 * near * b.push(0.0, 5.0, 0.07);
        if let Some(t) = b.run() {
            let late = far * 0.0021;
            drop += 6.0 * (1.0 - near) * bump((t - late) / 0.17) * (-late * 2.0).exp();
        }
        if b.full >= 0.0 {
            drop -= 6.0 * bump((b.full - i as f32 * 0.028) / 0.2);
        }
        let on = (b.way * count as f32 - i as f32).clamp(0.0, 1.0);
        let y = mid.y + 3.0 + drop;
        to.text(letter.encode_utf8(&mut [0; 4]), at(x, y), how, sheet::INK, Side::Middle);
        let bar = |x1: f32, thick: f32, shade: Shade, to: &mut Sheet| to.fill([at(x0, y + 7.0), at(x1, y + 7.0), at(x1, y + 7.0 + thick), at(x0, y + 7.0 + thick)], shade);
        bar(x1, mix(4.5, 1.2, busy), Shade(sheet::INK.0, mix(1.0, FAINT.1, busy)), to);
        if on > 0.0 {
            // 進んだ所は、もとより太くなる
            bar(mix(x0, x1, on), mix(4.5, 7.0, busy), sheet::INK, to);
        }
    }
}

fn eclipse(b: &Beat, name: &str, to: &mut Sheet) {
    let mid = b.mid();
    let (w, h) = b.size();
    let r = (h * 0.36).min(16.0);
    let (name, how) = fit(name, NAME, w - 2.0 * r - 10.0);
    let sun = at(mid.x - (2.0 * r + 10.0 + wide(&name, how)) * 0.5 + r, mid.y);
    let side = if b.from.x < sun.x { -1.0 } else { 1.0 };
    let push = b.push(0.0, 0.0, 1.0);
    let glow = if b.full >= 0.0 { bump(b.full / 0.45) } else { b.run().map_or(push.powi(3), |t| (-t / 0.09).exp()) * (1.0 - b.busy()) };
    let size = r * (1.0 + if b.full >= 0.0 { 0.12 * bump(b.full / 0.3) } else { 0.0 });
    to.dot(sun, size, sheet::INK);
    // 影は指の側から入り、離すと、そのまま反対へ抜ける
    let off = match b.run() {
        Some(t) => -side * land(t / 0.34) * mix(1.0, b.way, b.busy()),
        None if b.way > 0.0 && !b.hold => -side * mix(1.0, b.way, b.busy()),
        None => side * (1.0 - push - b.way * push),
    } * 2.0;
    if off.abs() < 1.99 && b.full < 0.0 {
        to.dot(at(sun.x + off * r, sun.y - off * r * 0.18), r * 0.9, GROUND);
    }
    // 進んだ分だけ、光の輪がまわりに伸びる。影が抜けたあとも、どこまで来たかが分かる
    if b.way > 0.0 {
        to.arc(sun, r + 4.0, 0.0, b.way, 2.0 * ease(b.way / 0.06), sheet::INK);
    }
    if glow > 0.01 {
        for i in 0..18 {
            let (sin, cos) = (TAU * i as f32 / 18.0).sin_cos();
            let end = r + 2.4 + if i % 3 == 0 { 6.0 } else { 3.2 } * glow;
            to.line(at(sun.x + sin * (r + 2.2), sun.y - cos * (r + 2.2)), at(sun.x + sin * end, sun.y - cos * end), 1.2, sheet::INK);
        }
    }
    to.text(&name, at(sun.x + r + 10.0, mid.y + 5.0), how, sheet::INK, Side::Left);
}

fn ripple(b: &Beat, name: &str, to: &mut Sheet) {
    let area = b.area;
    let mid = b.mid();
    let (w, h) = b.size();
    let lines = (h / 5.4).round().max(4.0) as usize;
    let half = wide(name, NAME).min(w - 14.0) * 0.5 + 7.0;
    let push = if b.run().is_some() { 0.0 } else { b.push(0.0, 0.0, 1.0) };
    let wave = |p: Point, from: Point, t: f32, size: f32| {
        let far = ((p.x - from.x).powi(2) + (p.y - from.y).powi(2)).sqrt();
        let front = far - 230.0 * t;
        size * (-(front / 20.0).powi(2)).exp() * (front * 0.24).cos() * (-t / 0.42).exp()
    };
    let off = |p: Point| {
        let (dx, dy) = (p.x - b.from.x, p.y - b.from.y);
        let mut y = push * 8.5 * dy / (dy.abs() + 4.0) * bell(dx, 21.0) * (-dy.abs() / 26.0).exp();
        if let Some(t) = b.run() {
            y += wave(p, b.from, t, 5.0 * ease(t / 0.05)) + b.top() * 8.5 * dy / (dy.abs() + 4.0) * bell(dx, 21.0) * (-dy.abs() / 26.0).exp() * (-t / 0.05).exp();
        }
        if b.full >= 0.0 {
            y += wave(p, mid, b.full, 5.0 * ease(b.full / 0.05));
        }
        y
    };
    for i in 0..=lines {
        let y = mix(area.y0, area.y1, i as f32 / lines as f32);
        // 文字の高さにある線は、文字をよけて 2 つに分かれる
        let cuts = if (y - mid.y).abs() < 9.5 { vec![(area.x0, mid.x - half), (mid.x + half, area.x1)] } else { vec![(area.x0, area.x1)] };
        for (x0, x1) in cuts {
            if x1 - x0 < 2.0 {
                continue;
            }
            let run = |x1: f32| {
                let n = ((x1 - x0) / 3.0).ceil().max(1.0) as usize;
                (0..=n).map(move |k| mix(x0, x1, k as f32 / n as f32)).map(move |x| at(x, y + off(at(x, y)))).collect::<Vec<_>>()
            };
            to.path(run(x1), 1.3, sheet::INK);
            let end = mix(area.x0, area.x1, b.way).min(x1);
            if b.way > 0.0 && end > x0 + 0.5 {
                to.path(run(end), 3.2, sheet::INK);
            }
        }
    }
    word(to, b, name, 0.0, sheet::INK);
}

fn shut(b: &Beat, name: &str, to: &mut Sheet) {
    let area = b.area;
    let (w, h) = b.size();
    let busy = b.busy();
    let ring = b.run().map_or(b.push(0.0, 0.0, 1.0), |_| b.push(0.0, 3.4, 0.085));
    let push = ring * (1.0 - busy) + b.flash();
    let shut = h * 0.5 + 0.6; // 閉じたとき、合わせ目に地の色が見えないように、少し重ねる
    let thick = mix(5.0, shut, push).clamp(1.5, shut);
    word(to, b, name, 0.0, sheet::INK);
    let bars = [Area { y1: area.y0 + thick, ..area }, Area { y0: area.y1 - thick, ..area }];
    for (i, bar) in bars.into_iter().enumerate() {
        if busy <= 0.0 {
            flood(to, b, name, bar);
            continue;
        }
        // 上は左から、下は右から進む
        let edge = if i == 0 { Area { y1: bar.y0 + 1.2, ..bar } } else { Area { y0: bar.y1 - 1.2, ..bar } };
        slab(to, edge, FAINT);
        to.faded(1.0 - busy, |to| flood(to, b, name, bar));
        let long = w * b.way;
        slab(to, if i == 0 { Area { x1: bar.x0 + long, ..bar } } else { Area { x0: bar.x1 - long, ..bar } }, sheet::INK);
    }
}

fn halftone(b: &Beat, name: &str, to: &mut Sheet) {
    const CELL: f32 = 5.0;
    let area = b.area;
    let mid = b.mid();
    let (w, h) = b.size();
    let rows = (((h - 21.0) / CELL).round() as usize).max(2);
    let columns = (w / CELL).floor() as usize;
    let left = mid.x - columns as f32 * CELL * 0.5;
    let busy = b.busy();
    let push = if b.run().is_some() { 0.0 } else { b.push(0.0, 0.0, 1.0) };
    to.fitted(name, at(mid.x, area.y0 + 13.0), NAME, sheet::INK, Side::Middle, w - 6.0);
    let dots = (0..rows * columns).map(|i| {
        let (row, column) = (i / columns, i % columns);
        let p = at(left + (column as f32 + 0.5) * CELL, area.y1 - (rows - 1 - row) as f32 * CELL - CELL * 0.5);
        let dx = p.x - b.from.x;
        let mut size = mix(0.3, 0.86, row as f32 / (rows - 1) as f32);
        size += 0.75 * push * bell(dx, 20.0);
        if let Some(t) = b.run() {
            size += b.top() * 0.75 * bell(dx, 20.0) * (-t / 0.06).exp() + 0.75 * bell(dx.abs() - 240.0 * t, 15.0) * (-t / 0.4).exp() * span(t, 0.0, 0.05);
        }
        if b.full >= 0.0 {
            size += 0.75 * bell(p.x - area.x0 - 320.0 * b.full, 18.0);
        }
        let on = (b.way * columns as f32 - column as f32).clamp(0.0, 1.0);
        (p, CELL * 0.5 * mix(size, mix(0.3, 1.18, on), busy).min(1.3))
    });
    to.dots(dots.collect::<Vec<_>>(), sheet::INK);
}

fn well(b: &Beat, name: &str, to: &mut Sheet) {
    const FRAMES: usize = 5;
    let mid = b.mid();
    let (w, h) = b.size();
    let gap = h * 0.052;
    // 奥の枠ほど遅れて沈む。見ている向きは、指と反対へずれる
    let lean = at((mid.x - b.from.x) / w, (mid.y - b.from.y) / h);
    let sink = |i: f32| {
        let late = i * 0.017;
        b.push(late, 4.4, 0.11) + b.after(late, 4.4, 0.11)
    };
    let frame = |i: f32| {
        let p = sink(i);
        let inset = i * gap * (1.0 + 0.55 * p);
        let (dx, dy) = (lean.x * i * p * 6.0, lean.y * i * p * 2.6);
        Area { x0: b.area.x0 + inset * 1.5 + dx, x1: b.area.x1 - inset * 1.5 + dx, y0: b.area.y0 + inset + dy, y1: b.area.y1 - inset + dy }
    };
    for i in 0..FRAMES {
        let area = frame(i as f32);
        let shade = Shade(sheet::INK.0, mix(1.0, 0.3, i as f32 / (FRAMES - 1) as f32));
        to.taper([at(area.x0, area.y0), at(area.x1, area.y0), at(area.x1, area.y1), at(area.x0, area.y1)].iter().chain([&at(area.x0, area.y0 - 0.6)]).map(|&p| (p, 1.2)), shade);
        let part = (b.way * FRAMES as f32 - i as f32).clamp(0.0, 1.0);
        along(to, area.grown(0.6), 0.0, part, 2.6, sheet::INK);
    }
    let p = sink(FRAMES as f32);
    let how = Type { size: NAME.size * (1.0 - 0.2 * p), ..NAME };
    let last = FRAMES as f32;
    to.fitted(name, at(mid.x + lean.x * last * p * 6.0, mid.y + 5.0 - 1.0 * p + lean.y * last * p * 2.6), how, sheet::INK, Side::Middle, w - 30.0);
}
