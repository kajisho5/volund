//! Meters in the window (docs/spec.md 11.1). Layout, how they draw, how they are touched

use crate::glue::{PageInfo, ParamInfo, PluginInfo, Reading, ReadoutInfo};
use crate::runtime::wire::News;
use crate::tests::view::SAMPLE;
use crate::tests::stepped;
use crate::view::canvas::{Canvas, TILE};
use crate::view::gauge::{ALL, Gauge, Reads, Scale};
use crate::view::line::{Area, Point, at};
use crate::view::parts::{Face, Paper};
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{DARK, LIGHT, Theme};
use std::f32::consts::TAU;

#[path = "../../tool/png.rs"]
mod png;

const FRAME: f32 = 1.0 / 60.0;
const RATE: f32 = 48000.0;

/// Lets a part hear sound at the same pace as the window. `wave` gives left and right from the time (seconds)
pub(crate) fn play(piece: &mut dyn Piece, seconds: f32, mut wave: impl FnMut(f32) -> [f32; 2]) {
    for frame in 0..(seconds * 60.0) as usize {
        let (left, right): (Vec<f32>, Vec<f32>) = (0..800).map(|i| <(f32, f32)>::from(wave((frame * 800 + i) as f32 / RATE))).unzip();
        piece.hear(&Sound { left: &left, right: &right, rate: RATE });
        piece.step(FRAME);
    }
}

/// The one with this look whose text gets as long as possible
pub(super) fn readout(gauge: &'static Gauge, slot: usize) -> ReadoutInfo {
    let reading = match gauge.reads {
        Reads::Sound => [Reading::Input, Reading::Output][slot % 2],
        Reads::Change => Reading::Change,
        Reads::Drop => Reading::Drop { slot, max: 48.0 },
        Reads::Value => Reading::Value { slot, min: -1000.0, max: 1000.0 },
    };
    assert!(gauge.suits(reading));
    ReadoutInfo { id: "x", name: "Reduction of the Low Band", unit: if gauge.reads.is_heard() { "" } else { "dB" }, reading, look: gauge }
}
fn with(gauges: &[&'static Gauge]) -> &'static PluginInfo {
    let mut slot = 0;
    let all: Vec<_> = gauges
        .iter()
        .map(|gauge| {
            let one = readout(gauge, slot);
            slot += usize::from(!gauge.reads.is_heard());
            one
        })
        .collect();
    Box::leak(Box::new(PluginInfo { readouts: all.leak(), ..SAMPLE }))
}

/// The sound and the values for one frame. `loud` is how loud the sound is
fn news(info: &PluginInfo, frame: usize, loud: f32) -> News {
    let part = |c: usize| (0..800).map(|i| ((frame * 800 + i) as f32 * (220.0 + 110.0 * c as f32) / RATE * TAU).sin() * loud).collect::<Vec<_>>();
    let sound = [part(0), part(1)];
    let slots = info.readouts.iter().filter(|r| !r.look.reads.is_heard());
    let shown = slots.map(|r| (0..25).map(|i| if r.look.reads == Reads::Drop { 40.0 * loud } else { -999.9 * loud * ((frame * 25 + i) as f32 * 0.01).sin() }).collect());
    News { rate: RATE, late: 0, lit: [0; 4], sound: [sound.clone(), sound], shown: shown.collect() }
}

struct Window {
    screen: Screen,
    values: Vec<f64>,
    acts: Vec<Act>,
    time: usize,
}
impl Window {
    fn new(info: &'static PluginInfo, theme: Theme, zoom: f32) -> Self {
        let values: Vec<f64> = info.params.iter().map(ParamInfo::default_host).collect();
        Window { screen: Screen::new(info, theme, zoom, &values), values, acts: Vec::new(), time: 0 }
    }
    /// Moves on while it hears sound
    fn run(&mut self, frames: usize, loud: f32) {
        for _ in 0..frames {
            self.screen.hear(&news(self.screen.face.info(), self.time, loud));
            self.screen.step(&self.values, FRAME);
            self.time += 1;
        }
    }
    fn picture(&mut self) -> Vec<u32> {
        let mut to = vec![0xff00ff; self.screen.width * self.screen.height];
        self.screen.canvas.spoil_all();
        self.screen.paint_into(&mut to);
        to
    }
    fn touch(&mut self, phase: Phase, to: Point, taps: u32) {
        self.screen.touch(&Touch { phase, at: to, from: to, turn: at(0.0, 0.0), taps, fine: false }, &mut self.acts);
    }
    fn middle(&self, meter: usize) -> Point {
        let area = self.screen.face.meters[meter].area;
        at((area.x0 + area.x1) * 0.5, (area.y0 + area.y1) * 0.5)
    }
}

fn apart(a: Area, b: Area) -> bool {
    a.x1 <= b.x0 || b.x1 <= a.x0 || a.y1 <= b.y0 || b.y1 <= a.y0
}

/// In any combination, the meters fit in the window, overlap neither each other nor the knobs, and line up with the columns of the knobs
#[test]
fn meter_layout_without_overlap() {
    let mut seed = 5_usize;
    for round in 0..200 {
        let count = 1 + round % 8;
        let gauges: Vec<_> = (0..count)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) & 0xffff_ffff;
                ALL[(seed >> 8) % ALL.len()]
            })
            .collect();
        let face = Face::standard(with(&gauges));
        assert_eq!(face.meters.iter().filter_map(|m| m.readout()).collect::<Vec<_>>(), (0..count).collect::<Vec<_>>());
        for (i, meter) in face.meters.iter().enumerate() {
            // the line of the name is included
            let whole = Area { y0: meter.area.y0 - 20.0, ..meter.area };
            assert!(whole.x0 >= 28.0 && whole.x1 <= face.width - 27.9 && whole.y0 >= 40.0 && whole.y1 < face.height, "{gauges:?}, number {i} {whole:?}");
            assert!((whole.x0 - 28.0) % 126.0 < 0.01, "not in line with the columns {whole:?}");
            assert!(face.meters[..i].iter().all(|other| apart(Area { y0: other.area.y0 - 20.0, ..other.area }, whole)), "{gauges:?}, number {i}");
            assert!(face.parts.iter().all(|part| apart(part.area, whole)), "{gauges:?}, number {i} overlaps a knob");
            // a row with a broad one uses the window up to its right edge
            let row: Vec<_> = face.meters.iter().filter(|other| other.area.y0 == meter.area.y0).collect();
            let end = row.iter().fold(0.0_f32, |most, other| most.max(other.area.x1));
            assert!(row.iter().all(|other| !gauges[other.readout().unwrap()].is_broad()) || end > face.width - 30.0, "{gauges:?}, the row of number {i} does not reach the right edge");
        }
    }
}

/// Even with the longest number, a meter does not go outside its own place. Only the ends of the lines of its marks may stick out, by up to 2 pixels
#[test]
fn meter_draws_inside_its_own_place() {
    for gauge in ALL {
        let mut window = Window::new(with(&[gauge]), LIGHT, 1.0);
        let area = window.screen.face.meters[0].area;
        let (mut most, mut inked) = ([f32::MAX, f32::MAX, 0.0, 0.0_f32], 0);
        for loud in [1.0, 0.0, 1e-3] {
            window.run(40, loud);
            let paper = Paper { theme: LIGHT, zoom: 1.0, shift: at(200.0, 100.0) };
            let (w, h) = (1200, 600);
            let mut canvas = Canvas::new(w, h, LIGHT.ground);
            canvas.show(0, window.screen.face.meter(0, &paper, &*window.screen.meters[0], false));
            let mut dots = vec![0; w * h];
            canvas.paint(|tile| {
                for y in 0..tile.height {
                    let from = (tile.y + y) * w + tile.x;
                    dots[from..from + tile.width].copy_from_slice(&tile.pixels[y * TILE..][..tile.width]);
                }
            });
            let ground = dots[0];
            for (i, _) in dots.iter().enumerate().filter(|(_, dot)| **dot != ground) {
                let (x, y) = ((i % w) as f32 - 200.0, (i / w) as f32 - 100.0);
                most = [most[0].min(x), most[1].min(y), most[2].max(x + 1.0), most[3].max(y + 1.0)];
                inked += 1;
            }
        }
        let [x0, y0, x1, y1] = most;
        assert!(inked > 300, "{gauge:?} draws nothing");
        assert!(
            x0 >= area.x0 - 2.1 && x1 <= area.x1 + 2.1 && y0 >= area.y0 - 20.0 && y1 <= area.y1 + 1.0,
            "{gauge:?} sticks out by {:.0} {:.0} {:.0} {:.0}", area.x0 - x0, area.y0 - 20.0 - y0, x1 - area.x1, y1 - area.y1
        );
    }
}

/// Even while sound is playing, the picture with only the changed places painted is the same to the pixel as the one painted in full
#[test]
fn meter_painting_only_what_changed_gives_the_same_picture() {
    for (gauges, theme, zoom) in [(&ALL[..8], LIGHT, 1.0), (&ALL[7..], DARK, 1.37)] {
        let mut window = Window::new(with(gauges), theme, zoom);
        let mut kept = window.picture();
        let mut painted = 0;
        for i in 0..60 {
            window.run(1, [0.8, 0.02, 0.0][i / 20]);
            painted += window.screen.paint_into(&mut kept);
            if i % 6 == 0 {
                assert!(kept == window.picture(), "something was left unpainted at frame {i}");
            }
        }
        assert!(painted > 100);
    }
}

/// It shows the number that follows from the sound and the values that arrived
#[test]
fn meter_shows_what_arrived() {
    let info = with(&[ALL[0], &crate::view::gauge::REDUCTION, &crate::view::gauge::LEVEL]);
    let mut window = Window::new(info, LIGHT, 1.0);
    let half = vec![0.5, -0.5, 0.25];
    for _ in 0..60 {
        let news = News { rate: RATE, late: 0, lit: [0; 4], sound: [[half.clone(), half.clone()], [vec![], vec![]]], shown: vec![vec![6.0; 20], vec![f32::NAN, 250.0]] };
        window.screen.hear(&news);
        window.screen.step(&window.values, FRAME);
    }
    let says: Vec<_> = window.screen.meters.iter().map(|m| m.says()).collect();
    assert_eq!(says[0], "Peak -6.0 dB");
    assert_eq!(says[1], "Reduction 6.0 dB");
    assert!(says[2].contains("250"), "{says:?}");
}

/// Touching it does not move a knob, and pressing twice in a row brings it back to how it was at first
#[test]
fn meter_pressed_twice_goes_back() {
    for gauge in ALL {
        let info = with(&[gauge]);
        let mut window = Window::new(info, DARK, 1.0);
        window.run(30, 0.7);
        let spot = window.middle(0);
        for phase in [Phase::Over, Phase::Down, Phase::Move, Phase::Up] {
            window.touch(phase, spot, 1);
            window.run(2, 0.7);
        }
        assert!(window.acts.is_empty(), "touching {gauge:?} moved a knob");
        window.touch(Phase::Leave, spot, 1);
        window.run(600, 0.0); // put back while sound is playing, it would remember again
        window.touch(Phase::Down, spot, 2);
        window.touch(Phase::Up, spot, 2);
        window.run(60, 0.0);
        let mut fresh = Window::new(info, DARK, 1.0);
        fresh.run(window.time, 0.0); // for pictures that flow, the time that passed is made the same too
        assert!(window.picture() == fresh.picture(), "{gauge:?} does not go back to how it was at first");
        assert!(window.acts.is_empty());
    }
}

/// An open list hides both the names of the pages and the meters
#[test]
fn meter_is_hidden_under_an_open_list() {
    const MANY: &[&str] = &["One", "Two", "Three", "Four", "Five", "Six", "Seven"];
    let mut params = SAMPLE.params.to_vec();
    params.push(ParamInfo { slot: Some(6), ..stepped(12, "many", "Many", MANY) });
    let base = with(&[ALL[0], ALL[1]]);
    let pages = &[PageInfo { name: "Main", params: &[6, 7, 8, 12] }, PageInfo { name: "Tone", params: &[9, 10, 11] }];
    let info: &'static PluginInfo = Box::leak(Box::new(PluginInfo { params: params.leak(), pages, ..*base }));
    let mut pictures = [0.9, 0.0].map(|loud| {
        let mut window = Window::new(info, LIGHT, 1.0);
        window.run(5, loud);
        let before = window.picture();
        let area = window.screen.face.parts.iter().find(|part| part.param == 9).unwrap().area;
        let spot = at(area.x0 + 20.0, area.y0 + 15.0);
        window.touch(Phase::Down, spot, 1);
        window.touch(Phase::Up, spot, 1);
        window.run(60, loud);
        // The open list covers the meter, so the picture is the same with sound and without
        (before, window.picture())
    });
    let (loud, quiet) = pictures.split_at_mut(1);
    assert!(loud[0].0 != quiet[0].0, "the meter does not move");
    assert!(loud[0].1 == quiet[0].1, "the meter still shows on top of the list");
}

/// A meter drawn with a line paints again only near the line. This is why it is light even in a large window
#[test]
fn meter_paints_only_near_the_line() {
    for name in ["spectrum", "trace", "scope"] {
        let gauge = ALL.iter().find(|gauge| gauge.name == name).unwrap();
        let info = with(&[gauge]);
        let mut window = Window::new(info, LIGHT, 2.0);
        window.run(30, 0.5);
        window.picture();
        let mut to = vec![0; window.screen.width * window.screen.height];
        let mut most = 0;
        for i in 0..30 {
            window.run(1, 0.2 + 0.02 * i as f32);
            most = most.max(window.screen.paint_into(&mut to));
        }
        let area = window.screen.face.meters[0].area;
        let whole = ((area.x1 - area.x0) * (area.y1 - area.y0) * 4.0) as usize / (TILE * TILE);
        assert!((1..whole / 2).contains(&most), "{name}: of {whole} tiles, {most}");
    }
}

/// Without sound it is "−∞". A full-scale 997 Hz sine on the left only gives −3.01 LUFS (ITU-R BS.1770)
#[test]
fn meter_loudness() {
    let gauge = ALL.iter().find(|gauge| gauge.name == "loudness").unwrap();
    for rate in [44100.0_f32, 48000.0, 96000.0] {
        let mut piece = (gauge.make)(&Scale { unit: "", min: 0.0, max: 1.0, wide: 350.0 });
        assert_eq!(piece.says(), "−∞ LUFS");
        let none = vec![0.0; (rate * 4.0) as usize];
        piece.hear(&Sound { left: &none, right: &none, rate });
        assert_eq!(piece.says(), "−∞ LUFS");
        let tone: Vec<f32> = (0..none.len()).map(|i| (TAU * (997.0 / rate * i as f32).fract()).sin()).collect();
        piece.hear(&Sound { left: &tone, right: &none, rate });
        assert_eq!(piece.says(), "-3.0 LUFS", "{rate} Hz");
        piece.reset();
        assert_eq!(piece.says(), "−∞ LUFS");
    }
}

/// The sound for looking at the meters: a low drum, a bass, a chord, a fine sound. `time` is in seconds
fn band(time: f32) -> [f32; 2] {
    let tone = |hertz: f32| (TAU * (hertz * time).fract()).sin();
    let since = |every: f32| time % every;
    let (beat, tick) = (since(0.5), since(0.25));
    let drum = (TAU * (50.0 * beat - 4.0 * (-beat * 30.0).exp())).sin() * (-beat * 9.0).exp() * 0.4;
    let low = (1..9).map(|k| tone(82.4 * k as f32) / k as f32).sum::<f32>() * 0.1;
    let mut noise = (time * RATE) as u32;
    noise = (noise ^ 61 ^ (noise >> 16)).wrapping_mul(9);
    noise = (noise ^ (noise >> 4)).wrapping_mul(0x27d4_eb2d);
    let fine = ((noise ^ (noise >> 15)) as f32 / u32::MAX as f32 - 0.5) * (-tick * 40.0).exp() * 0.25;
    [0, 1].map(|side| {
        let notes = [329.6, 392.0, 493.9, 659.3].into_iter().enumerate();
        let chord = notes.map(|(i, hertz)| (1..5).map(|k| tone(hertz * k as f32) / (k * k) as f32).sum::<f32>() * if i % 2 == side { 0.07 } else { 0.03 });
        drum + low + fine + chord.sum::<f32>() * (-since(1.0) * 1.5).exp()
    })
}

/// Pictures to look at: VOLUND_LOOK=tilt,peak cargo test --release --lib look_sheets -- --ignored --nocapture
/// One target/looks/<name>.png for each name. White on top, black below. From the left: silence, a quiet sound, a loud sound, a loud sound while touched.
/// With VOLUND_SONG=<a file of only 32-bit floats at 48 kHz, left and right in turn>, that song is used
#[test]
#[ignore = "writes pictures. Only for looking at them"]
fn look_sheets() {
    let song = std::env::var("VOLUND_SONG").map(|path| std::fs::read(path).unwrap()).unwrap_or_default();
    let song: Vec<[f32; 2]> = song.as_chunks::<8>().0.iter().map(|b| [0, 4].map(|at| f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]))).collect();
    let part = |frame: usize, loud: f32| -> [Vec<f32>; 2] {
        [0, 1].map(|c| (frame * 800..(frame + 1) * 800).map(|i| loud * if song.is_empty() { band(i as f32 / RATE)[c] } else { song[i % song.len()][c] }).collect())
    };
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/looks");
    std::fs::create_dir_all(&folder).unwrap();
    for name in std::env::var("VOLUND_LOOK").expect("put the names of the looks to see in VOLUND_LOOK").split(',') {
        let gauge = crate::view::gauge::find(name).unwrap_or_else(|| panic!("there is no look called {name}"));
        let info: &PluginInfo = Box::leak(Box::new(PluginInfo { readouts: vec![ReadoutInfo { name: gauge.name, ..readout(gauge, 0) }].leak(), ..SAMPLE }));
        let (mut rows, mut wide, mut times) = (Vec::new(), 0, Vec::new());
        for theme in [LIGHT, DARK] {
            let shots = [(0.0, false), (0.03, false), (1.0, false), (1.0, true)].map(|(loud, touched)| {
                let mut window = Window::new(info, theme, 2.0);
                let area = window.screen.face.meters[0].area;
                let mut picture = vec![0; window.screen.width * window.screen.height];
                for frame in 0..300 {
                    if touched && frame >= 260 {
                        let t = (frame - 260) as f32 / 40.0;
                        let to = at(area.x0 + (area.x1 - area.x0) * (0.3 + 0.4 * t), area.y0 + (area.y1 - area.y0) * (0.5 + 0.2 * (t * 6.0).sin()));
                        window.touch(if frame == 260 { Phase::Down } else { Phase::Move }, to, 1);
                    }
                    let mut news = news(info, frame, loud);
                    let before = part(frame, loud);
                    if info.readouts[0].reading == Reading::Change {
                        news.sound = [before.clone(), before.map(|part| part.iter().map(|x| (x * 2.0).tanh() * 0.6).collect())];
                    } else {
                        news.sound = [before.clone(), before];
                    }
                    let clock = std::time::Instant::now();
                    window.screen.hear(&news);
                    window.screen.step(&window.values, FRAME);
                    window.screen.paint_into(&mut picture);
                    if loud == 1.0 && frame > 60 {
                        times.push(clock.elapsed().as_secs_f64() * 1000.0);
                    }
                }
                let [x0, x1] = [area.x0 - 12.0, area.x1 + 12.0].map(|x| (x * 2.0) as usize);
                let [y0, y1] = [area.y0 - 28.0, area.y1 + 12.0].map(|y| (y * 2.0) as usize);
                (y0..y1).map(|y| picture[y * window.screen.width + x0..y * window.screen.width + x1].to_vec()).collect::<Vec<_>>()
            });
            for y in 0..shots[0].len() {
                let row = shots.iter().flat_map(|shot| shot[y].iter().copied()).collect::<Vec<_>>();
                wide = row.len();
                rows.extend(row);
            }
        }
        let path = folder.join(format!("{name}.png"));
        std::fs::write(&path, png::write(wide, &rows)).unwrap();
        println!("{name}: average {:.2} ms, longest {:.2} ms (double size, loud sound) {}", times.iter().sum::<f64>() / times.len() as f64, times.iter().fold(0.0, |a: f64, b| a.max(*b)), path.display());
    }
}

/// The cost of one frame for each meter: cargo test --release --lib meter_speed -- --include-ignored --nocapture
#[test]
#[ignore = "only measures speed"]
fn meter_speed() {
    let only = std::env::var("VOLUND_METER").unwrap_or_default();
    let turns: usize = std::env::var("VOLUND_TURNS").map_or(1200, |turns| turns.parse().unwrap());
    for zoom in [1.0_f32, 2.0] {
        for gauge in ALL.iter().filter(|gauge| only.is_empty() || gauge.name == only) {
            let info = with(&[gauge]);
            let mut window = Window::new(info, LIGHT, zoom);
            let mut picture = vec![0; window.screen.width * window.screen.height];
            window.screen.paint_into(&mut picture);
            // like real sound, its pitch and loudness change
            let all: Vec<News> = (0..240).map(|i| news(info, i, 0.05 + 0.9 * (i as f32 * 0.13).sin().abs())).collect();
            let (mut hear, mut step, mut paint, mut tiles) = (Vec::new(), Vec::new(), Vec::new(), 0);
            for i in 0..turns {
                let clock = std::time::Instant::now();
                window.screen.hear(&all[i % all.len()]);
                let heard = clock.elapsed();
                window.screen.step(&window.values, FRAME);
                let stepped = clock.elapsed();
                tiles += window.screen.paint_into(&mut picture);
                hear.push(heard);
                step.push(stepped - heard);
                paint.push(clock.elapsed() - stepped);
            }
            let [hear, step, paint] = [hear, step, paint].map(|mut x| {
                x.sort();
                x[turns / 2].as_secs_f64() * 1.0e6
            });
            println!("{zoom} x {:12} hear {hear:6.1}, step {step:6.1}, paint {paint:7.1} µs, {:4} tiles", gauge.name, tiles / turns);
        }
    }
}

/// The meter with a balance: level with pink noise, the left sinks with low sound, the right with high sound. It does not move while pressed
#[test]
fn meter_balance() {
    let lean = |piece: &dyn Piece| piece.says().split(' ').nth(1).unwrap().parse::<f32>().unwrap();
    let hear = |piece: &mut dyn Piece, seconds: f32, wave: &mut dyn FnMut(f32) -> f32| play(piece, seconds, |time| [wave(time); 2]);
    let new = || (crate::view::gauge::find("tilt").unwrap().make)(&Scale { unit: "", min: 0.0, max: 0.0, wide: 160.0 });
    // From 20 Hz to 20 kHz, sounds of the same strength every third of an octave. The strength in each octave is the same as in pink noise
    let mut pink = |t: f32| (0..31).map(|i| (TAU * (20.0 * 2.0_f32.powf(i as f32 / 3.0) * t).fract() + i as f32 * i as f32).sin()).sum::<f32>() * 0.03;
    let mut even = new();
    hear(&mut *even, 4.0, &mut pink);
    assert!(lean(&*even).abs() < 0.5, "with the same strength at every pitch: {}", even.says());
    let mut tone = new();
    hear(&mut *tone, 2.0, &mut |t| (TAU * 100.0 * t).sin() * 0.5);
    assert!(lean(&*tone) < -11.5, "at 100 Hz: {}", tone.says());
    let touch = |phase, taps| Touch { phase, at: at(80.0, 40.0), from: at(80.0, 40.0), turn: at(0.0, 0.0), taps, fine: false };
    tone.touch(&touch(Phase::Down, 1));
    hear(&mut *tone, 1.0, &mut |t| (TAU * 6000.0 * t).sin() * 0.5);
    assert!(lean(&*tone) < -11.5, "it moved while pressed: {}", tone.says());
    tone.touch(&touch(Phase::Up, 1));
    hear(&mut *tone, 3.0, &mut |t| (TAU * 6000.0 * t).sin() * 0.5);
    assert!(lean(&*tone) > 11.5, "at 6 kHz: {}", tone.says());
    hear(&mut *tone, 6.0, &mut |_| 0.0);
    assert_eq!(lean(&*tone), 0.0, "it does not go back when the sound stops");
}
