//! 届いた MIDI を、製品に渡す音符に直す：押し直し、サスティンペダル、ピッチベンド（docs/spec.md 5.6）

use crate::effect::Note;

const KEYS: usize = 128;
const CHANNELS: usize = 16;
/// ピッチベンドの幅（半音）
const SPAN: f32 = 2.0;
/// ピッチベンドとホイールが、次の値へ動く時間（秒）。MIDI の粗い段を、段差に聞こえなくする
const GLIDE: f64 = 0.005;

/// 届いた知らせ 1 つ。形式ごとの違いは、もうない
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Message {
    On { channel: u8, key: u8, force: f32 },
    /// `key` か `channel` がなければ、全部
    Off { channel: Option<u8>, key: Option<u8>, force: f32 },
    /// ペダルを踏んでいても離す
    Cut { channel: Option<u8>, key: Option<u8> },
    Pedal { channel: u8, down: bool },
    /// −1〜1
    Bend(f32),
    /// 0〜1
    Wheel(f32),
    /// ペダル、ベンド、ホイールを初めに戻す
    Calm { channel: u8 },
}

impl Message {
    /// 使わないものなら None
    pub(crate) fn from_midi([status, a, b]: [u8; 3]) -> Option<Self> {
        let (channel, a, b) = (status & 15, a & 127, b & 127);
        let force = f32::from(b) / 127.0;
        Some(match (status >> 4, a) {
            (9, _) if b > 0 => Message::On { channel, key: a, force },
            (8 | 9, _) => Message::Off { channel: Some(channel), key: Some(a), force },
            (11, 1) => Message::Wheel(force),
            (11, 64) => Message::Pedal { channel, down: b >= 64 },
            (11, 120) => Message::Cut { channel: Some(channel), key: None },
            (11, 121) => Message::Calm { channel },
            (11, 123..=127) => Message::Off { channel: Some(channel), key: None, force: 0.0 },
            // まん中（8192）でちょうど 0、両端でちょうど ±1 にする
            (14, _) => {
                let x = (i32::from(b) << 7 | i32::from(a)) - 8192;
                Message::Bend(x as f32 / if x < 0 { 8192.0 } else { 8191.0 })
            }
            _ => return None,
        })
    }
}

// ---- 設計の表 ----
//
// 鍵 1 つに起こりうることの全部。鍵が押されたときも、設計書の図（docs/design.md 7.7）を描くときも、この表を引く。
// `_` で残りをまとめない。様子や出来事を足すと、全部のマスを決めるまで、組み立てが通らない

/// 鍵 1 つ
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    /// 鳴っていない。製品にも、離したと伝えてある
    Free,
    /// 指で押している
    Held,
    /// 指は離した。ペダルを踏んでいるので、製品にはまだ伝えていない
    Kept,
}

/// 今の様子
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Now {
    pub key: Key,
    pub pedal: bool,
    pub bypass: bool,
}

/// 起こること
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// 鍵を押す
    Press,
    /// 鍵を離す。全部の鍵を離す
    Lift,
    /// ペダルを踏む
    PedalDown,
    /// ペダルを上げる。コントローラーを初めに戻す
    PedalUp,
    /// ペダルを踏んでいても、音を切る
    Cut,
    /// 再生を止める、曲の位置が飛ぶ。製品の音も消える
    Stop,
    /// Bypass に入りきる。製品の音も消える
    Bypass,
    /// Bypass から戻る。鍵には何も起こらないので、設計の表だけにある
    #[cfg_attr(not(test), expect(dead_code))]
    Return,
}

/// 製品に伝えること
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tell {
    Nothing,
    On,
    Off,
    /// 離してから、押す
    Again,
}

/// 次の様子と、製品に伝えること
pub(crate) const fn next(now: Now, event: Event) -> (Now, Tell) {
    use Key::{Free, Held, Kept};
    let Now { key, pedal, bypass } = now;
    let (key, tell) = match (event, key) {
        // Bypass の間は、押したことにしない
        (Event::Press, Free) => if bypass { (Free, Tell::Nothing) } else { (Held, Tell::On) },
        (Event::Press, Held | Kept) => (Held, Tell::Again),
        (Event::Lift, Held | Kept) => if pedal { (Kept, Tell::Nothing) } else { (Free, Tell::Off) },
        (Event::PedalUp, Kept) => (Free, Tell::Off),
        (Event::Cut, Held | Kept) => (Free, Tell::Off),
        (Event::Lift | Event::Cut, Free) => (Free, Tell::Nothing),
        (Event::PedalDown | Event::Return, Free | Held | Kept) | (Event::PedalUp, Free | Held) => (key, Tell::Nothing),
        // 製品も、鳴っていた音を忘れる
        (Event::Stop | Event::Bypass, Free | Held | Kept) => (Free, Tell::Nothing),
    };
    // ペダルは、Bypass の間も見ている
    let pedal = match event {
        Event::PedalDown => true,
        Event::PedalUp | Event::Stop => false,
        Event::Press | Event::Lift | Event::Cut | Event::Bypass | Event::Return => pedal,
    };
    let bypass = match event {
        Event::Bypass => true,
        Event::Return => false,
        Event::Press | Event::Lift | Event::PedalDown | Event::PedalUp | Event::Cut | Event::Stop => bypass,
    };
    (Now { key, pedal, bypass }, tell)
}

// ---- 鍵の全部 ----

/// どの鍵が、どの様子か
pub(crate) struct Keys {
    state: Box<[[Key; KEYS]; CHANNELS]>,
    pedals: [bool; CHANNELS],
    sounding: u32,
}

impl Keys {
    pub(crate) fn new() -> Self {
        Keys { state: Box::new([[Key::Free; KEYS]; CHANNELS]), pedals: [false; CHANNELS], sounding: 0 }
    }
    /// 製品に、離したとまだ伝えていない鍵の数
    pub(crate) fn sounding(&self) -> u32 {
        self.sounding
    }

    /// 音符にして渡す。離した知らせは、押した分だけが 1 度ずつ
    pub(crate) fn take(&mut self, message: Message, bypass: bool, tell: impl FnMut(Note)) {
        let (event, channel, key, force) = match message {
            Message::On { channel, key, force } => (Event::Press, Some(channel), Some(key), force),
            Message::Off { channel, key, force } => (Event::Lift, channel, key, force),
            Message::Cut { channel, key } => (Event::Cut, channel, key, 0.0),
            Message::Pedal { channel, down: true } => (Event::PedalDown, Some(channel), None, 0.0),
            Message::Pedal { channel, down: false } | Message::Calm { channel } => (Event::PedalUp, Some(channel), None, 0.0),
            Message::Bend(_) | Message::Wheel(_) => return,
        };
        self.happen(event, bypass, channel, key, force, tell);
    }
    /// 全部の鍵に起こること
    pub(crate) fn all(&mut self, event: Event, bypass: bool) {
        self.happen(event, bypass, None, None, 0.0, |_| {});
    }

    /// `channel` か `key` がなければ、全部に起こる
    fn happen(&mut self, event: Event, bypass: bool, channel: Option<u8>, key: Option<u8>, force: f32, mut tell: impl FnMut(Note)) {
        for channel in channel.map_or(0..CHANNELS as u8, |c| c & 15..(c & 15) + 1) {
            let pedal = &mut self.pedals[usize::from(channel)];
            let was = *pedal;
            for key in key.map_or(0..KEYS as u8, |k| k & 127..(k & 127) + 1) {
                let state = &mut self.state[usize::from(channel)][usize::from(key)];
                let (now, told) = next(Now { key: *state, pedal: was, bypass }, event);
                self.sounding = self.sounding + u32::from(now.key != Key::Free) - u32::from(*state != Key::Free);
                (*state, *pedal) = (now.key, now.pedal);
                let note = |on, force| Note { key, on, force, channel };
                match told {
                    Tell::Nothing => {}
                    Tell::On => tell(note(true, within(force))),
                    Tell::Off => tell(note(false, within(force))),
                    Tell::Again => {
                        tell(note(false, 0.0));
                        tell(note(true, within(force)));
                    }
                }
            }
        }
    }
}

fn within(force: f32) -> f32 {
    if force > 0.0 { force.min(1.0) } else { 0.0 } // NaN も 0 になる
}

/// 次の値へ、まっすぐ動く。区切り方が違っても同じ値になるように、残りのサンプル数から求める
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Glide {
    to: f32,
    step: f32,
    left: u32,
}
impl Glide {
    /// 今から `i` サンプル先
    #[inline]
    pub(crate) fn at(&self, i: usize) -> f32 {
        self.to - self.step * self.left.saturating_sub(i as u32) as f32
    }
    pub(crate) fn go(&mut self, to: f32, rate: f64) {
        let from = self.at(0);
        self.left = (rate * GLIDE) as u32;
        (self.to, self.step) = (to, if self.left == 0 { 0.0 } else { (to - from) / self.left as f32 });
    }
    #[inline]
    pub(crate) fn pass(&mut self, frames: usize) {
        self.left = self.left.saturating_sub(frames as u32);
    }
}

/// ピッチベンド（半音）と、モジュレーションホイール（0〜1）
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wheels {
    pub bend: Glide,
    pub wheel: Glide,
}
impl Wheels {
    pub(crate) fn take(&mut self, message: Message, rate: f64) {
        match message {
            Message::Bend(x) => self.bend.go(if x.abs() <= 1.0 { x * SPAN } else { 0.0 }, rate),
            Message::Wheel(x) => self.wheel.go(within(x), rate),
            Message::Calm { .. } => {
                self.bend.go(0.0, rate);
                self.wheel.go(0.0, rate);
            }
            _ => {}
        }
    }
    #[inline]
    pub(crate) fn pass(&mut self, frames: usize) {
        self.bend.pass(frames);
        self.wheel.pass(frames);
    }
}
