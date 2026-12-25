//! 正しい製品：Learn を押すと 0.1 秒聴いて Drive を決め、Clear で元に戻す

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    listen: usize, // 聴く長さ（サンプル）
    left: usize,   // 聴く残り
    peak: f32,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.listen = (0.1 * s.rate) as usize;
    }
    fn reset(&mut self) {
        (self.left, self.peak) = (0, 0.0);
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        if cx.pressed(&p.learn) {
            (self.left, self.peak) = (self.listen, 0.0);
        }
        if cx.pressed(&p.clear) {
            self.left = 0;
            cx.write(&p.drive, 0.0);
        }
        if self.left > 0 {
            cx.show(&p.learn, 1.0 - self.left as f32 / self.listen as f32);
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            if self.left > 0 {
                self.left -= 1;
                self.peak = b.both(i).iter().fold(self.peak, |peak, x| peak.max(x.abs()));
                if self.left == 0 && self.peak > 0.0 {
                    b.write(&p.drive, (-6.0 - 20.0 * self.peak.log10()).clamp(-12.0, 12.0));
                }
            }
            b.put(i, b.both(i).map(|x| x * p.drive.gain(i)));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
