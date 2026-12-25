//! 音の絵の試験

use crate::view::kit::{graph, solid};
use crate::view::kit::form::{Form, Hand};
use crate::view::kit::nature::{Life, Nature};
use crate::view::kit::{change, fire, grain, light, water};
use crate::view::line::{Area, at};
use crate::view::piece::{Phase, Piece, Sound, Stage, Touch};
use crate::view::sheet::{DARK, LIGHT};
use std::time::Instant;

/// 目で見るための絵と、1 枚を描く時間。FORMS=<出す所> SONG=<左右 32 ビット小数の生の音> cargo test --release 絵_見る -- --ignored
#[test]
#[ignore = "絵を書き出す。目で見るときだけ"]
fn 絵_見る() {
    let out = std::env::var("FORMS").unwrap();
    let song: Vec<f32> = std::fs::read(std::env::var("SONG").unwrap()).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    let zoom: f32 = std::env::var("ZOOM").map_or(2.0, |v| v.parse().unwrap());
    let from: usize = std::env::var("FROM").map_or(0, |v| v.parse::<f32>().unwrap() as usize * 48000);
    let (left, right): (Vec<f32>, Vec<f32>) = song.chunks(2).skip(from).map(|s| (s[0], s[1])).unzip();
    type Make = Box<dyn Fn() -> Box<dyn Piece>>;
    let mut all: Vec<(&str, Make)> = vec![];
    macro_rules! solids {
        ($($name:ident)*) => { $(all.push((stringify!($name), Box::new(|| Box::new(Form::new(solid::$name, Hand::Turn, (382.0, 246.0), Area::of(16.0, 8.0, 350.0, 230.0))))));)* };
    }
    solids! { waterfall terrain sphere torus room helix tunnel lattice carousel spring blocks ribbon speaker groove spikes orbit ripple tie lathe dome vortex strands gyro cube shell faders }
    macro_rules! lives {
        ($($word:literal $of:ty;)*) => { $(all.push(($word, Box::new(|| {
            let make = |w: f32, h: f32| -> Box<dyn Life> { Box::new(<$of>::new(w, h)) };
            Box::new(Nature::new(make, (382.0, 246.0), Area::of(16.0, 8.0, 350.0, 230.0)))
        })));)* };
    }
    lives! { "marble" water::Marble; "beads" water::Beads; "pool" water::Pool; "fire" fire::Fire; "smoke" fire::Smoke; "bolt" fire::Bolt; "sand" fire::Sand; "grass" fire::Grass; "plume" grain::Plume; "swarm" grain::Swarm; "caustics" light::Caustics; "aurora" light::Aurora; "beams" light::Beams; }
    macro_rules! graphs {
        ($($name:ident)*) => { $(all.push((stringify!($name), Box::new(|| Box::new(Form::new(graph::$name, Hand::Hold, (382.0, 246.0), Area::of(16.0, 8.0, 350.0, 230.0)))))); )* };
    }
    graphs! { bars mirror wave roll rain rivers sides phase habits score strings air flow swing corona bloom moire chord matrix drift moon beats contours }
    for (name, entry) in ["overlay", "difference", "transfer", "ghost", "residue"].into_iter().zip(change::CHANGE) {
        all.push((name, Box::new(entry.make)));
    }
    let only = std::env::var("ONLY").unwrap_or_default();
    for (name, make) in all.iter().filter(|one| only.is_empty() || only.split(',').any(|w| w == one.0)) {
        let mut line = String::new();
        for (theme, word) in [(LIGHT, "w"), (DARK, "b")] {
            let mut stage = Stage::new(make(), theme, zoom);
            let mut picture = vec![0_u32; stage.width * stage.height];
            let (mut spent, mut most) = (0.0_f64, 0.0_f64);
            let save: Vec<usize> = std::env::var("AT").unwrap_or("239".into()).split(',').map(|v| v.parse().unwrap()).collect();
            for i in 0..240 {
                let part = i * 800..(i + 1) * 800;
                stage.hear(&Sound { left: &left[part.clone()], right: &right[part], rate: 48000.0 });
                if std::env::var("TOUCH").is_ok() && i >= 180 {
                    // 左から右へ、ゆるく曲がりながらなぞる
                    let t = (i - 180) as f32 / 59.0;
                    let p = at(90.0 + 200.0 * t, 140.0 + 40.0 * (t * 6.0).sin());
                    let phase = if i == 180 { Phase::Down } else { Phase::Move };
                    stage.touch(Touch { phase, at: p, from: p, turn: at(0.0, 0.0), taps: 1, fine: false });
                }
                let start = Instant::now();
                stage.step(1.0 / 60.0);
                stage.paint(&mut picture);
                let took = start.elapsed().as_secs_f64() * 1000.0;
                (spent, most) = (spent + took, most.max(took));
                if save.contains(&i) {
                    let bytes = picture.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                    let mut file = format!("P6 {} {} 255\n", stage.width, stage.height).into_bytes();
                    file.extend(bytes);
                    std::fs::write(format!("{out}/{name}{i:03}-{word}.ppm"), file).unwrap();
                }
            }
            line += &format!(" {word} 平均 {:.2} ms 最長 {most:.2} ms", spent / 240.0);
        }
        println!("{name:10}{line}");
    }
}
