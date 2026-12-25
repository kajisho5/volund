//! 高い細かさで計算する部品

use super::shape::{dirt, on_grid};
use super::*;

fn part(rate: f64, times: usize, live: bool) -> Oversample {
    let mut part = Oversample::default();
    part.prepare(&Setup { live, ..setup(rate) }, times);
    part
}

#[test]
fn oversample_は_20_キロヘルツ_まで変えず_遅延は答えたとおり() {
    for rate in [44100.0, 48000.0, 96000.0] {
        for times in [1, 2, 4, 8] {
            for live in [false, true] {
                let mut part = part(rate, times, live);
                let late = part.latency();
                assert_eq!(late == 0, live || times == 1);
                let mut worst = (0.0_f64, 0.0_f64);
                for hz in [50.0, 1000.0, 7000.0, 15000.0, 19000.0, 20000.0] {
                    part.reset();
                    let x = sine(hz, rate, 24000);
                    let y: Vec<f32> = x.iter().map(|x| part.next(0, *x, |v| v)).collect();
                    let (level, turn) = tone(&y[9600..], hz, rate);
                    let (_, was) = tone(&x[9600 - late..24000 - late], hz, rate);
                    let slip = (turn - was + 180.0).rem_euclid(360.0) - 180.0;
                    worst.0 = worst.0.max(db(level).abs());
                    if !live {
                        worst.1 = worst.1.max(slip.abs());
                    }
                }
                println!("{rate} Hz {times} 倍 {}：遅延 {late}、大きさのずれ {:.4} dB、向きのずれ {:.4} 度", if live { "すぐ" } else { "ふつう" }, worst.0, worst.1);
                assert!(worst.0 < 0.01 && worst.1 < 0.02, "{rate} {times} {live} {worst:?}");
            }
        }
    }
}

#[test]
fn oversample_は_折り返しを減らす() {
    const N: usize = 16384;
    for rate in [44100.0, 48000.0] {
        for live in [false, true] {
            let mut before = 0.0;
            for times in [1, 2, 4, 8] {
                let mut part = part(rate, times, live);
                // 4 倍の細かさの中に、そのまま収まる曲げ方（3 次）と、収まらない曲げ方
                let high = on_grid(10000.0, rate, N);
                let x = sine(high, rate, 2 * N);
                let cube: Vec<f32> = x.iter().map(|x| part.next(0, *x, |v| v - v * v * v / 3.0)).collect();
                part.reset();
                let hz = on_grid(1244.5, rate, N);
                let clip: Vec<f32> = sine(hz, rate, 2 * N).iter().map(|x| part.next(0, 4.0 * x, |v| v.clamp(-1.0, 1.0))).collect();
                let clip = dirt(&clip[N..], hz, rate, 20000.0);
                let cube = dirt(&cube[N..], high, rate, 20000.0);
                println!("{rate} Hz {times} 倍 {}：3 次 {cube:.1} dB、頭打ち {clip:.1} dB", if live { "すぐ" } else { "ふつう" });
                if times > 1 {
                    assert!(cube < -90.0, "{times} {cube}");
                    assert!(clip < before - 3.0, "{times} {clip} {before}");
                }
                before = clip;
            }
        }
    }
}
