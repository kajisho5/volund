//! {{鍵盤で弾くシンセ。鍵ごとに、少しずらした 2 本ののこぎり波|A synth you play from a keyboard. Two saw waves a key, slightly apart}}

#![forbid(unsafe_code)]

use volund::dsp::{Envelope, Filter, Osc, Part, Voice, Voices};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

/// {{鍵 1 つ分の音。和音は Voices が受け持つ|The sound of one key. Voices takes care of the chords}}
#[derive(Default)]
struct Key {
    rate: f32,
    hz: f32,
    force: f32,
    touch: Touch,
    steps: [f32; 2],
    saws: [Osc; 2],
    size: Envelope,
    snap: Envelope,
    filter: Filter,
}

impl Key {
    /// {{つまみの値を渡す。押したときと、32 サンプルごとに 1 回|Takes the settings: when the key goes down, and once every 32 samples}}
    fn set(&mut self, p: &Params, cx: &Context) {
        self.size.set(p.attack.now(), 600.0, 0.75, p.release.now());
        self.snap.set(1.0, 350.0, 0.0, 200.0);
        let step = self.hz * ((cx.bend() + self.touch.bend) / 12.0).exp2() / self.rate;
        let apart = (p.apart.now() / 2400.0).exp2();
        self.steps = [step / apart, step * apart];
        let finger = 2.0 * self.touch.press + self.touch.slide;
        let open = self.snap.now() * p.snap.now() * 0.05 * self.force + finger; // {{オクターブ|octaves}}
        self.filter.low_pass((p.cutoff.now() * open.exp2()).min(16000.0), 1.1);
    }
}

impl Voice for Key {
    fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate as f32;
        self.size.prepare(s);
        self.snap.prepare(s);
        self.filter.prepare(s);
    }
    fn start(&mut self, note: &Note) {
        (self.hz, self.force) = (note.hz(), note.force);
        // {{前の音を残さない。同じ鍵なら、いつも同じ音になる|Nothing of the last note is kept: the same key always gives the same sound}}
        self.saws = [Osc::new(0.0), Osc::new(0.37)];
        self.size.reset();
        self.snap.reset();
        self.filter.reset();
        self.size.start();
        self.snap.start();
    }
    /// {{この鍵の上の指の動き。start() のすぐあとと、動くたびに届く|Where the finger is on this key: right after start(), and whenever it moves}}
    fn touch(&mut self, touch: &Touch) {
        self.touch = *touch;
    }
    fn release(&mut self) {
        self.size.release();
        self.snap.release();
    }
    fn next(&mut self) -> [f32; 2] {
        self.snap.next();
        let [a, b] = [0, 1].map(|k| self.saws[k].saw(self.steps[k]));
        let size = self.size.next() * (0.3 + 0.7 * self.force) * 0.16;
        [self.filter.next(0, a + 0.6 * b) * size, self.filter.next(1, b + 0.6 * a) * size]
    }
    fn done(&self) -> bool {
        self.size.done()
    }
}

#[derive(Default)]
struct @CLASS@ {
    keys: Voices<Key, 16>,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.keys.prepare(s);
    }
    fn reset(&mut self) {
        self.keys.reset();
    }

    /// {{32 サンプルごとに 1 回|Once every 32 samples}}
    fn control(&mut self, p: &Params, cx: &Context) {
        self.keys.each(|key| key.set(p, cx));
    }

    /// {{鍵が押された、離された。process() は、その時刻でちょうど区切られる|A key went down or up. process() is split exactly there}}
    fn note(&mut self, p: &Params, cx: &Context, note: &Note) {
        if let Some(key) = self.keys.play(note) {
            key.set(p, cx);
        }
    }

    /// {{1 音ごとに曲げる、押し込む、すべらせる（MPE の鍵盤や、DAW の 1 音ごとの線）|One note is bent, pressed or slid, by an MPE keyboard or a line drawn for that note in the DAW}}
    fn touch(&mut self, _: &Params, _: &Context, touch: &Touch) {
        self.keys.touch(touch);
    }

    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.put(i, self.keys.next());
        }
    }

    fn tail(&self, p: &Params) -> f64 {
        f64::from(p.release.now()) * 0.002 + 0.01
    }
}

volund::plugin!(@CLASS@);
