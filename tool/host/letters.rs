//! S21: the notes that a product sends (docs/spec.md 5.7). Always the same ones at the same times, and each is released

use super::bench::{Bench, Take, play_in};
use super::check::{Items, Verdict, failed, passed, skipped};
use super::plugin::{Done, Letter, Transport};
use crate::text::{pick, say};
use std::rc::Rc;

pub const ITEMS: Items = &[("S21", letters)];

const BLOCKS: [&[usize]; 5] = [&[480], &[1], &[7, 0, 1, 33, 512], &[64], &[4096]];

fn letters(b: &Bench) -> Done<Verdict> {
    if !b.sends {
        return Ok(skipped(say!("この製品は、音符を出さない（audio.midi_out）", "This product does not send notes (audio.midi_out)")));
    }
    let mut most = 0;
    for s in b.settings(3) {
        let mut input = b.noise(1.5, 1);
        input.add(&b.silence(0.5));
        let take = b.take(input);
        let quiet = Take { transport: Rc::new(|sample| Transport { playing: false, sample, ..Transport::default() }), ..b.take(b.silence(0.1)) };
        // what it sends during the song, and then after the host has stopped
        let play = |blocks: &[usize]| {
            let mut p = b.ready(&s.values)?;
            play_in(&mut *p, &take, blocks)?;
            let song = p.take_sent();
            p.reset();
            play_in(&mut *p, &quiet, &[512])?;
            Ok((song, p.take_sent()))
        };
        let (first, after) = play(BLOCKS[0])?;
        if let Some((title, found, expected)) = unpaired(&first, &after) {
            return Ok(failed(title, say!("{}、{found}", "{}, {found}", s.name), expected));
        }
        for (n, blocks) in std::iter::once((0, BLOCKS[0])).chain(BLOCKS.into_iter().enumerate().skip(1)) {
            let (now, _) = play(blocks)?;
            if let Some(at) = apart(&first, &now) {
                let title = if n == 0 { say!("同じ曲をもう一度流すと、出す音符が変わる", "Playing the same song again sends other notes") } else { say!("ブロックの長さで、出す音符が変わる", "The notes sent depend on the block length") };
                let found = say!("{}、ブロック長 {blocks:?}、{:.4} 秒の所から", "{}, block length {blocks:?}, from {:.4} s", s.name, b.seconds(at));
                let expected = say!("時刻まで同じ音符。cx.transport() と b.offset() から決める", "the same notes at the same times. Decide them from cx.transport() and b.offset()");
                return Ok(failed(title, found, expected));
            }
        }
        most = most.max(first.iter().filter(|x| x.force.is_some()).count());
    }
    if most == 0 {
        let found = say!("鍵を押しながら 1.5 秒流しても、1 つも出ない（設定 4 通り）", "none in 1.5 s with keys held (4 settings)");
        return Ok(failed(say!("音符を 1 つも出さない", "It never sends a note"), found, say!("cx.send() か b.send() で出す。出さない製品なら audio.midi_out を消す", "cx.send() or b.send(). A product that sends none does not need audio.midi_out")));
    }
    Ok(passed(say!("{most} 個の音符", "{most} notes")))
}

/// The time from which the two differ
fn apart(a: &[Letter], b: &[Letter]) -> Option<usize> {
    let at = a.iter().zip(b).position(|(a, b)| a != b).or((a.len() != b.len()).then(|| a.len().min(b.len())))?;
    [a, b].iter().filter_map(|x| x.get(at)).map(|x| x.time).min()
}

/// The title, what was found, and what was expected, for a note that is not pressed and released in turns
pub fn unpaired(song: &[Letter], after: &[Letter]) -> Option<(String, String, String)> {
    let mut ringing: Vec<(usize, Letter)> = Vec::new();
    let turns = || say!("押す、離す、の順に 1 回ずつ", "pressed and released in turns");
    for (n, x) in song.iter().chain(after).enumerate() {
        let what = say!("鍵 {}（チャンネル {}）、{} サンプル目", "key {} (channel {}), at sample {}", x.key, x.channel + 1, x.time);
        if !x.fits {
            return Some((say!("ブロックの外の時刻か、時刻の順でない音符を出した", "A note was sent outside the block, or out of order"), what, say!("ブロックの中の時刻を、早い順に", "times within the block, the earliest first")));
        }
        let there = ringing.iter().position(|(_, y)| (y.channel, y.key) == (x.channel, x.key));
        match (x.force, there) {
            (Some(_), Some(_)) => return Some((say!("鳴っている鍵を、もう一度押した", "A key that still rings was pressed again"), what, turns())),
            (None, None) => return Some((say!("押していない鍵を離した", "A key that was not pressed was released"), what, turns())),
            (Some(_), None) => ringing.push((n, *x)),
            (None, Some(at)) => _ = ringing.remove(at),
        }
    }
    ringing.retain(|(n, _)| *n < song.len()); // what a product begins after the host has stopped is not left over from the song
    let (_, left) = ringing.first()?;
    let found = say!("{} 個。1 つめは鍵 {}（チャンネル {}）", "{} of them. The first is key {} (channel {})", ringing.len(), left.key, left.channel + 1);
    Some((pick("ホストが止まっても、鳴ったままの音符がある", "Notes go on ringing after the host has stopped").into(), found, say!("全部を離す", "all of them released")))
}
