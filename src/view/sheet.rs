//! The sheet on which what to draw is listed. Lengths are written in pixels at 100 %; zoom, position and clipping are all applied here

use crate::view::canvas::{Ink, Mark, Outline, Rgb, Shape};
use crate::view::font::{self, Type};
use crate::view::line::{Area, Line, Point, at};
use crate::view::plate::Plate;
use std::f32::consts::TAU;

/// The colors. The ground, the ink, and a color used only where a person has to act
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub ground: Rgb,
    pub ink: Rgb,
    pub alarm: Rgb,
    /// The number the thickness of thick lines is multiplied by. A white line on a black ground looks thicker at the same thickness
    pub thick: f32,
}

pub const LIGHT: Theme = Theme { ground: [0xff; 3], ink: [0x11, 0x13, 0x17], alarm: [0xed, 0x3b, 0x17], thick: 1.0 };
pub const DARK: Theme = Theme { ground: [0x16, 0x18, 0x1b], ink: [0xec, 0xee, 0xf1], alarm: [0xff, 0x52, 0x2e], thick: 0.95 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ink,
    Ground,
    Alarm,
}

/// A color and how dense it is (0 to 1)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade(pub Tone, pub f32);

/// The main thing. Thick lines, and text meant to be read
pub const INK: Shade = Shade(Tone::Ink, 1.0);
/// Units, and what is not chosen
pub const SOFT: Shade = Shade(Tone::Ink, 0.6);
/// Thin lines that show how far something can move
pub const FAINT: Shade = Shade(Tone::Ink, 0.5);
/// Marks on a scale
pub const HINT: Shade = Shade(Tone::Ink, 0.16);
/// The color of the ground. Placed on top of what is painted with ink
pub const GROUND: Shade = Shade(Tone::Ground, 1.0);
/// Where a person has to act
pub const ALARM: Shade = Shade(Tone::Alarm, 1.0);

impl Shade {
    pub fn times(self, by: f32) -> Self {
        Shade(self.0, self.1 * by)
    }
}

/// How thick the line that shows a value is
pub const BOLD: f32 = 6.5;
/// How thick the lines around it are
pub const THIN: f32 = 1.2;

pub const NAME: Type = Type { size: 14.0, weight: 540.0, gap: 0.0 };
pub const PLAIN: Type = Type { size: 14.0, weight: 500.0, gap: 0.0 };
pub const VALUE: Type = Type { size: 27.0, weight: 480.0, gap: -0.9 };
pub const UNIT: Type = Type { size: 12.0, weight: 500.0, gap: 0.0 };
pub const MARKS: Type = Type { size: 11.0, weight: 500.0, gap: 0.0 };
pub const TITLE: Type = Type { size: 17.0, weight: 560.0, gap: -0.2 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Middle,
    Right,
}

const EVERYWHERE: Area = Area { x0: -1.0e9, y0: -1.0e9, x1: 1.0e9, y1: 1.0e9 };

pub struct Sheet<'a> {
    pub(crate) out: Vec<Mark>,
    theme: &'a Theme,
    zoom: f32,
    origin: Point,
    clip: Area,
    fade: f32,
}

impl<'a> Sheet<'a> {
    pub(crate) fn new(theme: &'a Theme, zoom: f32) -> Self {
        Sheet { out: Vec::with_capacity(16), theme, zoom, origin: at(0.0, 0.0), clip: EVERYWHERE, fade: 1.0 }
    }

    fn ink(&self, Shade(tone, dense): Shade) -> Ink {
        let rgb = match tone {
            Tone::Ink => self.theme.ink,
            Tone::Ground => self.theme.ground,
            Tone::Alarm => self.theme.alarm,
        };
        Ink { rgb, dense: ((dense * self.fade).clamp(0.0, 1.0) * 256.0 + 0.5) as u16 }
    }
    fn put(&self, p: Point) -> Point {
        at((p.x + self.origin.x) * self.zoom, (p.y + self.origin.y) * self.zoom)
    }
    fn push(&mut self, shape: Shape, shade: Shade) {
        let ink = self.ink(shade);
        if ink.dense > 0 {
            self.out.push(Mark { shape, ink, clip: self.clip });
        }
    }
    /// Thick lines are made a little thinner on a black ground. However much it is shrunk, never thinner than one pixel
    fn thick(&self, thick: f32) -> f32 {
        (if thick > 2.0 { thick * self.theme.thick } else { thick } * self.zoom).max(1.0)
    }

    #[cfg(not(target_family = "wasm"))]
    /// Draws, and if that breaks half-way, takes back what was drawn. false if it broke
    pub(crate) fn unless_broken(&mut self, draw: impl FnOnce(&mut Self)) -> bool {
        let (count, origin, clip, fade) = (self.out.len(), self.origin, self.clip, self.fade);
        let went = crate::runtime::instance::shielded(|| draw(self)).is_ok();
        if !went {
            self.out.truncate(count);
            (self.origin, self.clip, self.fade) = (origin, clip, fade);
        }
        went
    }
    /// Draws with an offset
    pub fn shifted(&mut self, x: f32, y: f32, draw: impl FnOnce(&mut Self)) {
        let before = self.origin;
        self.origin = at(before.x + x, before.y + y);
        draw(self);
        self.origin = before;
    }
    /// Draws with whatever falls outside `area` cut off
    pub fn within(&mut self, area: Area, draw: impl FnOnce(&mut Self)) {
        let before = self.clip;
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        self.clip = Area { x0: a.x.round(), y0: a.y.round(), x1: b.x.round(), y1: b.y.round() }.cut(&before);
        if self.clip.x0 < self.clip.x1 && self.clip.y0 < self.clip.y1 {
            draw(self);
        }
        self.clip = before;
    }
    /// Draws with everything made fainter
    pub fn faded(&mut self, by: f32, draw: impl FnOnce(&mut Self)) {
        let before = self.fade;
        self.fade *= by.clamp(0.0, 1.0);
        if self.fade > 0.002 {
            draw(self);
        }
        self.fade = before;
    }

    /// A straight line. The ends are cut flat
    pub fn line(&mut self, a: Point, b: Point, thick: f32, shade: Shade) {
        // Horizontal and vertical lines are aligned to the pixel edges, so that they are not blurred even when thin
        let (mut a, mut b, thick) = (self.put(a), self.put(b), self.thick(thick));
        let snap = |v: f32| (v - thick * 0.5).round() + thick * 0.5;
        if a.y == b.y {
            (a.y, b.y) = (snap(a.y), snap(a.y));
        } else if a.x == b.x {
            (a.x, b.x) = (snap(a.x), snap(a.x));
        }
        if a != b {
            self.push(Shape::Line(Line::straight(a, b, thick)), shade);
        }
    }

    /// The ring of a knob. `from` to `to` (0 to 1) of the 270 degrees clockwise from the bottom left
    pub fn ring(&mut self, mid: Point, r: f32, from: f32, to: f32, thick: f32, shade: Shade) {
        let line = Line::ring(self.put(mid), r * self.zoom, from, to, self.thick(thick));
        self.push(Shape::Line(line), shade);
    }

    /// Part of a circle. In turns clockwise, with straight up as 0
    pub fn arc(&mut self, mid: Point, r: f32, from: f32, to: f32, thick: f32, shade: Shade) {
        if to - from >= 1.0 {
            // A full circle is split in two so that no seam shows
            self.arc(mid, r, from, from + 0.5, thick, shade);
            return self.arc(mid, r, from + 0.5, from + 1.0, thick, shade);
        }
        let (r, way) = (r * self.zoom, (from + to) * 0.5);
        let (sin, cos) = (way * TAU).sin_cos();
        let mid = self.put(mid);
        let half = (to - from) * 0.5 * TAU * r;
        let line = Line { mid: at(mid.x + sin * r, mid.y - cos * r), way: way * TAU, bend: 1.0 / r, from: -half, to: half, half: self.thick(thick) * 0.5 };
        self.push(Shape::Line(line), shade);
    }

    /// A line of even thickness through the points
    pub fn path(&mut self, points: impl IntoIterator<Item = Point>, thick: f32, shade: Shade) {
        let thick = if thick > 2.0 { thick * self.theme.thick } else { thick };
        self.taper(points.into_iter().map(|p| (p, thick)), shade);
    }

    /// A line through the points whose thickness differs from place to place
    pub fn taper(&mut self, points: impl IntoIterator<Item = (Point, f32)>, shade: Shade) {
        let points: Vec<_> = points.into_iter().map(|(p, thick)| (self.put(p), thick * self.zoom * 0.5)).collect();
        self.outline(Outline::stroke(&points), shade);
    }

    /// Fills the shape enclosed by the points
    pub fn fill(&mut self, points: impl IntoIterator<Item = Point>, shade: Shade) {
        let mut outline = Outline::default();
        outline.add(points.into_iter().map(|p| self.put(p)));
        self.outline(outline, shade);
    }

    /// Fills a band that runs sideways. The top edge and the bottom edge at each place
    pub fn band(&mut self, ends: impl IntoIterator<Item = [Point; 2]>, shade: Shade) {
        let mut outline = Outline::default();
        let mut last: Option<[Point; 2]> = None;
        for ends in ends {
            let [top, bottom] = ends.map(|p| self.put(p));
            if let Some([l, m]) = last.replace([top, bottom]) {
                outline.add([l, top, bottom, m]);
            }
        }
        self.outline(outline, shade);
    }

    fn outline(&mut self, outline: Outline, shade: Shade) {
        if !outline.points.is_empty() && outline.points.iter().all(|p| p.x.abs() < 1.0e6 && p.y.abs() < 1.0e6) {
            self.push(Shape::Fill(outline), shade);
        }
    }

    /// Fills a rectangle. Aligned to the pixel edges
    pub fn block(&mut self, area: Area, shade: Shade) {
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        let (y0, y1) = (a.y.round(), b.y.round());
        if y1 > y0 && b.x > a.x {
            let y = (y0 + y1) * 0.5;
            self.push(Shape::Line(Line::straight(at(a.x.round(), y), at(b.x.round().max(a.x.round() + 1.0), y), y1 - y0)), shade);
        }
    }

    /// Fills a grid of squares. `dense` holds how dense each square is (0 to 255), row by row from the top left
    pub fn cells(&mut self, area: Area, columns: usize, dense: Vec<u8>, shade: Shade) {
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        let area = Area { x0: a.x.round(), y0: a.y.round(), x1: b.x.round(), y1: b.y.round() };
        if columns > 0 && dense.len() >= columns && dense.len().is_multiple_of(columns) && area.x1 > area.x0 && area.y1 > area.y0 {
            self.push(Shape::Cells { area, columns, dense }, shade);
        }
    }

    /// A picture made of thousands of thin lines is drawn on one plate and then placed. Whatever is outside `area` is cut off
    pub fn plate(&mut self, area: Area, shade: Shade, draw: impl FnOnce(&mut Plate)) {
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        let area = Area { x0: a.x.round(), y0: a.y.round(), x1: b.x.round(), y1: b.y.round() };
        if area.x1 > area.x0 && area.y1 > area.y0 {
            let origin = at(self.origin.x * self.zoom, self.origin.y * self.zoom);
            let mut plate = Plate::new(area, origin, self.zoom, self.theme.ground[1] < 128);
            draw(&mut plate);
            self.push(Shape::Cells { area, columns: plate.wide, dense: plate.dense }, shade);
        }
    }

    /// A thin frame. `thick` grows inwards
    pub fn frame(&mut self, area: Area, thick: f32, shade: Shade) {
        let (a, b) = (self.put(at(area.x0, area.y0)), self.put(at(area.x1, area.y1)));
        let (x0, y0, x1, y1) = (a.x.round(), a.y.round(), b.x.round(), b.y.round());
        let t = self.thick(thick).min((x1 - x0) * 0.5).min((y1 - y0) * 0.5);
        if t <= 0.0 {
            return;
        }
        let mut outline = Outline::default();
        outline.add([at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)]);
        outline.add([at(x0 + t, y0 + t), at(x0 + t, y1 - t), at(x1 - t, y1 - t), at(x1 - t, y0 + t)]);
        self.outline(outline, shade);
    }

    /// A filled circle
    pub fn dot(&mut self, mid: Point, r: f32, shade: Shade) {
        if r > 0.05 {
            let n = ((r * self.zoom).sqrt() * 7.0).ceil().clamp(10.0, 64.0);
            self.fill((0..n as u32).map(|i| (i as f32 / n * TAU).sin_cos()).map(|(sin, cos)| at(mid.x + sin * r, mid.y - cos * r)), shade);
        }
    }

    pub fn text(&mut self, text: &str, p: Point, how: Type, shade: Shade, side: Side) {
        if text.is_empty() {
            return;
        }
        let how = Type { size: how.size * self.zoom, gap: how.gap * self.zoom, ..how };
        let p = self.put(p);
        // The length added between characters also follows the last character, so that much is taken back
        let wide = font::width(text, how) - how.gap;
        let x = match side {
            Side::Left => p.x,
            Side::Middle => p.x - wide * 0.5,
            Side::Right => p.x - wide,
        };
        self.push(Shape::Text { text: text.into(), from: at(x, p.y.round()), how }, shade);
    }

    /// Made smaller until it fits in `wide`; if it still does not fit, the end becomes …
    pub fn fitted(&mut self, text: &str, p: Point, how: Type, shade: Shade, side: Side, wide: f32) {
        let (text, how) = fit(text, how, wide);
        self.text(&text, p, how, shade, side);
    }

    /// Many filled circles. Centers and radii
    pub fn dots(&mut self, dots: impl IntoIterator<Item = (Point, f32)>, shade: Shade) {
        let mut outline = Outline::default();
        for (mid, r) in dots {
            if r > 0.05 {
                let n = ((r * self.zoom).sqrt() * 6.0).ceil().clamp(8.0, 40.0);
                outline.add((0..n as u32).map(|i| (i as f32 / n * TAU).sin_cos()).map(|(sin, cos)| self.put(at(mid.x + sin * r, mid.y - cos * r))));
            }
        }
        self.outline(outline, shade);
    }
}

/// The text and type, made smaller until it fits in `wide`; if it still does not fit, the end becomes …
pub fn fit(text: &str, how: Type, wide: f32) -> (String, Type) {
    let full = font::width(text, how);
    if full <= wide {
        return (text.into(), how);
    }
    let how = Type { size: (how.size * wide / full).max(how.size * 0.78), ..how };
    let mut short = text.to_string();
    while font::width(&short, how) > wide && short.chars().count() > 2 {
        short.pop();
        short.pop();
        short.truncate(short.trim_end().len());
        short.push('…');
    }
    (short, how)
}

/// The width of a run of characters (at 100 %)
pub fn wide(text: &str, how: Type) -> f32 {
    font::width(text, how) - how.gap
}

/// Between two types
pub fn between(a: Type, b: Type, t: f32) -> Type {
    Type { weight: a.weight + (b.weight - a.weight) * t, ..a }
}
