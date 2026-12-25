//! プラグインの窓。OS の窓を開いて、触れたことを中身（view/screen.rs）に渡し、変わった所だけを描く。
//! どの形式の口からも、メインスレッドだけが使う

#[cfg(target_os = "macos")]
pub(crate) mod cocoa;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "linux")]
pub(crate) mod x11;

use crate::runtime::instance::Instance;
use crate::runtime::wire::Watch;
use crate::view::line::at;
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{DARK, LIGHT};
#[cfg(target_os = "macos")]
use cocoa::Surface;
use std::ffi::{CStr, c_void};
use std::time::{Duration, Instant};
#[cfg(windows)]
use win32::Surface;
#[cfg(target_os = "linux")]
use x11::Surface;

#[cfg(test)]
thread_local! {
    /// 窓が動いた回数。試験が、時計を待つのに使う
    pub(crate) static TICKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// 重い絵を描いたあとと同じように、描くのを休ませる
    pub(crate) static RESTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 1 秒に 60 回、様子を見る。描くのは、変わった所だけ
pub(crate) const BEAT: u32 = 16; // ミリ秒

/// 描くのに使う時間を、全体の 4 割までに抑える。窓はホストの画面と同じスレッドで動くので、残りはホストのためにあける。
/// 1 回に 6.4 ミリ秒までなら毎回描き、それより重い窓は、1 秒に描く回数が自然に減る。動く速さは変わらない
#[derive(Default)]
pub(crate) struct Pace(Option<Instant>);

impl Pace {
    /// 描き終わったあと、描くのにかかった時間の何倍休むか
    const REST: f32 = 1.5;
    /// どんなに重くても、これより長くは休まない
    const MOST: Duration = Duration::from_millis(50);

    pub(crate) fn is_resting(&self, now: Instant) -> bool {
        self.0.is_some_and(|until| now < until)
    }
    pub(crate) fn drew(&mut self, start: Instant, end: Instant) {
        self.0 = Some(end + (end - start).mul_f32(Self::REST).min(Self::MOST));
    }
}

/// OS の窓の種類の名前。CLAP と、VST3
#[cfg(target_os = "linux")]
pub(crate) const KIND: (&CStr, &CStr) = (c"x11", c"X11EmbedWindowID");
#[cfg(windows)]
pub(crate) const KIND: (&CStr, &CStr) = (c"win32", c"HWND");
#[cfg(target_os = "macos")]
pub(crate) const KIND: (&CStr, &CStr) = (c"cocoa", c"NSView");

/// 1 回分動かすときに呼ぶもの。Linux のほかでは、OS の窓が時計を持つ。Linux では、ホストの時計を借りる
#[derive(Clone, Copy)]
#[cfg_attr(target_os = "linux", expect(dead_code, reason = "Linux では使わない"))]
pub(crate) struct Beat {
    pub call: unsafe fn(*const c_void),
    pub to: *const c_void, // 窓より長く生きる
}

/// OS の窓に届いたこと。場所は、窓の左上からの画素
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event {
    Down { x: f32, y: f32, fine: bool, time: u32 },
    Move { x: f32, y: f32, fine: bool },
    Up { x: f32, y: f32, fine: bool },
    /// 1 刻みが 1。下と右がプラス
    Wheel { x: f32, y: f32, right: f32, down: f32, fine: bool },
    Key { key: Key, fine: bool },
    /// 押している途中で、マウスの行き先が、ほかの窓に移った
    #[cfg_attr(not(windows), expect(dead_code, reason = "ほかの OS では、離すまで必ず届く"))]
    Taken,
    /// キーの行き先が、ほかの窓に移った
    KeysGone,
    /// 隠れていた所が見えた。絵は OS が持っていないので、描き直す
    #[cfg_attr(target_os = "macos", expect(dead_code, reason = "macOS では、絵を覚えておいて、頼まれるたびに渡す"))]
    Expose,
}

/// 続けて押したことにする、間の長さ（ミリ秒）と、場所のずれ（画素）
const AGAIN: (u32, f32) = (400, 5.0);

/// 窓 1 枚
pub(crate) struct Window {
    screen: Screen,
    zoom: f32,
    size: (u32, u32), // ホストの数え方で。macOS ではポイント、ほかでは画素
    dots: f32,        // その 1 つの中の画素の数。macOS のほかでは、いつも 1
    surface: Option<Surface>,
    values: Vec<f64>,
    watch: Option<Watch>, // 開いている間だけ、音と値を受け取る
    last: Option<Instant>,
    pace: Pace,
    pressed: Option<Event>, // 前に押したとき
    taps: u32,
    whole: bool, // 全部を描き直す
    keys: bool,  // キーを預かっている
}

impl Window {
    /// まだ、OS の窓は開かない
    pub(crate) fn new(it: &Instance, dark: bool) -> Self {
        let values = values_of(it);
        let mut screen = Screen::new(it.info(), if dark { DARK } else { LIGHT }, 1.0, &values);
        screen.listen(|| it.taste());
        let size = (screen.width as u32, screen.height as u32);
        let mut window = Window { screen, zoom: 1.0, size, dots: 1.0, surface: None, values, watch: None, last: None, pace: Pace::default(), pressed: None, taps: 0, whole: true, keys: false };
        // ホストが教えてくれるまでは、利用者が OS に決めた細かさ
        window.scale(Surface::scale().unwrap_or(1.0));
        window
    }

    // ---- 大きさ ----

    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }
    /// 等倍での、縦横の比
    pub(crate) fn shape(&self) -> (u32, u32) {
        (self.screen.face.width.ceil() as u32, self.screen.face.height.ceil() as u32)
    }
    /// 画面の細かさ。1 が等倍
    pub(crate) fn scale(&mut self, zoom: f32) -> bool {
        // macOS では、細かさは OS が受け持つ
        if cfg!(target_os = "macos") || !zoom.is_finite() || !(0.5..=8.0).contains(&zoom) {
            return false;
        }
        let (width, height) = (self.screen.face.width, self.screen.face.height);
        self.zoom = zoom;
        self.resize((width * zoom).ceil() as u32, (height * zoom).ceil() as u32);
        true
    }
    /// 望まれた大きさに入る、比の合った大きさ
    pub(crate) fn fit(&self, width: u32, height: u32) -> (u32, u32) {
        let (own, high) = (self.screen.face.width, self.screen.face.height);
        let (low, top) = LIMITS;
        let zoom = (width as f32 / own).min(height as f32 / high).clamp(low * self.zoom, top * self.zoom);
        ((own * zoom).round() as u32, (high * zoom).round() as u32)
    }
    /// 比が合わない大きさでも、入る大きさで、まんなかに描く
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.clamp(1, 16384), height.clamp(1, 16384));
        if (width, height) == self.size {
            return;
        }
        self.size = (width, height);
        self.fill();
        if let Some(surface) = &mut self.surface {
            surface.resize(width, height);
        }
    }

    /// 今の大きさの全部を、描き直す
    fn fill(&mut self) {
        let (width, height) = pixels(self.size, self.dots);
        self.screen.resize(width, height);
        self.whole = true;
    }

    // ---- 開く、閉じる ----

    /// ホストの窓 `parent` の中に開く。まだ見えない
    pub(crate) fn attach(&mut self, parent: usize, beat: Beat) -> Result<(), String> {
        let surface = Surface::open(parent, self.size.0, self.size.1, beat).map_err(|why| why.to_string())?;
        self.surface = Some(surface);
        Ok(())
    }
    pub(crate) fn is_open(&self) -> bool {
        self.surface.is_some()
    }
    pub(crate) fn show(&mut self) {
        self.reveal(true);
        self.whole = true;
    }
    /// 隠す。戻り値は、ホストに伝えること
    pub(crate) fn hide(&mut self) -> Vec<Act> {
        self.reveal(false);
        self.lost()
    }
    fn reveal(&mut self, on: bool) {
        if let Some(surface) = &mut self.surface {
            surface.show(on);
            let _ = surface.flush();
        }
        self.last = None;
    }
    /// OS の窓だけを閉じる
    pub(crate) fn detach(&mut self) {
        self.surface = None;
        self.watch = None;
    }

    // ---- 動かす ----

    /// 届いたことを受け取り、時間を進めて、変わった所を描く。戻り値は、ホストに伝えること
    pub(crate) fn tick(&mut self, it: &Instance) -> Vec<Act> {
        #[cfg(test)]
        TICKS.set(TICKS.get() + 1);
        let now = Instant::now();
        let Some(mut surface) = self.surface.take() else { return Vec::new() };
        #[cfg(target_os = "macos")]
        if surface.dots() != self.dots {
            self.dots = surface.dots();
            self.fill();
        }
        let mut events = Vec::new();
        if surface.poll(|e| events.push(e)).is_err() {
            return self.lost();
        }
        let mut acts = Vec::new();
        for (i, e) in events.iter().enumerate() {
            // 続けて動いた分は、最後だけを見る
            if !matches!((e, events.get(i + 1)), (Event::Move { .. }, Some(Event::Move { .. }))) {
                self.receive(*e, &mut acts);
            }
        }
        if self.keys != self.screen.writes() {
            self.keys = !self.keys;
            surface.take_keys(self.keys);
            // 描くのを休む回でも、次に打つキーから届くように
            if surface.flush().is_err() {
                acts.extend(self.lost());
                return acts;
            }
        }
        // 触ったことは、休んでいる間もすぐ伝える。描くのは次の回
        let resting = self.pace.is_resting(now);
        #[cfg(test)]
        let resting = resting || RESTING.get();
        if !self.whole && resting {
            self.surface = Some(surface);
            return acts;
        }
        // 止まっていた間の時間を、1 度に進めない
        let seconds = self.last.replace(now).map_or(0.0, |last| (now - last).as_secs_f32().min(0.1));
        for (i, to) in self.values.iter_mut().enumerate() {
            *to = it.value(i);
        }
        // 今の回に動かした分は、まだホストの値になっていない
        for act in &acts {
            if let Act::Turn(i, x) = act {
                self.values[*i] = *x;
            }
        }
        if let Some(watch) = &mut self.watch {
            self.screen.hear(watch.read(seconds));
        } else {
            self.watch = it.watch();
        }
        self.screen.step(&self.values, seconds);
        acts.extend(self.screen.presses().map(Act::Press));
        if std::mem::take(&mut self.whole) {
            self.screen.canvas.spoil_all();
        }
        self.screen.paint(|tile| surface.put(tile));
        if surface.flush().is_err() {
            acts.extend(self.lost());
            return acts;
        }
        self.surface = Some(surface);
        self.pace.drew(now, Instant::now());
        acts
    }

    /// 窓がなくなった。つかんでいたつまみを離す
    pub(crate) fn lost(&mut self) -> Vec<Act> {
        self.watch = None;
        let mut acts = Vec::new();
        self.screen.touch(&Touch { phase: Phase::Leave, at: at(0.0, 0.0), from: at(0.0, 0.0), turn: at(0.0, 0.0), taps: 0, fine: false }, &mut acts);
        acts
    }

    fn receive(&mut self, e: Event, acts: &mut Vec<Act>) {
        let (phase, x, y, turn, fine) = match e {
            Event::Down { x, y, fine, time } => {
                let again = matches!(self.pressed, Some(Event::Down { x: a, y: b, time: before, .. })
                    if time.wrapping_sub(before) < AGAIN.0 && (a - x).abs() < AGAIN.1 && (b - y).abs() < AGAIN.1);
                self.taps = if again { self.taps % 2 + 1 } else { 1 };
                self.pressed = Some(e);
                (Phase::Down, x, y, at(0.0, 0.0), fine)
            }
            Event::Move { x, y, fine } => (Phase::Move, x, y, at(0.0, 0.0), fine),
            Event::Up { x, y, fine } => (Phase::Up, x, y, at(0.0, 0.0), fine),
            Event::Wheel { x, y, right, down, fine } => (Phase::Wheel, x, y, at(right, down), fine),
            Event::Key { key, fine } => {
                self.screen.key(key, fine, acts);
                return;
            }
            Event::Taken => (Phase::Leave, 0.0, 0.0, at(0.0, 0.0), false),
            Event::KeysGone => {
                self.keys = false;
                return self.screen.leave();
            }
            Event::Expose => {
                self.whole = true;
                return;
            }
        };
        let from = match self.pressed {
            Some(Event::Down { x, y, .. }) => self.screen.place(x, y),
            _ => self.screen.place(x, y),
        };
        self.screen.touch(&Touch { phase, at: self.screen.place(x, y), from, turn, taps: self.taps, fine }, acts);
    }
}

/// 引いて変えられる大きさの、下限と上限（画面の細かさに掛ける）
const LIMITS: (f32, f32) = (0.75, 3.0);

/// 画素で数えた大きさ
fn pixels((width, height): (u32, u32), dots: f32) -> (usize, usize) {
    let of = |x: u32| (x as f32 * dots).round() as usize;
    (of(width), of(height))
}

pub(crate) fn values_of(it: &Instance) -> Vec<f64> {
    (0..it.info().params.len()).map(|i| it.value(i)).collect()
}
