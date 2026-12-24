//! 画面の試験

use crate::glue::{Curve, ParamInfo, PluginInfo};
use crate::tests::{BYPASS, INFO, MIX, OFF_ON, OUTPUT, knob, stepped};
use crate::view::canvas::Canvas;
use crate::view::parts::{DARK, Face, LIGHT, Theme};

/// どの種類の部品も出てくる製品
static SAMPLE: PluginInfo = PluginInfo {
    name: c"First Blade",
    params: &[
        stepped(BYPASS, "volund.bypass", "Bypass", OFF_ON),
        ParamInfo { unit: "%", ..knob(MIX, "volund.mix", "Mix", 0.0, 100.0, 100.0) },
        ParamInfo { unit: "dB", ..knob(OUTPUT, "volund.output", "Output", -24.0, 24.0, 0.0) },
        ParamInfo { unit: "dB", slot: Some(0), ..knob(6, "drive", "Drive", 0.0, 24.0, 6.0) },
        ParamInfo { unit: "Hz", curve: Curve::Log, slot: Some(1), ..knob(7, "tone", "Tone", 500.0, 20000.0, 12000.0) },
        ParamInfo { slot: Some(2), ..stepped(8, "shape", "Shape", &["Soft", "Hard"]) },
        ParamInfo { slot: Some(3), ..stepped(9, "room", "Room", &["Small Room", "Large Hall", "Cathedral", "Plate"]) },
        ParamInfo { slot: Some(4), default: 1.0, ..stepped(10, "limit", "Limit", OFF_ON) },
        ParamInfo { slot: Some(5), ..stepped(11, "phase", "Phase", &["Zero", "Min", "Linear"]) },
    ],
    ..INFO_COPY
};
const INFO_COPY: PluginInfo = crate::tests::info(false);

struct Picture {
    width: usize,
    pixels: Vec<u32>,
}

fn paint(canvas: &mut Canvas, on: &mut Picture) -> usize {
    canvas.paint(|tile| {
        for y in 0..tile.height {
            let from = (tile.y + y) * on.width + tile.x;
            on.pixels[from..from + tile.width].copy_from_slice(&tile.pixels[y * 16..][..tile.width]);
        }
    })
}

fn blank(width: usize, height: usize) -> Picture {
    Picture { width, pixels: vec![0xff00ff; width * height] }
}

fn defaults(info: &PluginInfo) -> Vec<f64> {
    info.params.iter().map(ParamInfo::default_host).collect()
}

fn canvas(face: &Face, theme: &Theme, zoom: f32) -> (Canvas, usize, usize) {
    let (w, h) = ((face.width * zoom).ceil() as usize, (face.height * zoom).ceil() as usize);
    (Canvas::new(w, h, theme.ground), w, h)
}

fn show(canvas: &mut Canvas, face: &Face, theme: &Theme, zoom: f32, values: &[f64]) {
    (0..face.groups()).for_each(|group| canvas.show(group, face.shapes(group, theme, zoom, values)));
}

/// 少しずつ塗り直した絵は、最初から塗った絵と 1 画素も違わない
#[test]
fn 画面_変わった所だけ塗っても同じ絵() {
    for (info, theme, zoom) in [(&SAMPLE, LIGHT, 1.0), (&INFO, DARK, 1.0), (&SAMPLE, DARK, 1.37), (&SAMPLE, LIGHT, 2.0)] {
        let face = Face::standard(info);
        let (mut kept, w, h) = canvas(&face, &theme, zoom);
        let mut picture = blank(w, h);
        let (mut values, mut seed) = (defaults(info), 7_u32);
        let mut dice = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 8) / f64::from(1 << 24)
        };
        let mut most = 0;
        for turn in 0..60 {
            let i = (dice() * values.len() as f64) as usize;
            // 小さな動きも、端から端への動きも
            let to = if turn % 3 == 0 { dice() } else { values[i] / info.params[i].host_max() + dice() * 0.06 - 0.03 };
            values[i] = info.params[i].clean_host(to * (info.params[i].host_max() + 0.999 * f64::from(u8::from(info.params[i].curve == Curve::Step))));
            show(&mut kept, &face, &theme, zoom, &values);
            let count = paint(&mut kept, &mut picture);
            if turn > 0 {
                most = most.max(count);
            }
            let (mut whole, ..) = canvas(&face, &theme, zoom);
            show(&mut whole, &face, &theme, zoom, &values);
            let mut fresh = blank(w, h);
            paint(&mut whole, &mut fresh);
            assert!(picture.pixels == fresh.pixels, "{turn} 回目に、つまみ {i} を {} にしたあと", values[i]);
        }
        let all = w.div_ceil(16) * h.div_ceil(16);
        assert!(most * 4 < all, "1 つ動かすだけで、{all} 枚のうち {most} 枚も塗った");
        show(&mut kept, &face, &theme, zoom, &values);
        assert_eq!(paint(&mut kept, &mut picture), 0); // 何も変わらなければ、何も塗らない
    }
}

/// 目で見るとき用。VOLUND_LOOK にフォルダを書いて流すと、絵を置く
#[test]
#[ignore = "目で見るための絵を作る"]
fn 画面_絵を置く() {
    let Ok(folder) = std::env::var("VOLUND_LOOK") else { return };
    let face = Face::standard(&SAMPLE);
    let values = defaults(&SAMPLE);
    for (name, theme) in [("light", LIGHT), ("dark", DARK)] {
        for zoom in [1.0_f32, 2.0] {
            let (w, h) = ((face.width * zoom) as usize, (face.height * zoom) as usize);
            let mut canvas = Canvas::new(w, h, theme.ground);
            show(&mut canvas, &face, &theme, zoom, &values);
            let mut picture = blank(w, h);
            let start = std::time::Instant::now();
            let count = paint(&mut canvas, &mut picture);
            println!("{name} {zoom} 倍 {w}×{h} {count} 枚 {:.0} µs", start.elapsed().as_secs_f64() * 1.0e6);
            let mut data = format!("P6 {w} {h} 255\n").into_bytes();
            data.extend(picture.pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
            std::fs::write(format!("{folder}/{name}-{zoom}.ppm"), data).unwrap();
        }
    }
}

/// 速さを見るとき用。つまみを 1 つ動かして、変わった所を塗り直すまで
#[test]
#[ignore = "速さを測る"]
fn 画面_動かす速さ() {
    let face = Face::standard(&SAMPLE);
    for zoom in [1.0_f32, 2.0] {
        for (name, i, by) in [("つまみ＋数字", 3, 0.004), ("つまみ＋数字を大きく", 3, 0.13), ("選ぶ", 5, 1.0), ("切り替え", 7, 1.0)] {
            let (mut canvas, w, h) = canvas(&face, &LIGHT, zoom);
            let (mut picture, mut values) = (blank(w, h), defaults(&SAMPLE));
            show(&mut canvas, &face, &LIGHT, zoom, &values);
            let group = 1 + face.parts.iter().position(|part| part.param == i).unwrap();
            paint(&mut canvas, &mut picture);
            let (mut times, mut tiles) = (Vec::new(), 0);
            for _ in 0..4000 {
                values[i] = (values[i] + by) % if by == 1.0 { 2.0 } else { 1.0 };
                let start = std::time::Instant::now();
                canvas.show(group, face.shapes(group, &LIGHT, zoom, &values));
                tiles += paint(&mut canvas, &mut picture);
                times.push(start.elapsed().as_secs_f64() * 1.0e6);
            }
            times.sort_by(f64::total_cmp);
            println!("{zoom} 倍 {name}：まん中 {:.1} µs、99 % {:.1} µs、{} 枚", times[2000], times[3960], tiles / 4000);
        }
    }
}
