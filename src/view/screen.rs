//! 窓 1 枚の中身。値・時間・触れたことだけで決まり、OS の窓とは関係ない

use crate::effect::GRID;
use crate::glue::{Curve, PluginInfo, Reading};
use crate::runtime::inspect::Look;
use crate::view::button::Button;
use crate::view::canvas::{Canvas, Mark, Said, TILE, Tile};
use crate::view::font;
use crate::view::hand::{self, Do, Hand, Spot, Turn};
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Leap, Spring, ease, mix, span};
use crate::runtime::taste::{CYCLE, Wave};
use crate::runtime::wire::News;
use crate::view::parts::{Face, HEAD, Heard, Kind, MARGIN, Mood, Paper, Pose, Typing};
use crate::view::piece::{Change, Key, Phase, Piece, Sound, Touch, far};
use crate::view::sheet::{DARK, GROUND, INK, LIGHT, NAME, Side, THIN, Theme};

const LONG: f64 = 200.0; // これだけ引くと、端から端まで動く
const FINE: f64 = 0.125; // Shift を押している間の細かさ
const CLICK: f32 = 4.0; // これより動かなければ、押しただけとみなす
const ROW: f32 = 26.0; // 開いた一覧の、1 行の高さ
const COLUMN: f32 = 112.0; // 開いた一覧の、1 列の幅の下限
const MOST: usize = 24; // 打てる文字の数

/// 利用者がしたこと。番号は `PluginInfo::params` の何番目か
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Act {
    Grab(usize),
    /// ホスト値
    Turn(usize, f64),
    Free(usize),
    /// ボタンを押した。番号は `PluginInfo::actions` の何番目か
    Press(usize),
}

/// 押している途中のこと
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    /// 引いて動かしている。細かい動きをためるため、丸める前の値も持つ
    Drag { part: usize, last: Point, exact: f64 },
    /// 離すと決まる
    Press(usize),
    /// ページの名前の上
    Page(usize),
    /// メーターの上
    Meter(usize),
    Button(usize),
    /// 開いた一覧の上
    Choose,
}
impl Hold {
    fn hand(self) -> Hand {
        match self {
            Hold::Drag { .. } => Hand::Drag,
            Hold::Press(_) | Hold::Page(_) | Hold::Choose => Hand::Press,
            Hold::Meter(_) | Hold::Button(_) => Hand::Pass,
        }
    }
}

/// 開いた一覧
struct Open {
    part: usize,
    over: usize, // 印を付けている行
    way: Spring, // 0 で閉じ、1 で開いた形
    mark: Spring,
    slide: Spring, // 入りきらないときの、送った列の数
    closing: bool,
}

/// ホスト値を渡すと、選んだ音の 1 周期を返す。鳴らせなければ None
pub(crate) type Listen = Box<dyn FnMut(&[f64]) -> Option<Wave> + Send>;

fn sine() -> Wave {
    std::array::from_fn(|i| (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin())
}

pub(crate) struct Screen {
    pub face: Face,
    pub width: usize,
    pub height: usize,
    paper: Paper,
    poses: Vec<Pose>,
    pub meters: Vec<Box<dyn Piece>>, // face.meters と同じ並び
    pub buttons: Vec<Button>, // face.buttons と同じ並び
    pressed: Vec<usize>, // 決まったボタン。まだ渡していないもの
    over: Option<usize>,         // マウスが上にあるメーター
    page: usize,
    slide: Spring, // いま見えている所。ページの番号で数える
    tab: Leap,     // 今のページの下の線
    taste: Option<Listen>,
    shown: Vec<f64>, // 今描いてある値
    turned: bool, // 前に step() してから、窓の側で値を変えた
    stale: Vec<bool>, // 値のほかの理由で、描き直す部品。そのあとにボタン
    hold: Option<Hold>,
    open: Option<Open>,
    focus: Option<usize>, // キーで動かすもの。部品の数より大きければ、その先のボタン
    typing: Option<Typing>,
    pub canvas: Canvas,
}

/// 縦横の比が違うときに、入る大きさ
pub(crate) fn zoom_for(face: &Face, width: f32, height: f32) -> f32 {
    (width / face.width).min(height / face.height)
}

impl Screen {
    /// 初めの絵は、もう動き終わった形
    pub(crate) fn new(info: &'static PluginInfo, theme: Theme, zoom: f32, values: &[f64]) -> Self {
        let face = Face::standard(info);
        let size = ((face.width * zoom).ceil() as usize, (face.height * zoom).ceil() as usize);
        let poses = face.parts.iter().map(|part| face.pose(part, values, sine)).collect();
        let stale = vec![true; face.parts.len() + face.buttons.len()];
        let tab = Leap::at(face.tab_line(0));
        let meters = face.meters.iter().map(|meter| (&info.readouts[meter.readout], meter.area)).map(|(r, area)| r.look.gauge(r, area.x1 - area.x0)).collect();
        let buttons = info.actions.iter().zip(&face.buttons).map(|(action, &area)| Button::new(action.name, action.look, action.feel, area)).collect();
        let mut screen = Screen {
            face, width: 0, height: 0, paper: Paper { theme, zoom, shift: at(0.0, 0.0) }, poses, meters, buttons, pressed: Vec::new(), over: None, page: 0, slide: Spring::new(0.0), tab, taste: None, shown: values.into(), turned: false, stale, hold: None, open: None,
            focus: None, typing: None, canvas: Canvas::new(0, 0, theme.ground),
        };
        screen.lay(size, zoom);
        screen
    }

    /// 波形の線に使う、製品の音の聞き方を渡す。波形の線がなければ、受け取らない
    pub(crate) fn listen(&mut self, taste: impl FnOnce() -> Listen) {
        if !self.poses.iter().any(|pose| matches!(pose, Pose::Walk { walk, .. } if walk.hears())) {
            return;
        }
        let mut taste = taste();
        // 鳴らせない製品は、まっすぐな線になる
        let first = taste(&self.shown).unwrap_or([0.0; CYCLE]);
        for (pose, stale) in self.poses.iter_mut().zip(&mut self.stale) {
            if let Pose::Walk { wave, .. } = pose {
                (**wave, *stale) = (Heard::new(first), true);
            }
        }
        self.taste = Some(taste);
        self.redraw();
    }

    /// 大きさを変えて、全部を描き直す
    pub(crate) fn resize(&mut self, width: usize, height: usize) {
        self.lay((width, height), zoom_for(&self.face, width as f32, height as f32));
    }
    fn lay(&mut self, (width, height): (usize, usize), zoom: f32) {
        (self.width, self.height) = (width, height);
        let spare = |size: usize, own: f32| ((size as f32 / zoom - own) * 0.5).max(0.0);
        let shift = if width as f32 - self.face.width * zoom < 1.0 && height as f32 - self.face.height * zoom < 1.0 {
            at(0.0, 0.0) // 1 画素に満たない余りで、線の位置をずらさない
        } else {
            at(spare(width, self.face.width), spare(height, self.face.height))
        };
        self.paper = Paper { zoom, shift, ..self.paper };
        self.canvas = Canvas::new(width, height, self.paper.theme.ground);
        self.canvas.show(0, self.face.title(&self.paper));
        self.canvas.show(1, self.tabs());
        self.show_meters();
        self.stale.fill(true);
        self.redraw();
    }
    fn tabs(&self) -> Vec<Mark> {
        if self.face.tabs.is_empty() { Vec::new() } else { self.face.tabs(&self.paper, &self.tab) }
    }

    // ---- 測った値 ----

    /// 届いた音と値を、メーターに聞かせる
    pub(crate) fn hear(&mut self, news: &News) {
        for (meter, piece) in self.face.meters.iter().zip(&mut self.meters) {
            let sound = |which: usize| Sound { left: &news.sound[which][0], right: &news.sound[which][1], rate: news.rate };
            let ([left, right], rate) = match self.face.info().readouts[meter.readout].reading {
                Reading::Input => (news.sound[0].each_ref(), news.rate),
                Reading::Output => (news.sound[1].each_ref(), news.rate),
                Reading::Change => {
                    if !news.sound[1][0].is_empty() {
                        piece.weigh(&Change { before: sound(0), after: sound(1), late: news.late });
                    }
                    continue;
                }
                Reading::Drop { slot, .. } | Reading::Value { slot, .. } => ([&news.shown[slot]; 2], news.rate / GRID as f32),
            };
            if !left.is_empty() {
                piece.hear(&Sound { left, right, rate });
            }
        }
        for (action, button) in self.face.info().actions.iter().zip(&mut self.buttons) {
            button.hear(&news.shown[action.slot]);
        }
    }
    fn show_meters(&mut self) {
        for (i, piece) in self.meters.iter().enumerate() {
            let marks = self.face.meter(i, &self.paper, &**piece);
            self.canvas.show(2 + self.face.parts.len() + i, marks);
        }
    }
    /// メーターに触れたことを渡す。続けて 2 回押すと、初めの様子に戻る
    fn touch_meter(&mut self, i: usize, touch: &Touch) {
        let from = self.face.meter_from(i);
        let near = |p: Point| at(p.x - from.x, p.y - from.y);
        if touch.phase == Phase::Down && touch.taps == 2 {
            self.meters[i].reset();
        } else {
            self.meters[i].touch(&Touch { at: near(touch.at), from: near(touch.from), ..*touch });
        }
    }

    // ---- ページ ----

    /// ページをめくる。部品は、横に滑って入れ替わる
    fn leaf(&mut self, page: usize) {
        if page == self.page {
            return;
        }
        self.page = page;
        self.typing = None;
        if self.focus.and_then(|i| self.face.parts.get(i)?.page).is_some_and(|own| own != page) {
            self.look_at(None);
        }
    }
    /// 動かずに、そのページにする
    pub(crate) fn open_at(&mut self, page: usize) {
        self.leaf(page.min(self.face.tabs.len().max(1) - 1));
        (self.slide, self.tab) = (Spring::new(self.page as f32), Leap::at(self.face.tab_line(self.page)));
        self.lay((self.width, self.height), self.paper.zoom);
    }
    /// 部品を、横にどれだけずらして描くか。見えない所なら None
    fn off(&self, part: usize) -> Option<f32> {
        let off = self.face.parts[part].page.map_or(0.0, |page| page as f32 - self.slide.at);
        (off.abs() < 0.999).then_some(off * self.face.width)
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.face.hit(self.page, p)
    }

    /// 窓の画素を、等倍での場所にする
    pub(crate) fn place(&self, x: f32, y: f32) -> Point {
        at(x / self.paper.zoom - self.paper.shift.x, y / self.paper.zoom - self.paper.shift.y)
    }

    #[cfg(test)]
    pub(crate) fn theme(&self) -> Theme {
        self.paper.theme
    }
    #[cfg(test)]
    pub(crate) fn page(&self) -> usize {
        self.page
    }
    #[cfg(test)]
    pub(crate) fn zoom(&self) -> f32 {
        self.paper.zoom
    }

    /// 文字を打っている途中か。この間だけ、キーをホストから預かる
    pub(crate) fn writes(&self) -> bool {
        self.typing.is_some()
    }
    /// 動かしている途中のつまみ
    fn held(&self) -> Option<usize> {
        match self.hold {
            Some(Hold::Drag { part, .. }) => Some(self.face.parts[part].param),
            _ => None,
        }
    }

    // ---- 時間と値 ----

    /// ホストの値を届けて、`seconds` だけ時間を進める。まだ動いているものがあれば true。メーターは、音しだいなので数えない
    pub(crate) fn step(&mut self, values: &[f64], seconds: f32) -> bool {
        let held = self.held();
        let mut changed = false;
        for (i, part) in self.face.parts.iter().enumerate() {
            let k = part.param;
            // 自分で動かしている間は、ホストから遅れて返る古い値を使わない
            if held != Some(k) && values[k] != self.shown[k] {
                self.shown[k] = values[k];
                self.stale[i] = true;
                changed = true;
            }
        }
        changed |= std::mem::take(&mut self.turned);
        let mut moving = false;
        for (i, part) in self.face.parts.iter().enumerate() {
            let went = match &mut self.poses[i] {
                Pose::Leap(leap) => leap.step(self.face.goal(part, &self.shown), part.kind == Kind::Pick, seconds),
                Pose::Walk { walk, wave } => {
                    walk.pick(self.shown[part.param] as usize);
                    let walked = walk.step(seconds);
                    let mut heard = wave.step(seconds);
                    if let Some(taste) = self.taste.as_mut().filter(|_| walk.hears()) {
                        wave.due |= changed;
                        if wave.due && wave.wait == 0.0 {
                            // 聞けなければ、今の形のままにする
                            wave.hear(taste(&self.shown).unwrap_or(wave.goal()));
                        }
                        heard |= wave.due || wave.is_moving();
                    }
                    walked || heard
                }
                Pose::Dial { dial, turn } => {
                    turn.hold(held == Some(part.param));
                    dial.go(turn, self.shown[part.param] as f32);
                    dial.step(turn, seconds)
                }
                Pose::Latch { latch, flip } => {
                    (flip.on, flip.down) = (self.shown[part.param] >= 0.5, self.hold == Some(Hold::Press(i)));
                    latch.step(flip, seconds)
                }
            };
            if went {
                self.stale[i] = true;
                moving = true;
            }
        }
        for (i, button) in self.buttons.iter_mut().enumerate() {
            let (went, done) = button.step(seconds);
            if done {
                self.pressed.push(i);
            }
            self.stale[self.face.parts.len() + i] |= went;
            moving |= went;
        }
        if !self.face.tabs.is_empty() {
            if self.slide.go(self.page as f32, 0.05, 0.0008, seconds) {
                self.face.parts.iter().zip(&mut self.stale).for_each(|(part, stale)| *stale |= part.page.is_some());
                moving = true;
            }
            if self.tab.step(self.face.tab_line(self.page), true, seconds) {
                self.canvas.show(1, self.tabs());
                moving = true;
            }
        }
        if let Some(open) = &mut self.open {
            let (columns, rows) = grid(&self.face, open.part);
            let fit = shown_columns(&self.face);
            let column = open.over / rows;
            let slide = (column as f32 - fit as f32 + 1.0).max(0.0).min((columns.max(fit) - fit) as f32);
            let mut went = open.way.go(f32::from(!open.closing), 0.05, 0.002, seconds);
            went |= open.mark.go(open.over as f32, 0.03, 0.004, seconds);
            went |= open.slide.go(slide, 0.06, 0.002, seconds);
            let gone = open.closing && !went;
            if gone {
                self.open = None;
            }
            self.unroll();
            moving |= went;
        }
        if !self.meters.is_empty() {
            self.meters.iter_mut().for_each(|piece| {
                piece.step(seconds);
            });
            self.show_meters();
        }
        self.redraw();
        moving
    }

    fn redraw(&mut self) {
        for i in 0..self.face.parts.len() {
            if std::mem::take(&mut self.stale[i]) {
                let mood = Mood { focus: self.focus == Some(i), typing: self.typing.as_ref().filter(|typing| typing.part == i) };
                let marks = self.off(i).map_or(Vec::new(), |off| {
                    let paper = Paper { shift: at(self.paper.shift.x + off, self.paper.shift.y), ..self.paper };
                    self.face.shapes(i, &paper, &self.shown, &self.poses[i], mood)
                });
                self.canvas.show(2 + i, marks);
            }
        }
        let from = self.face.parts.len();
        for (i, button) in self.buttons.iter().enumerate() {
            if std::mem::take(&mut self.stale[from + i]) {
                let marks = self.paper.draw(|to| button.draw(to, self.focus == Some(from + i)));
                self.canvas.show(2 + from + self.meters.len() + i, marks);
            }
        }
    }

    /// 開いた一覧を描き直す
    fn unroll(&mut self) {
        let marks = self.open.as_ref().map_or(Vec::new(), |open| self.list(open));
        self.canvas.show(2 + self.face.parts.len() + self.meters.len() + self.buttons.len(), marks); // いちばん上
    }

    // ---- 描く ----

    /// 塗り直す所を塗って、1 枚ずつ渡す。戻り値は、塗った枚数
    pub(crate) fn paint(&mut self, give: impl FnMut(&Tile)) -> usize {
        self.canvas.paint(give)
    }
    /// 塗り直す所を塗って、窓 1 枚ぶんの場所に置く
    pub(crate) fn paint_into(&mut self, to: &mut [u32]) -> usize {
        let width = self.width;
        self.paint(|tile| {
            for y in 0..tile.height {
                let from = (tile.y + y) * width + tile.x;
                to[from..from + tile.width].copy_from_slice(&tile.pixels[y * TILE..][..tile.width]);
            }
        })
    }

    /// 一覧。名前の下の線が窓の幅まで伸びて、その下に名前が並ぶ
    fn list(&self, open: &Open) -> Vec<Mark> {
        let (part, info) = (&self.face.parts[open.part], self.face.param(open.part));
        let (_, rows) = grid(&self.face, open.part);
        let (t, wide) = (open.way.at.clamp(0.0, 1.0), column_width(&self.face, open.part));
        let (width, height) = (self.face.width, self.face.height);
        self.paper.draw(|to| {
            let top = HEAD - 8.0;
            to.faded(span(t, 0.0, 0.45), |to| to.block(Area { x0: 0.0, y0: top - 6.0, x1: width, y1: height }, GROUND));
            let y = mix(part.area.y0 + 32.0, top, ease(t));
            let (x0, x1) = (mix(part.area.x0, MARGIN, ease(t)), mix(part.area.x1, width - MARGIN, ease(t)));
            to.line(at(x0, y), at(x1, y), mix(THIN, 4.0, t), INK.times(mix(0.5, 1.0, t)));
            to.within(Area { x0: MARGIN - 14.0, y0: top, x1: width - MARGIN + 14.0, y1: height }, |to| {
                for (i, step) in info.steps.iter().enumerate() {
                    let (column, row) = (i / rows, i % rows);
                    let come = span(t, 0.2 + 0.05 * row as f32, 0.6 + 0.05 * row as f32);
                    let on = (1.0 - (open.mark.at - i as f32).abs()).clamp(0.0, 1.0);
                    let x = MARGIN + (column as f32 - open.slide.at) * wide;
                    let y = HEAD + 17.0 + ROW * row as f32;
                    if x < -wide || x > width {
                        continue;
                    }
                    to.fitted(step, at(x + 13.0 * on, y - 8.0 * (1.0 - ease(come))), NAME, INK.times((0.6 + 0.4 * on) * come), Side::Left, wide - 18.0);
                    to.line(at(x, y - 4.5 - 7.0 * on), at(x, y - 4.5 + 7.0 * on), 4.0, INK.times(on * come));
                }
            });
        })
    }

    // ---- 触れる ----

    /// 指やマウス。`acts` に、ホストへ伝えることを足す。どの場面で何をするかは、[`hand::next`] の表にある
    pub(crate) fn touch(&mut self, touch: &Touch, acts: &mut Vec<Act>) {
        let mut aim = None;
        let turn = match touch.phase {
            Phase::Down => {
                if self.hold.is_none() {
                    self.settle_keys(acts);
                }
                aim = self.aim(touch.at);
                Turn::Down(match aim.map(Hold::hand) {
                    None | Some(Hand::Idle) => Spot::Empty,
                    Some(Hand::Drag) if touch.taps == 2 => Spot::Twice,
                    Some(Hand::Drag) => Spot::Knob,
                    Some(Hand::Press) => Spot::Press,
                    Some(Hand::Pass) => Spot::Pass,
                })
            }
            Phase::Move | Phase::Over => Turn::Move,
            Phase::Up => Turn::Up,
            Phase::Leave => Turn::Lost,
            Phase::Wheel => Turn::Wheel,
        };
        let (to, act) = hand::next(self.hand(), turn);
        let own = self.hold.or(aim);
        self.hold = own.filter(|_| to != Hand::Idle);
        match (act, own) {
            (Do::Nothing | Do::Keys, _) => {}
            (Do::Again, _) => {
                self.hold = own;
                self.touch(&Touch { phase: Phase::Leave, ..*touch }, acts);
                self.touch(touch, acts);
            }
            (Do::Grab, Some(Hold::Drag { part, exact, .. })) => self.grab(part, exact, touch, acts),
            (Do::Default, Some(Hold::Drag { part, .. })) => self.set(self.face.parts[part].param, self.face.param(part).default_host(), acts),
            (Do::Pull, Some(Hold::Drag { part, last, exact })) => self.pull(part, last, exact, touch, acts),
            (Do::Free, Some(Hold::Drag { part, .. })) => acts.push(Act::Free(self.face.parts[part].param)),
            (Do::Follow, _) => self.follow(touch.at),
            (Do::Decide, Some(hold)) => self.decide(hold, touch, acts),
            (Do::Pass, Some(Hold::Meter(i))) => self.touch_meter(i, touch),
            (Do::Pass, Some(Hold::Button(i))) => self.touch_button(i, touch),
            (Do::Hover, _) => self.hover(touch),
            (Do::Nudge, _) => self.wheel(touch, acts),
            (Do::Grab | Do::Default | Do::Pull | Do::Free | Do::Decide | Do::Pass, _) => unreachable!("押しているものと、表が食い違う"),
        }
        if touch.phase == Phase::Leave
            && let Some(i) = self.over.take()
        {
            self.touch_meter(i, touch);
        }
        self.redraw();
    }
    pub(crate) fn hand(&self) -> Hand {
        self.hold.map_or(Hand::Idle, Hold::hand)
    }

    /// ほかを触った。打っていた数を決め、キーの行き先から外す
    fn settle_keys(&mut self, acts: &mut Vec<Act>) {
        if self.open.as_ref().is_some_and(|open| !open.closing) {
            return;
        }
        if !self.finish_typing(acts) {
            self.typing = None; // 読めないまま、ほかを触った
        }
        self.look_at(None);
    }
    /// ここを押すと、何を押したことになるか
    fn aim(&self, p: Point) -> Option<Hold> {
        if self.open.as_ref().is_some_and(|open| !open.closing) {
            return Some(Hold::Choose);
        }
        let other = || self.face.tab(p).map(Hold::Page).or_else(|| self.face.over(p).map(Hold::Meter)).or_else(|| self.face.button(p).map(Hold::Button));
        other().or_else(|| {
            let part = self.hit(p)?;
            if !matches!(self.face.parts[part].kind, Kind::Knob | Kind::Turn) || self.face.is_label(part, p) {
                return Some(Hold::Press(part));
            }
            Some(Hold::Drag { part, last: p, exact: self.shown[self.face.parts[part].param] / self.face.param(part).host_max() })
        })
    }
    /// 開いた一覧の、指の下の行に印を付ける
    fn follow(&mut self, p: Point) {
        if let (Some(i), Some(open)) = (self.row(p), &mut self.open) {
            open.over = i;
        }
    }
    /// 押さずに、上を通った
    fn hover(&mut self, touch: &Touch) {
        self.follow(touch.at);
        let touch = &Touch { phase: Phase::Over, ..*touch };
        let over = self.face.over(touch.at).filter(|_| self.open.is_none());
        if let Some(before) = self.over.filter(|_| self.over != over) {
            self.touch_meter(before, &Touch { phase: Phase::Leave, ..*touch });
        }
        self.over = over;
        if let Some(i) = over {
            self.touch_meter(i, touch);
        }
    }

    fn grab(&mut self, part: usize, mut exact: f64, touch: &Touch, acts: &mut Vec<Act>) {
        let param = self.face.parts[part].param;
        acts.push(Act::Grab(param));
        // 押した所へ飛ぶ見た目もある
        if let Pose::Dial { dial, turn } = &mut self.poses[part] {
            let (fit, from) = self.face.fit(part, dial);
            if let Some(to) = dial.press(turn, &fit, at(touch.at.x - from.x, touch.at.y - from.y)) {
                exact = to;
                let to = dial.snapped(turn, exact);
                self.turn_to(param, to, acts);
            }
        }
        self.hold = Some(Hold::Drag { part, last: touch.at, exact });
    }

    fn pull(&mut self, part: usize, last: Point, mut exact: f64, touch: &Touch, acts: &mut Vec<Act>) {
        let (param, info) = (self.face.parts[part].param, self.face.param(part));
        // 段階のあるものは、1 段ぶんを 36 画素で
        let long = if info.curve == Curve::Step { LONG.min(36.0 * info.host_max()) } else { LONG };
        let to = if let Pose::Dial { dial, turn } = &mut self.poses[part] {
            let (fit, from) = self.face.fit(part, dial);
            let near = |p: Point| at(p.x - from.x, p.y - from.y);
            exact = dial.pull(turn, &fit, (near(last), near(touch.at)), exact, long as f32, touch.fine);
            dial.snapped(turn, exact)
        } else {
            let moved = f64::from(touch.at.x - last.x - (touch.at.y - last.y));
            exact = (exact + moved / long * if touch.fine { FINE } else { 1.0 }).clamp(0.0, 1.0);
            exact
        };
        self.hold = Some(Hold::Drag { part, last: touch.at, exact });
        self.turn_to(param, to, acts);
    }

    /// 離すと決まるものを、離した
    fn decide(&mut self, hold: Hold, touch: &Touch, acts: &mut Vec<Act>) {
        match hold {
            Hold::Page(page) if self.face.tab(touch.at) == Some(page) => self.leaf(page),
            Hold::Press(part) if self.hit(touch.at) == Some(part) => {
                let param = self.face.parts[part].param;
                match self.face.parts[part].kind {
                    Kind::Knob if far(touch.at, touch.from) < CLICK => self.type_into(part, ""),
                    Kind::Knob | Kind::Turn => {}
                    Kind::Switch => self.set(param, 1.0 - self.shown[param], acts),
                    Kind::Pick => self.set(param, self.face.word(part, touch.at) as f64, acts),
                    Kind::List => self.unfold(part),
                }
            }
            Hold::Choose => {
                // 開いたときと同じ 1 回で、離しても閉じない。外を押したら、選ばずに閉じる
                if let Some(i) = self.row(touch.at) {
                    self.choose(i, acts);
                } else if !self.on_list(touch.at) {
                    self.fold();
                }
            }
            _ => {}
        }
    }

    fn wheel(&mut self, touch: &Touch, acts: &mut Vec<Act>) {
        let turn = touch.turn.x - touch.turn.y;
        if let Some(open) = self.open.as_mut().filter(|open| !open.closing) {
            let last = self.face.param(open.part).steps.len() - 1;
            open.over = if turn < 0.0 { (open.over + 1).min(last) } else { open.over.saturating_sub(1) };
            return;
        }
        if let Some(part) = self.hit(touch.at) {
            // 選ぶものは、上に回すと前へ、下に回すと次へ
            let way = if matches!(self.face.parts[part].kind, Kind::Pick | Kind::List) { -turn } else { turn };
            self.nudge(part, f64::from(way), touch.fine, acts);
        }
    }

    // ---- キー ----

    /// 使ったら true。使わなかったものは、ホストに返す
    pub(crate) fn key(&mut self, key: Key, fine: bool, acts: &mut Vec<Act>) -> bool {
        let used = self.pass(key, fine, acts);
        self.redraw();
        used
    }
    fn pass(&mut self, key: Key, fine: bool, acts: &mut Vec<Act>) -> bool {
        if hand::next(self.hand(), Turn::Key).1 != Do::Keys {
            return false;
        }
        if self.typing.is_some() {
            return self.write(key, fine, acts);
        }
        if let Some(open) = self.open.as_mut().filter(|open| !open.closing) {
            let (last, rows) = (self.face.param(open.part).steps.len() - 1, grid(&self.face, open.part).1);
            match key {
                Key::Up => open.over = open.over.saturating_sub(1),
                Key::Down => open.over = (open.over + 1).min(last),
                Key::Left => open.over = open.over.saturating_sub(rows),
                Key::Right => open.over = (open.over + rows).min(last),
                Key::Home => open.over = 0,
                Key::End => open.over = last,
                Key::Enter => {
                    let over = open.over;
                    self.choose(over, acts);
                }
                Key::Escape => self.fold(),
                _ => return false,
            }
            return true;
        }
        if key == Key::Tab {
            let count = self.face.parts.len() + self.buttons.len();
            let next = self.focus.map_or(if fine { count - 1 } else { 0 }, |i| (i + if fine { count - 1 } else { 1 }) % count);
            if let Some(page) = self.face.parts.get(next).and_then(|part| part.page) {
                self.leaf(page);
            }
            self.look_at(Some(next));
            return true;
        }
        let Some(part) = self.focus else { return false };
        if let Some(i) = part.checked_sub(self.face.parts.len()) {
            match key {
                Key::Enter if self.buttons[i].enter() => self.pressed.push(i),
                Key::Enter => {}
                Key::Escape => self.look_at(None),
                _ => return false,
            }
            return true;
        }
        let (param, info, kind) = (self.face.parts[part].param, self.face.param(part), self.face.parts[part].kind);
        match key {
            Key::Up | Key::Right => self.nudge(part, 1.0, fine, acts),
            Key::Down | Key::Left => self.nudge(part, -1.0, fine, acts),
            Key::Home => self.set(param, 0.0, acts),
            Key::End => self.set(param, info.host_max(), acts),
            Key::Delete | Key::Backspace => self.set(param, info.default_host(), acts),
            Key::Escape => self.look_at(None),
            Key::Enter => match kind {
                Kind::Knob => self.type_into(part, ""),
                Kind::Switch => self.set(param, 1.0 - self.shown[param], acts),
                Kind::Turn | Kind::Pick => self.set(param, (self.shown[param] + 1.0) % (info.host_max() + 1.0), acts),
                Kind::List => self.unfold(part),
            },
            Key::Char(c) if kind == Kind::Knob && (c.is_ascii_digit() || "+-.".contains(c)) => self.type_into(part, c.encode_utf8(&mut [0; 4])),
            _ => return false,
        }
        true
    }

    fn look_at(&mut self, part: Option<usize>) {
        for i in [std::mem::replace(&mut self.focus, part), part].into_iter().flatten() {
            self.stale[i] = true;
            if let Some(button) = i.checked_sub(self.face.parts.len()) {
                self.buttons[button].leave(); // Enter で回り始めた長押し
            }
        }
    }

    // ---- ボタン ----

    fn touch_button(&mut self, i: usize, touch: &Touch) {
        if self.buttons[i].touch(touch) {
            self.pressed.push(i);
        }
    }
    /// 決まったボタンを、順に渡す。長押しは、触っていないときに決まるので、`step` のあとで呼ぶ
    pub(crate) fn presses(&mut self) -> impl Iterator<Item = usize> {
        std::mem::take(&mut self.pressed).into_iter()
    }

    /// ホストが、この窓をキーの行き先から外した
    pub(crate) fn leave(&mut self) {
        if let Some(typing) = self.typing.take() {
            self.stale[typing.part] = true;
        }
        self.look_at(None);
        self.redraw();
    }

    // ---- 数を打つ ----

    fn type_into(&mut self, part: usize, text: &str) {
        self.look_at(Some(part));
        self.typing = Some(Typing { part, text: text.into(), wrong: false });
        self.stale[part] = true;
    }
    fn write(&mut self, key: Key, fine: bool, acts: &mut Vec<Act>) -> bool {
        let Some(typing) = &mut self.typing else { return false };
        self.stale[typing.part] = true;
        match key {
            Key::Char(c) => {
                if typing.text.chars().count() < MOST && !c.is_control() {
                    typing.text.push(c);
                }
                typing.wrong = false;
            }
            Key::Backspace | Key::Delete => {
                typing.text.pop();
                typing.wrong = false;
            }
            Key::Escape => self.typing = None,
            Key::Tab if self.finish_typing(acts) => return self.pass(Key::Tab, fine, acts),
            Key::Enter => {
                self.finish_typing(acts);
            }
            _ => {}
        }
        true
    }
    /// 打った数にする。空なら、変えずに終わる。読めなければ、直せるように残して false
    fn finish_typing(&mut self, acts: &mut Vec<Act>) -> bool {
        let Some(typing) = &mut self.typing else { return true };
        let (part, text) = (typing.part, typing.text.trim().to_owned());
        self.stale[part] = true;
        if !text.is_empty() {
            let Some(x) = self.face.param(part).parse(&text) else {
                typing.wrong = true;
                return false;
            };
            self.set(self.face.parts[part].param, x, acts);
        }
        self.typing = None;
        true
    }

    // ---- 一覧 ----

    fn unfold(&mut self, part: usize) {
        let now = self.shown[self.face.parts[part].param] as usize;
        self.open = Some(Open { part, over: now, way: Spring::new(0.0), mark: Spring::new(now as f32), slide: Spring::new(0.0), closing: false });
    }
    fn fold(&mut self) {
        if let Some(open) = &mut self.open {
            open.closing = true;
        }
    }
    fn choose(&mut self, row: usize, acts: &mut Vec<Act>) {
        if let Some(open) = &mut self.open {
            open.over = row;
            let param = self.face.parts[open.part].param;
            self.set(param, row as f64, acts);
        }
        self.fold();
    }
    fn on_list(&self, p: Point) -> bool {
        p.y > HEAD - 8.0
    }
    /// 開いた一覧の、その場所の行
    fn row(&self, p: Point) -> Option<usize> {
        let open = self.open.as_ref().filter(|open| !open.closing)?;
        let (_, rows) = grid(&self.face, open.part);
        let (column, row) = (((p.x - MARGIN + 6.0) / column_width(&self.face, open.part) + open.slide.at).floor(), ((p.y - HEAD) / ROW).floor());
        if column < 0.0 || !(0.0..rows as f32).contains(&row) || !(0.0..self.face.width).contains(&p.x) {
            return None;
        }
        Some(column as usize * rows + row as usize).filter(|i| *i < self.face.param(open.part).steps.len())
    }

    // ---- 値 ----

    /// 1 刻みずつ動かす。段階のあるものは 1 段、ほかは 1 %（細かくは 0.1 %）
    fn nudge(&mut self, part: usize, by: f64, fine: bool, acts: &mut Vec<Act>) {
        let (param, info) = (self.face.parts[part].param, self.face.param(part));
        let to = if info.curve == Curve::Step { self.shown[param] + by.signum() * by.abs().ceil() } else { self.shown[param] + by * if fine { 0.001 } else { 0.01 } };
        self.set(param, to, acts);
    }
    /// 押して、値を決めて、離す
    fn set(&mut self, param: usize, to: f64, acts: &mut Vec<Act>) {
        let from = acts.len();
        acts.push(Act::Grab(param));
        if self.turn(param, to, acts) { acts.push(Act::Free(param)) } else { acts.truncate(from) }
    }
    /// 0〜1 の場所へ。段階のあるものは、いちばん近い段
    fn turn_to(&mut self, param: usize, to: f64, acts: &mut Vec<Act>) {
        let info = &self.face.info().params[param];
        let to = if info.curve == Curve::Step { (to * info.host_max()).round() } else { to };
        self.turn(param, to, acts);
    }
    /// 値が変わったら true
    fn turn(&mut self, param: usize, to: f64, acts: &mut Vec<Act>) -> bool {
        let info = &self.face.info().params[param];
        let to = info.clean_host(to.clamp(0.0, info.host_max()));
        if info.same_host(self.shown[param], to) {
            return false;
        }
        self.shown[param] = to;
        self.turned = true;
        for (i, part) in self.face.parts.iter().enumerate() {
            self.stale[i] |= part.param == param;
        }
        acts.push(Act::Turn(param, to));
        true
    }
}

/// 開いた一覧の、列と行の数。窓の高さに入る行の数だけ並べて、次の列へ
fn grid(face: &Face, part: usize) -> (usize, usize) {
    let rows = (((face.height - HEAD - 6.0) / ROW) as usize).max(1);
    (face.param(part).steps.len().div_ceil(rows), rows)
}
fn shown_columns(face: &Face) -> usize {
    (((face.width - MARGIN * 2.0) / COLUMN) as usize).max(1)
}
/// 名前が長ければ、列を広くする。1 列だけなら、窓の幅まで使ってよい
fn column_width(face: &Face, part: usize) -> f32 {
    let (columns, _) = grid(face, part);
    let most = (face.width - MARGIN * 2.0) / columns.min(shown_columns(face)) as f32;
    let need = face.param(part).steps.iter().map(|step| font::width(step, NAME)).fold(0.0, f32::max) + 34.0;
    need.clamp(COLUMN.min(most), most)
}

/// 窓を開かずに描く
impl Screen {
    pub(crate) fn of(info: &'static PluginInfo, look: &Look, values: &[f64]) -> Self {
        let zoom = if look.zoom.is_finite() { look.zoom.clamp(0.5, 4.0) } else { 1.0 };
        Screen::new(info, if look.dark == 0 { LIGHT } else { DARK }, zoom, values)
    }

    /// 頼まれたページと一覧を開き、動き終わった形にする
    pub(crate) fn settle(&mut self, look: &Look, values: &[f64], taste: impl FnOnce() -> Listen, play: impl FnOnce(&mut dyn FnMut(&News, f32))) {
        self.open_at(usize::try_from(look.page).unwrap_or(0));
        self.listen(taste);
        if !self.meters.is_empty() {
            // 音のないメーターの絵では何も分からないので、見本の音を鳴らしたところを描く
            play(&mut |news, seconds| {
                self.hear(news);
                self.step(values, seconds);
            });
        }
        let part = usize::try_from(look.open).ok().and_then(|open| open.checked_sub(1));
        if let Some(part) = part.filter(|&part| self.face.parts.get(part).is_some_and(|part| part.kind == Kind::List)) {
            self.unfold(part);
            (0..120).for_each(|_| _ = self.step(values, 1.0 / 60.0));
        }
    }

    /// いま描いてある文字の全部を、場所と一緒に読み戻す。場所は等倍での画素。初めの数は Face::place() の番号で、製品の名前とページの名前なら None
    pub(crate) fn words(&self) -> Vec<(Option<usize>, Said)> {
        let list = 2 + self.face.parts.len() + self.meters.len() + self.buttons.len();
        let of = |group: usize| if group == list { self.open.as_ref().map(|open| open.part) } else { group.checked_sub(2) };
        self.canvas.words().map(|(group, said)| (of(group), Said { area: self.near(said.area), ..said })).collect()
    }
    fn near(&self, area: Area) -> Area {
        let (a, b) = (self.place(area.x0, area.y0), self.place(area.x1, area.y1));
        Area { x0: a.x, y0: a.y, x1: b.x, y1: b.y }
    }
}
