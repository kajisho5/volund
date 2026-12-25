//! 届いた MIDI を、製品に渡す音符に直す：押し直し、サスティンペダル、ピッチベンド（docs/spec.md 5.6）

use crate::effect::Note;

const KEYS: usize = 128;
const CHANNELS: usize = 16;
const DOWN: u8 = 1; // 指で押している
const SOUNDS: u8 = 2; // 製品に、離したとまだ伝えていない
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

/// どの鍵が押されているか
pub(crate) struct Keys {
    state: Box<[[u8; KEYS]; CHANNELS]>,
    pedals: u16,
    sounding: u32,
}

impl Keys {
    pub(crate) fn new() -> Self {
        Keys { state: Box::new([[0; KEYS]; CHANNELS]), pedals: 0, sounding: 0 }
    }
    /// 製品に、離したとまだ伝えていない鍵の数
    pub(crate) fn sounding(&self) -> u32 {
        self.sounding
    }
    /// 押していた鍵を忘れる。製品には伝えない
    pub(crate) fn forget(&mut self) {
        if self.sounding > 0 {
            self.state.iter_mut().for_each(|keys| keys.fill(0));
            self.sounding = 0;
        }
    }
    pub(crate) fn reset(&mut self) {
        self.forget();
        self.pedals = 0;
    }

    /// 音符にして渡す。離した知らせは、押した分だけが 1 度ずつ
    pub(crate) fn take(&mut self, message: Message, mut tell: impl FnMut(Note)) {
        match message {
            Message::On { channel, key, force } => {
                let (channel, key) = (channel & 15, key & 127);
                let state = &mut self.state[usize::from(channel)][usize::from(key)];
                if *state & SOUNDS != 0 {
                    tell(Note { key, on: false, force: 0.0, channel });
                } else {
                    self.sounding += 1;
                }
                *state = DOWN | SOUNDS;
                tell(Note { key, on: true, force: within(force), channel });
            }
            Message::Off { channel, key, force } => self.release(channel, key, force, true, &mut tell),
            Message::Cut { channel, key } => self.release(channel, key, 0.0, false, &mut tell),
            Message::Pedal { channel, down } => {
                let bit = 1 << (channel & 15);
                self.pedals = if down { self.pedals | bit } else { self.pedals & !bit };
                if !down {
                    self.lift(channel & 15, &mut tell);
                }
            }
            Message::Calm { channel } => {
                self.pedals &= !(1 << (channel & 15));
                self.lift(channel & 15, &mut tell);
            }
            Message::Bend(_) | Message::Wheel(_) => {}
        }
    }

    fn release(&mut self, channel: Option<u8>, key: Option<u8>, force: f32, held: bool, tell: &mut impl FnMut(Note)) {
        let channels = channel.map_or(0..CHANNELS as u8, |c| c & 15..(c & 15) + 1);
        for channel in channels {
            let keeps = held && self.pedals >> channel & 1 != 0;
            for key in key.map_or(0..KEYS as u8, |k| k & 127..(k & 127) + 1) {
                let state = &mut self.state[usize::from(channel)][usize::from(key)];
                *state &= !DOWN;
                if *state & SOUNDS != 0 && !keeps {
                    *state = 0;
                    self.sounding -= 1;
                    tell(Note { key, on: false, force: within(force), channel });
                }
            }
        }
    }
    /// ペダルを上げた。指で押していない鍵が、離れる
    fn lift(&mut self, channel: u8, tell: &mut impl FnMut(Note)) {
        for key in 0..KEYS as u8 {
            let state = &mut self.state[usize::from(channel)][usize::from(key)];
            if *state == SOUNDS {
                *state = 0;
                self.sounding -= 1;
                tell(Note { key, on: false, force: 0.0, channel });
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
