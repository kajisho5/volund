//! P: the checks of parameters and of saving

use super::bench::{Bench, Curve, Random, Setting, Values, decibels, play};
use super::buttons::press;
use super::check::{Items, Verdict, dbfs, dbfs_to, difference, failed, is_quiet, passed, quiet_text};
use super::plugin::{Done, Plugin};
use crate::text::{count, say};

pub const ITEMS: Items = &[("P01", extremes), ("P02", round_trip), ("P03", broken_state), ("P06", texts)];

fn read(p: &dyn Plugin) -> Values {
    (0..p.face().params.len()).map(|i| p.value(i)).collect()
}
/// The first knob that differs. None if all are the same
fn first_changed(a: &[f64], b: &[f64]) -> Option<usize> {
    a.iter().zip(b).position(|(a, b)| (a - b).is_nan() || (a - b).abs() > 1e-9)
}
/// The value of step `k` of a knob with steps
fn mark(k: usize, steps: usize) -> f64 {
    k as f64 / (steps - 1).max(1) as f64
}

// ---- P01 values at the ends and random settings -----------------------------

fn extremes(b: &Bench) -> Done<Verdict> {
    let limit = b.limit(24.0);
    let mut cases = b.settings(20);
    let start = cases[0].values.clone();
    let mut p = b.ready(&start)?;
    let (mut low, mut high) = (start.clone(), start.clone());
    for (i, param) in b.params.iter().enumerate().filter(|(_, param)| !param.read_only && !param.bypass) {
        (low[i], high[i]) = (0.0, 1.0);
        let marks = if param.steps > 0 { param.steps } else { 2 };
        for value in (0..marks).map(|k| mark(k, marks)) {
            let mut values = start.clone();
            values[i] = value;
            cases.push(Setting { name: format!("{} = {}", param.name, p.text(i, value)), values });
        }
    }
    cases.push(Setting { name: say!("全部が最小", "everything at its minimum"), values: low });
    cases.push(Setting { name: say!("全部が最大", "everything at its maximum"), values: high });

    let (mut now, mut top) = (&start, 0.0_f64);
    for s in &cases {
        let mut take = b.take(b.noise(0.3, 1));
        let changed = || (0..now.len()).filter(|i| now[*i] != s.values[*i]);
        if changed().any(|i| b.restarts[i] || !b.params[i].automate) {
            p.stop();
            p.set(&s.values);
            b.start(&mut *p, b.rate(), 4096, false)?;
        } else {
            take.curves = changed().map(|i| Curve::new(i, [(0, now[i]), (1, s.values[i])])).collect();
        }
        now = &s.values;
        let level = f64::from(play(&mut *p, &take)?.top());
        top = top.max(level);
        let is_hidden = p.take_complaint();
        // Output in the frame goes up to +24 dB, so many products output exactly +24 dBFS. Compared at 1/1000 dB, so that rounding in the computation does not make them fail
        if (decibels(level) * 1000.0).round() / 1000.0 <= limit && !is_hidden {
            continue;
        }
        let title = if level.is_finite() && !is_hidden {
            say!("音が大きすぎる", "The output is too loud")
        } else {
            say!("有限でない値を出した", "The output is not finite")
        };
        let found = if is_hidden {
            say!("壊れた値を出し、枠が無音にした（{}）", "a broken value, muted by the frame ({})", s.name)
        } else {
            say!("{}（{}、入力は平均 -20 dBFS の雑音）", "{} ({}, with noise at -20 dBFS)", dbfs_to(level, 3), s.name)
        };
        return Ok(failed(title, found, say!("有限の値で、{limit:+} dBFS まで", "finite values up to {limit:+} dBFS")));
    }
    Ok(passed(say!("{} 通りで、最大 {}", "{} settings, at most {}", cases.len(), dbfs(top))))
}

// ---- P02 saving and loading -------------------------------------------------

fn round_trip(b: &Bench) -> Done<Verdict> {
    let settings = b.settings(3);
    let mut top = 0.0_f64;
    for s in &settings {
        let mut original = b.ready(&s.values)?;
        let Some(data) = original.save() else { return Ok(cannot_save(&s.name)) };
        let wanted = read(&*original);

        let mut fresh = b.create()?; // when a project is opened
        let mut playing = b.ready(&settings[0].values)?; // when it is loaded while playing
        play(&mut *playing, &b.take(b.noise(0.1, 2)))?;
        let places = [say!("新しく作って読み込み", "loaded into a new instance"), say!("鳴らしながら読み込み", "loaded while playing")];
        for (p, place) in [&mut fresh, &mut playing].into_iter().zip(places) {
            if !p.load(&data, 7) {
                return Ok(cannot_load(&s.name));
            }
            let got = read(&**p);
            let Some(i) = first_changed(&wanted, &got) else { continue };
            let text = |value| say!("{}（つまみの位置 {:.12}）", "{} (knob position {:.12})", original.text(i, value), value);
            let title = say!("読み込んだ値が、保存した値と違う", "The loaded value differs from the saved value");
            let found = say!("{}：{}（{}、{}）", "{}: {} ({}, {})", b.params[i].name, text(got[i]), place, s.name);
            return Ok(failed(title, found, text(wanted[i])));
        }
        b.start(&mut *fresh, b.rate(), 4096, false)?;
        let take = b.take(b.noise(0.5, 1));
        let gap = difference(&play(&mut *original, &take)?, &play(&mut *fresh, &take)?);
        top = top.max(gap.level);
        if !is_quiet(b, gap) {
            let title = say!("読み込んだあとの音が違う", "The sound after loading is different");
            return Ok(failed(title, say!("差 {}（{}）", "difference {} ({})", dbfs(gap.level), s.name), quiet_text(b)));
        }
    }
    // the last button may put everything back, so each of them is saved right after it did its work
    for button in (0..b.options.actions.len()).filter(|_| b.options.saves) {
        for s in &settings {
            let (level, trouble) = learned(b, button, s, &settings[0])?;
            if let Some(trouble) = trouble {
                return Ok(trouble);
            }
            top = top.max(level);
        }
    }
    Ok(passed(say!("音の差 {}", "sound difference {}", dbfs(top))))
}
/// What the product keeps itself ([[saved]]) comes back too, and it is heard the same way whether the product has just learned it with that button or read it from a project
fn learned(b: &Bench, button: usize, s: &Setting, other: &Setting) -> Done<(f64, Option<Verdict>)> {
    let mut original = b.ready(&s.values)?;
    let listen = b.take(b.noise(0.3, 3));
    play(&mut *original, &listen)?;
    press(&*original, button);
    play(&mut *original, &listen)?;
    let Some(data) = original.save() else { return Ok((0.0, Some(cannot_save(&s.name)))) };
    let mut fresh = b.create()?;
    let mut playing = b.ready(&other.values)?;
    play(&mut *playing, &listen)?;
    if !fresh.load(&data, 7) || !playing.load(&data, 7) {
        return Ok((0.0, Some(cannot_load(&s.name))));
    }
    b.start(&mut *fresh, b.rate(), 4096, false)?;
    let take = b.take(b.noise(0.5, 1));
    original.reset();
    let sound = play(&mut *original, &take)?;
    let mut top = 0.0_f64;
    let restarts = (0..b.restarts.len()).any(|i| b.restarts[i] && s.values[i] != other.values[i]);
    let places = [(&mut fresh, true, say!("新しく作って読み込み", "loaded into a new instance")), (&mut playing, !restarts, say!("鳴らしながら読み込み", "loaded while playing"))];
    for (p, _, place) in places.into_iter().filter(|(_, comparable, _)| *comparable) {
        p.reset();
        let gap = difference(&sound, &play(&mut **p, &take)?);
        top = top.max(gap.level);
        if !is_quiet(b, gap) {
            let title = say!("製品が覚えた値（[[saved]]）を読み込んだあとの音が違う", "The sound after loading what the product has kept ([[saved]]) is different");
            let name = &b.options.actions[button];
            let found = say!("差 {}（{name} を押したあと、{}、{}）", "difference {} (after pressing {name}, {}, {})", dbfs(gap.level), place, s.name);
            return Ok((top, Some(failed(title, found, quiet_text(b)))));
        }
    }
    Ok((top, None))
}
fn cannot_save(found: &str) -> Verdict {
    failed(say!("保存できない", "The state cannot be saved"), found, say!("保存できる", "a saved state"))
}
fn cannot_load(found: &str) -> Verdict {
    failed(say!("保存したものを読み込めない", "The saved state cannot be loaded"), found, say!("読み込める", "a loaded state"))
}

// ---- P03 broken saved data --------------------------------------------------

fn broken_state(b: &Bench) -> Done<Verdict> {
    // makes the current settings, the saved settings and the default settings as different as possible, so that it always shows if something was loaded
    let initial = b.settings(0).remove(0).values;
    let (mut before, mut after) = (initial.clone(), initial.clone());
    for (i, param) in b.params.iter().enumerate().filter(|(_, param)| !param.read_only) {
        let step = if param.steps > 1 { 1.0 / (param.steps - 1) as f64 } else { 0.3 };
        before[i] = if initial[i] < 0.5 { initial[i] + step } else { initial[i] - step };
        after[i] = if before[i] < 0.5 { 1.0 } else { 0.0 };
    }
    let mut writer = b.create()?;
    writer.set(&after);
    let Some(good) = writer.save() else { return Ok(cannot_save("-")) };
    let mut reader = b.create()?;
    if !reader.load(&good, 4096) {
        return Ok(cannot_load("-"));
    }
    let after = read(&*reader);

    let mut p = b.create()?;
    p.set(&before);
    let before = read(&*p);
    let (mut tried, mut harmless) = (0, 0);
    // if the settings have changed, the result that says so
    let mut test = |name: String, data: &[u8]| {
        let loaded = p.load(data, 4096);
        let now = read(&*p);
        tried += 1;
        let i = first_changed(&before, &now)?;
        if loaded && first_changed(&after, &now).is_none() {
            // the broken place had nothing to do with the contents, and the saved settings came back as they were
            harmless += 1;
            p.set(&before);
            return None;
        }
        let title = say!("壊れた保存を読んで、設定が変わった", "A broken state changed the settings");
        let found = say!("{}：{} → {}（{name}）", "{}: {} -> {} ({name})", b.params[i].name, p.text(i, before[i]), p.text(i, now[i]));
        Some(failed(title, found, say!("設定が変わらない", "unchanged settings")))
    };

    // tries every byte of small saved data. The larger it is, the longer reading takes, so except at the start some places are skipped
    let head = ((1 << 27) / good.len().max(1)).clamp(50, 2500);
    let mut at = 0;
    while at < good.len() {
        let place = count(at as f64);
        if let Some(bad) = test(say!("{place} バイト目で切れた", "cut at byte {place}"), &good[..at]) {
            return Ok(bad);
        }
        for flip in [0x01, 0x80, 0xFF] {
            let mut data = good.clone();
            data[at] ^= flip;
            if let Some(bad) = test(say!("{place} バイト目が壊れた", "broken byte {place}"), &data) {
                return Ok(bad);
            }
        }
        at += if at < head { 1 } else { 1 + good.len() / head };
    }
    let mut r = Random::new(3);
    for size in [1, 12, 100, 4096, 100_000] {
        for kept in [0, 12, 24] {
            // nonsense, with only the start correct
            let mut data: Vec<u8> = (0..size).map(|_| r.below(256) as u8).collect();
            let kept = good.len().min(size).min(kept);
            data[..kept].copy_from_slice(&good[..kept]);
            if let Some(bad) = test(say!("でたらめな {size} バイト", "{size} random bytes"), &data) {
                return Ok(bad);
            }
        }
    }

    b.start(&mut *p, b.rate(), 4096, false)?;
    if !play(&mut *p, &b.take(b.noise(0.1, 1)))?.top().is_finite() {
        let title = say!("壊れた保存のあと、有限でない値を出した", "The output is not finite after a broken state");
        return Ok(failed(title, "-", say!("有限の値", "finite values")));
    }
    let measured = say!(
        "{tried} 通り。うち {harmless} 通りは、壊れていても保存した設定がそのまま戻った",
        "{tried} states; {harmless} of them still gave exactly the saved settings"
    );
    Ok(passed(measured))
}

// ---- P06 values and texts ---------------------------------------------------

fn texts(b: &Bench) -> Done<Verdict> {
    let p = b.create()?;
    let mut tried = 0;
    for (i, param) in b.params.iter().enumerate() {
        let mut values = vec![param.initial, 0.0, 1.0];
        values.extend((0..param.steps).map(|k| mark(k, param.steps)));
        let mut r = Random::new(i as u64);
        values.extend((0..if param.steps == 0 { 300 } else { 0 }).map(|_| r.unit()));
        for value in values {
            let first = p.text(i, value);
            let back = if first.is_empty() { None } else { p.parse(i, &first) };
            let second = back.map_or_else(|| say!("値に戻せない", "cannot be read back"), |back| p.text(i, back));
            tried += 1;
            if back.is_none() || first != second {
                let title = say!("値を文字にして、値に戻すと、表示が変わる", "The text changes after a round trip");
                return Ok(failed(title, format!("{}: {first} → {second}", param.name), first));
            }
        }
    }
    Ok(passed(say!("{} 通り", "{} values", count(f64::from(tried)))))
}
