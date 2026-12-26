//! S22: the outputs beyond the main one ([[output]])

use super::bench::{Bench, Sound, play};
use super::check::{Items, Verdict, dbfs, difference, failed, gap_text, is_quiet, not_finite, passed, quiet_text, skipped};
use super::plugin::{Done, Key};
use crate::text::{pick, say};

pub const ITEMS: Items = &[("S22", every_output)];

const SETTINGS: u64 = 8;
const EACH: f64 = 0.02; // how long each key is held (in seconds)

/// Is every output heard with some setting? And when the host does not use them, is what they give in the main one?
fn every_output(b: &Bench) -> Done<Verdict> {
    if b.others == 0 {
        return Ok(skipped(pick("この製品の出力は 1 つだけ", "This product has only one output")));
    }
    let together = b.joined();
    let mut take = b.take(b.noise(if b.notes { 128.0 * EACH } else { 1.0 }, 1));
    if b.notes {
        // which key goes to which output is up to the product, so all of them, one after the other
        let at = |key: u8| b.samples(f64::from(key) * EACH);
        take.keys = (0..128).flat_map(|key| [Key::press(at(key), key, 0.8), Key::release(at(key + 1) - 1, key)]).collect();
    }
    let (mut heard, mut top) = (vec![false; b.others], 0.0_f64);
    for mut s in b.settings(SETTINGS) {
        // the common frame as it is at first, but all of the wet sound: Mix and the like work on the main output alone
        for i in (0..s.values.len()).filter(|i| b.framed[*i]) {
            s.values[i] = if b.mix == Some(i) { 1.0 } else { b.params[i].initial };
        }
        let apart = play(&mut *b.ready(&s.values)?, &take)?;
        let whole = play(&mut *together.ready(&s.values)?, &take)?;
        if !apart.top().is_finite() || !whole.top().is_finite() {
            return Ok(not_finite(&s.name));
        }
        let mut sum = Sound { channels: apart.channels[..b.channels].to_vec() };
        for (heard, other) in heard.iter_mut().zip(apart.channels[b.channels..].chunks(b.channels)) {
            for (sum, x) in sum.channels.iter_mut().zip(other) {
                *heard |= x.iter().any(|x| *x != 0.0);
                sum.iter_mut().zip(x).for_each(|(sum, x)| *sum += x);
            }
        }
        let gap = difference(&sum, &whole);
        top = top.max(gap.level);
        if !is_quiet(b, gap) {
            let title = say!("ホストが使っていない出力の音が、本線に来ない", "What goes to an output the host does not use is not in the main one");
            return Ok(failed(title, gap_text(b, gap, &s.name), quiet_text(b)));
        }
    }
    let silent: Vec<&str> = b.names.iter().zip(&heard).filter(|(_, heard)| !**heard).map(|(name, _)| name.as_str()).collect();
    if !silent.is_empty() {
        let found = say!("{} が、{} 通りの設定でずっと無音", "{} stayed silent with {} settings", silent.join(pick("・", ", ")), 1 + SETTINGS);
        let title = say!("一度も鳴らない出力がある", "An output never sounds");
        return Ok(Verdict {
            why: say!("process() で b.output_to() か b.put_to() に書いていない", "process() does not write to it with b.output_to() or b.put_to()"),
            ..failed(title, found, say!("どの出力も、どれかの設定で鳴る", "every output sounds with some setting"))
        });
    }
    Ok(passed(say!("{} 個の出力。まとめたときの差 {}", "{} outputs, difference when they are together {}", b.others, dbfs(top))))
}
