//! 楽器の部品：音符を声に振り分ける、音の出入り、発振

use crate::effect::{MAX_CHANNELS, Note, Setup};
use std::f32::consts::TAU;

/// 鍵 1 つ分の音。これを 1 つ書けば、和音は [`Voices`] が受け持つ
pub trait Voice: Default + Send + 'static {
    /// 音を始める前。長さがレートで変わる置き場は、ここで受け取る
    fn prepare(&mut self, _s: &Setup) {}
    /// 鍵が押された。声は使い回すので、前の音が残らないように、全部を初めに戻す
    fn start(&mut self, note: &Note);
    /// 鍵が離された
    fn release(&mut self);
    /// 1 サンプル。左右
    fn next(&mut self) -> [f32; MAX_CHANNELS];
    /// もう聞こえない
    fn done(&self) -> bool;
}

/// 音符を、`N` 個までの声に振り分ける。足りなければ、離された古い声から譲る
pub struct Voices<V, const N: usize> {
    seats: [Seat<V>; N],
    turn: u32,
    left: [f32; MAX_CHANNELS], // 譲った声の、最後の高さ。すぐに 0 へ戻して、ぷつっと鳴るのを防ぐ
    fall: f32,
}
#[derive(Default)]
struct Seat<V> {
    voice: V,
    key: u8,
    channel: u8,
    held: bool,
    busy: bool,
    born: u32,
    last: [f32; MAX_CHANNELS],
}
impl<V: Voice, const N: usize> Default for Voices<V, N> {
    fn default() -> Self {
        Voices { seats: std::array::from_fn(|_| Seat::default()), turn: 0, left: [0.0; MAX_CHANNELS], fall: 0.0 }
    }
}
impl<V: Voice, const N: usize> Voices<V, N> {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.fall = (-1.0 / (0.003 * s.rate as f32)).exp();
        self.seats.iter_mut().for_each(|seat| seat.voice.prepare(s));
    }
    /// 全部を黙らせる
    pub fn reset(&mut self) {
        // 古さも忘れる。残すと、次に選ぶ席が変わり、足す順番の違いで、最後の桁が前と合わない
        self.seats.iter_mut().for_each(|seat| (seat.busy, seat.held, seat.born) = (false, false, 0));
        (self.turn, self.left) = (0, [0.0; MAX_CHANNELS]);
    }
    /// 届いた音符を渡す。製品の `note()` から呼ぶ。鳴り始めた声を返すので、つまみの値を渡す
    pub fn play(&mut self, note: &Note) -> Option<&mut V> {
        for seat in self.seats.iter_mut().filter(|seat| seat.held && seat.key == note.key && seat.channel == note.channel) {
            seat.held = false;
            seat.voice.release();
        }
        if !note.on {
            return None;
        }
        self.turn = self.turn.wrapping_add(1);
        let now = self.turn;
        // 空いた席、離された中で古い席、いちばん古い席の順
        let seat = self.seats.iter_mut().max_by_key(|seat| (!seat.busy, !seat.held, now.wrapping_sub(seat.born)))?;
        if seat.busy {
            (0..MAX_CHANNELS).for_each(|c| self.left[c] += seat.last[c]);
        }
        (seat.key, seat.channel, seat.held, seat.busy, seat.born) = (note.key, note.channel, true, true, now);
        seat.voice.start(note);
        Some(&mut seat.voice)
    }
    /// 鳴っている声の全部に。`control()` で、設定を渡す
    pub fn each(&mut self, mut to: impl FnMut(&mut V)) {
        self.seats.iter_mut().filter(|seat| seat.busy).for_each(|seat| to(&mut seat.voice));
    }
    /// 全部の声を足した 1 サンプル
    #[inline]
    #[expect(clippy::should_implement_trait, reason = "ほかの部品と同じ呼び方にそろえる。終わりはない")]
    pub fn next(&mut self) -> [f32; MAX_CHANNELS] {
        let mut sum = self.left;
        self.left = self.left.map(|x| x * self.fall);
        for seat in self.seats.iter_mut().filter(|seat| seat.busy) {
            seat.last = seat.voice.next();
            (0..MAX_CHANNELS).for_each(|c| sum[c] += seat.last[c]);
            seat.busy = !seat.voice.done();
        }
        sum
    }
}

/// 音の出入り（ADSR）
#[derive(Clone, Copy, Debug, Default)]
pub struct Envelope {
    rate: f32,
    up: f32,
    down: f32,
    hold: f32,
    end: f32,
    at: f32,
    rising: bool,
    held: bool,
}
impl Envelope {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate as f32;
    }
    /// 立ち上がり、下がる速さ、離した後の長さはミリ秒。`hold` は、押している間に落ち着く高さ（0〜1）
    pub fn set(&mut self, attack: f32, decay: f32, hold: f32, release: f32) {
        let pull = |ms: f32, times: f32| 1.0 - (-times / (ms.max(0.1) * 0.001 * self.rate)).exp();
        (self.up, self.down, self.hold, self.end) = (pull(attack, 1.6), pull(decay, 4.6), hold, pull(release, 4.6));
    }
    /// 押された
    pub fn start(&mut self) {
        (self.rising, self.held) = (true, true);
    }
    /// 離された
    pub fn release(&mut self) {
        (self.rising, self.held) = (false, false);
    }
    /// 消す
    pub fn reset(&mut self) {
        (self.at, self.rising, self.held) = (0.0, false, false);
    }
    /// 1 サンプル進める。0〜1
    #[inline]
    #[expect(clippy::should_implement_trait, reason = "ほかの部品と同じ呼び方にそろえる。終わりはない")]
    pub fn next(&mut self) -> f32 {
        if self.rising {
            // 1.25 を目指して 1 で止めるので、丸みのある立ち上がりになる
            self.at += (1.25 - self.at) * self.up;
            if self.at >= 1.0 {
                (self.at, self.rising) = (1.0, false);
            }
        } else if self.held {
            self.at += (self.hold - self.at) * self.down;
        } else {
            self.at -= self.at * self.end;
        }
        self.at
    }
    /// 今の高さ。進めない
    #[inline]
    pub fn now(&self) -> f32 {
        self.at
    }
    /// もう聞こえない
    pub fn done(&self) -> bool {
        !self.rising && self.at < 1e-4
    }
}

/// 音の高さで回り続けるもの。1 周で 1
#[derive(Clone, Copy, Debug, Default)]
pub struct Osc {
    turn: f32,
}
impl Osc {
    /// 始める場所（0〜1）
    pub fn new(turn: f32) -> Self {
        Osc { turn }
    }
    #[inline]
    fn go(&mut self, step: f32) -> f32 {
        let turn = self.turn;
        self.turn += step;
        self.turn -= self.turn.floor();
        turn
    }
    /// なめらかな波。`bend` は、位置をずらす量（1 で 1 周）
    #[inline]
    pub fn sine(&mut self, step: f32, bend: f32) -> f32 {
        ((self.go(step) + bend) * TAU).sin()
    }
    /// のこぎりの波。角を丸めて、にごりを抑える
    #[inline]
    pub fn saw(&mut self, step: f32) -> f32 {
        let turn = self.go(step);
        2.0 * turn - 1.0 - corner(turn, step)
    }
    /// 四角い波
    #[inline]
    pub fn square(&mut self, step: f32) -> f32 {
        let turn = self.go(step);
        let half = if turn < 0.5 { turn + 0.5 } else { turn - 0.5 };
        (if turn < 0.5 { 1.0 } else { -1.0 }) + corner(turn, step) - corner(half, step)
    }
}
#[inline]
fn corner(turn: f32, step: f32) -> f32 {
    if turn < step {
        let x = turn / step;
        2.0 * x - x * x - 1.0
    } else if turn > 1.0 - step {
        let x = (turn - 1.0) / step;
        x * x + 2.0 * x + 1.0
    } else {
        0.0
    }
}
