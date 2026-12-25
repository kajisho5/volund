//! S19: the buttons in the window (docs/spec.md 5.5). Whichever is pressed, whenever and however often: does nothing break, is the sound the same, and does the product read them?

use super::bench::{Bench, Sound, play_in};
use super::check::{Items, Verdict, dbfs, difference, failed, gap_text, is_quiet, not_finite, passed, quiet_text, skipped};
use super::plugin::{Done, Plugin};
use super::replay::inspector;
use crate::text::say;

pub const ITEMS: Items = &[("S19", buttons)];

/// Presses it the same way as pressing it in the window. It reaches the product at the start of the next cell
pub fn press(p: &dyn Plugin, button: usize) {
    let it = inspector(p);
    // SAFETY: this is passed, as the interface asks
    unsafe { (it.press)(it.this, button as i32) };
}
/// Has the product asked about this button even once so far?
fn is_heeded(p: &dyn Plugin, button: usize) -> bool {
    let it = inspector(p);
    // SAFETY: the same
    unsafe { (it.heeded)(it.this) >> button & 1 != 0 }
}

fn buttons(b: &Bench) -> Done<Verdict> {
    let names = &b.options.actions;
    if names.is_empty() || b.create()?.face().inspector.is_none() {
        return Ok(skipped(say!("この製品には、ボタンがない", "This product has no buttons")));
    }
    // one at a time, all at once, the same one 3 times in a row, and all of them once more during a rest
    let all: Vec<usize> = (0..names.len()).collect();
    let mut order: Vec<Vec<usize>> = all.iter().map(|i| vec![*i]).collect();
    order.extend([all.clone(), vec![0; 3], vec![names.len() - 1; 3]]);
    let (step, mut input) = (b.samples(0.12) + 5, b.noise(0.12 * (order.len() + 1) as f64, 1));
    let rest = input.frames() + b.samples(0.2);
    input.add(&b.silence(0.3));
    input.add(&b.noise(0.3, 2));
    let mut presses: Vec<(usize, Vec<usize>)> = order.into_iter().enumerate().map(|(i, these)| (step * i + step / 2, these)).collect();
    presses.push((rest, all));

    let (mut top, mut heeded) = (0.0_f64, vec![false; names.len()]);
    for s in b.settings(2) {
        let take = b.take(input.clone());
        let mut runs: Vec<(usize, Sound)> = Vec::new();
        for length in [7, 480, 4096] {
            let mut p = b.ready(&s.values)?;
            let (mut now, mut from) = (Sound::silence(b.channels, 0), 0);
            for (at, these) in &presses {
                now.add(&play_in(&mut *p, &take.part(from..*at), &[length])?);
                these.iter().for_each(|i| press(&*p, *i));
                from = *at;
            }
            now.add(&play_in(&mut *p, &take.part(from..take.input.frames()), &[length])?);
            heeded.iter_mut().enumerate().for_each(|(i, heeded)| *heeded |= is_heeded(&*p, i));
            if let Some(at) = (0..now.frames()).find(|i| now.channels.iter().any(|x| !x[*i].is_finite())) {
                return Ok(not_finite(&say!("ボタンを押したあと（{}、{:.3} 秒の所）", "after pressing a button ({}, at {:.3} s)", s.name, b.seconds(at))));
            }
            for (old, before) in &runs {
                let gap = difference(before, &now);
                top = top.max(gap.level);
                if !is_quiet(b, gap) {
                    let title = say!("ボタンを押したあとの音が、ブロックの長さで変わる", "The sound after pressing a button depends on the block length");
                    let place = say!("{old} と {length} サンプル、{}", "{old} and {length} samples, {}", s.name);
                    return Ok(failed(title, gap_text(b, gap, &place), quiet_text(b)));
                }
            }
            runs.push((length, now));
        }
    }
    let unread: Vec<&str> = names.iter().zip(&heeded).filter(|(_, heeded)| !**heeded).map(|(name, _)| name.as_str()).collect();
    if !unread.is_empty() {
        let title = say!("押しても何も起きないボタンがある", "A button does nothing");
        return Ok(failed(title, unread.join(", "), say!("control() で cx.pressed() を呼んで、押されたかを聞く", "control() asks cx.pressed() about it")));
    }
    Ok(passed(dbfs(top)))
}
