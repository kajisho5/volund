//! 画面を、窓を開かずに描いて PNG にする（volund look）

use super::bench::Bench;
use super::check::{Items, Verdict, failed, passed};
use super::plugin::Done;
use crate::text::say;
use crate::value::{Value, table};
use crate::{files, png};
use std::ptr::null_mut;
use volund::glue::abi::{KINDS, Look, Place};

pub const ITEMS: Items = &[("look", look)];

/// 描く画面
#[derive(Clone, Default)]
pub struct Wish {
    pub values: Vec<(u32, String)>, // つまみの番号と、人が読む値
    pub zoom: f32,
    pub dark: bool,
    pub page: i32, // 0 から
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
    // SAFETY: 口は、プラグインが消えるまである
    let inspector = unsafe { inspector.as_ref() };
    let mut look = Look { zoom: b.options.look.zoom, dark: b.options.look.dark.into(), page: b.options.look.page, ..Look::default() };
    // SAFETY: 1 回目で大きさを聞き、2 回目で、そのとおりの場所を渡す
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
    let mut parts: Vec<Value> = Vec::new();
    let mut place = Place::default();
    // SAFETY: place には 1 つ書ける
    while unsafe { (inspector.part)(inspector.this, parts.len() as i32, &raw mut place) } != 0 {
        let kind = KINDS.get(place.kind as usize).copied().unwrap_or_default();
        let number = |x: f32| Value::from(f64::from(x));
        let [x, y, width, height] = [("x", place.x), ("y", place.y), ("width", place.width), ("height", place.height)].map(|(key, x)| (key, number(x)));
        if let Some(key) = [("v-meter", "readout"), ("v-button", "action")].iter().find(|of| of.0 == kind).map(|of| of.1) {
            // 名前は、呼んだ側が volund.toml から足す
            parts.push(table([("kind", kind.into()), (key, (place.param as usize).into()), ("page", Value::Null), ("name", Value::Null), x, y, width, height]));
            continue;
        }
        let Some(i) = b.params.iter().position(|param| param.id == place.param) else { break };
        parts.push(table([
            ("kind", kind.into()),
            ("param", (place.param as usize).into()),
            ("page", usize::try_from(place.page).map_or(Value::Null, |page| (page + 1).into())),
            ("name", b.params[i].name.as_str().into()),
            ("text", p.text(i, values[i]).into()),
            x,
            y,
            width,
            height,
        ]));
    }
    let more = vec![("width", (look.width as usize).into()), ("height", (look.height as usize).into()), ("parts", Value::List(parts))];
    Ok(Verdict { more, ..passed("") })
}
