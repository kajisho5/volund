//! {{4 つの太鼓の音源。太鼓ごとに、DAW の別のトラックへ出せる|Four drums, and each can go to a track of its own in the DAW}}

#![forbid(unsafe_code)]

use volund::dsp::{Envelope, Filter, Noise, Osc, Part, Voice, Voices};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

const KICK: usize = 0;
const SNARE: usize = 1;
const HAT: usize = 2;
const TOM: usize = 3;

/// {{鍵の番号から、どの太鼓か。C がキック、D がスネア、F♯ と A♯ がハット、F・G・A がタム。どのオクターブでも同じ|Which drum a key plays: C the kick, D the snare, F♯ and A♯ the hat, F, G and A the toms, in every octave}}
fn drum(key: u8) -> usize {
    match key % 12 {
        0 | 1 => KICK,
        2..=4 => SNARE,
        5 | 7 | 9 => TOM,
        _ => HAT,
    }
}

/// {{1 回の打音。下がっていく正弦波と、削ったノイズ|One hit: a sine that falls, and noise without its lows}}
#[derive(Default)]
struct Hit {
    rate: f32,
    key: u8,
    force: f32,
    step: f32,
    body: f32,
    hiss: f32,
    wave: Osc,
    noise: Noise,
    lows: Filter,
    highs: Filter,
    size: Envelope,
    fall: Envelope,
}

impl Hit {
    /// {{つまみの値を渡す。打ったときと、32 サンプルごとに 1 回|Takes the settings: at the hit, and once every 32 samples}}
    fn set(&mut self, p: &Params) {
        let snap = p.snap.now() * 0.01;
        // {{長さ（ミリ秒）、高さ（Hz）、始めに何オクターブ上か、正弦波とノイズの量、ノイズの下の端（Hz）|length in ms, pitch in Hz, octaves above it at the start, how much sine and noise, and where the noise begins in Hz}}
        let (length, hz, above, body, hiss, from) = match drum(self.key) {
            KICK => (p.kick.now(), 48.0, 3.5 * snap, 0.8, 0.04, 2000.0),
            SNARE => (p.snare.now(), 185.0, 0.8 * snap, 0.35, 0.45, 1400.0),
            TOM => (p.tom.now(), [80.0, 110.0, 150.0][usize::from(self.key % 12 - 5) / 2], 1.2 * snap, 0.6, 0.03, 2000.0),
            _ => (p.hat.now() * if self.key % 12 == 10 { 5.0 } else { 1.0 }, 0.0, 0.0, 0.0, 0.4, 7000.0), // {{A♯ は開いたハット|A♯ is the open hat}}
        };
        self.size.set(0.5, length, 0.0, length);
        self.fall.set(0.1, 60.0, 0.0, 60.0);
        self.step = hz * (above * self.fall.now()).exp2() / self.rate;
        // {{ノイズは、強さを周波数ごとにそろえ、上の端を切る。どのサンプルレートでも、同じ音量になる|The noise is equally strong at every frequency, and ends where hearing does. So it is as loud at every sample rate}}
        (self.body, self.hiss) = (body, hiss * (self.rate / 48000.0).sqrt());
        self.lows.high_pass(from, 0.7);
        self.highs.low_pass(14000.0, 0.7);
    }
}

impl Voice for Hit {
    fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate as f32;
        self.noise.prepare(s);
        self.lows.prepare(s);
        self.highs.prepare(s);
        self.size.prepare(s);
        self.fall.prepare(s);
    }
    fn start(&mut self, note: &Note) {
        (self.key, self.force) = (note.key, note.force);
        // {{前の音を残さない。同じ鍵なら、いつも同じ音になる|Nothing of the last hit is kept: the same key always gives the same sound}}
        (self.wave, self.noise) = (Osc::new(0.0), Noise::new(note.key.into()));
        self.lows.reset();
        self.highs.reset();
        self.size.reset();
        self.fall.reset();
        self.size.start();
        self.fall.start();
    }
    fn release(&mut self) {} // {{太鼓は、鍵を離しても最後まで鳴る|A drum rings to its end, also when the key is up}}
    fn next(&mut self) -> [f32; 2] {
        self.fall.next();
        let tone = self.wave.sine(self.step, 0.0) * self.body;
        let noise = self.highs.next(0, self.lows.next(0, self.noise.white(0))) * self.hiss;
        let x = (tone + noise) * self.size.next() * self.force * 0.5;
        [x, x]
    }
    fn done(&self) -> bool {
        self.size.done()
    }
}

#[derive(Default)]
struct @CLASS@ {
    drums: [Voices<Hit, 4>; 4],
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
    fn control(&mut self, p: &Params, _: &Context) {
        self.drums.iter_mut().for_each(|drum| drum.each(|hit| hit.set(p)));
    }

    /// {{鍵が押された、離された。process() は、その時刻でちょうど区切られる|A key went down or up. process() is split exactly there}}
    fn note(&mut self, p: &Params, _: &Context, note: &Note) {
        if let Some(hit) = self.drums[drum(note.key)].play(note) {
            hit.set(p);
        }
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            // {{DAW が切っている出力の音は、add_to() が本線へ足す。音が消えることはない|If the DAW has an output switched off, add_to() puts its sound on the main one. Nothing is lost}}
            b.add_to(&p.kick_out, i, self.drums[KICK].next());
            b.add_to(&p.snare_out, i, self.drums[SNARE].next());
            b.add_to(&p.hat_out, i, self.drums[HAT].next());
            b.add_to(&p.tom_out, i, self.drums[TOM].next());
        }
    }

    fn tail(&self, p: &Params) -> f64 {
        let longest = p.kick.now().max(p.snare.now()).max(p.hat.now() * 5.0).max(p.tom.now());
        f64::from(longest) * 0.002 + 0.01
    }
}

volund::plugin!(@CLASS@);
