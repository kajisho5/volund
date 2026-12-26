//! {{ドラム 4 つ。1 つずつ別の出力へも送れる|Four drums. Each can go to its own output}}

#![forbid(unsafe_code)]

use volund::dsp::{Filter, Osc, Part, Random, Voice, Voices};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

/// {{ドラムの種類：高さの落ちていく音と、ある高さから上の雑音|One kind of drum: a tone that falls in pitch, and noise above some frequency}}
struct Kind {
    key: u8,
    hz: f32,
    fall: f32, // {{叩いた瞬間に、何倍高いか|how many times higher it is when it is hit}}
    tone: f32,
    noise: f32,
    above: f32, // Hz
    long: f32,  // {{60 dB 小さくなるまでの秒数|seconds until it is 60 dB quieter}}
}
/// {{volund.toml の [[output]] と同じ順。鍵は、ドラムの音源の慣習に合わせた|In the order of [[output]] in volund.toml. The keys are where drums are by custom}}
const KINDS: [Kind; 4] = [
    Kind { key: 36, hz: 48.0, fall: 6.0, tone: 0.8, noise: 0.0, above: 20.0, long: 0.55 },
    Kind { key: 38, hz: 180.0, fall: 1.2, tone: 0.35, noise: 0.5, above: 1500.0, long: 0.28 },
    Kind { key: 42, hz: 0.0, fall: 0.0, tone: 0.0, noise: 0.35, above: 7000.0, long: 0.09 },
    Kind { key: 46, hz: 0.0, fall: 0.0, tone: 0.0, noise: 0.35, above: 7000.0, long: 0.6 },
];
const SNARE: usize = 1;
const CLOSED: usize = 2;
const OPEN: usize = 3;

/// {{1 回叩いた音|The sound of one hit}}
#[derive(Default)]
struct Hit {
    rate: f32,
    kind: usize,
    size: f32,
    keep: f32, // {{1 サンプルあとに残る割合|how much is left after one sample}}
    fall: f32, // {{叩いた瞬間は 1、高さが落ちきると 0|1 when it is hit, 0 when the pitch has fallen}}
    slow: f32,
    step: f32,
    punch: f32,
    noise: f32,
    choked: bool,
    wave: Osc,
    random: Random,
    low: Filter,
    high: Filter,
}

impl Hit {
    /// {{つまみの値を渡す。叩いたときと、32 サンプルごとに 1 回|Takes the settings: when it is hit, and once every 32 samples}}
    fn set(&mut self, p: &Params, cx: &Context) {
        let kind = &KINDS[self.kind];
        let long = if self.choked { 0.02 } else { kind.long * p.length.now() * 0.01 };
        self.keep = (-6.9 / (long * self.rate)).exp();
        self.slow = (-1.0 / (0.018 * self.rate)).exp();
        self.step = kind.hz * (p.tune.now() / 12.0).exp2() / self.rate;
        self.punch = kind.fall * p.punch.now() * 0.01;
        let snap = if self.kind == SNARE { p.snap.now() * 0.02 } else { 1.0 };
        // {{どのサンプルレートでも、同じ大きさと明るさに。上を止めないと、192 kHz では聞こえない高さまで鳴る|As loud and as bright at every sample rate. Without an upper end, it would go on far beyond what can be heard at 192 kHz}}
        self.noise = kind.noise * snap * (self.rate / 48000.0).sqrt();
        self.low.high_pass(kind.above * (p.tune.now() / 24.0).exp2(), 0.8);
        self.high.low_pass(14000.0, 0.7);
        self.random.follow(cx);
    }
}

impl Voice for Hit {
    fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate as f32;
        self.low.prepare(s);
        self.high.prepare(s);
    }
    fn start(&mut self, note: &Note) {
        // {{前の音を残さない|Nothing of the last hit is kept}}
        (self.size, self.fall, self.choked) = (note.force * note.force, 1.0, false);
        self.wave = Osc::new(0.0);
        self.low.reset();
        self.high.reset();
    }
    /// {{ドラムは、鍵を離しても最後まで鳴る|A drum rings to its end, whether the key is held or not}}
    fn release(&mut self) {}
    fn next(&mut self) -> [f32; 2] {
        let kind = &KINDS[self.kind];
        let tone = self.wave.sine(self.step * (1.0 + self.punch * self.fall), 0.0) * kind.tone;
        let noise = self.high.next(0, self.low.next(0, self.random.next(0))) * self.noise;
        let x = (tone + noise) * self.size;
        self.size *= self.keep;
        self.fall *= self.slow;
        [x, x]
    }
    fn done(&self) -> bool {
        self.size < 1e-5
    }
}

#[derive(Default)]
struct @CLASS@ {
    drums: [Voices<Hit, 2>; 4],
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.drums.iter_mut().for_each(|drum| drum.prepare(s));
    }
    fn reset(&mut self) {
        self.drums.iter_mut().for_each(Voices::reset);
    }

    /// {{32 サンプルごとに 1 回|Once every 32 samples}}
    fn control(&mut self, p: &Params, cx: &Context) {
        self.drums.iter_mut().for_each(|drum| drum.each(|hit| hit.set(p, cx)));
    }

    /// {{鍵が押された、離された。process() は、その時刻でちょうど区切られる|A key went down or up. process() is split exactly there}}
    fn note(&mut self, p: &Params, cx: &Context, note: &Note) {
        let Some(kind) = KINDS.iter().position(|kind| kind.key == note.key) else { return };
        if note.on && kind == CLOSED {
            // {{ハイハットを閉じると、開いた音は止まる|closing the hat stops the open one}}
            self.drums[OPEN].each(|hit| {
                hit.choked = true;
                hit.set(p, cx);
            });
        }
        if let Some(hit) = self.drums[kind].play(note) {
            hit.kind = kind;
            hit.random = Random::new(kind as u32);
            hit.set(p, cx);
        }
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        let separate = p.outputs.now() == Outputs::Separate;
        let outputs = [&p.kick, &p.snare, &p.closed, &p.open];
        for i in 0..b.frames() {
            let mut main = [0.0; 2];
            for (drum, output) in self.drums.iter_mut().zip(outputs) {
                let x = drum.next();
                if separate {
                    b.put_to(output, i, x);
                } else {
                    main = [main[0] + x[0], main[1] + x[1]];
                }
            }
            b.put(i, main);
        }
    }

    fn tail(&self, p: &Params) -> f64 {
        f64::from(KINDS[OPEN].long * p.length.now()) * 0.016 + 0.01
    }
}

volund::plugin!(@CLASS@);
