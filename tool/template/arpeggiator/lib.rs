//! {{押さえた和音を、曲の速さで 1 音ずつ弾く。音符を受けて、音符を出す|Plays the chord you hold one note at a time, in time with the song. Takes notes in and sends notes out}}

#![forbid(unsafe_code)]

use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

/// {{同時に押さえておける鍵の数|How many keys can be held at once}}
const MOST: usize = 16;

#[derive(Default)]
struct @CLASS@ {
    beats: f64, // {{毎秒 1 拍の速さのときの、1 サンプルの拍数|beats in one sample, at one beat a second}}
    held: [Option<Note>; MOST], // {{押した順に、前から詰まっている|in the order they were pressed, with no gaps}}
    clock: f64, // {{止まっているホストで使う拍。最初の鍵から数える|the beat while the host is stopped, counted from the first key}}
    step: Option<f64>, // {{いまの段。最初の鍵を待っているあいだは None|the step we are in. None while waiting for the first key}}
    turn: usize, // {{最初の鍵から何段目か|how many steps since the first key}}
    now: Option<Note>, // {{鳴らしている音符|the note that rings}}
}

impl @CLASS@ {
    /// {{次に弾く音符|The note to play next}}
    fn next(&self, p: &Params) -> Option<Note> {
        let mut keys = self.held;
        let count = keys.iter().flatten().count();
        if count == 0 {
            return None;
        }
        if p.order.now() != Order::Played {
            keys[..count].sort_unstable_by_key(|note| note.map(|note| note.key));
        }
        let octaves = p.octaves.now() as usize + 1;
        let all = count * octaves;
        let at = match p.order.now() {
            Order::Up | Order::Played => self.turn % all,
            Order::Down => all - 1 - self.turn % all,
            Order::UpDown => {
                let at = self.turn % (2 * all - 2).max(1);
                at.min(2 * all - 2 - at)
            }
            Order::Random => self.turn.wrapping_mul(0x9E37_79B9).rotate_left(15).wrapping_mul(0x85EB_CA77) % 65521 % all,
        };
        let mut note = keys[at % count]?;
        note.key += 12 * (at / count) as u8; // {{MIDI にない高さは、VOLUND が送らない|VOLUND does not send a key that MIDI does not have}}
        Some(note)
    }
    fn release(&mut self, i: usize, b: &Block) {
        if let Some(mut note) = self.now.take() {
            note.on = false;
            b.send(i, &note);
        }
    }
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.beats = 1.0 / s.rate;
    }
    /// {{忘れるだけでよい。鳴らしたままの音符は、VOLUND が離す|Forgetting is enough. VOLUND releases the note that still rings}}
    fn reset(&mut self) {
        *self = Self { beats: self.beats, ..Self::default() };
    }

    /// {{鍵が押された、離された。process() は、その時刻でちょうど区切られる|A key went down or up. process() is split exactly there}}
    fn note(&mut self, _: &Params, _: &Context, note: &Note) {
        let mut keys: [Option<Note>; MOST] = [None; MOST];
        let others = self.held.into_iter().flatten().filter(|one| one.key != note.key);
        keys.iter_mut().zip(others.chain(note.on.then_some(*note))).for_each(|(to, one)| *to = Some(one));
        if note.on && self.held[0].is_none() {
            (self.clock, self.step, self.turn) = (0.0, None, 0);
        }
        self.held = keys;
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        let song = *b.transport();
        let beats = self.beats * if song.tempo > 0.0 { song.tempo / 60.0 } else { 2.0 };
        let long = match p.rate.now() {
            Rate::_1_4 => 1.0,
            Rate::_1_8 => 0.5,
            Rate::_1_8T => 1.0 / 3.0,
            Rate::_1_16 => 0.25,
            Rate::_1_16T => 1.0 / 6.0,
            Rate::_1_32 => 0.125,
        };
        for i in 0..b.frames() {
            let beat = if song.playing { song.beat + (b.offset() + i) as f64 * beats } else { self.clock };
            self.clock += beats;
            let at = (beat + 1e-6) / long; // {{1e-6 は、丸めの誤差で 1 サンプル遅れないため|1e-6, so that rounding never makes a step one sample late}}
            let (step, part) = (at.floor(), at - at.floor());
            if self.step != Some(step) || part * 100.0 >= f64::from(p.gate.now()) {
                self.release(i, b);
            }
            // {{最初の鍵が拍のすぐあとに来たら、その拍の音として弾く。遅すぎたら、次の段から|A first key just after the beat still belongs to it. Any later, and it waits for the next step}}
            let is_time = self.step.map_or(part * long < 0.04, |old| old != step);
            self.step = Some(step);
            if is_time && let Some(note) = self.next(p) {
                b.send(i, &note);
                self.now = Some(note);
                self.turn += 1;
            }
        }
    }

    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(@CLASS@);
