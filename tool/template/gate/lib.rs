//! {{鳴っていない間の雑音を消す|Silences the noise while nothing is played}}

#![forbid(unsafe_code)]

use volund::dsp::{Gate, Part};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

const LISTEN: f32 = 2.0; // {{Learn で聴く長さ（秒）|how long Learn listens, in seconds}}
const ABOVE: f32 = 3.0; // {{雑音より、どれだけ上で閉じるか（dB）|how far above the noise it closes, in dB}}

#[derive(Default)]
struct @CLASS@ {
    gate: Gate,
    listen: usize, // {{聴く残り（サンプル）|samples left to listen to}}
    peak: f32,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.gate.prepare(s);
    }
    fn reset(&mut self) {
        self.gate.reset();
        (self.listen, self.peak) = (0, 0.0);
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, cx: &Context) {
        let whole = LISTEN * cx.rate();
        if cx.pressed(&p.learn) {
            (self.listen, self.peak) = (whole as usize, 0.0);
        }
        if self.listen > 0 {
            cx.show(&p.learn, 1.0 - self.listen as f32 / whole); // {{ボタンの枠を回る線|the line around the button}}
        }
        self.gate.set(p.threshold.now(), p.margin.now(), p.floor.now());
        self.gate.speed(p.attack.now(), p.hold.now(), p.release.now());
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let x = b.both(i);
            let [l, r] = if p.key == Key::Sidechain { b.side_both(i).unwrap_or_default() } else { x }; // {{つながっていなければ無音|silence when nothing is connected}}
            let loud = l.abs().max(r.abs());
            if self.listen > 0 {
                (self.listen, self.peak) = (self.listen - 1, self.peak.max(loud));
                if self.listen == 0 && self.peak > 0.0 {
                    let noise = 20.0 * self.peak.log10();
                    b.write(&p.threshold, (noise + ABOVE + p.margin.now()).clamp(-80.0, 0.0));
                }
            }
            let gain = self.gate.next(loud);
            b.put(i, x.map(|x| x * gain));
        }
        b.show(&p.gr, self.gate.reduction()); // {{窓のメーターへ|for the meter in the window}}
    }

    fn tail(&self, _: &Params) -> f64 {
        self.gate.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.gate.memory()
    }
}

volund::plugin!(@CLASS@);
