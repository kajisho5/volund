//! U02 and U04: checks what is drawn in the window without looking at the image, by the numbers of places and texts (docs/spec.md, chapter 15)

use super::bench::Bench;
use super::check::{Items, Verdict, failed, passed, skipped};
use super::plugin::{Done, Plugin};
use super::replay::inspector;
use crate::text::say;
use std::ffi::{CStr, c_int};
use std::ptr::null_mut;
use volund::glue::abi::{KINDS, Look, Place, Word};
use volund::glue::unexpected_letter;

pub const ITEMS: Items = &[("U02", reach), ("U04", reading)];

/// All the parts of the window. Their order is the number in `Word::part`
pub fn places(p: &dyn Plugin) -> Vec<Place> {
    let it = inspector(p);
    let mut place = Place::default();
    // SAFETY: this is passed, as the interface asks. One can be written to place
    (0..).map_while(|i| (unsafe { (it.part)(it.this, i, &raw mut place) } != 0).then_some(place)).collect()
}

/// One text that was drawn
pub struct Said {
    pub part: Option<usize>,
    pub text: String,
    pub cut: bool,
    pub lost: usize,
    pub area: [f32; 4], // left, top, width, height
}

/// All the texts drawn in the window with the present values
pub fn words(p: &dyn Plugin, look: &Look) -> Vec<Said> {
    let it = inspector(p);
    // SAFETY: this is passed, as the interface asks. With a count of 0, nothing is written
    let count = unsafe { (it.words)(it.this, look, null_mut(), 0) };
    let empty = Word { part: -1, cut: 0, lost: 0, x: 0.0, y: 0.0, width: 0.0, height: 0.0, text: [0; 160] };
    let mut words = vec![empty; usize::try_from(count).unwrap_or(0)];
    // SAFETY: the same. count of them can be written to words
    unsafe { (it.words)(it.this, look, words.as_mut_ptr(), count) };
    let read = |word: &Word| {
        // SAFETY: text ends with a 0
        let text = unsafe { CStr::from_ptr(word.text.as_ptr()) }.to_string_lossy().into_owned();
        Said { part: usize::try_from(word.part).ok(), text, cut: word.cut != 0, lost: word.lost as usize, area: [word.x, word.y, word.width, word.height] }
    };
    words.iter().map(read).collect()
}

/// The size of the window in pixels. (0, 0) if the plug-in was built without one
pub fn size(p: &dyn Plugin, look: &Look) -> (usize, usize) {
    let (it, mut look) = (inspector(p), *look);
    // SAFETY: this is passed, as the interface asks. If it is null, only the size is written
    unsafe { (it.look)(it.this, &raw mut look, null_mut()) };
    (look.width as usize, look.height as usize)
}

/// Why there is nothing to look at
fn nothing(b: &Bench) -> Done<Option<Verdict>> {
    let p = b.create()?;
    if p.face().inspector.is_none() {
        return Ok(Some(skipped(say!("VOLUND で作っていないプラグイン", "This plug-in was not made with VOLUND"))));
    }
    let is_there = size(&*p, &Look { zoom: 1.0, ..Look::default() }) != (0, 0);
    Ok((!is_there).then(|| skipped(say!("窓を入れずに作ってある（--no-window）", "It was built without a window (--no-window)"))))
}

/// Is every knob somewhere in the window?
fn reach(b: &Bench) -> Done<Verdict> {
    if let Some(verdict) = nothing(b)? {
        return Ok(verdict);
    }
    let places = places(&*b.create()?);
    let moves = |place: &Place, id: u32| match KINDS[place.kind as usize] {
        "v-knob" | "v-switch" | "v-select" => place.param == id,
        "v-own" => place.params[..place.count as usize].contains(&id),
        _ => false,
    };
    let is_needed = |id: u32| !b.options.hidden.contains(&id);
    let of = |found: &dyn Fn(u32) -> bool| b.params.iter().filter(|param| !param.read_only && found(param.id)).map(|param| param.name.as_str()).collect::<Vec<_>>();
    let lost = of(&|id| is_needed(id) && !places.iter().any(|place| moves(place, id)));
    if !lost.is_empty() {
        let title = say!("窓から動かせないつまみがある", "A parameter cannot be moved in the window");
        return Ok(failed(title, lost.join(", "), say!("どのつまみも、窓のどこかにある", "every parameter is somewhere in the window")));
    }
    // put where nobody can reach it
    let mut size = Look { zoom: 1.0, ..Look::default() };
    let p = b.create()?;
    let it = inspector(&*p);
    // SAFETY: this is passed, as the interface asks. If it is null, only the size is written
    unsafe { (it.look)(it.this, &raw mut size, null_mut()) };
    let is_inside = |place: &Place| place.x + place.width <= size.width as f32 + 0.5 && place.y + place.height <= size.height as f32 + 0.5;
    let outside = of(&|id| places.iter().any(|place| moves(place, id) && !is_inside(place)));
    if !outside.is_empty() {
        let title = say!("窓からはみ出しているつまみがある", "A parameter is partly outside the window");
        return Ok(failed(title, outside.join(", "), say!("窓（{} × {}）の中に収まる", "inside the window ({} x {})", size.width, size.height)));
    }
    Ok(passed(say!("つまみ {} 個", "{} parameters", b.params.len())))
}

/// Looks at the text of all the pages and lists while changing the values to the ends, the initial values, values in between, and every step
fn reading(b: &Bench) -> Done<Verdict> {
    if let Some(verdict) = nothing(b)? {
        return Ok(verdict);
    }
    let mut p = b.create()?;
    let places = places(&*p);
    let pages = places.iter().map(|place| place.page + 1).max().unwrap_or(0).max(1);
    let most = b.params.iter().map(|param| param.steps).max().unwrap_or(0);
    let with = |at: &dyn Fn(usize, f64) -> f64| b.params.iter().map(|param| at(param.steps, param.initial)).collect::<Vec<f64>>();
    let mut settings = vec![with(&|_, initial| initial)];
    settings.extend([0.0, 1.0, 0.37, 0.61].map(|t| with(&|steps, _| if steps == 0 { t } else { (t * (steps as f64 - 1.0)).round() })));
    settings.extend((0..most).map(|i| with(&|steps, _| if steps == 0 { 0.5 } else { (i % steps) as f64 })));

    let mut count = 0;
    for (i, values) in settings.iter().enumerate() {
        p.set(values);
        for page in 0..pages {
            let plain = Look { zoom: 1.0, page, ..Look::default() };
            let mut looks = vec![plain];
            if i == 0 {
                looks.extend([0.75, 1.5, 2.0].map(|zoom| Look { zoom, ..plain }));
                // parts to choose from are also looked at while open. A part that does not open gives the same image
                let picks = places.iter().enumerate().filter(|(_, place)| KINDS[place.kind as usize] == "v-select" && [page, -1].contains(&place.page));
                looks.extend(picks.map(|(part, _)| Look { open: part as c_int + 1, ..plain }));
            }
            for look in looks {
                let words = words(&*p, &look);
                if let Some(verdict) = flaw(&*p, &look, &words) {
                    return Ok(verdict);
                }
                count += words.len();
            }
        }
    }
    Ok(passed(say!("文字 {count} か所", "{count} pieces of text")))
}

/// If there is a place that cannot be read, up to 3 of the first kind found
fn flaw(p: &dyn Plugin, look: &Look, words: &[Said]) -> Option<Verdict> {
    let first = |bad: &dyn Fn(&Said) -> bool| {
        let texts: Vec<&str> = words.iter().filter(|said| bad(said)).map(|said| said.text.as_str()).take(3).collect();
        (!texts.is_empty()).then(|| texts.join(", "))
    };
    // not whether this computer has it, so that the answer is the same on every computer
    if let Some(found) = first(&|said| unexpected_letter(&said.text).is_some()) {
        let expected = say!("ヨーロッパの文字・日本語・中国語・韓国語", "letters of Europe, Japanese, Chinese or Korean");
        return Some(failed(say!("どのパソコンでも読めるとは限らない文字があり、□ になる", "Not every computer has a letter, and shows it as □"), found, expected));
    }
    if let Some(found) = first(&|said| said.cut) {
        return Some(failed(say!("窓で、文字が途中で切れる", "Text is cut off in the window"), found, say!("全部が見える長さ", "text short enough to show in full")));
    }
    let (wide, high) = size(p, look);
    let (wide, high) = (wide as f32 / look.zoom, high as f32 / look.zoom);
    if let Some(found) = first(&|Said { area: [x, y, w, h], .. }| *x < 0.0 || *y < 0.0 || x + w > wide || y + h > high) {
        return Some(failed(say!("文字が、窓の外へはみ出す", "Text runs out of the window"), found, say!("窓の中に収まる", "text inside the window")));
    }
    // an open list is drawn over the parts below it and hides them
    let over = |a: &Said, b: &Said| {
        let ([ax, ay, aw, ah], [bx, by, bw, bh]) = (a.area, b.area);
        a.part != b.part && look.open == 0 && ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
    };
    let pair = words.iter().enumerate().find_map(|(i, a)| words[..i].iter().find(|b| over(a, b)).map(|b| (b, a)));
    pair.map(|(a, b)| {
        let title = say!("窓で、違う部品の文字が重なる", "Text of different parts overlaps in the window");
        failed(title, format!("{} / {}", a.text, b.text), say!("重ならない", "no overlap"))
    })
}
