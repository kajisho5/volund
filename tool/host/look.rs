//! Draws the window without opening it and makes a PNG (volund look)

use super::bench::Bench;
use super::check::{Items, Verdict, failed, passed};
use super::plugin::Done;
use super::window::{places, words};
use crate::text::say;
use crate::value::{Value, table};
use crate::{files, png};
use std::ptr::null_mut;
use volund::glue::abi::{KINDS, Look};

pub const ITEMS: Items = &[("look", look)];

/// The window to draw
#[derive(Clone, Default)]
pub struct Wish {
    pub values: Vec<(u32, String)>, // the number of the knob, and a value as people read it
    pub zoom: f32,
    pub dark: bool,
    pub page: i32, // from 0
}

fn look(b: &Bench) -> Done<Verdict> {
    let mut p = b.create()?;
    let mut values: Vec<f64> = b.params.iter().map(|param| param.initial).collect();
    for (number, text) in &b.options.look.values {
        let i = b.params.iter().position(|param| param.id == *number);
        let Some((i, value)) = i.and_then(|i| Some((i, p.parse(i, text)?))) else {
            let name = i.map_or(number.to_string(), |i| b.params[i].name.clone());
            return Ok(failed(say!("{name} の値として読めない", "Not a value of {name}"), text, say!("画面に出る形の値", "a value as the window shows it")));
        };
        values[i] = value;
    }
    p.set(&values);
    let Some(inspector) = p.face().inspector else {
        return Ok(failed(say!("画面を描けない", "The window cannot be drawn"), say!("描く口がない", "no way to draw it"), say!("今の volund forge で作ったもの", "a plug-in made with this volund forge")));
    };
    // SAFETY: the interface exists until the plug-in is gone
    let inspector = unsafe { inspector.as_ref() };
    let mut look = Look { zoom: b.options.look.zoom, dark: b.options.look.dark.into(), page: b.options.look.page, ..Look::default() };
    // SAFETY: the first call asks for the size, and the second passes a place of exactly that size
    let pixels = unsafe {
        (inspector.look)(inspector.this, &raw mut look, null_mut());
        let mut pixels = vec![0_u32; look.width as usize * look.height as usize];
        (inspector.look)(inspector.this, &raw mut look, pixels.as_mut_ptr());
        pixels
    };
    if let Err(trouble) = files::put(&b.options.out, &png::write(look.width as usize, &pixels), false) {
        let found = format!("{}: {}", trouble.file.display(), trouble.why);
        return Ok(failed(say!("画像を書けない", "The image cannot be written"), found, say!("書ける", "a written file")));
    }
    let number = |x: f32| Value::from(f64::from(x));
    let (mut parts, mut names): (Vec<Value>, Vec<Value>) = (Vec::new(), Vec::new());
    for place in places(&*p) {
        let kind = KINDS.get(place.kind as usize).copied().unwrap_or_default();
        let [x, y, width, height] = [("x", place.x), ("y", place.y), ("width", place.width), ("height", place.height)].map(|(key, x)| (key, number(x)));
        if let Some(key) = [("v-meter", "readout"), ("v-button", "action")].iter().find(|of| of.0 == kind).map(|of| of.1) {
            // the caller adds the names from volund.toml
            parts.push(table([("kind", kind.into()), (key, (place.param as usize).into()), ("page", Value::Null), ("name", Value::Null), x, y, width, height]));
            continue;
        }
        let page = usize::try_from(place.page).map_or(Value::Null, |page| (page + 1).into());
        if matches!(kind, "v-title" | "v-sounds" | "v-pages") {
            names.push(table([("kind", kind.into()), x, y, width, height]));
            continue;
        }
        if kind == "v-own" {
            parts.push(table([("kind", kind.into()), ("own", (place.param as usize).into()), ("params", Value::Null), ("page", page), x, y, width, height]));
            continue;
        }
        let Some(i) = b.params.iter().position(|param| param.id == place.param) else { break };
        parts.push(table([
            ("kind", kind.into()),
            ("param", (place.param as usize).into()),
            ("page", page),
            ("name", b.params[i].name.as_str().into()),
            ("text", p.text(i, values[i]).into()),
            x,
            y,
            width,
            height,
        ]));
    }
    // which part a text belongs to is turned by the caller from a number in parts into an id
    let words = words(&*p, &look).into_iter().map(|said| {
        let [x, y, width, height] = said.area.map(number);
        let of = said.part.map_or(Value::Null, Value::from);
        table([("text", said.text.into()), ("of", of), ("x", x), ("y", y), ("width", width), ("height", height), ("cut", said.cut.into()), ("missing", said.lost.into())])
    });
    let more = vec![("width", (look.width as usize).into()), ("height", (look.height as usize).into()), ("parts", Value::List(parts)), ("names", Value::List(names)), ("words", Value::List(words.collect()))];
    Ok(Verdict { more, ..passed("") })
}
