//! 標準の画面。つまみの一覧から、部品の並びと、その描き方を決める。寸法は等倍での画素

use crate::glue::{Curve, ParamInfo, PluginInfo};
use crate::runtime::inspect::Place;
use crate::runtime::taste::{CYCLE, Wave};
use crate::view::canvas::Mark;
use crate::view::dial::{Dial, Fit, Form, Turn};
use crate::view::font::{self, Type};
use crate::view::gait::{Ends, Walk};
use crate::view::gauge::Gauge;
use crate::view::latch::{Flip, Latch};
use crate::view::line::{Area, Point, at};
use crate::view::look::{Look, is_switch};
use crate::view::motion::Leap;
use crate::view::piece::Piece;
use crate::view::sheet::{ALARM, BOLD, FAINT, INK, MARKS, NAME, PLAIN, SOFT, Shade, Sheet, Side, THIN, TITLE, Theme, UNIT, VALUE, between};

pub(crate) const MARGIN: f32 = 28.0;
const WIDE: f32 = 98.0; // 部品 1 つの幅
const STEP: f32 = 126.0; // 次の部品までの幅
pub(crate) const HEAD: f32 = 58.0; // 製品の名前の行
const TABS: f32 = 54.0; // ページの名前の行。ページが 1 つなら、ない
const TALL: f32 = 660.0; // 自動で並べるとき、1 枚で見せる高さの上限
const KNOB: f32 = 142.0; // つまみの行の高さ
const ROW: f32 = 58.0; // 選ぶものの行の高さ
const PRESS: (f32, f32) = (36.0, 48.0); // ボタンの高さと、次の行まで
const FOOT: f32 = 8.0;
const CAPTION: f32 = 20.0; // メーターの名前の行
const COLUMNS: usize = 6;
const RING: f32 = 46.0;

const REACH: f32 = 1.5 * std::f32::consts::PI * RING; // つまみの輪の長さ
const SLOT: f32 = 26.0; // 切り替えの線の長さ
const UNDER: f32 = 4.0; // 選んだものの下の線の太さ
const LABEL: f32 = 92.0; // つまみの、名前の行の頭
const FLAT: f32 = 76.0; // つまみの場所に置く、まっすぐな線の高さ

/// 描くときの、紙の側の決まり
#[derive(Clone, Copy)]
pub(crate) struct Paper {
    pub theme: Theme,
    pub zoom: f32,
    pub shift: Point, // 窓の形が合わないときに、まんなかへ寄せる分（等倍での画素）
}

/// 打っている途中の数
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Typing {
    pub part: usize,
    pub text: String,
    pub wrong: bool, // 読めない書き方だった
}

/// 値のほかに、部品の見た目を決めるもの
#[derive(Clone, Copy)]
pub(crate) struct Mood<'a> {
    pub focus: bool, // キーで動かす部品
    pub typing: Option<&'a Typing>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Knob,
    /// 段階を、つまみのように回して選ぶ
    Turn,
    /// 段階が 2 つで、Off と On
    Switch,
    /// 名前を並べて選ぶ
    Pick,
    /// 今のものだけを見せて、開いて選ぶ
    List,
}

/// 部品 1 つ
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub kind: Kind,
    pub param: usize, // `PluginInfo::params` の何番目か
    pub page: Option<usize>, // どのページでも見えるなら None
    pub area: Area,
}

/// 測った値を見せる所
#[derive(Clone, Copy, Debug)]
pub(crate) struct Meter {
    pub readout: usize, // `PluginInfo::readouts` の何番目か
    pub area: Area,     // 名前の行の下
}

/// 部品 1 つの、動いている様子
pub(crate) enum Pose {
    /// 標準の線
    Leap(Leap),
    /// 設定で選んだ見た目
    Walk { walk: Walk, wave: Box<Heard> },
    Dial { dial: Dial, turn: Box<Turn> },
    Latch { latch: Latch, flip: Box<Flip> },
}

/// 選んだ音の波形。つまみが動くと、今の形から新しい形へ、なめらかに移る
pub(crate) struct Heard {
    now: Wave,
    goal: Wave,
    pub due: bool, // 音の形が変わったかもしれない
    pub wait: f32, // 次に聞くまでの秒数
}

impl Heard {
    const PACE: f32 = 0.05;
    const EVERY: f32 = 1.0 / 15.0; // つまみを動かし続けている間、聞き直す間

    pub(crate) fn new(wave: Wave) -> Self {
        Heard { now: wave, goal: wave, due: false, wait: 0.0 }
    }
    pub(crate) fn hear(&mut self, wave: Wave) {
        (self.goal, self.due, self.wait) = (wave, false, Self::EVERY);
    }
    pub(crate) fn goal(&self) -> Wave {
        self.goal
    }
    pub(crate) fn is_moving(&self) -> bool {
        self.now != self.goal
    }
    /// 絵が変わるなら true
    pub(crate) fn step(&mut self, seconds: f32) -> bool {
        self.wait = (self.wait - seconds).max(0.0);
        if !self.is_moving() {
            return false;
        }
        let near = 1.0 - (-seconds / Self::PACE).exp();
        let far = self.now.iter().zip(&self.goal).map(|(now, goal)| (goal - now).abs()).fold(0.0, f32::max);
        if far < 0.004 {
            self.now = self.goal;
        } else {
            self.now.iter_mut().zip(&self.goal).for_each(|(now, goal)| *now += (goal - *now) * near);
        }
        true
    }
    fn at(&self, phase: f32) -> f32 {
        let place = phase * CYCLE as f32;
        let i = place as usize;
        let (a, b) = (self.now[i % CYCLE], self.now[(i + 1) % CYCLE]);
        a + (b - a) * place.fract()
    }
}

/// 画面 1 つの中身
pub(crate) struct Face {
    info: &'static PluginInfo,
    pub width: f32,
    pub height: f32,
    pub parts: Vec<Part>,
    /// どのページでも見える
    pub meters: Vec<Meter>,
    /// ボタンの場所。`PluginInfo::actions` と同じ並び。どのページでも見える
    pub buttons: Vec<Area>,
    top: f32, // つまみか、ページの名前の行が始まる所
    /// ページの名前と、その左の端、幅。1 つだけなら空
    pub tabs: Vec<Word>,
}

/// 横に並べる名前と、その左の端、幅
type Word = (&'static str, f32, f32);

/// 段階のあるつまみの部品と、使う列の数。1 列に入らない選択肢は、2 列ぶんまで使い、それでも入らなければ開いて選ぶ形にする
pub(crate) fn stepped(steps: &[&str]) -> (Kind, usize) {
    let need = steps.iter().map(|step| font::width(step, NAME)).sum::<f32>() + 14.0 * (steps.len() as f32 - 1.0);
    match need {
        _ if is_switch(steps) => (Kind::Switch, 1),
        need if need <= WIDE => (Kind::Pick, 1),
        need if need <= WIDE + STEP && steps.len() <= 4 => (Kind::Pick, 2),
        _ => (Kind::List, 1),
    }
}

/// 幅 `most` に入る大きさ。NAME より小さくはしない
fn smaller(text: &str, how: Type, most: f32) -> Type {
    Type { size: (how.size * most / font::width(text, how)).clamp(NAME.size, how.size), ..how }
}

/// 段階を、つまみの場所で回して選ぶか
fn turns(info: &ParamInfo) -> bool {
    info.curve == Curve::Step && matches!(look_of(info), Some(Look::Dial(_)))
}
/// つまみの場所に置くものと、その下に並べるもの
fn sorted(info: &PluginInfo, shown: &[usize]) -> (Vec<usize>, Vec<usize>) {
    shown.iter().partition(|&&i| info.params[i].curve != Curve::Step || turns(&info.params[i]))
}
/// 列の数。何行かになるなら、どの行も同じくらいの数にそろえる
fn columns(info: &PluginInfo, shown: &[usize]) -> usize {
    let (knobs, picks) = sorted(info, shown);
    let even = knobs.len().div_ceil(knobs.len().div_ceil(COLUMNS).max(1));
    even.max(picks.len()).clamp(3, COLUMNS)
}
fn across(columns: usize) -> f32 {
    MARGIN * 2.0 + STEP * columns as f32 - (STEP - WIDE)
}

/// 最後の、選ぶものの行：次に空いている列と、行の頭
type Room = Option<(usize, f32)>;

/// `top` から下へ、部品を並べる。戻り値は、部品と、下の端と、最後の行の空き
fn rows(info: &PluginInfo, shown: &[usize], columns: usize, page: Option<usize>, top: f32) -> (Vec<Part>, f32, Room) {
    let (knobs, picks) = sorted(info, shown);
    let (mut parts, mut y) = (Vec::new(), top);
    for row in knobs.chunks(columns) {
        for (i, &param) in row.iter().enumerate() {
            let kind = if turns(&info.params[param]) { Kind::Turn } else { Kind::Knob };
            parts.push(Part { kind, param, page, area: Area::of(MARGIN + STEP * i as f32, y, WIDE, KNOB - 28.0) });
        }
        y += KNOB;
    }
    let mut column = 0;
    for &param in &picks {
        let (kind, span) = stepped(info.params[param].steps);
        if column + span > columns {
            (column, y) = (0, y + ROW);
        }
        parts.push(Part { kind, param, page, area: Area::of(MARGIN + STEP * column as f32, y, WIDE + STEP * (span - 1) as f32, ROW - 14.0) });
        column += span;
    }
    if picks.is_empty() { (parts, y, None) } else { (parts, y + ROW, Some((column, y))) }
}

/// メーターが使う列の数
fn span_of(gauge: &Gauge) -> usize {
    ((gauge.area.1 - gauge.area.0 + STEP - WIDE) / STEP).ceil() as usize
}
/// メーターを 1 行に並べるのに要る列の数。入りきらなければ、窓のいちばん広い幅
fn spread(info: &PluginInfo) -> usize {
    info.readouts.iter().map(|r| span_of(r.look)).sum::<usize>().min(COLUMNS)
}
/// メーターを、製品の名前の下に、つまみと同じ列にそろえて並べる。戻り値は、メーターと、下の端
fn shelf(info: &PluginInfo, columns: usize) -> (Vec<Meter>, f32) {
    let (mut meters, mut y, mut readout) = (Vec::new(), HEAD - 6.0, 0);
    let all = info.readouts;
    while readout < all.len() {
        // この行に入る分
        let (from, mut used) = (readout, 0);
        while readout < all.len() && (used == 0 || used + span_of(all[readout].look) <= columns) {
            used += span_of(all[readout].look);
            readout += 1;
        }
        // 空いた列は、いちばん右の、横に広いものが使う
        let broad = (from..readout).rev().find(|&i| all[i].look.is_broad());
        let (mut column, mut high) = (0, 0.0_f32);
        for (i, it) in all.iter().enumerate().take(readout).skip(from) {
            let span = span_of(it.look) + if broad == Some(i) { columns.saturating_sub(used) } else { 0 };
            let wide = STEP * span as f32 - (STEP - WIDE);
            let h = it.look.gauge(it, wide).size().1;
            meters.push(Meter { readout: i, area: Area::of(MARGIN + STEP * column as f32, y + CAPTION, wide, h) });
            (column, high) = (column + span, high.max(CAPTION + h + 8.0));
        }
        y += high;
    }
    (meters, if all.is_empty() { HEAD } else { y + 6.0 })
}

/// ボタンを、つまみと同じ列にそろえて並べる。長い名前は 2 列ぶん使う。戻り値は、場所と、下の端。
/// 選ぶものの右に全部が入るなら、そこに置く（文字の高さと、下の線がそろう）。入らなければ、いちばん下の行
fn bottom(info: &PluginInfo, columns: usize, top: f32, room: Room) -> (Vec<Area>, f32) {
    let span_of = |name| if font::width(name, NAME) + 20.0 > WIDE { 2 } else { 1 };
    let need: usize = info.actions.iter().map(|action| span_of(action.name)).sum();
    let room = room.filter(|(column, _)| column + need <= columns);
    let (mut areas, (mut column, mut y)) = (Vec::new(), room.map_or((0, top + 2.0), |(column, y)| (column, y - 4.0)));
    for action in info.actions {
        let span = span_of(action.name);
        if column + span > columns {
            (column, y) = (0, y + PRESS.1);
        }
        areas.push(Area::of(MARGIN + STEP * column as f32, y, WIDE + STEP * (span - 1) as f32, PRESS.0));
        column += span;
    }
    (areas, if info.actions.is_empty() || room.is_some() { top } else { y + PRESS.1 + 2.0 })
}

/// 名前を左から並べる。入りきらなければ、同じ幅ずつ分ける
fn side_by_side(names: impl Iterator<Item = &'static str> + Clone, room: f32) -> Vec<Word> {
    let count = names.clone().count() as f32;
    let widths = names.clone().map(|name| font::width(name, NAME)).collect::<Vec<_>>();
    let gap = ((room - widths.iter().sum::<f32>()) / (count - 1.0).max(1.0)).min(26.0);
    if gap < 12.0 {
        let one = room / count;
        return names.enumerate().map(|(i, name)| (name, one * i as f32, widths[i].min(one - 12.0))).collect();
    }
    let mut next = 0.0;
    let place = |(name, wide)| {
        let x = next;
        next += wide + gap;
        (name, x, wide)
    };
    names.zip(widths).map(place).collect()
}

impl Face {
    /// 標準の画面。つまみは上、選ぶものは下に並べ、Bypass は名前の行の右に置く
    pub(crate) fn standard(info: &'static PluginInfo) -> Self {
        let find = |&n: &u32| info.params.iter().position(|p| p.n == n && !p.is_bypass());
        let pages: Vec<Vec<usize>> = info.pages.iter().map(|page| page.params.iter().filter_map(find).collect()).collect();
        let mut every = pages.concat();
        if every.is_empty() {
            let is_shown = |own: bool| move |&i: &usize| info.params[i].slot.is_some() == own && !info.params[i].is_bypass();
            every = (0..info.params.len()).filter(is_shown(true)).chain((0..info.params.len()).filter(is_shown(false))).collect();
        }
        let own = columns(info, &every);
        let mut count = own.max(spread(info));
        let (mut meters, mut top) = shelf(info, count);
        let (mut parts, mut height, room) = rows(info, &every, own, None, top);
        let (mut buttons, mut end) = bottom(info, count, height, room);
        let mut tabs = Vec::new();
        // 自動で分けただけのページは、入るかぎり 1 枚で見せる
        if pages.len() > 1 && !(info.auto_pages && end <= TALL) {
            count = pages.iter().map(|page| columns(info, page)).max().unwrap_or(own).max(spread(info));
            (meters, top) = shelf(info, count);
            tabs = side_by_side(info.pages.iter().map(|page| page.name), across(count) - MARGIN * 2.0);
            (parts, height) = (Vec::new(), 0.0);
            for (i, page) in pages.iter().enumerate() {
                let (more, bottom, _) = rows(info, page, columns(info, page), Some(i), top + TABS);
                parts.extend(more);
                height = bottom.max(height);
            }
            (buttons, end) = self::bottom(info, count, height, None); // どのページでも同じ場所に見えるように、下の行へ
        }
        let width = across(count);
        if let Some(param) = info.params.iter().position(ParamInfo::is_bypass) {
            parts.push(Part { kind: Kind::Switch, param, page: None, area: Area::of(width - MARGIN - WIDE, 14.0, WIDE, 32.0) });
        }
        Face { info, width, height: end + FOOT, parts, meters, buttons, top, tabs }
    }

    pub(crate) fn place(&self, index: usize) -> Option<Place> {
        let Some(part) = self.parts.get(index) else {
            let index = index - self.parts.len();
            if let Some((button, a)) = index.checked_sub(self.meters.len()).map(|i| (i, self.buttons.get(i))) {
                let a = a?;
                return Some(Place { kind: 4, param: button as u32, page: -1, x: a.x0, y: a.y0, width: a.x1 - a.x0, height: a.y1 - a.y0 });
            }
            let Meter { readout, area: a } = self.meters[index];
            return Some(Place { kind: 3, param: readout as u32, page: -1, x: a.x0, y: a.y0 - CAPTION, width: a.x1 - a.x0, height: a.y1 - a.y0 + CAPTION });
        };
        let kind = match part.kind {
            Kind::Knob => 0,
            Kind::Switch => 1,
            Kind::Turn | Kind::Pick | Kind::List => 2,
        };
        let a = part.area;
        let page = part.page.map_or(-1, |page| page as i32);
        Some(Place { kind, param: self.info.params[part.param].n, page, x: a.x0, y: a.y0, width: a.x1 - a.x0, height: a.y1 - a.y0 })
    }

    /// 太い線の、行き先（始まりと終わり）
    pub(crate) fn goal(&self, part: &Part, values: &[f64]) -> (f32, f32) {
        let (info, value) = (&self.info.params[part.param], values[part.param]);
        match part.kind {
            Kind::Knob => {
                let (zero, value) = (zero_of(info), value.clamp(0.0, 1.0));
                let (from, to) = (value.min(zero) as f32, value.max(zero) as f32);
                // 0 の所でも、どこにあるかが見えるように、4 度ぶんは塗る
                let least = 4.0 / 270.0;
                let middle = ((from + to) * 0.5).clamp(least * 0.5, 1.0 - least * 0.5);
                let half = ((to - from) * 0.5).max(least * 0.5);
                ((middle - half).max(0.0) * REACH, (middle + half).min(1.0) * REACH)
            }
            Kind::Switch => (0.0, if value >= 0.5 { SLOT } else { 0.0 }),
            Kind::Pick => words(info, part.area).nth(value as usize).map_or((0.0, 0.0), |(_, x, wide)| (x, x + wide)),
            Kind::Turn | Kind::List => (0.0, 0.0),
        }
    }

    /// 動き終わった様子。`wave` は、音を聞くまでの波形
    pub(crate) fn pose(&self, part: &Part, values: &[f64], wave: impl Fn() -> Wave) -> Pose {
        let (info, value) = (&self.info.params[part.param], values[part.param]);
        match look_of(info) {
            Some(Look::Gait(gait)) => {
                let places: Vec<Ends> = words(info, part.area).map(|(_, x, wide)| (x, x + wide)).collect();
                Pose::Walk { walk: Walk::new(gait, places, part.area.x1 - part.area.x0, value as usize), wave: Box::new(Heard::new(wave())) }
            }
            Some(Look::Dial(dial)) => Pose::Dial { dial, turn: Box::new(Turn::new(value as f32, zero_of(info) as f32, info.steps.len())) },
            Some(Look::Latch(latch)) => Pose::Latch { latch, flip: Box::new(latch.start(value >= 0.5)) },
            None => Pose::Leap(Leap::at(self.goal(part, values))),
        }
    }

    /// 選んだつまみの見た目の、大きさと、(0, 0) の場所
    pub(crate) fn fit(&self, index: usize, dial: &Dial) -> (Fit, Point) {
        let area = self.parts[index].area;
        match dial.form {
            Form::Flat => (Fit { size: WIDE, long: WIDE, low: true }, at(area.x0, area.y0 + if dial.steps { FLAT - 12.0 } else { FLAT })),
            Form::Round | Form::Tight => (Fit { size: RING, long: STEP - 10.0, low: true }, middle(area)),
        }
    }

    /// 製品の名前
    pub(crate) fn title(&self, paper: &Paper) -> Vec<Mark> {
        let most = self.width - MARGIN * 3.0 - WIDE; // 右には Bypass がある
        paper.draw(|to| to.fitted(self.info.name.to_str().unwrap_or_default(), at(MARGIN, 36.0), TITLE, INK, Side::Left, most))
    }

    /// メーター 1 つと、その名前
    pub(crate) fn meter(&self, index: usize, paper: &Paper, piece: &dyn Piece) -> Vec<Mark> {
        let Meter { readout, area } = self.meters[index];
        paper.draw(|to| {
            to.fitted(self.info.readouts[readout].name, at(area.x0, area.y0 - 6.0), NAME, INK, Side::Left, area.x1 - area.x0);
            let from = self.meter_from(index);
            to.shifted(from.x, from.y, |to| piece.draw(to));
        })
    }
    /// メーターの、自分の中での (0, 0) の場所
    pub(crate) fn meter_from(&self, index: usize) -> Point {
        let Meter { readout, area } = self.meters[index];
        at(area.x0 - self.info.readouts[readout].look.area.0, area.y0)
    }
    /// その場所にあるボタン。少し外れていてもよい
    pub(crate) fn button(&self, p: Point) -> Option<usize> {
        self.buttons.iter().position(|area| area.grown(6.0).has(p))
    }
    /// その場所にあるメーター
    pub(crate) fn over(&self, p: Point) -> Option<usize> {
        self.meters.iter().position(|meter| meter.area.has(p))
    }

    /// 部品 1 つの、描くものの並び。`values` はホスト値で、`params` と同じ並び
    pub(crate) fn shapes(&self, index: usize, paper: &Paper, values: &[f64], pose: &Pose, mood: Mood) -> Vec<Mark> {
        let part = &self.parts[index];
        let (info, value) = (&self.info.params[part.param], values[part.param]);
        paper.draw(|to| {
            match pose {
                Pose::Leap(leap) => match (part.kind, leap.ends()) {
                    (Kind::Knob | Kind::Turn, ends) => {
                        to.ring(middle(part.area), RING, 0.0, 1.0, THIN, FAINT);
                        to.ring(middle(part.area), RING, ends.0 / REACH, ends.1 / REACH, BOLD, INK);
                        to.figure(part.area, info, value, Form::Round, mood.typing);
                    }
                    (Kind::Switch, ends) if info.is_bypass() => to.bypass(part.area, info, ends),
                    (Kind::Switch, ends) => to.switch(part.area, info, ends),
                    (Kind::Pick, ends) => to.names(part.area, &words(info, part.area).collect::<Vec<_>>(), ends, leap.thick()),
                    (Kind::List, _) => to.list(part.area, info, value),
                },
                Pose::Walk { walk, wave } => {
                    to.shifted(part.area.x0, part.area.y0 + 32.0, |to| walk.draw(to, info.steps, &|phase| wave.at(phase)));
                }
                Pose::Dial { dial, turn } => {
                    let (fit, from) = self.fit(index, dial);
                    to.shifted(from.x, from.y, |to| dial.draw(turn, &fit, to));
                    to.figure(part.area, info, value, dial.form, mood.typing);
                }
                Pose::Latch { latch, flip } => {
                    to.shifted(part.area.x0, part.area.y0 + 14.5, |to| latch.draw(flip, SLOT, to));
                    to.beside(part.area, info, flip.lit());
                }
            }
            if mood.focus {
                to.focus(part, info);
            }
        })
    }

    pub(crate) fn info(&self) -> &'static PluginInfo {
        self.info
    }
    pub(crate) fn param(&self, index: usize) -> &'static ParamInfo {
        &self.info.params[self.parts[index].param]
    }

    /// そのページの、その場所にある部品。少し外れていてもよい
    pub(crate) fn hit(&self, page: usize, p: Point) -> Option<usize> {
        self.parts.iter().position(|part| part.page.is_none_or(|own| own == page) && part.area.grown(8.0).has(p))
    }
    /// ページの名前の行。太い線は、今のページの下
    pub(crate) fn tabs(&self, paper: &Paper, line: &Leap) -> Vec<Mark> {
        paper.draw(|to| to.names(self.tab_area(), &self.tabs, line.ends(), line.thick()))
    }
    fn tab_area(&self) -> Area {
        Area::of(MARGIN, self.top - 4.0, self.width - MARGIN * 2.0, 34.0)
    }
    pub(crate) fn tab_line(&self, page: usize) -> (f32, f32) {
        self.tabs.get(page).map_or((0.0, 0.0), |(_, x, wide)| (*x, x + wide))
    }
    /// その場所にある、ページの名前
    pub(crate) fn tab(&self, p: Point) -> Option<usize> {
        let area = self.tab_area();
        if self.tabs.is_empty() || !(area.y0..area.y1).contains(&p.y) {
            return None;
        }
        self.tabs.iter().position(|(_, x, wide)| (area.x0 + x - 8.0..area.x0 + x + wide + 8.0).contains(&p.x))
    }
    /// つまみの、名前の行か。押すと、数を打てる
    pub(crate) fn is_label(&self, index: usize, p: Point) -> bool {
        self.parts[index].kind == Kind::Knob && p.y > self.parts[index].area.y0 + LABEL
    }
    /// 並べた名前のうち、いちばん近いもの
    pub(crate) fn word(&self, index: usize, p: Point) -> usize {
        let area = self.parts[index].area;
        let away = |(_, x, wide): (&str, f32, f32)| (p.x - area.x0 - x - wide * 0.5).abs() - wide * 0.5;
        words(self.param(index), area).map(away).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |(i, _)| i)
    }
}

impl Paper {
    pub(crate) fn draw(&self, draw: impl FnOnce(&mut Sheet)) -> Vec<Mark> {
        let mut to = Sheet::new(&self.theme, self.zoom);
        to.shifted(self.shift.x, self.shift.y, draw);
        to.out
    }
}

/// 設定で選んだ見た目。このつまみで使えないものなら None
fn look_of(info: &ParamInfo) -> Option<Look> {
    info.look.copied().filter(|look| look.suits(info.steps))
}
/// 太い線が伸び始める所。マイナスとプラスのあるものは、0 の所から伸びる
fn zero_of(info: &ParamInfo) -> f64 {
    let both = info.min < 0.0 && info.max > 0.0 && !matches!(info.curve, Curve::Fader | Curve::Step);
    if both { info.to_host(0.0) } else { 0.0 }
}
/// つまみの輪の中心
fn middle(area: Area) -> Point {
    at((area.x0 + area.x1) * 0.5, area.y0 + 49.0)
}

/// 並べて見せる段階
fn words(info: &ParamInfo, area: Area) -> impl Iterator<Item = Word> {
    let widths: Vec<f32> = info.steps.iter().map(|step| font::width(step, NAME)).collect();
    let room = (area.x1 - area.x0 - widths.iter().sum::<f32>()) / (widths.len() as f32 - 1.0).max(1.0);
    let mut next = 0.0;
    info.steps.iter().zip(widths).map(move |(step, wide)| {
        let x = next;
        next += wide + room.min(26.0);
        (*step, x, wide)
    })
}

/// 標準の画面だけで使う描き方
impl Sheet<'_> {
    /// キーで動かす部品の左に、短い線を立てる
    fn focus(&mut self, part: &Part, info: &ParamInfo) {
        let y = match part.kind {
            Kind::Knob | Kind::Turn => part.area.y0 + 99.0,
            _ if info.is_bypass() => part.area.y0 + 17.0,
            _ => part.area.y0 + 14.0,
        };
        let x = if info.is_bypass() { part.area.x1 + 8.0 } else { part.area.x0 - 9.0 };
        self.line(at(x, y - 7.0), at(x, y + 7.0), 3.0, INK);
    }

    /// つまみの、数と名前
    fn figure(&mut self, area: Area, info: &ParamInfo, value: f64, form: Form, typing: Option<&Typing>) {
        let mid = middle(area);
        self.fitted(info.name, at(mid.x, mid.y + RING + 9.0), NAME, INK, Side::Middle, STEP - 14.0);
        // 数の大きさ、入る幅、線のずれ
        let (how, room, most) = match form {
            Form::Round => (VALUE, 70.0, 74.0),
            Form::Tight => (Type { size: 18.0, ..VALUE }, 36.0, 38.0),
            Form::Flat => (VALUE, 70.0, WIDE),
        };
        if let Some(typing) = typing {
            // 打っている間は、数の下に線を引き、終わりに縦の線を立てる。読めなければ、線を知らせの色にする
            let shade = if typing.wrong { ALARM } else { INK };
            let wide = font::width(&typing.text, how).min(room);
            let q = how.size / VALUE.size;
            self.fitted(&typing.text, at(mid.x, mid.y + 8.0), how, INK, Side::Middle, room);
            self.line(at(mid.x + wide * 0.5 + 2.5, mid.y + 8.0 - 21.0 * q), at(mid.x + wide * 0.5 + 2.5, mid.y + 10.0), 1.6, shade);
            let half = if form == Form::Tight { 16.0 } else { 24.0 };
            self.line(at(mid.x - half, mid.y + 17.0), at(mid.x + half, mid.y + 17.0), 2.4, shade);
            return;
        }
        let shown = info.format(value);
        if info.curve == Curve::Step {
            return match form {
                Form::Flat => self.fitted(&shown, at(mid.x, mid.y - 7.0), smaller(&shown, how, most), INK, Side::Middle, most),
                _ => self.inside(&shown, mid, how, most),
            };
        }
        // 数と単位を分けて、単位は小さく下に置く。% は数のすぐ下
        let split = shown.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c))).filter(|&i| i > 0);
        let (number, unit) = split.map_or((shown.as_str(), ""), |i| shown.split_at(i));
        let unit = unit.trim();
        if form == Form::Flat {
            // 線の上に、数と単位を 1 行で
            let gap = if unit.is_empty() { 0.0 } else { 4.0 + font::width(unit, UNIT) };
            let wide = font::width(number, how).min(most - gap);
            let x = mid.x - (wide + gap) * 0.5;
            self.fitted(number, at(x, mid.y + 8.0), how, INK, Side::Left, most - gap);
            return self.text(unit, at(x + wide + 4.0, mid.y + 8.0), UNIT, SOFT, Side::Left);
        }
        let lower = if form == Form::Tight { 7.0 } else if unit.is_empty() { 9.5 } else { 8.0 };
        self.fitted(number, at(mid.x, mid.y + lower), how, INK, Side::Middle, most);
        let (small, under) = if form == Form::Tight { (MARKS, 20.0) } else { (UNIT, 25.0) };
        self.text(unit, at(mid.x, mid.y + under), small, SOFT, Side::Middle);
    }

    /// 段階の名前を、輪の中に。1 行では小さくなりすぎるなら、言葉の間で 2 段に分ける
    fn inside(&mut self, name: &str, mid: Point, how: Type, most: f32) {
        let low = most * 0.9; // 2 段のときに、上と下で使える幅
        let broad = |(a, b): (&str, &str)| font::width(a, how).max(font::width(b, how));
        let halves = name.match_indices(' ').map(|(i, _)| (&name[..i], &name[i + 1..])).min_by(|a, b| broad(*a).total_cmp(&broad(*b)));
        if font::width(name, how) * 0.78 > most
            && let Some(two) = halves
        {
            let how = Type { size: (how.size * low / broad(two)).clamp(NAME.size, how.size * 0.7), ..how };
            self.fitted(two.0, at(mid.x, mid.y - 2.5), how, INK, Side::Middle, low);
            return self.fitted(two.1, at(mid.x, mid.y + how.size * 1.02 - 2.5), how, INK, Side::Middle, low);
        }
        let how = smaller(name, how, most);
        self.fitted(name, at(mid.x, mid.y + how.size * 0.35), how, INK, Side::Middle, most);
    }

    /// 名前を並べ、選んだものの下を太くする。`thick` は、太さが何倍か
    fn names(&mut self, area: Area, words: &[Word], (from, to): (f32, f32), thick: f32) {
        let y = area.y0 + 19.0;
        self.line(at(area.x0, y + 13.0), at(area.x1, y + 13.0), THIN, FAINT);
        for &(step, x, wide) in words {
            // 線が下にある分だけ、濃く、太くなる
            let on = ((to.min(x + wide) - from.max(x)) / wide).clamp(0.0, 1.0);
            self.fitted(step, at(area.x0 + x, y), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Left, wide + 0.5);
        }
        self.line(at(area.x0 + from, y + 13.0), at(area.x0 + to, y + 13.0), UNDER * thick, INK);
    }

    fn list(&mut self, area: Area, info: &ParamInfo, value: f64) {
        let y = area.y0 + 19.0;
        self.fitted(&info.format(value), at(area.x0, y), NAME, INK, Side::Left, area.x1 - area.x0 - 18.0);
        let mid = at(area.x1 - 6.0, y - 4.0);
        self.path([at(mid.x - 4.2, mid.y - 2.0), at(mid.x, mid.y + 2.2), at(mid.x + 4.2, mid.y - 2.0)], 1.4, INK);
        self.line(at(area.x0, y + 13.0), at(area.x1, y + 13.0), THIN, FAINT);
    }

    fn switch(&mut self, area: Area, info: &ParamInfo, (_, to): (f32, f32)) {
        self.slot(at(area.x0, area.y0 + 14.5), to, INK);
        self.beside(area, info, to / SLOT);
    }
    /// 切り替えの右の名前。入っているほど、濃く、太い
    fn beside(&mut self, area: Area, info: &ParamInfo, on: f32) {
        self.fitted(info.name, at(area.x0 + SLOT + 8.0, area.y0 + 19.0), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Left, WIDE - SLOT - 8.0);
    }

    /// 切り替えの線。入れると、左から太い線が伸びる
    fn slot(&mut self, from: Point, to: f32, shade: Shade) {
        self.line(from, at(from.x + SLOT, from.y), THIN, FAINT);
        if to > 0.0 {
            self.line(from, at(from.x + to, from.y), BOLD, shade);
        }
    }

    /// 名前の行の右。入っている間は、音が素通しなので、知らせの色にする
    fn bypass(&mut self, area: Area, info: &ParamInfo, (_, to): (f32, f32)) {
        let (y, on) = (area.y0 + 22.0, to / SLOT);
        self.text(info.name, at(area.x1, y), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Right);
        self.slot(at(area.x1 - font::width(info.name, NAME) - 8.0 - SLOT, y - 4.5), to, ALARM);
    }
}
