//! S20: what a finger does to a single note (docs/spec.md 5.6). Does the product that asks for it do anything with it?

use super::bench::{Bench, play_in};
use super::check::{Items, Verdict, difference, failed, not_finite, passed, skipped};
use super::plugin::{Done, Finger, Key};
use crate::text::{pick, say};

pub const ITEMS: Items = &[("S20", fingers)];

fn fingers(b: &Bench) -> Done<Verdict> {
    if !b.options.mpe {
        return Ok(skipped(say!("この製品は、1 音ごとの動きを受け取らない（audio.mpe）", "This product does not receive the movements of each finger (audio.mpe)")));
    }
    let all = [(Finger::Bend, 7.0, say!("高さ", "the pitch")), (Finger::Press, 1.0, say!("押す強さ", "the pressure")), (Finger::Slide, 1.0, say!("すべらせ", "the slide"))];
    let mut heard = [false; 3];
    for s in b.settings(2) {
        // one key that is held, and moved on the way
        let play = |moves: &[Key]| {
            let mut take = b.take(b.silence(0.6));
            take.keys = vec![Key::press(b.samples(0.02) + 3, 60, 0.8)];
            take.keys.extend(moves);
            take.keys.push(Key::release(b.samples(0.5), 60));
            play_in(&mut *b.ready(&s.values)?, &take, &[480])
        };
        let still = play(&[])?;
        for (heard, (finger, far, name)) in heard.iter_mut().zip(&all) {
            let moved = play(&[Key { time: b.samples(0.2), key: 60, force: *far, finger: Some(*finger) }])?;
            if let Some(at) = (0..moved.frames()).find(|i| moved.channels.iter().any(|x| !x[*i].is_finite())) {
                return Ok(not_finite(&say!("{name}を動かしたあと（{}、{:.3} 秒の所）", "after moving {name} ({}, at {:.3} s)", s.name, b.seconds(at))));
            }
            *heard |= difference(&still, &moved).level > 0.0;
        }
    }
    let of = |wanted: bool| all.iter().zip(heard).filter(|x| x.1 == wanted).map(|x| x.0.2.as_str()).collect::<Vec<_>>().join(pick("・", ", "));
    if !heard[0] {
        let title = say!("音を曲げても、高さが変わらない", "Bending a single note changes nothing");
        let expected = say!("touch() か Voice::touch() で touch.bend を読み、cx.bend() に足す", "touch() or Voice::touch() reads touch.bend and adds it to cx.bend()");
        return Ok(failed(title, say!("効かない：{}", "without effect: {}", of(false)), expected));
    }
    Ok(passed(if heard == [true; 3] { of(true) } else { say!("{}（使っていない：{}）", "{} (not used: {})", of(true), of(false)) }))
}
