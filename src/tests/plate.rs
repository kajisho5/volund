//! 画素の板の試験。置き場所と、塗り直す所

use crate::view::canvas::{Canvas, TILE};
use crate::view::line::{Area, at};
use crate::view::plate::Plate;
use crate::view::sheet::{INK, LIGHT, Sheet};

const WIDE: usize = 192;
const HIGH: usize = 160;

/// 左から `x`、上から 8 の所に、128×112 の板を置いた絵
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

/// 窓の左へはみ出しても、中の絵は、はみ出した分だけずれた同じ絵になる
#[test]
fn 板_窓の左にはみ出す() {
    let (mut inside, mut outside) = (vec![0; WIDE * HIGH], vec![0; WIDE * HIGH]);
    board(&mut Canvas::new(WIDE, HIGH, LIGHT.ground), &mut inside, 0.0, pattern);
    board(&mut Canvas::new(WIDE, HIGH, LIGHT.ground), &mut outside, -37.0, pattern);
    for y in 0..HIGH {
        for x in 0..WIDE - 37 {
            assert_eq!(outside[y * WIDE + x], inside[y * WIDE + x + 37], "{x}, {y}");
        }
    }
}

/// 同じ場所の板は、変わった行だけを塗り直す。絵は、全部を塗った絵と同じ
#[test]
fn 板_変わった行だけ塗る() {
    let mut canvas = Canvas::new(WIDE, HIGH, LIGHT.ground);
    let (mut picture, mut whole) = (vec![0; WIDE * HIGH], vec![0; WIDE * HIGH]);
    board(&mut canvas, &mut picture, 16.0, pattern);
    assert_eq!(board(&mut canvas, &mut picture, 16.0, pattern), 0, "変わっていないのに塗った");
    let more = |to: &mut Plate| {
        pattern(to);
        to.dot(at(20.0, 20.0), 4.0, 1.0);
    };
    let count = board(&mut canvas, &mut picture, 16.0, more);
    board(&mut Canvas::new(WIDE, HIGH, LIGHT.ground), &mut whole, 16.0, more);
    assert!(picture == whole, "塗り残し");
    // 点は 24〜32 行目。板の幅いっぱいの、1 段だけ
    let columns = (16.0 + 128.0_f32).div_euclid(TILE as f32) as usize + 1;
    assert!(count <= columns * 2, "{count} 枚も塗った");
}
