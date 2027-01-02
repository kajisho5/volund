//! {{WAV を 1 つ読んで、鍵盤で鳴らすサンプラー|A sampler: one WAV, played from a keyboard}}

#![forbid(unsafe_code)]

use volund::Wave;
use volund::dsp::{Envelope, Filter, Part, Voice, Voices};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

/// {{鍵 1 つ分の音。和音は Voices が受け持つ|The sound of one key. Voices takes care of the chords}}
#[derive(Default)]
struct Key {
    rate: f64,
    key: f32,
    force: f32,
    wave: Option<Wave>, // {{鳴らしている録音。途中で別のファイルが選ばれても、この音は最後まで同じ録音で鳴る|the recording it plays. If another file is chosen meanwhile, this note still ends with the one it began with}}
    place: f64,         // {{録音のどこか（サンプル）|where in the recording, in samples}}
    step: f64,
    size: Envelope,
    filter: Filter,
}

impl Key {
    /// {{つまみの値を渡す。押したときと、32 サンプルごとに 1 回|Takes the settings: when the key goes down, and once every 32 samples}}
    fn set(&mut self, p: &Params, cx: &Context) {
        self.size.set(p.attack.now(), 1.0, 1.0, p.release.now());
        self.filter.low_pass(p.tone.now().min(self.rate as f32 * 0.45), 0.7);
        if let Some(wave) = &self.wave {
            let root = p.root.now() as i32 + 24; // {{一覧の最初は C1（鍵の番号 24）|the list begins with C1, which is key 24}}
            let up = self.key - root as f32 + p.tune.now() + cx.bend(); // {{半音|semitones}}
            self.step = f64::from((up / 12.0).exp2()) * wave.rate() / self.rate;
        }
    }
}

impl Voice for Key {
    fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        self.size.prepare(s);
        self.filter.prepare(s);
    }
    fn start(&mut self, note: &Note) {
        (self.key, self.force, self.place) = (note.key.into(), note.force, 0.0);
        self.size.reset();
        self.filter.reset();
        self.size.start();
    }
    fn release(&mut self) {
        self.size.release();
    }
    fn next(&mut self) -> [f32; 2] {
        let Some(wave) = &self.wave else { return [0.0; 2] };
        let [left, right] = wave.at(self.place);
        self.place += self.step;
        let size = self.size.next() * self.force;
        if self.done() {
            self.wave = None; // {{鳴り終えた。録音を手放す|it has ended, and lets go of the recording}}
        }
        [self.filter.next(0, left) * size, self.filter.next(1, right) * size]
    }
    fn done(&self) -> bool {
        self.size.done() || self.wave.as_ref().is_none_or(|wave| self.place >= wave.len() as f64)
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
        self.keys.each(|key| key.wave = None);
        self.keys.reset();
    }

    /// {{32 サンプルごとに 1 回|Once every 32 samples}}
    fn control(&mut self, p: &Params, cx: &Context) {
        let mut play = -1.0; // {{何も鳴っていない|nothing plays}}
        self.keys.each(|key| {
            key.set(p, cx);
            if let Some(wave) = &key.wave {
                // {{縦線は、いちばん頭に近い音、つまり新しい音に付ける|the line follows the note nearest to the start, which is the newest}}
                let at = (key.place / wave.len() as f64) as f32;
                play = if play < 0.0 { at } else { at.min(play) };
            }
        });
        cx.show(&p.play, play);
    }

    /// {{鍵が押された、離された。process() は、その時刻でちょうど区切られる|A key went down or up. process() is split exactly there}}
    fn note(&mut self, p: &Params, cx: &Context, note: &Note) {
        if let Some(key) = self.keys.play(note) {
            key.wave = p.sample.now().cloned(); // {{中身は写さない。同じ録音を指すだけ|the contents are not copied. It points to the same recording}}
            key.set(p, cx);
        }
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
