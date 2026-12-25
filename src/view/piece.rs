//! 部品 1 つの約束。値と動きを自分で持ち、描くものを並べる。OS の窓とは関係なく、触れたことと時間だけで決まる

use crate::view::canvas::{Canvas, TILE};
use crate::view::line::{Point, at};
use crate::view::sheet::{Sheet, Theme};

/// 指やマウスの動き
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// 押さずに上を通っている（マウスだけ）
    Over,
    Down,
    /// 押したまま動いている
    Move,
    Up,
    /// 上から離れた。押している途中で取り上げられたときも来る
    Leave,
    /// ホイール。動いた量は `turn`
    Wheel,
}

/// 触れたこと 1 つ。場所は等倍での画素
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub phase: Phase,
    pub at: Point,
    /// 押し始めた場所
    pub from: Point,
    /// ホイールの量。1 刻みが 1
    pub turn: Point,
    /// 続けて押した回数。2 なら 2 回目
    pub taps: u32,
    /// 細かく動かす（Shift）
    pub fine: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    /// 次へ。細かく（Shift）なら前へ
    Tab,
    Enter,
    Escape,
    Backspace,
    Delete,
    /// 文字。空白も含む
    Char(char),
}

/// メーターなどに届く音。前に届いた分の続き
#[derive(Clone, Copy, Debug)]
pub struct Sound<'a> {
    pub left: &'a [f32],
    pub right: &'a [f32],
    pub rate: f32,
}

/// 入る音と、出る音。同じ数だけ届く
#[derive(Clone, Copy, Debug)]
pub struct Change<'a> {
    pub before: Sound<'a>,
    pub after: Sound<'a>,
    /// 出る音が、入る音から遅れるサンプル数
    pub late: usize,
}

pub trait Piece: Send {
    /// 等倍での幅と高さ
    fn size(&self) -> (f32, f32);
    fn draw(&self, to: &mut Sheet);
    /// 時間を進める。まだ動いていれば true
    fn step(&mut self, seconds: f32) -> bool {
        let _ = seconds;
        false
    }
    /// ここを押したら、指を離すまで自分のものにするか。false なら、画面を送る指として扱ってよい
    fn grabs(&self, at: Point) -> bool {
        let _ = at;
        false
    }
    fn touch(&mut self, touch: &Touch) {
        let _ = touch;
    }
    /// キーを受け取ったら true。使わないキーは false にして、ほかへ回す
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let _ = (key, fine);
        false
    }
    /// 文字を打つ部品で、いま打てる状態か
    fn writes(&self) -> bool {
        false
    }
    fn hear(&mut self, sound: &Sound) {
        let _ = sound;
    }
    /// 製品の前と後を比べるものにだけ届く
    fn weigh(&mut self, change: &Change) {
        let _ = change;
    }
    /// 既定から変わっているか
    fn changed(&self) -> bool {
        false
    }
    /// 既定に戻す。動きながら戻る
    fn reset(&mut self) {}
    /// 今の値を言葉にする。読み上げと、説明に使う
    fn says(&self) -> String {
        String::new()
    }
}

/// 部品 1 つを、画素にする所
pub struct Stage {
    piece: Box<dyn Piece>,
    canvas: Canvas,
    theme: Theme,
    zoom: f32,
    pub width: usize,
    pub height: usize,
    pressed: Option<Point>,
    stale: bool,
    /// 使えない状態。薄くして、触れても動かさない
    off: bool,
}

impl Stage {
    pub fn new(piece: Box<dyn Piece>, theme: Theme, zoom: f32) -> Self {
        let (w, h) = piece.size();
        let (width, height) = ((w * zoom).round() as usize, (h * zoom).round() as usize);
        Stage { piece, canvas: Canvas::new(width, height, theme.ground), theme, zoom, width, height, pressed: None, stale: true, off: false }
    }
    pub fn piece(&self) -> &dyn Piece {
        &*self.piece
    }
    /// 色や大きさを変えて、全部を塗り直す
    pub fn look(&mut self, theme: Theme, zoom: f32) {
        let (w, h) = self.piece.size();
        (self.width, self.height) = ((w * zoom).round() as usize, (h * zoom).round() as usize);
        (self.theme, self.zoom, self.stale) = (theme, zoom, true);
        self.canvas = Canvas::new(self.width, self.height, theme.ground);
    }
    pub fn turn_off(&mut self, off: bool) {
        self.stale |= self.off != off;
        self.off = off;
    }
    pub fn grabs(&self, at: Point) -> bool {
        !self.off && self.piece.grabs(at)
    }
    pub fn touch(&mut self, mut touch: Touch) {
        if self.off {
            return;
        }
        match touch.phase {
            Phase::Down => self.pressed = Some(touch.at),
            Phase::Over | Phase::Wheel => {}
            Phase::Move | Phase::Up | Phase::Leave if self.pressed.is_none() && touch.phase != Phase::Leave => return,
            Phase::Move | Phase::Up | Phase::Leave => {}
        }
        touch.from = self.pressed.unwrap_or(touch.at);
        self.piece.touch(&touch);
        if matches!(touch.phase, Phase::Up | Phase::Leave) {
            self.pressed = None;
        }
        self.stale = true;
    }
    pub fn key(&mut self, key: Key, fine: bool) -> bool {
        let used = !self.off && self.piece.key(key, fine);
        self.stale |= used;
        used
    }
    pub fn hear(&mut self, sound: &Sound) {
        self.piece.hear(sound);
    }
    pub fn reset(&mut self) {
        self.piece.reset();
        self.stale = true;
    }
    /// 時間を進める。まだ動いていれば true
    pub fn step(&mut self, seconds: f32) -> bool {
        let moving = self.piece.step(seconds);
        self.stale |= moving;
        moving
    }
    /// 変わった所だけを塗って、`to`（1 行 `width` 個、0xffBBGGRR）に置く。戻り値は、塗った範囲の左上と右下と、枚数
    pub fn paint(&mut self, to: &mut [u32]) -> (usize, usize, usize, usize, usize) {
        if std::mem::take(&mut self.stale) {
            let mut sheet = Sheet::new(&self.theme, self.zoom);
            let piece = &self.piece;
            sheet.faded(if self.off { 0.35 } else { 1.0 }, |to| piece.draw(to));
            self.canvas.show(0, sheet.out);
        }
        let width = self.width;
        let mut area = (width, self.height, 0, 0);
        let count = self.canvas.paint(|tile| {
            for y in 0..tile.height {
                let from = (tile.y + y) * width + tile.x;
                for (to, &p) in to[from..from + tile.width].iter_mut().zip(&tile.pixels[y * TILE..]) {
                    *to = 0xff00_0000 | p >> 16 & 0xff | p & 0xff00 | (p & 0xff) << 16;
                }
            }
            area = (area.0.min(tile.x), area.1.min(tile.y), area.2.max(tile.x + tile.width), area.3.max(tile.y + tile.height));
        });
        (area.0, area.1, area.2, area.3, count)
    }
}

/// 2 つの場所の間の長さ
pub fn far(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// `mid` から見た `p` の向き。真上が 0、時計回りに 1 周で 1
pub fn turn_of(mid: Point, p: Point) -> f32 {
    ((p.x - mid.x).atan2(mid.y - p.y) / std::f32::consts::TAU).rem_euclid(1.0)
}

/// `mid` のまわりの、向き `turn`（真上が 0）で `r` 離れた場所
pub fn around(mid: Point, r: f32, turn: f32) -> Point {
    let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
    at(mid.x + sin * r, mid.y - cos * r)
}
