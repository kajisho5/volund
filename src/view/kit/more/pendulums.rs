//! A wave of pendulums. The longer ones swing more slowly, so they drift apart and the shape keeps changing

use crate::view::kit::form::Scene;
use crate::view::kit::show::show;
use crate::view::line::at;
use crate::view::plate::Plate;

show! { "pendulums" ["Pendulum wave", "振り子の波"]
    ["One pendulum for each band, low to high. They all meet again every 40 seconds", "音の高さごとに 1 本。左が低い音。ずれては、40 秒ごとに全部がそろう"]
    Hold draw }

const MANY: usize = 25;

/// The length and the angle of pendulum `i`. It swings 20 + i times in 40 seconds. As with real pendulums, the length goes with one over the square of that number
fn hang(i: usize, s: &Scene) -> (f32, f32) {
    let swings = 20.0 + i as f32;
    let long = 262.0 * (20.0 / swings) * (20.0 / swings);
    let far = 0.34 * (262.0 / long).sqrt(); // the shorter it is, the further it leans
    (long, far * s.field.at(i as f32, 0.0).sqrt() * s.round(40.0 / swings).cos())
}

fn draw(to: &mut Plate, s: &Scene) {
    let top = 28.0;
    to.line(at(s.along(0.0), top), at(s.along(1.0), top), 1.2, 0.5);
    let ends: Vec<_> = (0..MANY).map(|i| {
        let (long, lean) = hang(i, s);
        let x = s.along(0.19 + 0.75 * i as f32 / (MANY - 1) as f32);
        (at(x, top), at(x + lean.sin() * long, top + lean.cos() * long))
    }).collect();
    for (from, end) in &ends {
        to.line(*from, *end, 0.8, 0.35);
    }
    for (i, (_, end)) in ends.iter().enumerate() {
        to.dot(*end, 4.6 + 4.4 * s.field.at(i as f32, 0.0), 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;
    use crate::view::kit::LARGE;
    use std::f32::consts::TAU;

    /// It moves only while there is sound
    #[test]
    fn it_hangs_still_without_sound() {
        let mut piece = MAKE(LARGE, 246.0);
        assert!(!piece.step(1.0 / 60.0));
        play(&mut *piece, 1.0, |time| [(TAU * (100.0 * time).fract()).sin() * 0.5; 2]);
        assert!(piece.step(1.0 / 60.0));
        play(&mut *piece, 12.0, |_| [0.0; 2]);
        assert!(!piece.step(1.0 / 60.0));
    }
}
