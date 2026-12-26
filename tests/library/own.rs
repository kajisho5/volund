//! A program in Rust that has VOLUND built in and brings its own math functions. Each must go on using its own.
//! tests/library.rs compiles it with rustc alone, on Windows also for the library that is loaded. It writes the note of examples/library to the file note.raw

use std::ffi::c_void;
use std::hint::black_box;
use std::ptr::null;

/// These answer 42 to everything, so it shows at once if somebody else uses them, or if the program gets those of somebody else
macro_rules! own {
    ($($name:ident)*) => { $(#[unsafe(no_mangle)] extern "C" fn $name(_: f64, _: f64) -> f64 { 42.0 })* };
}
macro_rules! own_f32 {
    ($($name:ident)*) => { $(#[unsafe(no_mangle)] extern "C" fn $name(_: f32, _: f32) -> f32 { 42.0 })* };
}
own!(sin cos tan exp log pow log2 log10 atan2 tanh sinh cosh);
own_f32!(sinf cosf tanf expf logf powf log2f log10f atan2f tanhf sinhf coshf);

#[repr(C)]
struct Setup {
    rate: f64,
    channels: u32,
    offline: bool,
    live: bool,
}
type Part = *mut c_void;
type From = *const *const f32;
type To = *const *mut f32;
#[cfg_attr(not(shared), link(name = "volund", kind = "static"))]
#[cfg_attr(shared, link(name = "volund.dll"))] // with volund.dll.lib, on Windows
unsafe extern "C" {
    fn volund_free(it: Part);
    fn volund_osc_new(turn: f32) -> Part;
    fn volund_osc_saw(it: Part, step: f32, out: *mut f32, frames: u32);
    fn volund_envelope_new(setup: *const Setup) -> Part;
    fn volund_envelope_set(it: Part, attack: f32, decay: f32, hold: f32, release: f32);
    fn volund_envelope_start(it: Part);
    fn volund_envelope_release(it: Part);
    fn volund_envelope_run(it: Part, out: *mut f32, frames: u32);
    fn volund_ladder_new(setup: *const Setup) -> Part;
    fn volund_ladder_set(it: Part, hz: f32, resonance: f32);
    fn volund_ladder_run(it: Part, from: From, to: To, frames: u32);
    fn volund_reverb_new(setup: *const Setup) -> Part;
    fn volund_reverb_set(it: Part, seconds: f32, size: f32, motion: f32);
    fn volund_reverb_run(it: Part, from: From, to: To, frames: u32);
}

fn main() {
    let setup = Setup { rate: 48000.0, channels: 2, offline: true, live: false };
    let mut file = Vec::new();
    unsafe {
        assert!(volund_reverb_new(null()).is_null());
        let (wave, shape, cut, room) = (volund_osc_new(0.0), volund_envelope_new(&setup), volund_ladder_new(&setup), volund_reverb_new(&setup));
        volund_envelope_set(shape, 2.0, 300.0, 0.4, 500.0);
        volund_ladder_set(cut, 1800.0, 0.3);
        volund_reverb_set(room, 1.8, 1.0, 0.5);
        volund_envelope_start(shape);
        for block in 0..200 {
            if block == 50 {
                volund_envelope_release(shape);
            }
            let [mut note, mut level] = [[0.0_f32; 480]; 2];
            volund_osc_saw(wave, 110.0 / 48000.0, note.as_mut_ptr(), 480);
            volund_envelope_run(shape, level.as_mut_ptr(), 480);
            let (mut dry, mut wet) = ([[0.0_f32; 480]; 2], [[0.0_f32; 480]; 2]);
            dry.iter_mut().for_each(|row| (0..480).for_each(|i| row[i] = note[i] * level[i]));
            let rows = dry.each_mut().map(|row| row.as_mut_ptr());
            volund_ladder_run(cut, rows.as_ptr().cast(), rows.as_ptr(), 480);
            volund_reverb_run(room, rows.as_ptr().cast(), wet.each_mut().map(|row| row.as_mut_ptr()).as_ptr(), 480);
            for i in 0..480 {
                file.extend([0, 1].map(|c| dry[c][i] + 0.25 * wet[c][i]).into_iter().flat_map(f32::to_le_bytes));
            }
        }
        [wave, shape, cut, room].into_iter().for_each(|part| volund_free(part));
    }
    std::fs::write("note.raw", file).unwrap();
    println!("{} {} {} {}", black_box(1.0_f64).sin(), black_box(1.0_f32).cos(), black_box(1.0_f64).powf(black_box(2.5)), black_box(1.0_f32).exp());
}
