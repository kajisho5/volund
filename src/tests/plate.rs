//! Tests for plates of pixels. Where they are put, and what is painted again

use crate::view::canvas::{Canvas, TILE};
use crate::view::line::{Area, at};
use crate::view::plate::Plate;
use crate::view::sheet::{INK, LIGHT, Sheet};

const WIDE: usize = 192;
const HIGH: usize = 160;

/// The picture with a plate of 128×112 put `x` from the left and 8 from the top
fn board(canvas: &mut Canvas, picture: &mut [u32], x: f32, draw: impl FnOnce(&mut Plate)) -> usize {
    let mut sheet = Sheet::new(&LIGHT, 1.0);
    sheet.plate(Area::of(x, 8.0, 128.0, 112.0), INK, |to| to.placed(at(x, 8.0), 1.0, at(0.0, 0.0), draw));
    canvas.show(0, sheet.out);
    canvas.paint(|tile| {
        for y in 0..tile.height {
            picture[(tile.y + y) * WIDE + tile.x..][..tile.width].copy_from_slice(&tile.pixels[y * TILE..][..tile.width]);
        }
    })
}
fn pattern(to: &mut Plate) {
    to.dot(at(64.0, 50.0), 30.0, 1.0);
    to.line(at(4.0, 100.0), at(120.0, 6.0), 3.0, 0.7);
}

/// Even when it sticks out on the left of the window, the picture inside is the same, only shifted by as much as it sticks out
#[test]
fn plate_sticks_out_on_the_left_of_the_window() {
    let (mut inside, mut outside) = (vec![0; WIDE * HIGH], vec![0; WIDE * HIGH]);
    board(&mut Canvas::new(WIDE, HIGH, LIGHT.ground), &mut inside, 0.0, pattern);
    board(&mut Canvas::new(WIDE, HIGH, LIGHT.ground), &mut outside, -37.0, pattern);
    for y in 0..HIGH {
        for x in 0..WIDE - 37 {
            assert_eq!(outside[y * WIDE + x], inside[y * WIDE + x + 37], "{x}, {y}");
        }
    }
}

/// A plate at the same place paints only the rows that changed again. The picture is the same as the one painted in full
#[test]
fn plate_paints_only_the_rows_that_changed() {
    let mut canvas = Canvas::new(WIDE, HIGH, LIGHT.ground);
    let (mut picture, mut whole) = (vec![0; WIDE * HIGH], vec![0; WIDE * HIGH]);
    board(&mut canvas, &mut picture, 16.0, pattern);
    assert_eq!(board(&mut canvas, &mut picture, 16.0, pattern), 0, "painted although nothing changed");
    let more = |to: &mut Plate| {
        pattern(to);
        to.dot(at(20.0, 20.0), 4.0, 1.0);
    };
    let count = board(&mut canvas, &mut picture, 16.0, more);
    board(&mut Canvas::new(WIDE, HIGH, LIGHT.ground), &mut whole, 16.0, more);
    assert!(picture == whole, "something was left unpainted");
    // the dot is on rows 24 to 32. At most 2 rows of tiles, over the full width of the plate
    let columns = (16.0 + 128.0_f32).div_euclid(TILE as f32) as usize + 1;
    assert!(count <= columns * 2, "as many as {count} tiles were painted");
}
