//! Makes a separate instance of the product, passes the largest sine wave (0 dBFS) through it, and returns one period of the wave that comes out.
//! The window uses this to draw the shape of the chosen sound as a line. The instance that is sounding is not touched

use crate::runtime::denormals::NoDenormals;
use crate::runtime::engine::{Engine, Io};
use crate::runtime::instance::{Product, shielded};
use crate::runtime::keys::Message;
use crate::runtime::replay::{Plan, Use};
use crate::runtime::wire::{News, Watch, Wire};
use crate::runtime::vault::Vault;
use std::f64::consts::TAU;
use std::sync::Arc;

/// The number of samples in one period
pub(crate) const CYCLE: usize = 64;
/// One period. The largest point is 1. All 0 if no sound comes out
pub(crate) type Wave = [f32; CYCLE];

/// Here the sound is computed much faster than it plays, so nothing is remembered, and the answers of a Job are waited for
const PATIENT: Plan = Plan { usage: Use::Never, cost: 0.0, pace: 0, reels: 0, direct: false, patient: true };
const RATE: f64 = 48_000.0; // one period is 64 samples, so 750 Hz
const SETTLE: usize = 75 * CYCLE; // 0.1 seconds, for the knobs and compressors to settle

pub(crate) struct Taste {
    product: Product,
    engine: Option<Engine>,
    values: Vec<f64>, // the host values given to engine
    vault: Option<Arc<Vault>>,
    count: u32, // how often the numbers in the vault had changed when engine got them
    gone: bool,       // it panicked on the way. No more sound from it
}

impl Taste {
    pub(crate) fn new(product: Product, vault: Option<Arc<Vault>>) -> Self {
        Taste { product, engine: None, values: Vec::new(), vault, count: 0, gone: false }
    }

    /// The shape of the sound with the knobs as they are now. None if the product panics on the way
    pub(crate) fn wave(&mut self, values: &[f64]) -> Option<Wave> {
        if self.gone {
            return None;
        }
        // what we want to see is the sound of the product, so the common frame is set to pass the processed sound as it is
        let own = |(p, x): (&crate::glue::ParamInfo, &f64)| match p.id {
            _ if p.slot.is_some() => *x,
            "volund.mix" => p.host_max(),
            "volund.output" => p.to_host(0.0),
            _ => 0.0,
        };
        let values: Vec<f64> = self.product.info.params.iter().zip(values).map(own).collect();
        let product = self.product;
        let engine = self.engine.take();
        let saved = self.vault.as_ref().map(|vault| vault.copy());
        let count = saved.as_ref().map_or(0, |saved| saved.1);
        let anew = count != self.count || product.info.params.iter().enumerate().any(|(i, p)| p.restart && self.values.get(i) != values.get(i));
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
                    engine.plan(PATIENT);
                    if let Some((all, _)) = &saved {
                        engine.fill(all);
                    }
                    engine.prepare(RATE, 2, false, &values).ok()?;
                    engine
                }
            };
            Some(run(engine, product.info.instrument))
        })
        .ok()
        .flatten()
        .or_else(|| {
            self.gone = true;
            None
        })?;
        (self.engine, self.values, self.count) = (Some(engine), values, count);
        Some(wave)
    }
}

/// Passes 3 seconds of sample sound (a drum every 0.5 seconds, tones of 3 pitches, short noise) through the product, and hands over what would reach the window, 1/60 of a second at a time
pub(crate) fn play(product: Product, vault: Option<&Vault>, values: &[f64], hear: &mut dyn FnMut(&News, f32)) {
    const FRAME: usize = 800;
    let Some(wire) = Wire::new(product.info) else { return };
    // if it panics on the way, the picture shows what came before that
    let _ = shielded(|| {
        let _quick = NoDenormals::new();
        let mut engine = Engine::new(product.info, (product.create)());
        engine.connect(Some(wire.clone()));
        engine.plan(PATIENT);
        if let Some(vault) = vault {
            engine.fill(&vault.copy().0);
        }
        if engine.prepare(RATE, 2, false, values).is_err() {
            return;
        }
        let mut watch = Watch::new(&wire);
        let mut seed = 1_u32;
        for frame in 0..180 {
            let sound: Vec<[f32; 2]> = (0..FRAME).map(|i| sample(frame * FRAME + i, &mut seed)).collect();
            let input = [0, 1].map(|c| sound.iter().map(|x| x[c]).collect::<Vec<_>>());
            let mut out = [[0.0_f32; FRAME]; 2];
            let from = input.each_ref().map(|x| x.as_ptr());
            let to = out.each_mut().map(|x| x.as_mut_ptr());
            // SAFETY: each has FRAME values, and the two in out are separate places. They live until run() returns
            let io = unsafe { Io::new(&from, &[], &to) };
            engine.begin_block(FRAME);
            if product.info.notes {
                strum(&mut engine, frame);
            }
            let mut at = 0;
            while at < FRAME {
                at = engine.run(&io, at, FRAME);
                while engine.next_write().is_some() {}
            }
            hear(watch.read(FRAME as f32 / RATE as f32), FRAME as f32 / RATE as f32);
        }
    });
}

/// Plays a new chord every 0.5 seconds
fn strum(engine: &mut Engine, frame: usize) {
    const CHORDS: [[u8; 4]; 3] = [[45, 60, 64, 69], [41, 57, 60, 65], [48, 55, 64, 72]];
    let (beat, place) = (frame / 30, frame % 30);
    for (i, key) in CHORDS[beat % 3].into_iter().enumerate() {
        match place {
            0 => engine.note(Message::On { channel: 0, key, force: 0.9 - 0.1 * i as f32, id: -1 }),
            24 => engine.note(Message::Off { channel: Some(0), key: Some(key), force: 0.5 }),
            _ => {}
        }
    }
}

fn sample(i: usize, seed: &mut u32) -> [f32; 2] {
    let t = i as f64 / RATE;
    let tone = |hertz: f64| (TAU * hertz * t).sin();
    let (hit, tick) = (t % 0.5, (t + 0.25) % 0.5);
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    let noise = f64::from(seed.cast_signed()) / f64::from(i32::MAX) * 0.12 * (-tick * 50.0).exp();
    let drum = (TAU * (52.0 * hit + 4.0 * (1.0 - (-hit * 30.0).exp()))).sin() * 0.6 * (-hit * 9.0).exp();
    let [low, mid, high] = [220.0, 277.18, 329.63].map(tone);
    [drum + noise + 0.1 * low + 0.07 * mid + 0.03 * high, drum + noise * 0.6 + 0.04 * low + 0.07 * mid + 0.1 * high].map(|x| x as f32)
}

fn run(mut engine: Engine, instrument: bool) -> (Engine, Wave) {
    if instrument {
        // 750 Hz is 0.2327 semitones above key 78. The end of the bend is 2 semitones
        engine.note(Message::Bend { channel: 0, to: 0.2327 / 2.0 });
        engine.note(Message::On { channel: 0, key: 78, force: 1.0, id: -1 });
    }
    let long = (SETTLE + engine.latency()).next_multiple_of(CYCLE) + CYCLE;
    let one: Vec<f32> = (0..long).map(|i| (TAU * (i % CYCLE) as f64 / CYCLE as f64).sin() as f32).collect();
    let mut out = [vec![0.0_f32; long], vec![0.0_f32; long]];
    let input = [one.as_ptr(), one.as_ptr()];
    let output = out.each_mut().map(|x| x.as_mut_ptr());
    // SAFETY: each has long values, and the two in out are separate places. They live until run() returns
    let io = unsafe { Io::new(&input, &[], &output) };
    engine.run(&io, 0, long);
    let last: &[f32] = &out[0][long - CYCLE..];
    (engine, line_up(last))
}

/// Puts the place where it rises through 0 at the start, and makes the size 1. This way the picture does not shift sideways even for a product with latency
fn line_up(x: &[f32]) -> Wave {
    let top = x.iter().fold(0.0_f32, |top, x| top.max(x.abs()));
    let mut to = [0.0; CYCLE];
    if !(top > 1.0e-6 && top.is_finite()) {
        return to;
    }
    let turn = |i: usize| TAU * i as f64 / CYCLE as f64;
    let (sin, cos) = x.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, x)| (s + f64::from(*x) * turn(i).sin(), c + f64::from(*x) * turn(i).cos()));
    // if the basic wave is a sin + b cos, the start is off by −atan2(b, a)
    let shift = (-cos.atan2(sin) / TAU).rem_euclid(1.0) * CYCLE as f64;
    let (whole, part) = (shift as usize, shift.fract() as f32);
    for (i, y) in to.iter_mut().enumerate() {
        let (a, b) = (x[(i + whole) % CYCLE], x[(i + whole + 1) % CYCLE]);
        *y = (a + (b - a) * part) / top;
    }
    to
}
