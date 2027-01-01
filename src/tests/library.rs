//! The parts as other programs get them (docs/spec.md, chapter 24): the header, and the same sound as in a product, down to the bit

use super::*;
use crate::dsp::{self, Part, curve};
use crate::effect::GRID;
use crate::foreign::{WiredContext, WiredSetup, WiredTransport};
use crate::library::*;
use std::path::Path;

const SETUP: WiredSetup = WiredSetup { rate: 48000.0, channels: 2, offline: false, live: false };
const MONO: WiredSetup = WiredSetup { channels: 1, ..SETUP };

// ---- The header --------------------------------------------------------------

const TOP: &str = r#"/* VOLUND @VERSION@: the DSP parts, for any program. Made by `volund library`, and described in chapter 24 of docs/spec.md

       volund_setup setup = {48000.0, 2, false, false};
       volund_filter *cut = volund_filter_new(&setup);
       volund_filter_low_pass(cut, 1000.0f, 0.707f);
       volund_filter_run(cut, in, out, frames); // as often as you like
       volund_free(cut);

   - _new takes the memory, and returns NULL if there is not enough or if the setup is not possible. volund_free() gives it back.
     All other functions take no memory and wait for nothing, so they can be called on the audio thread.
   - _run lets sound through. `in` and `out` point to one pointer for each channel, each with `frames` numbers behind it. They may be the
     same places. Where `in` has NULL, there is silence, and where `out` has NULL, nothing is written. What is not a finite number counts as 0.
   - The sound does not depend on how it is divided into calls, nor on the system or the CPU: every bit is the same.
   - Settings can change between two calls of _run. Those of the parts that move with the song take effect at the next multiple of 32 samples.
     Values out of range are brought into it.
   - Only one thread may use a part at a time. Different parts can be used on different threads.
   - Every part can be NULL. Then nothing happens.                                                                                        */
#ifndef VOLUND_H
#define VOLUND_H

#include <stdbool.h>
#include <stdint.h>

#define VOLUND_VERSION "@VERSION@"

#ifdef __cplusplus
extern "C" {
#endif

#ifndef VOLUND_SETUP
#define VOLUND_SETUP
/* The conditions when the sound starts */
typedef struct volund_setup {
    double rate;       /* sample rate (Hz) */
    uint32_t channels; /* 1 or 2 */
    bool offline;      /* the sound is computed faster or slower than it plays */
    bool live;         /* the parts with latency change to a design with latency 0 */
} volund_setup;

/* The tempo and the position in the song */
typedef struct volund_transport {
    double tempo; /* beats per minute */
    double beat;  /* beats from the start of the song */
    double bar;   /* the beat at the start of the current bar */
    uint32_t numerator;
    uint32_t denominator;
    bool playing;
} volund_transport;
#endif
"#;
const CURVE: &str = "typedef float (*volund_curve)(void *with, float x);\n\n";
const WAVES: &str = "\
/* The shapes of a movement */
enum volund_wave {
    VOLUND_SINE,
    VOLUND_TRIANGLE,
    VOLUND_RISE,   /* straight up, then back at once */
    VOLUND_FALL,   /* up at once, then straight down */
    VOLUND_SQUARE,
    VOLUND_STEPS,  /* jumps to a random height every turn */
    VOLUND_DRIFT   /* moves smoothly between random heights */
};

";
const END: &str = "\n#ifdef __cplusplus\n}\n#endif\n#endif\n";

/// A type as C writes it, up to the name that follows
fn in_c(rust: &str) -> String {
    let plain = match rust {
        "" => "void",
        "f32" => "float",
        "f64" => "double",
        "u32" => "uint32_t",
        "i64" => "int64_t",
        "c_void" => "void",
        "c_char" => "char",
        other => other,
    };
    for (start, word) in [("*const ", "const"), ("*mut ", "")] {
        if let Some(behind) = rust.strip_prefix(start) {
            let behind = in_c(behind);
            return if behind.ends_with('*') { format!("{behind}{word} *") } else { format!("{word} {behind} *").trim_start().to_string() };
        }
    }
    plain.to_string()
}
fn joined(kind: &str, name: &str) -> String {
    let space = if kind.ends_with('*') { "" } else { " " };
    format!("{kind}{space}{name}")
}

fn header() -> String {
    let mut text = TOP.replace("@VERSION@", env!("CARGO_PKG_VERSION"));
    for chapter in ALL {
        let title: Vec<&str> = chapter.title.iter().map(|line| line.trim()).collect();
        text += &format!("\n/* ---- {}", title[0]);
        text += &if title.len() == 1 { " ---- */\n\n".to_string() } else { format!(" ----\n\n   {} */\n\n", title[2..].join("\n   ")) };
        text += match title[0] {
            "Bending the wave" => CURVE,
            title if title.starts_with("Movement") => WAVES,
            _ => "",
        };
        for (name, say) in chapter.parts {
            text += &format!("/* {} */\ntypedef struct {name} {name};\n", say.trim());
        }
        let mut last = "";
        for f in chapter.functions {
            let part = f.name.split('_').nth(1).unwrap_or_default();
            // the functions of one part stand together
            if part != last && !chapter.parts.is_empty() {
                text += "\n";
            }
            last = part;
            if !f.doc.is_empty() {
                text += &format!("/* {} */\n", f.doc.iter().map(|line| line.trim()).collect::<Vec<_>>().join("\n   "));
            }
            let args: Vec<String> = f.args.iter().map(|(name, kind)| joined(&in_c(kind), name.trim_matches('_'))).collect();
            text += &format!("{}({});\n", joined(&in_c(f.out), f.name), if args.is_empty() { "void".to_string() } else { args.join(", ") });
        }
    }
    text + END
}

/// If it is out of date, write it again with `VOLUND_HEADER=write cargo test --lib library_`
#[test]
fn library_header_matches_the_code() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tool/library.h");
    if std::env::var_os("VOLUND_HEADER").is_some() {
        std::fs::write(&file, header()).unwrap();
    }
    assert!(std::fs::read_to_string(&file).unwrap() == header(), "tool/library.h is out of date. Write it again with VOLUND_HEADER=write cargo test --lib library_");
}
#[test]
fn library_names_all_begin_the_same() {
    let names: Vec<&str> = ALL.iter().flat_map(|chapter| chapter.functions.iter().map(|f| f.name).chain(chapter.parts.iter().map(|p| p.0))).collect();
    assert!(names.iter().all(|name| name.starts_with("volund_")), "{names:?}");
    let once: std::collections::BTreeSet<_> = names.iter().collect();
    assert_eq!(once.len(), names.len());
    // every part has a way to begin, and every part of volund::dsp is here, except the one that is generic over your own type and what is not a part
    for (part, _) in ALL.iter().flat_map(|chapter| chapter.parts) {
        assert!(names.contains(&format!("{part}_new").as_str()), "{part}");
    }
    let there = include_str!("../dsp/mod.rs").lines().filter_map(|line| line.strip_prefix("pub use ")?.split_once('{')).flat_map(|(_, list)| list.trim_end_matches("};").split(", "));
    let missing: Vec<_> = there
        .filter(|name| name.starts_with(|c: char| c.is_ascii_uppercase()) && !["Impulse", "Voice", "Voices", "Wave"].contains(name))
        .map(|name| name.chars().flat_map(|c| if c.is_uppercase() { vec!['_', c.to_ascii_lowercase()] } else { vec![c] }).collect::<String>())
        .filter(|name| !names.contains(&format!("volund{name}").as_str()))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

// ---- The same sound as in a product ------------------------------------------

/// Sound that every part goes through, in both ways
const LONG: usize = 24000;
/// Some settings change here. A multiple of the grid
const TURN: usize = 300 * GRID;

/// A product with every part in a row
#[derive(Default)]
struct Everything {
    filter: dsp::Filter,
    pole: dsp::Pole,
    dc: dsp::Dc,
    slope: dsp::Slope,
    split: dsp::Split<4>,
    ladder: dsp::Ladder,
    quadrature: dsp::Quadrature,
    shift: dsp::Shift,
    bend: dsp::Bend,
    over: dsp::Oversample,
    crush: dsp::Crush,
    follower: dsp::Follower,
    comp: dsp::Compressor,
    gate: dsp::Gate,
    transient: dsp::Transient,
    smooth: dsp::Smooth,
    delay: dsp::Delay,
    echo: dsp::Echo,
    chorus: dsp::Chorus,
    phaser: dsp::Phaser,
    pitch: dsp::Pitch,
    widen: dsp::Widen,
    reverb: dsp::Reverb,
    lfo: dsp::Lfo,
    beats: dsp::Lfo,
    random: dsp::Random,
    noise: dsp::Noise,
    limiter: dsp::Limiter,
    loudness: dsp::Loudness,
    peak: dsp::TruePeak,
    together: dsp::Together,
}
thread_local! {
    static FIRST: Cell<Option<i64>> = const { Cell::new(None) }; // the first cell of the song that the product saw
    static SEEN: Cell<[f32; 8]> = const { Cell::new([0.0; 8]) }; // what was measured at the end
}
/// The later settings
fn is_late(grid: i64) -> bool {
    grid - FIRST.get().unwrap_or(grid) >= (TURN / GRID) as i64
}
impl Effect for Everything {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        let each: [&mut dyn FnMut(&Setup); 26] = [
            &mut |s| self.filter.prepare(s), &mut |s| self.pole.prepare(s), &mut |s| self.dc.prepare(s), &mut |s| self.slope.prepare(s),
            &mut |s| self.split.prepare(s), &mut |s| self.ladder.prepare(s), &mut |s| self.quadrature.prepare(s), &mut |s| self.shift.prepare(s),
            &mut |s| self.bend.prepare(s), &mut |s| self.crush.prepare(s), &mut |s| self.follower.prepare(s), &mut |s| self.comp.prepare(s),
            &mut |s| self.gate.prepare(s), &mut |s| self.transient.prepare(s), &mut |s| self.smooth.prepare(s), &mut |s| self.chorus.prepare(s),
            &mut |s| self.phaser.prepare(s), &mut |s| self.pitch.prepare(s), &mut |s| self.widen.prepare(s), &mut |s| self.reverb.prepare(s),
            &mut |s| self.lfo.prepare(s), &mut |s| self.beats.prepare(s), &mut |s| self.noise.prepare(s), &mut |s| self.loudness.prepare(s),
            &mut |s| self.peak.prepare(s), &mut |s| self.together.prepare(s),
        ];
        each.into_iter().for_each(|prepare| prepare(s));
        self.over.prepare(s, 4);
        self.delay.prepare(s, 0.1);
        self.echo.prepare(s, 0.5);
        self.limiter.prepare(s, 2.0);
        (self.lfo.wave, self.lfo.spread, self.beats.wave) = (dsp::Wave::Triangle, 0.25, dsp::Wave::Drift);
        (self.random, self.noise) = (dsp::Random::new(5), dsp::Noise::new(9));
        self.noise.prepare(s);
    }
    fn reset(&mut self) {
        let all: [&mut dyn Part; 31] = [
            &mut self.filter, &mut self.pole, &mut self.dc, &mut self.slope, &mut self.split, &mut self.ladder, &mut self.quadrature, &mut self.shift,
            &mut self.bend, &mut self.over, &mut self.crush, &mut self.follower, &mut self.comp, &mut self.gate, &mut self.transient, &mut self.smooth,
            &mut self.delay, &mut self.echo, &mut self.chorus, &mut self.phaser, &mut self.pitch, &mut self.widen, &mut self.reverb, &mut self.lfo,
            &mut self.beats, &mut self.random, &mut self.noise, &mut self.limiter, &mut self.loudness, &mut self.peak, &mut self.together,
        ];
        all.into_iter().for_each(Part::reset);
        FIRST.set(None);
    }
    fn control(&mut self, _: &Params, cx: &Context) {
        if FIRST.get().is_none() {
            FIRST.set(Some(cx.grid()));
        }
        let late = is_late(cx.grid());
        self.filter.bell(if late { 3000.0 } else { 800.0 }, 1.2, 5.0);
        self.pole.low_pass(9000.0);
        self.slope.high_pass(40.0, 18);
        self.split.set(&[150.0, 900.0, 5000.0]);
        self.ladder.set(if late { 2500.0 } else { 7000.0 }, 0.4);
        self.shift.set(cx, if late { -30.0 } else { 12.5 });
        self.crush.set(cx, 11.0, 17000.0);
        self.follower.set(2.0, 50.0);
        self.comp.set(-20.0, 3.0, 4.0);
        self.comp.speed(5.0, 60.0);
        self.gate.set(-60.0, 4.0, -30.0);
        self.gate.speed(1.0, 5.0, 40.0);
        self.transient.set(4.0, -2.0);
        self.smooth.set(20.0);
        self.smooth.to(if late { 0.3 } else { 0.9 });
        self.echo.set(if late { 0.05 } else { 0.12 }, 0.4, 0.5);
        self.echo.tone(100.0, 6000.0);
        self.chorus.set(cx, if late { 3.0 } else { 1.0 }, 6.0, 2.0, 0.2, 3);
        self.phaser.set(cx, 0.7, 300.0, 3000.0, 8, 0.3);
        self.pitch.set(cx, if late { -5.0 } else { 3.0 });
        self.widen.set(0.6);
        self.reverb.wait(12.0);
        self.reverb.tone(1.3, 300.0, 0.6, 4000.0);
        self.reverb.set(cx, if late { 0.6 } else { 1.8 }, if late { 0.7 } else { 1.1 }, 0.8);
        self.lfo.run(cx, 5.0);
        self.beats.run_beats(cx, 0.5);
        self.random.follow(cx);
        self.noise.follow(cx);
        self.limiter.set(-3.0, 80.0);
        self.loudness.follow(cx);
        self.together.set(100.0);
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        let n = b.channels();
        for i in 0..b.frames() {
            let mut x = [0, 1].map(|c| if c < n { b.input(c)[i] } else { 0.0 });
            for (c, x) in x[..n].iter_mut().enumerate() {
                let v = self.dc.next(c, self.pole.next(c, self.filter.next(c, *x)));
                let [a, b, d, e] = self.split.next(c, self.slope.next(c, v));
                let v = self.ladder.next(c, a * 0.5 + b + d * 0.8 + e);
                let (one, quarter) = self.quadrature.next(c, v);
                let v = self.shift.next(c, one + 0.25 * quarter);
                let v = self.over.next(c, self.bend.next(c, 2.0 * v, f32::tanh), curve::tube);
                *x = self.crush.next(c, v);
            }
            let levels = [0, 1].map(|c| if c < n { self.follower.next(c, x[c]) } else { 0.0 });
            let key = levels[0].max(levels[1]);
            let gain = self.comp.next(key) * self.gate.next(key) * self.transient.next(key) * self.smooth.next();
            for (c, x) in x[..n].iter_mut().enumerate() {
                let v = self.delay.next(c, *x * gain, 480.25);
                *x = self.pitch.next(c, self.phaser.next(c, self.chorus.next(c, v)) + v);
            }
            let twice = |x: [f32; 2]| [x[0], x[n - 1]];
            let (echo, room) = (self.echo.next(twice(x)), self.reverb.next(twice(x)));
            x = self.widen.next(twice([0, 1].map(|c| x[c] + echo[c] + room[c])));
            for (c, x) in x[..n].iter_mut().enumerate() {
                let moved = *x * (1.0 + 0.5 * self.lfo.next(c)) * (1.0 + 0.5 * self.beats.next(c));
                *x = moved + 0.01 * self.random.next(c) + 0.02 * self.noise.pink(c);
            }
            x = self.limiter.next(twice(x));
            self.loudness.next([x[0], if n == 2 { x[1] } else { 0.0 }]);
            self.together.next(twice(x));
            let peak = [0, 1].map(|c| if c < n { self.peak.next(c, x[c]) } else { 0.0 });
            SEEN.set([
                peak[0], peak[1], self.loudness.momentary(), self.loudness.short_term(), self.loudness.integrated(), self.together.now(),
                self.comp.reduction(), self.limiter.reduction(),
            ]);
            (0..n).for_each(|c| b.output(c)[i] = x[c]);
        }
    }
    fn latency(&self, _: &Params) -> usize {
        dsp::latency(&[&self.bend, &self.over, &self.limiter])
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Sound as C holds it
struct Sound {
    rows: Vec<Vec<f32>>,
    cut: isize, // how to divide it into calls, as in Rig::play
}
impl Sound {
    fn like(&self, rows: usize) -> Sound {
        Sound { rows: vec![vec![0.0; self.rows[0].len()]; rows], cut: self.cut }
    }
    fn at(&mut self, at: usize) -> Vec<*mut f32> {
        self.rows.iter_mut().map(|row| row[at..].as_mut_ptr()).collect()
    }
    /// Calls `run` with stretch after stretch. `turn` comes before the later settings
    fn through(&mut self, turn: impl FnOnce(), mut run: impl FnMut(*const *const f32, *const *mut f32, u32)) {
        self.stretches(turn, |it, at, frames| {
            let it = it.at(at);
            run(it.as_ptr().cast(), it.as_ptr(), frames as u32);
        });
    }
    fn stretches(&mut self, turn: impl FnOnce(), mut go: impl FnMut(&mut Sound, usize, usize)) {
        let (mut turn, mut dice, mut at) = (Some(turn), Dice(self.cut.unsigned_abs() as u64), 0);
        let long = self.rows[0].len();
        while at < long {
            if at == TURN {
                turn.take().unwrap()();
            }
            let to = if at < TURN { TURN } else { long };
            let frames = (to - at).min(if self.cut > 0 { self.cut as usize } else { dice.below(200) });
            go(self, at, frames);
            at += frames;
        }
    }
}

/// The same parts through the functions of the header. Returns the sound and what was measured at the end
fn through_c(input: &Audio, setup: &WiredSetup, first: i64, tempo: f64, cut: isize) -> (Vec<Vec<f32>>, [f32; 8], u32) {
    let n = setup.channels as usize;
    let mut x = Sound { rows: input.0[..n].to_vec(), cut };
    let start = first * GRID as i64;
    let song = WiredTransport { tempo, beat: start as f64 * tempo / 60.0 / 48000.0, bar: 0.0, numerator: 4, denominator: 4, playing: true };
    let ready = |part: *mut c_void| {
        assert!(!part.is_null());
        // SAFETY: a living part. So for every call in this file
        unsafe {
            volund_at(part, start);
            volund_play(part, &song);
        }
    };
    /// The usual kind: makes a part, gives it the settings, lets the sound through at the same place, and gives the memory back
    macro_rules! through {
        ($new:expr, |$it:ident| $set:expr, $later:expr, |$from:ident, $to:ident, $frames:ident| $run:expr) => {{
            let $it = $new;
            ready($it.cast());
            $set;
            let late = volund_latency($it.cast());
            x.through(|| $later, |$from, $to, $frames| $run);
            volund_free($it.cast());
            late
        }};
    }
    // SAFETY: every part is a living one of the kind that the function wants, and the rows are as long as they say
    unsafe {
        through!(volund_filter_new(setup), |it| volund_filter_bell(it, 800.0, 1.2, 5.0), volund_filter_bell(it, 3000.0, 1.2, 5.0), |from, to, f| volund_filter_run(it, from, to, f));
        through!(volund_pole_new(setup), |it| volund_pole_low_pass(it, 9000.0), (), |from, to, f| volund_pole_run(it, from, to, f));
        through!(volund_dc_new(setup), |it| {}, {}, |from, to, f| volund_dc_run(it, from, to, f));
        through!(volund_slope_new(setup), |it| volund_slope_high_pass(it, 40.0, 18), (), |from, to, f| volund_slope_run(it, from, to, f));

        let split = volund_split_new(setup, 4);
        volund_split_set(split, [150.0, 900.0, 5000.0].as_ptr());
        let mut bands = x.like(4 * n);
        x.stretches(|| (), |x, at, frames| volund_split_run(split, x.at(at).as_ptr().cast(), bands.at(at).as_ptr(), frames as u32));
        volund_free(split.cast());
        for (c, row) in x.rows.iter_mut().enumerate() {
            let [a, b, d, e] = [0, 1, 2, 3].map(|band| &bands.rows[band * n + c]);
            row.iter_mut().enumerate().for_each(|(i, x)| *x = a[i] * 0.5 + b[i] + d[i] * 0.8 + e[i]);
        }

        through!(volund_ladder_new(setup), |it| volund_ladder_set(it, 7000.0, 0.4), volund_ladder_set(it, 2500.0, 0.4), |from, to, f| volund_ladder_run(it, from, to, f));

        let quadrature = volund_quadrature_new(setup);
        let mut quarter = x.like(n);
        x.stretches(|| (), |x, at, frames| {
            let place = x.at(at);
            volund_quadrature_run(quadrature, place.as_ptr().cast(), place.as_ptr(), quarter.at(at).as_ptr(), frames as u32)
        });
        volund_free(quadrature.cast());
        for (row, quarter) in x.rows.iter_mut().zip(&quarter.rows) {
            row.iter_mut().zip(quarter).for_each(|(x, q)| *x += 0.25 * q);
        }

        through!(volund_shift_new(setup), |it| volund_shift_set(it, 12.5), volund_shift_set(it, -30.0), |from, to, f| volund_shift_run(it, from, to, f));
        x.rows.iter_mut().flatten().for_each(|x| *x *= 2.0);
        let mut late = through!(volund_bend_new(setup), |it| {}, {}, |from, to, f| volund_bend_run(it, from, to, f, Some(volund_curve_tanh), null_mut()));
        late += through!(volund_oversample_new(setup, 4), |it| {}, {}, |from, to, f| volund_oversample_run(it, from, to, f, Some(volund_curve_tube), null_mut()));
        through!(volund_crush_new(setup), |it| volund_crush_set(it, 11.0, 17000.0), (), |from, to, f| volund_crush_run(it, from, to, f));

        // from the level to a gain
        let mut levels = Sound { rows: x.rows.clone(), cut };
        let follower = volund_follower_new(setup);
        volund_follower_set(follower, 2.0, 50.0);
        levels.through(|| (), |from, to, f| volund_follower_run(follower, from, to, f));
        volund_free(follower.cast());
        let key: Vec<f32> = (0..levels.rows[0].len()).map(|i| levels.rows[0][i].max(if n == 2 { levels.rows[1][i] } else { 0.0 })).collect();
        let mut gains = Sound { rows: vec![vec![0.0; key.len()]; 4], cut };
        let (comp, gate, transient, smooth) = (volund_compressor_new(setup), volund_gate_new(setup), volund_transient_new(setup), volund_smooth_new(setup));
        volund_compressor_set(comp, -20.0, 3.0, 4.0);
        volund_compressor_speed(comp, 5.0, 60.0);
        volund_gate_set(gate, -60.0, 4.0, -30.0);
        volund_gate_speed(gate, 1.0, 5.0, 40.0);
        volund_transient_set(transient, 4.0, -2.0);
        volund_smooth_set(smooth, 20.0);
        volund_smooth_to(smooth, 0.9);
        gains.stretches(|| volund_smooth_to(smooth, 0.3), |gains, at, frames| {
            let (key, to, frames) = (key[at..].as_ptr(), gains.at(at), frames as u32);
            volund_compressor_run(comp, key, to[0], frames);
            volund_gate_run(gate, key, to[1], frames);
            volund_transient_run(transient, key, to[2], frames);
            volund_smooth_run(smooth, to[3], frames);
        });
        let reduction = volund_compressor_reduction(comp);
        [comp.cast(), gate.cast(), transient.cast(), smooth.cast()].into_iter().for_each(|part| volund_free(part));
        for row in &mut x.rows {
            row.iter_mut().enumerate().for_each(|(i, x)| *x *= gains.rows[0][i] * gains.rows[1][i] * gains.rows[2][i] * gains.rows[3][i]);
        }

        through!(volund_delay_new(setup, 0.1), |it| {}, {}, |from, to, f| volund_delay_run(it, from, to, f, 480.25));
        let dry = x.rows.clone();
        let chorus = |it, hz| volund_chorus_set(it, hz, 6.0, 2.0, 0.2, 3);
        through!(volund_chorus_new(setup), |it| chorus(it, 1.0), chorus(it, 3.0), |from, to, f| volund_chorus_run(it, from, to, f));
        through!(volund_phaser_new(setup), |it| volund_phaser_set(it, 0.7, 300.0, 3000.0, 8, 0.3), (), |from, to, f| volund_phaser_run(it, from, to, f));
        for (row, dry) in x.rows.iter_mut().zip(&dry) {
            row.iter_mut().zip(dry).for_each(|(x, dry)| *x += dry);
        }
        through!(volund_pitch_new(setup), |it| volund_pitch_set(it, 3.0), volund_pitch_set(it, -5.0), |from, to, f| volund_pitch_run(it, from, to, f));

        let (echo, reverb) = (volund_echo_new(setup, 0.5), volund_reverb_new(setup));
        ready(echo.cast());
        ready(reverb.cast());
        volund_echo_set(echo, 0.12, 0.4, 0.5);
        volund_echo_tone(echo, 100.0, 6000.0);
        volund_reverb_wait(reverb, 12.0);
        volund_reverb_tone(reverb, 1.3, 300.0, 0.6, 4000.0);
        volund_reverb_set(reverb, 1.8, 1.1, 0.8);
        let [mut echoes, mut room] = [x.like(n), x.like(n)];
        x.stretches(
            || {
                volund_echo_set(echo, 0.05, 0.4, 0.5);
                volund_reverb_set(reverb, 0.6, 0.7, 0.8);
            },
            |x, at, frames| {
                let from = x.at(at);
                volund_echo_run(echo, from.as_ptr().cast(), echoes.at(at).as_ptr(), frames as u32);
                volund_reverb_run(reverb, from.as_ptr().cast(), room.at(at).as_ptr(), frames as u32);
            },
        );
        volund_free(echo.cast());
        volund_free(reverb.cast());
        for (c, row) in x.rows.iter_mut().enumerate() {
            row.iter_mut().enumerate().for_each(|(i, x)| *x = *x + echoes.rows[c][i] + room.rows[c][i]);
        }
        through!(volund_widen_new(setup), |it| volund_widen_set(it, 0.6), (), |from, to, f| volund_widen_run(it, from, to, f));

        let (lfo, beats, random, noise) = (volund_lfo_new(setup), volund_lfo_new(setup), volund_random_new(setup, 5), volund_noise_new(setup, 9));
        [lfo.cast(), beats.cast(), random.cast(), noise.cast()].into_iter().for_each(ready);
        volund_lfo_shape(lfo, 1, 0.25);
        volund_lfo_hz(lfo, 5.0);
        volund_lfo_shape(beats, 6, 0.0);
        volund_lfo_beats(beats, 0.5);
        let mut made = [0; 4].map(|_| x.like(n));
        x.stretches(|| (), |_, at, frames| {
            let to = made.each_mut().map(|one| one.at(at));
            volund_lfo_run(lfo, to[0].as_ptr(), frames as u32);
            volund_lfo_run(beats, to[1].as_ptr(), frames as u32);
            volund_random_run(random, to[2].as_ptr(), frames as u32);
            volund_noise_pink(noise, to[3].as_ptr(), frames as u32);
        });
        [lfo.cast(), beats.cast(), random.cast(), noise.cast()].into_iter().for_each(|part| volund_free(part));
        for (c, row) in x.rows.iter_mut().enumerate() {
            let [lfo, beats, random, noise] = made.each_ref().map(|one| &one.rows[c]);
            row.iter_mut().enumerate().for_each(|(i, x)| *x = *x * (1.0 + 0.5 * lfo[i]) * (1.0 + 0.5 * beats[i]) + 0.01 * random[i] + 0.02 * noise[i]);
        }

        let limiter = volund_limiter_new(setup, 2.0);
        volund_limiter_set(limiter, -3.0, 80.0);
        late += volund_latency(limiter.cast());
        x.through(|| (), |from, to, f| volund_limiter_run(limiter, from, to, f));
        let limited = volund_limiter_reduction(limiter);
        volund_free(limiter.cast());

        let (loudness, peak, together) = (volund_loudness_new(setup), volund_true_peak_new(setup), volund_together_new(setup));
        ready(loudness.cast());
        volund_together_set(together, 100.0);
        let mut peaks = x.like(n);
        x.stretches(|| (), |x, at, frames| {
            let from = x.at(at);
            volund_loudness_run(loudness, from.as_ptr().cast(), frames as u32);
            volund_together_run(together, from.as_ptr().cast(), frames as u32);
            volund_true_peak_run(peak, from.as_ptr().cast(), peaks.at(at).as_ptr(), frames as u32);
        });
        let last = |c: usize| peaks.rows.get(c).map_or(0.0, |row| *row.last().unwrap());
        let seen = [
            last(0), last(1), volund_loudness_momentary(loudness), volund_loudness_short_term(loudness), volund_loudness_integrated(loudness),
            volund_together_now(together), reduction, limited,
        ];
        [loudness.cast(), peak.cast(), together.cast()].into_iter().for_each(|part| volund_free(part));
        (x.rows, seen, late)
    }
}

#[test]
fn library_sounds_as_in_a_product_down_to_the_bit() {
    let input = Audio::noise_of(LONG, 0.4, 3);
    for (setup, cuts) in [(SETUP, &[64, 1, -7, 4096][..]), (MONO, &[-3])] {
        let mut rig = Rig::new(Product::of::<Everything>(), &[], 48000.0, setup.channels as usize);
        rig.tempo = 133.0;
        FIRST.set(None);
        let want = rig.run(&input);
        let (first, seen) = (FIRST.get().unwrap(), SEEN.get());
        assert!(want.0[0].iter().any(|x| x.abs() > 0.1));
        for &cut in cuts {
            let (rows, got, late) = through_c(&input, &setup, first, 133.0, cut);
            for (c, row) in rows.iter().enumerate() {
                let differs = row.iter().zip(&want.0[c]).position(|(a, b)| a.to_bits() != b.to_bits());
                assert_eq!(differs, None, "channel {c} of {}, divided by {cut}", setup.channels);
            }
            assert_eq!(got.map(f32::to_bits), seen.map(f32::to_bits), "{got:?} {seen:?}");
            assert_eq!(late, rig.latency());
        }
    }
}

#[test]
fn library_convolution_is_the_same_too() {
    let row = |seed: u64, count: usize| { let mut dice = Dice(seed); (0..count).map(|_| dice.unit() as f32 - 0.5).collect::<Vec<f32>>() };
    let (left, right, sides) = (row(1, 9000), row(2, 9000), [row(3, 30000), row(4, 30000)]);
    let mut part = dsp::Convolution::<u32>::default();
    let sound = dsp::Impulse::stereo(left.clone(), right.clone());
    part.prepare(&Setup::new(48000.0, 2, true), 0.5, 0, move |_| sound.clone());
    let mut want = [vec![0.0_f32; 30000], vec![0.0_f32; 30000]];
    for (c, want) in want.iter_mut().enumerate() {
        for (x, y) in sides[c].chunks(GRID).zip(want.chunks_mut(GRID)) {
            part.pass(c, 0, x, y);
        }
    }
    let setup = volund_setup { rate: 48000.0, channels: 2, offline: false, live: false };
    // SAFETY: the pointers have room for what the header asks for, and the part is used by nobody else
    unsafe {
        let it = volund_convolution_new(&setup, left.as_ptr(), right.as_ptr(), 9000);
        for cut in [1, 500, 30000] {
            let mut y = [vec![0.0_f32; 30000], vec![0.0_f32; 30000]];
            for at in (0..30000).step_by(cut) {
                let count = cut.min(30000 - at) as u32;
                let from = [0, 1].map(|c| sides[c][at..].as_ptr());
                let to = y.each_mut().map(|y| y[at..].as_mut_ptr());
                volund_convolution_run(it, from.as_ptr(), to.as_ptr(), count);
            }
            assert!((0..2).all(|c| (0..30000).all(|i| y[c][i].to_bits() == want[c][i].to_bits())), "divided by {cut}");
            volund_reset(it.cast());
        }
        volund_free(it.cast());
        // nothing at all is silence
        let it = volund_convolution_new(&setup, std::ptr::null(), std::ptr::null(), 5);
        let mut y = [1.0_f32; 40];
        volund_convolution_run(it, [sides[0].as_ptr(); 2].as_ptr(), [y.as_mut_ptr(), std::ptr::null_mut()].as_ptr(), 40);
        assert_eq!(y, [0.0; 40]);
        volund_free(it.cast());
    }
}
/// The programs in examples/library, as a product
#[derive(Default)]
struct Note {
    wave: dsp::Osc,
    shape: dsp::Envelope,
    cut: dsp::Ladder,
    room: dsp::Reverb,
    at: usize,
}
const NOTE: usize = 96_000;
impl Effect for Note {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.shape.prepare(s);
        self.shape.set(2.0, 300.0, 0.4, 500.0);
        self.cut.prepare(s);
        self.cut.set(1800.0, 0.3);
        self.room.prepare(s);
    }
    fn reset(&mut self) {
        (self.wave, self.at) = (dsp::Osc::default(), 0);
        self.shape.reset();
        [&mut self.cut as &mut dyn Part, &mut self.room].into_iter().for_each(Part::reset);
        FIRST.set(None);
    }
    fn control(&mut self, _: &Params, cx: &Context) {
        if FIRST.get().is_none() {
            FIRST.set(Some(cx.grid()));
        }
        self.room.set(cx, 1.8, 1.0, 0.5);
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            match self.at {
                0 => self.shape.start(),
                24_000 => self.shape.release(),
                _ => {}
            }
            self.at += 1;
            let x = self.wave.saw(110.0 / 48000.0) * self.shape.next();
            let dry = [0, 1].map(|c| self.cut.next(c, x));
            let wet = self.room.next(dry);
            (0..2).for_each(|c| b.output(c)[i] = dry[c] + 0.25 * wet[c]);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY // it makes the sound itself, so silence at the input is no reason to rest
    }
}
/// The same through the functions of the header, from `first` (in cells of the grid) in the song on
fn note_through_c(first: i64) -> [Vec<f32>; 2] {
    let mut sound = [Vec::new(), Vec::new()];
    // SAFETY: every part is a living one of the kind that the function wants, and the rows are as long as they say
    unsafe {
        let (wave, shape, cut, room) = (volund_osc_new(0.0), volund_envelope_new(&SETUP), volund_ladder_new(&SETUP), volund_reverb_new(&SETUP));
        volund_envelope_set(shape, 2.0, 300.0, 0.4, 500.0);
        volund_ladder_set(cut, 1800.0, 0.3);
        volund_reverb_set(room, 1.8, 1.0, 0.5);
        volund_at(room.cast(), first * GRID as i64);
        volund_envelope_start(shape);
        for block in 0..NOTE / 480 {
            if block == 50 {
                volund_envelope_release(shape);
            }
            let [mut note, mut level] = [[0.0; 480]; 2];
            volund_osc_saw(wave, 110.0 / 48000.0, note.as_mut_ptr(), 480);
            volund_envelope_run(shape, level.as_mut_ptr(), 480);
            let mut dry = [std::array::from_fn::<f32, 480, _>(|i| note[i] * level[i]); 2];
            let mut wet = [[0.0; 480]; 2];
            let rows = dry.each_mut().map(|row| row.as_mut_ptr());
            volund_ladder_run(cut, rows.as_ptr().cast(), rows.as_ptr(), 480);
            volund_reverb_run(room, rows.as_ptr().cast(), wet.each_mut().map(|row| row.as_mut_ptr()).as_ptr(), 480);
            for (c, sound) in sound.iter_mut().enumerate() {
                sound.extend(dry[c].iter().zip(&wet[c]).map(|(dry, wet)| dry + 0.25 * wet));
            }
        }
        [wave.cast(), shape.cast(), cut.cast(), room.cast()].into_iter().for_each(|part| volund_free(part));
    }
    sound
}

/// tests/library.rs runs those programs, and wants the same number from the files that they write
#[test]
fn library_examples_sound_as_in_a_product() {
    let mut rig = Rig::new(Product::of::<Note>(), &[], 48000.0, 2);
    FIRST.set(None);
    let want = rig.run(&Audio::new(NOTE));
    let got = note_through_c(FIRST.get().unwrap());
    assert!(got == want.0 && got[0][..4800].iter().any(|x| x.abs() > 0.5));
    let sound = note_through_c(0);
    let bytes = (0..NOTE).flat_map(|i| [sound[0][i], sound[1][i]]).flat_map(f32::to_le_bytes);
    let number = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    assert_eq!(format!("{number:016x}"), include_str!("../../tests/library/note.txt").trim());
}

// ---- What the header promises ------------------------------------------------

/// Two channels of sound through one part that is run by `go`
fn once(input: &[Vec<f32>; 2], go: impl FnOnce(*const *const f32, *const *mut f32, u32)) -> [Vec<f32>; 2] {
    let mut out = input.each_ref().map(|row| vec![9.0; row.len()]);
    go(input.each_ref().map(|row| row.as_ptr()).as_ptr(), out.each_mut().map(|row| row.as_mut_ptr()).as_ptr(), input[0].len() as u32);
    out
}

#[test]
fn library_takes_nothing() {
    ALL.iter().for_each(|chapter| (chapter.call_with_nothing)());
    let (sound, long) = (Audio::noise(100).0, 100);
    // SAFETY: a living part, and NULL is allowed
    unsafe {
        let it = volund_filter_new(&SETUP);
        volund_filter_run(it, null(), null(), long);
        volund_filter_run(it, [null(), null()].as_ptr(), [null_mut(), null_mut()].as_ptr(), long);
        volund_split_set(volund_split_new(&SETUP, 7), null());
        // silence goes in where there is no channel, and the other channel sounds as always
        volund_filter_low_pass(it, 500.0, 0.7);
        volund_reset(it.cast());
        let both = once(&sound, |from, to, frames| volund_filter_run(it, from, to, frames));
        volund_reset(it.cast());
        let one = once(&sound, |from, to, frames| volund_filter_run(it, [null(), *from.add(1)].as_ptr(), to, frames));
        assert!(one[0].iter().all(|x| *x == 0.0) && one[1] == both[1]);
        volund_free(it.cast());
    }
}

#[test]
fn library_refuses_what_cannot_be() {
    let bad = |rate, channels| WiredSetup { rate, channels, ..SETUP };
    // SAFETY: every setup is a real one or NULL
    unsafe {
        for setup in [bad(0.0, 2), bad(-48000.0, 2), bad(f64::NAN, 2), bad(f64::INFINITY, 2), bad(48000.0, 0), bad(48000.0, 3)] {
            assert!(volund_filter_new(&setup).is_null() && volund_reverb_new(&setup).is_null());
        }
        assert!(volund_split_new(&SETUP, 1).is_null() && volund_split_new(&SETUP, 7).is_null());
        assert!(is_null_without_memory());
        volund_free(volund_delay_new(&SETUP, f64::NAN).cast());
        // numbers that are none
        let it = volund_delay_new(&SETUP, 0.01);
        let broken = [vec![f32::NAN, f32::INFINITY, -f32::INFINITY, 1.0], vec![0.5; 4]];
        let out = once(&broken, |from, to, frames| volund_delay_run(it, from, to, frames, 0.0));
        assert_eq!(out, [vec![0.0, 0.0, 0.0, 1.0], vec![0.5; 4]]);
        let out = once(&broken, |from, to, frames| volund_delay_run(it, from, to, frames, f64::NAN));
        assert!(out.iter().flatten().all(|x| x.is_finite()));
        volund_free(it.cast());
        for (hz, q, db) in [(f32::NAN, f32::NAN, f32::NAN), (f32::INFINITY, f32::INFINITY, f32::INFINITY), (-1.0, -1.0, -1e30)] {
            let it = volund_filter_new(&SETUP);
            volund_filter_bell(it, hz, q, db);
            let out = once(&Audio::noise(500).0, |from, to, frames| volund_filter_run(it, from, to, frames));
            assert!(out.iter().flatten().all(|x| x.is_finite()), "{hz} {q} {db}");
            volund_free(it.cast());
        }
    }
}

/// Wherever it starts, the movement is where the song says. After volund_reset(), everything is as at the start
#[test]
fn library_sounds_the_same_at_the_same_place() {
    let sound = Audio::noise(3000).0;
    let run = |it: *mut volund_chorus, from: usize| {
        // SAFETY: a living part
        unsafe {
            volund_at(it.cast(), 100_000 + from as i64);
            once(&sound.each_ref().map(|row| row[from..].to_vec()), |a, b, frames| volund_chorus_run(it, a, b, frames))
        }
    };
    // SAFETY: the same
    unsafe {
        let it = volund_chorus_new(&SETUP);
        volund_chorus_set(it, 2.0, 8.0, 3.0, 0.3, 2);
        let one = run(it, 0);
        assert_ne!(one, run(it, 0)); // it remembers
        volund_reset(it.cast());
        assert_eq!(one, run(it, 0));
        // starting within a cell is the same as starting at its first sample with silence
        volund_reset(it.cast());
        let late = run(it, 13);
        let silent = sound.each_ref().map(|row| row.iter().enumerate().map(|(i, x)| if i < 13 { 0.0 } else { *x }).collect::<Vec<f32>>());
        volund_reset(it.cast());
        volund_at(it.cast(), 100_000);
        let whole = once(&silent, |a, b, frames| volund_chorus_run(it, a, b, frames));
        assert_eq!(late.map(|row| row[..].to_vec()), whole.map(|row| row[13..].to_vec()));
        volund_free(it.cast());
    }
}

/// The place in the song and the tempo, when they come in the middle of everything
#[test]
fn library_follows_the_song() {
    let sound = |frames: usize, go: &dyn Fn(*const *mut f32, u32)| once(&[vec![0.0; frames], vec![0.0; frames]], |_, to, frames| go(to, frames));
    // SAFETY: living parts, and rows as long as they say
    unsafe {
        // before the song begins, the places are negative
        let noise = |from: i64, frames: usize| {
            let it = volund_noise_new(&SETUP, 3);
            volund_at(it.cast(), from);
            sound(frames, &|to, frames| volund_noise_white(it, to, frames))[0].clone()
        };
        let all = noise(-128, 300);
        assert_eq!(noise(-100, 272), all[28..]);
        assert_eq!(noise(0, 172), all[128..]);
        // a jump into the middle of a cell, after something else was played
        let it = volund_noise_new(&SETUP, 3);
        volund_at(it.cast(), 1000);
        let _ = sound(10, &|to, frames| volund_noise_white(it, to, frames));
        volund_at(it.cast(), -100);
        assert_eq!(sound(272, &|to, frames| volund_noise_white(it, to, frames))[0], all[28..]);

        // being told the place where it is anyway changes nothing, in the middle of a cell too
        let hiss = Audio::noise(2000).0;
        let chorus = |is_told: bool| {
            let it = volund_chorus_new(&SETUP);
            volund_chorus_set(it, 2.0, 8.0, 3.0, 0.3, 2);
            let mut all = vec![];
            for (i, at) in (0..2000).step_by(50).enumerate() {
                if is_told || i == 0 {
                    volund_at(it.cast(), at as i64);
                }
                all.extend(once(&hiss.each_ref().map(|row| row[at..at + 50].to_vec()), |a, b, frames| volund_chorus_run(it, a, b, frames)));
            }
            volund_free(it.cast());
            all
        };
        assert!(chorus(true) == chorus(false));

        // the beat is that of the next sample, wherever in the song it is. At 120 beats per minute, 4800 samples are 0.2 beats
        let beats = |at: i64, beat: f64, frames: usize| {
            let it = volund_lfo_new(&SETUP);
            volund_lfo_shape(it, 1, 0.0);
            volund_lfo_beats(it, 1.0);
            volund_at(it.cast(), at);
            volund_play(it.cast(), &WiredTransport { tempo: 120.0, beat, bar: 8.0, numerator: 4, denominator: 4, playing: true });
            sound(frames, &|to, frames| volund_lfo_run(it, to, frames))[0].clone()
        };
        let (late, early) = (beats(4800, 10.0, 480), beats(0, 9.8, 5280));
        assert!(late.iter().zip(&early[4800..]).all(|(a, b)| (a - b).abs() < 1e-4));
        assert!(early[..480].iter().zip(&early[4800..]).any(|(a, b)| (a - b).abs() > 0.1));
    }
}

/// A core in another language: what its control() does with a part is the same as in Rust, also what the part answers right after it
#[test]
fn library_a_core_follows_the_song() {
    let (sound, setup) = (Audio::noise(GRID * 400).0, Setup::new(48000.0, 2, false));
    let (mut chorus, mut lfo) = (dsp::Chorus::default(), dsp::Lfo::default());
    chorus.prepare(&setup);
    lfo.prepare(&setup);
    let mut cx = Context::new(0, 0, &[]);
    cx.rate = 48000.0;
    // SAFETY: living parts, a context that is lent only during the call, and rows as long as they say
    unsafe {
        let (wide, sway) = (volund_chorus_new(&SETUP), volund_lfo_new(&SETUP));
        for cell in 0..400_usize {
            // it jumps, back and forth, and the tempo changes
            cx.grid = [0, 1000, 37][cell / 50 % 3] + (cell % 50) as i64;
            let tempo = if cell < 200 { 120.0 } else { 93.0 };
            let beat = (cx.grid * GRID as i64) as f64 / 48000.0 * tempo / 60.0;
            cx.transport = crate::Transport { playing: cell < 350, tempo, beat, ..Default::default() };
            if cell == 130 {
                chorus.reset();
                lfo.reset();
                volund_reset(wide.cast());
                volund_reset(sway.cast());
            }
            let (hz, delay) = if cell < 90 { (0.7, 9.0) } else { (2.0, 14.0) };
            let wired = WiredContext { door: std::ptr::null(), inside: std::ptr::from_ref(&cx).cast(), rate: 48000.0 };
            chorus.set(&cx, hz, delay, 3.0, 0.2, 2);
            volund_chorus_set(wide, hz, delay, 3.0, 0.2, 2);
            volund_follow(wide.cast(), &wired);
            lfo.run_beats(&cx, 1.5);
            volund_lfo_beats(sway, 1.5);
            volund_follow(sway.cast(), &wired);
            assert_eq!([volund_memory(wide.cast()), volund_memory(sway.cast())], [chorus.memory(), lfo.memory()], "{cell}");
            assert_eq!(volund_tail(wide.cast()), chorus.tail(), "{cell}");
            let at = cell * GRID;
            for piece in [at..at + 5, at + 5..at + GRID] {
                let input = sound.each_ref().map(|row| row[piece.clone()].to_vec());
                let got = once(&input, |from, to, frames| volund_chorus_run(wide, from, to, frames));
                let moves = once(&input, |_, to, frames| volund_lfo_run(sway, to, frames));
                for i in 0..input[0].len() {
                    for c in 0..2 {
                        assert_eq!([got[c][i].to_bits(), moves[c][i].to_bits()], [chorus.next(c, input[c][i]).to_bits(), lfo.next(c).to_bits()], "{cell} {i} {c}");
                    }
                }
            }
        }
        volund_free(wide.cast());
        volund_free(sway.cast());
    }
}

/// Before the first sound, settings can be changed as often as one likes. Only the last ones count, and nothing glides towards them
#[test]
fn library_starts_with_the_last_settings() {
    let sound = Audio::noise(4000).0;
    macro_rules! same {
        ($new:ident$(($more:expr))? $set:ident $run:ident ($($wrong:expr),*) ($($right:expr),*)) => {{
            // SAFETY: a living part of this kind, and rows of the same length
            let run = |is_wrong_first: bool| unsafe {
                let it = $new(&SETUP $(, $more)?);
                if is_wrong_first {
                    $set(it, $($wrong),*);
                }
                $set(it, $($right),*);
                let tail = volund_tail(it.cast());
                let got = once(&sound, |from, to, frames| $run(it, from, to, frames));
                assert_eq!(tail, volund_tail(it.cast()), stringify!($set)); // could be asked at once
                volund_free(it.cast());
                got
            };
            assert!(run(true) == run(false), stringify!($set));
        }};
    }
    same!(volund_filter_new volund_filter_low_pass volund_filter_run (9000.0, 0.7) (300.0, 2.0));
    same!(volund_ladder_new volund_ladder_set volund_ladder_run (9000.0, 0.1) (300.0, 0.6));
    same!(volund_echo_new(0.5) volund_echo_set volund_echo_run (0.4, 0.9, 1.0) (0.05, 0.3, 0.0));
    same!(volund_limiter_new(1.0) volund_limiter_set volund_limiter_run (-40.0, 1.0) (-1.0, 200.0));
    same!(volund_reverb_new volund_reverb_set volund_reverb_run (0.3, 0.4, 1.0) (4.0, 1.5, 0.2));
    same!(volund_chorus_new volund_chorus_set volund_chorus_run (3.0, 30.0, 10.0, 0.0, 1) (1.0, 5.0, 2.0, 0.6, 3));
    same!(volund_phaser_new volund_phaser_set volund_phaser_run (3.0, 100.0, 8000.0, 12, 0.0) (1.0, 300.0, 900.0, 4, 0.5));
    same!(volund_pitch_new volund_pitch_set volund_pitch_run (12.0) (-3.0));
    same!(volund_shift_new volund_shift_set volund_shift_run (700.0) (-40.0));
    same!(volund_widen_new volund_widen_set volund_widen_run (1.0) (0.2));
    // an echo after 50 milliseconds is not heard before that. If it glided there from another time, it would be
    // SAFETY: a living part, and rows of the same length
    let echo = unsafe {
        let it = volund_echo_new(&SETUP, 0.5);
        volund_echo_set(it, 0.05, 0.3, 0.0);
        let got = once(&sound, |from, to, frames| volund_echo_run(it, from, to, frames));
        volund_free(it.cast());
        got
    };
    assert!(echo[0][..2400].iter().all(|x| *x == 0.0) && echo[0][2400..].iter().zip(&sound[0]).all(|(a, b)| a == b));
}

#[test]
fn library_run_and_settings_take_no_memory() {
    let mut sound = Audio::noise(1000).0;
    let rows = sound.each_mut().map(|row| row.as_mut_ptr());
    // SAFETY: living parts, and enough room
    unsafe {
        let (reverb, limiter, chorus) = (volund_reverb_new(&SETUP), volund_limiter_new(&SETUP, 5.0), volund_chorus_new(&SETUP));
        let filter = volund_filter_new(&SETUP);
        let guard = NoMemory::new();
        for i in 0..5 {
            volund_reverb_set(reverb, 1.0 + i as f32, 1.0, 0.5);
            volund_reverb_wait(reverb, 5.0 * i as f32);
            volund_reverb_run(reverb, rows.as_ptr().cast(), rows.as_ptr(), 1000);
            volund_filter_low_pass(filter, 100.0 * i as f32, 1.0);
            volund_filter_run(filter, rows.as_ptr().cast(), rows.as_ptr(), 1000);
            volund_limiter_run(limiter, rows.as_ptr().cast(), rows.as_ptr(), 1000);
            volund_chorus_run(chorus, rows.as_ptr().cast(), rows.as_ptr(), 1000);
            volund_at(chorus.cast(), 17 * i);
            volund_reset(reverb.cast());
            assert!(volund_tail(reverb.cast()) > 1.0 && volund_memory(reverb.cast()) > volund_tail(reverb.cast()));
        }
        drop(guard);
        assert_eq!(volund_latency(limiter.cast()), 240);
        [reverb.cast(), limiter.cast(), chorus.cast(), filter.cast()].into_iter().for_each(|part| volund_free(part));
        // the recording switch
        let limiter = volund_limiter_new(&WiredSetup { live: true, ..SETUP }, 5.0);
        assert_eq!(volund_latency(limiter.cast()), 0);
        volund_free(limiter.cast());
    }
}

/// The parts that are not in the product above
/// The shapes of the filters, which only differ in the name of the function
#[test]
fn library_every_shape_of_a_filter() {
    let (s, sound) = (Setup::new(48000.0, 2, false), Audio::noise(2000).0);
    macro_rules! shapes {
        ($part:ident $new:ident $run:ident: $($c:ident $rust:ident($($value:expr),*))*) => { $({
            let mut plain = dsp::$part::default();
            plain.prepare(&s);
            plain.$rust($($value),*);
            // SAFETY: a living part of this kind, and rows of the same length
            let got = unsafe {
                let it = $new(&SETUP);
                $c(it, $($value),*);
                let got = once(&sound, |from, to, frames| $run(it, from, to, frames));
                volund_free(it.cast());
                got
            };
            for (c, got) in got.iter().enumerate() {
                assert!(got.iter().zip(&sound[c]).all(|(got, x)| got.to_bits() == plain.next(c, *x).to_bits()), stringify!($c));
            }
            assert!(got != sound, stringify!($c)); // it does something
        })* };
    }
    shapes!(Filter volund_filter_new volund_filter_run:
        volund_filter_low_pass low_pass(900.0, 0.8) volund_filter_high_pass high_pass(900.0, 0.8) volund_filter_band_pass band_pass(900.0, 0.8)
        volund_filter_notch notch(900.0, 0.8) volund_filter_all_pass all_pass(900.0, 0.8) volund_filter_bell bell(900.0, 0.8, 5.0)
        volund_filter_low_shelf low_shelf(900.0, 0.8, 5.0) volund_filter_high_shelf high_shelf(900.0, 0.8, 5.0) volund_filter_tilt tilt(900.0, 5.0));
    shapes!(Pole volund_pole_new volund_pole_run: volund_pole_low_pass low_pass(900.0) volund_pole_high_pass high_pass(900.0) volund_pole_all_pass all_pass(900.0));
    shapes!(Slope volund_slope_new volund_slope_run: volund_slope_low_pass low_pass(900.0, 24) volund_slope_high_pass high_pass(900.0, 24));
}

/// A function that this file does not try could do anything
#[test]
fn library_every_function_is_tried() {
    let text = include_str!("library.rs");
    let is_tried = |name: &str| text.match_indices(name).any(|(at, _)| !text[at + name.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'));
    let not_tried: Vec<_> = ALL.iter().flat_map(|chapter| chapter.functions).map(|f| f.name).filter(|name| !is_tried(name)).collect();
    assert!(not_tried.is_empty(), "{not_tried:?}");
}

#[test]
fn library_other_parts_are_the_same_too() {
    let s = Setup::new(48000.0, 2, false);
    let bits = |x: &[f32]| x.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    // SAFETY: living parts, and enough room
    unsafe {
        let (mut osc, mut env) = ([0.25_f32, 0.0, 0.5].map(dsp::Osc::new), dsp::Envelope::default());
        env.prepare(&s);
        env.set(3.0, 50.0, 0.5, 80.0);
        let (one, level) = ([0.25_f32, 0.0, 0.5].map(|turn| volund_osc_new(turn)), volund_envelope_new(&MONO));
        volund_envelope_set(level, 3.0, 50.0, 0.5, 80.0);
        volund_envelope_start(level);
        env.start();
        let bend: Vec<f32> = (0..2000).map(|i| (i as f32 * 0.01).sin() * 0.2).collect();
        let mut out = [(); 4].map(|()| vec![0.0; 2000]);
        for at in (0..2000).step_by(125) {
            if at == 1000 {
                volund_envelope_release(level);
            }
            volund_osc_sine(one[0], 0.0123, bend[at..].as_ptr(), out[0][at..].as_mut_ptr(), 125);
            volund_osc_saw(one[1], 0.0123, out[1][at..].as_mut_ptr(), 125);
            volund_osc_square(one[2], 0.0123, out[2][at..].as_mut_ptr(), 125);
            volund_envelope_run(level, out[3][at..].as_mut_ptr(), 125);
        }
        let want = |go: &mut dyn FnMut(usize) -> f32| bits(&(0..2000).map(go).collect::<Vec<_>>());
        assert_eq!(bits(&out[0]), want(&mut |i| osc[0].sine(0.0123, bend[i])));
        assert_eq!(bits(&out[1]), want(&mut |_| osc[1].saw(0.0123)));
        assert_eq!(bits(&out[2]), want(&mut |_| osc[2].square(0.0123)));
        assert_eq!(bits(&out[3]), want(&mut |i| { if i == 1000 { env.release() } env.next() }));
        assert!(!volund_envelope_done(level));
        volund_reset(level.cast());
        assert!(volund_envelope_done(level));

        let sound = Audio::noise(2000).0;
        let samples: Vec<f32> = (0..2000).map(|i| 200.0 + 100.0 * (i as f32 * 0.003).sin()).collect();
        let (mut delay, moved) = (dsp::Delay::default(), volund_delay_new(&SETUP, 0.01));
        delay.prepare(&s, 0.01);
        let got = once(&sound, |from, to, frames| volund_delay_move(moved, from, to, frames, samples.as_ptr()));
        for (c, got) in got.iter().enumerate() {
            assert_eq!(bits(got), want(&mut |i| delay.next(c, sound[c][i], samples[i].into())));
        }

        for (setup, right) in [(&SETUP, 1), (&MONO, 0)] {
            let (mut rms, level, mut out) = (dsp::Rms::default(), volund_rms_new(setup, 12.0), vec![0.0; 2000]);
            rms.prepare(&s, 12.0);
            for at in (0..2000).step_by(125) {
                volund_rms_run(level, sound.each_ref().map(|row| row[at..].as_ptr()).as_ptr(), out[at..].as_mut_ptr(), 125);
            }
            assert_eq!(bits(&out), want(&mut |i| rms.next([sound[0][i], sound[right][i]])));
            volund_free(level.cast());
        }

        let (fft, mut plain) = (volund_fft_new(1000), dsp::Fft::default());
        plain.prepare(&s, 1000);
        assert_eq!(volund_fft_size(fft), 1024);
        let (mut a, mut b) = ([sound[0][..1024].to_vec(), sound[1][..1024].to_vec()], [sound[0][..1024].to_vec(), sound[1][..1024].to_vec()]);
        let ([re, im], [re2, im2]) = (&mut a, &mut b);
        volund_fft_forward(fft, re.as_mut_ptr(), im.as_mut_ptr());
        plain.forward(re2, im2);
        assert_eq!((bits(re), bits(im)), (bits(re2), bits(im2)));
        volund_fft_back(fft, re.as_mut_ptr(), im.as_mut_ptr());
        plain.back(re2, im2);
        assert_eq!((bits(re), bits(im)), (bits(re2), bits(im2)));

        let mut noise = dsp::Noise::new(4);
        noise.prepare(&s);
        let (white, mut cx) = (volund_noise_new(&SETUP, 4), Context::new(0, 0, &[]));
        let got = once(&sound, |_, to, frames| volund_noise_white(white, to, frames));
        assert_eq!(bits(&got[1]), want(&mut |i| {
            if i % GRID == 0 {
                cx.grid = (i / GRID) as i64;
                noise.follow(&cx);
            }
            noise.white(1)
        }));

        // what is asked of a part
        let (comp, mut plain) = (volund_compressor_new(&SETUP), dsp::Compressor::default());
        plain.prepare(&s);
        volund_compressor_set(comp, -20.0, 3.0, 4.0);
        plain.set(-20.0, 3.0, 4.0);
        assert_eq!(volund_compressor_curve(comp, -6.0).to_bits(), plain.curve(-6.0).to_bits());
        assert!(volund_compressor_curve(comp, -6.0).abs() > 5.0);
        let gate = volund_gate_new(&SETUP);
        let mut gains = [0.0; 4800];
        volund_gate_run(gate, [0.5; 4800].as_ptr(), gains.as_mut_ptr(), 4800);
        assert!(volund_gate_is_open(gate) && volund_gate_reduction(gate).abs() < 0.01);
        for _ in 0..20 {
            volund_gate_run(gate, [0.0; 4800].as_ptr(), gains.as_mut_ptr(), 4800);
        }
        assert!(!volund_gate_is_open(gate) && (volund_gate_reduction(gate).abs() - 80.0).abs() < 0.1, "{}", volund_gate_reduction(gate));

        let (mut left, mut right) = (0.0, 0.0);
        volund_pan(0.3, &mut left, &mut right);
        assert_eq!([left, right], dsp::pan(0.3));
        let filter = volund_filter_new(&SETUP);
        volund_filter_tilt(filter, 1000.0, 6.0);
        let mut plain = dsp::Filter::default();
        plain.prepare(&s);
        plain.tilt(1000.0, 6.0);
        assert_eq!(volund_filter_response(filter, 3000.0), plain.response(3000.0));
        for (curve, plain) in [
            (volund_curve_clip as unsafe extern "C" fn(*mut c_void, f32) -> f32, curve::clip as fn(f32) -> f32), (volund_curve_fold, curve::fold),
            (volund_curve_tape, curve::tape), (volund_curve_mirror, curve::mirror), (volund_curve_tube, curve::tube), (volund_curve_tanh, f32::tanh),
        ] {
            assert!([-2.0, -0.8, 0.3, 1.1].iter().all(|x| curve(null_mut(), *x) == plain(*x)));
        }
        assert_eq!(CStr::from_ptr(volund_version()).to_str().unwrap(), env!("CARGO_PKG_VERSION"));
        for part in [one[0].cast(), one[1].cast(), one[2].cast(), level.cast(), moved.cast(), fft.cast(), white.cast(), filter.cast()] {
            volund_free(part);
        }
    }
}
