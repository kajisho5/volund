//! 製品を別に 1 つ作って、いちばん大きい正弦波（0 dBFS）を通し、出てきた波の 1 周期を返す。窓が、選んだ音の形を線にするため。
//! 鳴っている 1 個には触らない

use crate::runtime::denormals::NoDenormals;
use crate::runtime::engine::{Engine, Io};
use crate::runtime::instance::{Product, shielded};
use std::f64::consts::TAU;

/// 1 周期のサンプル数
pub(crate) const CYCLE: usize = 64;
/// 1 周期。いちばん大きい所が 1。音が出なければ、全部 0
pub(crate) type Wave = [f32; CYCLE];

const RATE: f64 = 48_000.0; // 1 周期が 64 サンプルなので、750 Hz
const SETTLE: usize = 75 * CYCLE; // 0.1 秒。つまみやコンプが落ち着くまで

pub(crate) struct Taste {
    product: Product,
    engine: Option<Engine>,
    values: Vec<f64>, // engine に渡してある、ホスト値
    gone: bool,       // 途中で panic した。もう鳴らさない
}

impl Taste {
    pub(crate) fn new(product: Product) -> Self {
        Taste { product, engine: None, values: Vec::new(), gone: false }
    }

    /// 今のつまみでの、音の形。製品が途中で panic したら None
    pub(crate) fn wave(&mut self, values: &[f64]) -> Option<Wave> {
        if self.gone {
            return None;
        }
        // 見たいのは製品の音なので、共通の枠は、処理した音をそのまま通す形にする
        let own = |(p, x): (&crate::glue::ParamInfo, &f64)| match p.id {
            _ if p.slot.is_some() => *x,
            "volund.mix" => p.host_max(),
            "volund.output" => p.to_host(0.0),
            _ => 0.0,
        };
        let values: Vec<f64> = self.product.info.params.iter().zip(values).map(own).collect();
        let product = self.product;
        let engine = self.engine.take();
        let anew = product.info.params.iter().enumerate().any(|(i, p)| p.restart && self.values.get(i) != values.get(i));
        let (engine, wave) = shielded(|| {
            let _quick = NoDenormals::new();
            let engine = match engine {
                Some(mut engine) if !anew => {
                    engine.jump(&values);
                    engine.reset();
                    engine
                }
                _ => {
                    let mut engine = Engine::new(product.info, (product.create)());
                    engine.prepare(RATE, 2, false, &values).ok()?;
                    engine
                }
            };
            Some(run(engine))
        })
        .ok()
        .flatten()
        .or_else(|| {
            self.gone = true;
            None
        })?;
        (self.engine, self.values) = (Some(engine), values);
        Some(wave)
    }
}

fn run(mut engine: Engine) -> (Engine, Wave) {
    let long = (SETTLE + engine.latency()).next_multiple_of(CYCLE) + CYCLE;
    let one: Vec<f32> = (0..long).map(|i| (TAU * (i % CYCLE) as f64 / CYCLE as f64).sin() as f32).collect();
    let mut out = [vec![0.0_f32; long], vec![0.0_f32; long]];
    let input = [one.as_ptr(), one.as_ptr()];
    let output = out.each_mut().map(|x| x.as_mut_ptr());
    // SAFETY: どれも long 個あり、out の 2 つは別の場所。run() が返るまで生きている
    let io = unsafe { Io::new(&input, &[], &output) };
    engine.run(&io, 0, long);
    let last: &[f32] = &out[0][long - CYCLE..];
    (engine, line_up(last))
}

/// 上がりながら 0 を通る所を頭にそろえ、大きさを 1 にする。遅延のある製品でも、絵が横にずれないように
fn line_up(x: &[f32]) -> Wave {
    let top = x.iter().fold(0.0_f32, |top, x| top.max(x.abs()));
    let mut to = [0.0; CYCLE];
    if !(top > 1.0e-6 && top.is_finite()) {
        return to;
    }
    let turn = |i: usize| TAU * i as f64 / CYCLE as f64;
    let (sin, cos) = x.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, x)| (s + f64::from(*x) * turn(i).sin(), c + f64::from(*x) * turn(i).cos()));
    // 基本の波が a sin + b cos なら、頭は −atan2(b, a) だけずれている
    let shift = (-cos.atan2(sin) / TAU).rem_euclid(1.0) * CYCLE as f64;
    let (whole, part) = (shift as usize, shift.fract() as f32);
    for (i, y) in to.iter_mut().enumerate() {
        let (a, b) = (x[(i + whole) % CYCLE], x[(i + whole + 1) % CYCLE]);
        *y = (a + (b - a) * part) / top;
    }
    to
}
