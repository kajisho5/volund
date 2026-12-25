//! Measures speed. `cargo test --release --lib dsp::speed -- --ignored --nocapture`

use super::*;
use std::hint::black_box;
use std::time::Instant;

/// The time for 1 sample (both left and right). The middle value of many runs over 0.1 seconds of sound (nanoseconds)
fn time(rig: &mut dyn Run) -> f64 {
    let (mut cx, x) = (context(FS), noise(1, 150 * GRID));
    rig.prepare(&setup(FS));
    let mut grid = 0;
    let mut times: Vec<f64> = (0..60)
        .map(|_| {
            let start = Instant::now();
            for x in x.as_chunks::<GRID>().0 {
                at(&mut cx, grid);
                grid += 1;
                rig.control(&cx, 0.5);
                x.iter().for_each(|x| {
                    std::hint::black_box(rig.next(x.map(|x| x * 0.5)));
                });
            }
            start.elapsed().as_secs_f64() * 1e9 / x.len() as f64
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

#[test]
#[ignore = "only for measuring"]
fn speed_of_the_parts() {
    for (name, mut rig) in all() {
        println!("{name:<16} {:7.1} ns", time(&mut *rig));
    }
}

/// Measures in the same form as inside a product (the part is called directly). `head` every 32 samples, `next` every sample
fn direct(name: &str, mut head: impl FnMut(&Context), mut next: impl FnMut([f32; 2]) -> [f32; 2]) {
    let (mut cx, x) = (context(FS), noise(1, 150 * GRID));
    let (mut grid, mut out) = (0, vec![[0.0; 2]; GRID]);
    let mut times: Vec<f64> = (0..60)
        .map(|_| {
            let start = Instant::now();
            for x in x.as_chunks::<GRID>().0 {
                at(&mut cx, grid);
                grid += 1;
                head(&cx);
                for (y, x) in out.iter_mut().zip(x) {
                    *y = next([x[0] * 0.5, x[1] * 0.5]);
                }
                black_box(&mut out);
            }
            start.elapsed().as_secs_f64() * 1e9 / x.len() as f64
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!("{name:<28} {:7.1} ns", times[times.len() / 2]);
}
fn ready<P: Default>(prepare: impl Fn(&mut P, &Setup)) -> std::cell::RefCell<P> {
    let mut part = P::default();
    prepare(&mut part, &setup(FS));
    std::cell::RefCell::new(part)
}
macro_rules! race {
    ($name:expr, $part:expr, $head:expr, $next:expr) => {{
        let part = $part;
        direct($name, |cx| $head(&mut *part.borrow_mut(), cx), |x| $next(&mut *part.borrow_mut(), x));
    }};
}

#[test]
#[ignore = "only for measuring"]
fn speed_under_the_same_conditions() {
    race!("Filter", ready(Filter::prepare), |p: &mut Filter, _| p.low_pass(1000.0, 0.707), |p: &mut Filter, x: [f32; 2]| [p.next(0, x[0]), p.next(1, x[1])]);
    race!("Split 2", ready(Split::<2>::prepare), |p: &mut Split<2>, _| p.set(&[1000.0]), |p: &mut Split<2>, x: [f32; 2]| [0, 1].map(|c| p.next(c, x[c]).iter().sum()));
    race!("Ladder", ready(Ladder::prepare), |p: &mut Ladder, _| p.set(1000.0, 0.7), |p: &mut Ladder, x: [f32; 2]| [p.next(0, x[0]), p.next(1, x[1])]);
    race!("Compressor", ready(Compressor::prepare), |p: &mut Compressor, _| p.set(-20.0, 4.0, 0.0), |p: &mut Compressor, x: [f32; 2]| {
        let g = p.next(x[0].abs().max(x[1].abs()));
        x.map(|x| x * g)
    });
    race!("Gate", ready(Gate::prepare), |p: &mut Gate, _| p.set(-30.0, 6.0, -60.0), |p: &mut Gate, x: [f32; 2]| {
        let g = p.next(x[0].abs().max(x[1].abs()));
        x.map(|x| x * g)
    });
    race!("Limiter (2 ms lookahead)", ready(|p: &mut Limiter, s| p.prepare(s, 2.0)), |p: &mut Limiter, _| p.set(-6.0, 100.0), |p: &mut Limiter, x| p.next(x));
    race!("Limiter (no lookahead)", ready(|p: &mut Limiter, s| p.prepare(s, 0.0)), |p: &mut Limiter, _| p.set(-6.0, 100.0), |p: &mut Limiter, x| p.next(x));
    race!("Delay", ready(|p: &mut Delay, s| p.prepare(s, 1.0)), |_: &mut Delay, _| (), |p: &mut Delay, x: [f32; 2]| [p.next(0, x[0], 1234.5), p.next(1, x[1], 1234.5)]);
    race!("Chorus (1 voice)", ready(Chorus::prepare), |p: &mut Chorus, cx: &Context| p.set(cx, 1.0, 7.0, 2.5, 0.0, 1), |p: &mut Chorus, x: [f32; 2]| [p.next(0, x[0]), p.next(1, x[1])]);
    race!("Chorus (4 voices)", ready(Chorus::prepare), |p: &mut Chorus, cx: &Context| p.set(cx, 1.0, 7.0, 2.5, 0.0, 4), |p: &mut Chorus, x: [f32; 2]| [p.next(0, x[0]), p.next(1, x[1])]);
    race!("Phaser (6 stages)", ready(Phaser::prepare), |p: &mut Phaser, cx: &Context| p.set(cx, 1.0, 300.0, 3000.0, 6, 0.5), |p: &mut Phaser, x: [f32; 2]| [p.next(0, x[0]), p.next(1, x[1])]);
    race!("Reverb (16 lines)", ready(Reverb::prepare), |p: &mut Reverb, cx: &Context| p.set(cx, 2.0, 1.0, 0.5), |p: &mut Reverb, x| p.next(x));
    for times in [2, 4, 8] {
        for live in [false, true] {
            let name = format!("Oversample {times} {}", if live { "live" } else { "usual" });
            let part = ready(|p: &mut Oversample, s| p.prepare(&Setup { live, ..s.clone() }, times));
            race!(&name, part, |_: &mut Oversample, _| (), |p: &mut Oversample, x: [f32; 2]| [p.next(0, x[0], |v| (4.0 * v).tanh()), p.next(1, x[1], |v| (4.0 * v).tanh())]);
        }
    }
    race!("tanh (directly)", ready(|_: &mut Bend, _| ()), |_: &mut Bend, _| (), |_: &mut Bend, x: [f32; 2]| x.map(|x| (4.0 * x).tanh()));
    race!("Bend tanh", ready(Bend::prepare), |_: &mut Bend, _| (), |p: &mut Bend, x: [f32; 2]| [p.next(0, 4.0 * x[0], f32::tanh), p.next(1, 4.0 * x[1], f32::tanh)]);
    let mut fft = Fft::default();
    fft.prepare(&setup(FS), 2048);
    let (re, im): (Vec<f32>, Vec<f32>) = noise(1, 2048).iter().map(|x| (x[0], x[1])).unzip();
    let mut times: Vec<f64> = (0..200)
        .map(|_| {
            let (mut re, mut im) = (re.clone(), im.clone());
            let start = Instant::now();
            fft.forward(&mut re, &mut im);
            black_box((&re, &im));
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!("FFT 2048                     {:7.2} us", times[100]);
}
