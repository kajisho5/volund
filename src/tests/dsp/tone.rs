//! Parts that split sound by frequency

use super::*;

/// The gain at `hz` when a sound of only 1 sample is passed through (dB)
fn gain_at(y: &[f32], hz: f64) -> f64 {
    let (re, im) = y.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, y)| {
        let (sin, cos) = (2.0 * PI * (hz / FS * i as f64).fract()).sin_cos();
        (re + f64::from(*y) * cos, im - f64::from(*y) * sin)
    });
    db(re.hypot(im))
}
fn click(count: usize, mut next: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..count).map(|i| next(if i == 0 { 1.0 } else { 0.0 })).collect()
}
fn near(a: f64, b: f64, by: f64, what: &str) {
    assert!((a - b).abs() <= by, "{what}: {a:.4} (should be {b:.4})");
}

type Set = fn(&mut Filter);

#[test]
fn filter_shapes_are_as_named_and_agree_with_response() {
    type Case = (&'static str, Set, &'static [(f64, f64, f64)]);
    let shapes: [Case; 9] = [
        ("low pass", |p| p.low_pass(1000.0, 0.707_106_77), &[(20.0, 0.0, 0.01), (1000.0, -3.01, 0.02), (4000.0, -24.6, 0.5)]),
        ("high pass", |p| p.high_pass(1000.0, 0.707_106_77), &[(18000.0, 0.0, 0.01), (1000.0, -3.01, 0.02), (250.0, -24.1, 0.2)]),
        ("band pass", |p| p.band_pass(1000.0, 2.0), &[(1000.0, 0.0, 0.01), (100.0, -26.0, 0.3)]),
        ("notch", |p| p.notch(1000.0, 2.0), &[(20.0, 0.0, 0.01), (18000.0, 0.0, 0.05)]),
        ("all pass", |p| p.all_pass(1000.0, 1.0), &[(100.0, 0.0, 0.001), (1000.0, 0.0, 0.001), (9000.0, 0.0, 0.001)]),
        ("peak", |p| p.bell(1000.0, 1.0, 9.0), &[(20.0, 0.0, 0.02), (1000.0, 9.0, 0.01), (20000.0, 0.0, 0.05)]),
        ("dip", |p| p.bell(1000.0, 1.0, -9.0), &[(20.0, 0.0, 0.02), (1000.0, -9.0, 0.01), (20000.0, 0.0, 0.05)]),
        ("low shelf", |p| p.low_shelf(1000.0, 0.707_106_77, 6.0), &[(20.0, 6.0, 0.01), (1000.0, 3.0, 0.01), (20000.0, 0.0, 0.02)]),
        ("high shelf", |p| p.high_shelf(1000.0, 0.707_106_77, 6.0), &[(20.0, 0.0, 0.01), (1000.0, 3.0, 0.01), (20000.0, 6.0, 0.02)]),
    ];
    for (name, set, wants) in shapes {
        let mut part = Filter::default();
        part.prepare(&setup(FS));
        set(&mut part);
        let y = click(48000, |x| part.next(0, x));
        for (hz, want, by) in wants {
            near(gain_at(&y, *hz), *want, *by, &format!("{name} {hz} Hz"));
        }
        for hz in [30.0, 200.0, 700.0, 1500.0, 6000.0, 15000.0, 22000.0] {
            near(db(part.response(hz as f32).into()), gain_at(&y, hz), 0.01, &format!("{name} response({hz})"));
        }
    }
    let mut part = Filter::default();
    part.prepare(&setup(FS));
    part.tilt(1000.0, 6.0);
    let y = click(48000, |x| part.next(0, x));
    near(gain_at(&y, 1000.0), 0.0, 0.05, "tilt middle");
    near(gain_at(&y, 20.0) + gain_at(&y, 20000.0), 0.0, 0.1, "tilt ends");
}

/// The curve of several filters in a row is the product of what each says, at every rate. This is how the curve of an EQ is drawn
#[test]
fn filter_response_of_a_whole_eq_at_every_rate() {
    let sets: [Set; 3] = [|p| p.low_shelf(120.0, 0.7, 6.0), |p| p.bell(1500.0, 2.0, -9.0), |p| p.high_shelf(8000.0, 0.7, 4.0)];
    for rate in [44100.0, 48000.0, 96000.0] {
        let mut bands: [Filter; 3] = Default::default();
        for (band, set) in bands.iter_mut().zip(sets) {
            band.prepare(&setup(rate));
            set(band);
        }
        let y = click(rate as usize, |x| bands.iter_mut().fold(x, |x, band| band.next(0, x)));
        for hz in [25.0, 120.0, 400.0, 1500.0, 1800.0, 8000.0, 19000.0] {
            let drawn: f32 = bands.iter().map(|band| band.response(hz as f32)).product();
            near(db(drawn.into()), gain_at(&y, hz * FS / rate), 0.01, &format!("{hz} Hz at {rate}")); // gain_at counts in FS
        }
    }
}

/// The sound does not jump when it is moved: every cell, it goes from one end to the other
#[test]
fn filter_does_not_go_wild_when_the_setting_moves_fast() {
    let mut part = Filter::default();
    part.prepare(&setup(FS));
    let x = sine(220.0, FS, 48000);
    let mut most = 0.0_f32;
    for (n, x) in x.as_chunks::<GRID>().0.iter().enumerate() {
        part.low_pass(if n % 2 == 0 { 100.0 } else { 12000.0 }, 0.707);
        x.iter().for_each(|x| most = most.max(part.next(0, *x).abs()));
    }
    assert!(most < 1.6, "{most}");
}

#[test]
fn slope_has_its_corner_at_exactly_3_db_from_6_to_96_db() {
    for step in 1..=16 {
        let slope = 6 * step;
        for high in [false, true] {
            let mut part = Slope::default();
            part.prepare(&setup(FS));
            if high { part.high_pass(400.0, slope) } else { part.low_pass(400.0, slope) }
            let y = click(48000, |x| part.next(0, x));
            near(gain_at(&y, 400.0), -3.01, 0.05, &format!("{slope} dB corner"));
            let [near_by, far] = if high { [200.0, 100.0] } else { [800.0, 1600.0] }.map(|hz| gain_at(&y, hz));
            if slope <= 48 {
                near(near_by - far, f64::from(slope), 0.06 * f64::from(slope) + 0.8, &format!("{slope} dB slope {high}"));
            }
        }
    }
}

fn split<const N: usize>(hz: &[f32]) {
    let mut part = Split::<N>::default();
    part.prepare(&setup(FS));
    part.set(hz);
    let bands: Vec<[f32; N]> = (0..48000).map(|i| part.next(0, if i == 0 { 1.0 } else { 0.0 })).collect();
    let sum: Vec<f32> = bands.iter().map(|x| x.iter().sum()).collect();
    for hz in [20.0, 60.0, 110.0, 230.0, 500.0, 1000.0, 2100.0, 5000.0, 9000.0, 16000.0, 20000.0] {
        near(gain_at(&sum, hz), 0.0, 0.001, &format!("sum of {N} bands, {hz} Hz"));
    }
    // At a split, both bands are at −6 dB
    for (i, hz) in hz.iter().enumerate() {
        for band in [i, i + 1] {
            let y: Vec<f32> = bands.iter().map(|x| x[band]).collect();
            near(gain_at(&y, f64::from(*hz)), -6.02, 0.3, &format!("band {band} of {N}, {hz} Hz"));
        }
    }
}
#[test]
fn split_is_back_at_the_original_level_when_all_are_added() {
    split::<2>(&[800.0]);
    split::<3>(&[150.0, 3000.0]);
    split::<4>(&[100.0, 800.0, 6000.0]);
    split::<5>(&[80.0, 400.0, 2000.0, 9000.0]);
    split::<6>(&[60.0, 240.0, 960.0, 3800.0, 12000.0]);
}

#[test]
fn ladder_cuts_as_4_stages_and_sings_when_turned_all_the_way() {
    let mut part = Ladder::default();
    part.prepare(&setup(FS));
    part.set(1000.0, 0.0);
    let y = click(48000, |x| part.next(0, x * 0.001));
    let [low, far] = [50.0, 8000.0].map(|hz| gain_at(&y, hz));
    assert!(low - far > 60.0, "{low} {far}");
    part.reset();
    part.set(1000.0, 1.0);
    let y = click(96000, |x| part.next(0, x * 0.5));
    let end = &y[48000..];
    let level = rms(end.iter().copied());
    assert!(level > 0.05 && level < 2.0, "{level}");
    // It sounds at the pitch that was set
    let ups = end.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    near(ups as f64, 1000.0, 15.0, "the pitch it sounds at");
}

#[test]
fn quadrature_is_90_degrees_from_20_hz_to_20_khz() {
    let mut part = Quadrature::default();
    for rate in [44100.0, FS, 96000.0, 192000.0] {
        part.prepare(&setup(rate));
        for hz in [20.0, 45.0, 100.0, 1000.0, 5000.0, 12000.0, 20000.0] {
            part.reset();
            let second = rate as usize;
            let (a, b): (Vec<f32>, Vec<f32>) = sine(hz, rate, 2 * second).into_iter().map(|x| part.next(0, x)).unzip();
            let [(la, pa), (lb, pb)] = [a, b].map(|x| tone(&x[second..], hz, rate));
            near(db(la), 0.0, 0.001, "level");
            near(db(lb), 0.0, 0.001, "level");
            near((pb - pa).rem_euclid(360.0), 90.0, 0.3, &format!("at {rate} Hz, the phase of {hz} Hz"));
        }
    }
}

#[test]
fn shift_moves_everything_by_the_same_number_of_hz() {
    for by in [150.0, -150.0] {
        let mut part = Shift::default();
        part.prepare(&setup(FS));
        let mut cx = context(FS);
        let mut y = Vec::new();
        for (n, x) in sine(1000.0, FS, 96000).as_chunks::<GRID>().0.iter().enumerate() {
            at(&mut cx, n as i64);
            part.set(&cx, by);
            y.extend(x.iter().map(|x| part.next(0, *x)));
        }
        let y = &y[48000..];
        near(db(tone(y, 1000.0 + f64::from(by), FS).0), 0.0, 0.01, "the shifted pitch");
        for other in [1000.0, 1000.0 - f64::from(by)] {
            let left = db(tone(y, other, FS).0);
            assert!(left < -52.0, "{by}: {left} dB at {other} Hz");
        }
    }
}
