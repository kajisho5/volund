//! The same control in a page. `index.html` calls these functions, and nothing else is needed: no package and no generated code

#![cfg(target_family = "wasm")]

mod panel;

use panel::Level;
use std::cell::RefCell;
use volund::draw::{Phase, Touch, at};
use volund::surface::{DARK, LIGHT, Surface, add_typeface};

struct Page {
    panel: Surface<Level>,
    pixels: Vec<u32>,
    given: Vec<u8>, // a file on its way in
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page { panel: Surface::new(Level::new("Threshold"), LIGHT, 1.0), pixels: Vec::new(), given: Vec::new() });
}
fn page<R>(work: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with_borrow_mut(work)
}

/// Room for a file of `bytes` bytes. Returns where to put it
#[unsafe(no_mangle)]
extern "C" fn room(bytes: usize) -> *mut u8 {
    page(|page| {
        page.given = vec![0; bytes];
        page.given.as_mut_ptr()
    })
}
/// What is in the room is a typeface. 0 if it cannot be used
#[unsafe(no_mangle)]
extern "C" fn typeface() -> u32 {
    let data = page(|page| std::mem::take(&mut page.given));
    u32::from(add_typeface(data))
}

#[unsafe(no_mangle)]
extern "C" fn look(dark: u32, zoom: f32) {
    page(|page| page.panel.look(if dark != 0 { DARK } else { LIGHT }, zoom));
}
/// 0 down, 1 move, 2 up. In pixels at 100 %
#[unsafe(no_mangle)]
extern "C" fn touch(phase: u32, x: f32, y: f32) {
    let phase = [Phase::Down, Phase::Move, Phase::Up][phase.min(2) as usize];
    page(|page| page.panel.touch(Touch { phase, at: at(x, y), from: at(x, y), turn: at(0.0, 0.0), taps: 1, fine: false }));
}
#[unsafe(no_mangle)]
extern "C" fn leave() {
    page(|page| page.panel.leave());
}

/// One picture. 1 if something was painted, 2 if it still moves, 3 for both
#[unsafe(no_mangle)]
extern "C" fn frame(seconds: f32) -> u32 {
    page(|page| {
        let moves = page.panel.step(seconds);
        let (width, height) = page.panel.size();
        page.pixels.resize(width * height, 0);
        u32::from(page.panel.paint(&mut page.pixels).is_some()) | u32::from(moves) << 1
    })
}
#[unsafe(no_mangle)]
extern "C" fn pixels() -> *const u32 {
    page(|page| page.pixels.as_ptr())
}
#[unsafe(no_mangle)]
extern "C" fn width() -> usize {
    page(|page| page.panel.size().0)
}
#[unsafe(no_mangle)]
extern "C" fn height() -> usize {
    page(|page| page.panel.size().1)
}

/// Step `n` of the story, as the program does it. 1 if something was painted
#[unsafe(no_mangle)]
extern "C" fn tell(n: usize) -> u32 {
    page(|page| {
        panel::tell(&mut page.panel, n);
        u32::from(panel::settle(&mut page.panel, &mut page.pixels).is_some())
    })
}
