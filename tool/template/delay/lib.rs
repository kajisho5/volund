//! {{繰り返すたびに暗くなる、曲の速さに合うこだま|Echoes that follow the tempo and darken as they repeat}}

#![forbid(unsafe_code)]

use volund::dsp::{Echo, Part};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    echo: Echo,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.echo.prepare(s, 2.0); // {{いちばん長い間隔（秒）|the longest interval, in seconds}}
    }
    fn reset(&mut self) {
        self.echo.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, cx: &Context) {
        self.echo.set(interval(p, cx), p.repeat.now() * 0.01, p.cross.now() * 0.01);
        self.echo.tone(p.low.now(), p.high.now());
    }

    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let y = self.echo.next(b.both(i));
            b.put(i, y);
        }
    }

    fn tail(&self, _: &Params) -> f64 {
        self.echo.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.echo.memory()
    }
}

/// {{こだまの間隔（秒）。音符で選んでも、曲の速さが分からないホストでは Time を使う|Interval in seconds. Time is also used when the host does not tell the tempo}}
fn interval(p: &Params, cx: &Context) -> f32 {
    let beats = match p.sync.now() {
        Sync::Free => return p.time.now() * 0.001,
        Sync::_1_16 => 0.25,
        Sync::_1_8T => 1.0 / 3.0,
        Sync::_1_8 => 0.5,
        Sync::_1_8D => 0.75,
        Sync::_1_4 => 1.0,
        Sync::_1_4D => 1.5,
        Sync::_1_2 => 2.0,
    };
    let tempo = cx.transport().tempo as f32;
    if tempo > 0.0 { (beats * 60.0 / tempo).min(2.0) } else { p.time.now() * 0.001 }
}

volund::plugin!(@CLASS@);
