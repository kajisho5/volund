//! R: the checks of real-time safety

use super::bench::{Bench, Curve, Random, play, play_in};
use super::buttons::press;
use super::check::{Items, Verdict, failed, passed, skipped};
use super::plugin::{Done, Transport};
use crate::text::{count, pick, say};
use super::watch::{heap, heap_is_watched};
use std::rc::Rc;

pub const ITEMS: Items = &[("R01", allocations), ("R05", open_and_close)];

// ---- R01 allocations on the audio thread ------------------------------------

fn allocations(b: &Bench) -> Done<Verdict> {
    if !heap_is_watched() {
        return Ok(skipped(say!("この OS では、まだ確保を数えられない", "Allocations cannot be counted on this OS yet")));
    }
    for s in b.settings(2) {
        let mut p = b.ready_for(&s.values, 512, false)?;
        let before = heap();
        let mut place = None; // what was going on when the number first grew
        let mut during = |ja, en| {
            let now = heap();
            if (now.taken, now.freed) != (before.taken, before.freed) {
                place.get_or_insert(pick(ja, en));
            }
        };
        let mut take = b.take(b.noise(0.5, 1));
        play_in(&mut *p, &take, &[512, 64, 1, 0, 480])?;
        during("ふつうの再生", "plain playback");

        take.curves = b.moves(&mut Random::new(5), &s.values, take.input.frames())?;
        play_in(&mut *p, &take, &[512, 100])?;
        during("つまみを動かしたとき", "moving the parameters");

        let restarting = (0..b.params.len()).filter(|i| b.restarts[*i]);
        take.curves.extend(restarting.map(|i| Curve::new(i, [(0, 0.0), (1, 1.0), (40, 1.0), (41, 0.0)])));
        play(&mut *p, &take)?;
        during("作り直しが要るつまみを動かしたとき", "moving a parameter that needs a restart");
        take.curves.clear();

        if p.face().inspector.is_some() {
            for i in 0..b.options.actions.len() {
                press(&*p, i);
                play(&mut *p, &take)?;
            }
        }
        during("ボタンを押したとき", "pressing a button");

        play(&mut *p, &b.take(b.silence(1.0)))?;
        play(&mut *p, &take)?;
        during("無音と、音が戻ったとき", "silence and the return of sound");

        take.transport = Rc::new(|at| Transport {
            playing: at % 8192 == 0,
            sample: at / 3,
            tempo: (at % 2000) as f64,
            beat: at as f64,
            bar: -1.0,
            numerator: 3,
            denominator: 0,
        });
        for x in &mut take.input.channels {
            (x[1000], x[3000]) = (f32::NAN, 3.4e38);
        }
        play_in(&mut *p, &take, &[4096])?;
        during("異常な入力とテンポ、長いブロック", "broken input, odd transport and long blocks");

        if let Some(data) = p.save()
            && p.load(&data, 4096)
        {
            play(&mut *p, &b.take(b.noise(0.1, 2)))?;
        }
        during("読み込みのあと", "after loading a state");

        p.reset();
        p.stop();
        during("reset() と停止", "reset() and stopping");

        let after = heap();
        let (taken, freed) = ((after.taken - before.taken) as f64, (after.freed - before.freed) as f64);
        if taken + freed > b.limit(0.0) {
            let (title, place) = (say!("音声スレッドでメモリを確保した", "Memory was allocated on the audio thread"), place.unwrap_or_default());
            let found = say!("確保 {} 回、解放 {} 回（最初は{}、{}）", "{} allocations, {} frees (first during {}, {})", count(taken), count(freed), place, s.name);
            return Ok(failed(title, found, say!("{} 回", "{} times", b.limit(0.0))));
        }
    }
    Ok(passed(say!("0 回", "0 times")))
}

// ---- R05 opening and closing ------------------------------------------------

/// How much space this process takes up. 0 on a system where this is not known
fn mapped_bytes() -> i64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let size = status.lines().find_map(|line| line.strip_prefix("VmSize:")?.trim().strip_suffix(" kB")?.parse::<i64>().ok());
    size.unwrap_or(0) * 1024
}

fn open_and_close(b: &Bench) -> Done<Verdict> {
    const TIMES: usize = 100;
    const EVERY: usize = 10;
    const FIRST: usize = 50; // at first, what the system sets aside to use again grows
    if !heap_is_watched() {
        return Ok(skipped(say!("この OS では、まだ使用量を測れない", "Memory use cannot be measured on this OS yet")));
    }
    let settings = b.settings(3);
    let (mut heaps, mut maps) = (Vec::with_capacity(TIMES), Vec::with_capacity(TIMES));
    for i in 1..=TIMES {
        {
            let mut p = b.ready(&settings[i % settings.len()].values)?;
            play(&mut *p, &b.take(b.noise(0.05, 1)))?;
            if let Some(data) = p.save() {
                p.load(&data, 4096);
            }
            play(&mut *p, &b.take(b.noise(0.01, 1)))?;
        }
        if i >= FIRST && i % EVERY == 0 {
            heaps.push(heap().live);
            maps.push(mapped_bytes());
        }
    }
    let growth = |sizes: &[i64]| (sizes[sizes.len() - 1] - sizes[0]) as f64;
    for sizes in [&heaps, &maps] {
        let each = growth(sizes) / (TIMES - FIRST) as f64;
        if sizes.is_sorted_by(|a, b| a < b) && each > b.limit(0.0) {
            let title = say!("開け閉めのたびに、使うメモリが増える", "Memory use grows each time the product is opened");
            let expected = if b.is_relaxed() {
                say!("1 回につき {} バイトまで", "at most {} bytes each time", b.limit(0.0))
            } else {
                say!("増え続けない", "no continued growth")
            };
            return Ok(failed(title, say!("1 回につき約 {} バイト", "about {} bytes each time", count(each)), expected));
        }
    }
    Ok(passed(say!("50 回目から 100 回目で {} バイト増えた", "{} bytes more from the 50th to the 100th time", count(growth(&heaps)))))
}
