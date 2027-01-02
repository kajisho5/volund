//! The standard screen. From the list of knobs, decides how the parts are lined up and how they are drawn. Sizes are in pixels at 100 %

use crate::glue::{Curve, OwnInfo, ParamInfo, PlaceInfo, PluginInfo, Reading, What};
use crate::runtime::inspect::{MOVED, Place};
use crate::runtime::sounds::counts;
use crate::runtime::taste::{CYCLE, Wave};
use crate::view::canvas::Mark;
use crate::view::dial::{Dial, Fit, Form, Turn};
use crate::view::font::{self, Type};
use crate::view::gait::{Ends, Walk};
use crate::view::gauge::Gauge;
use crate::view::latch::{Flip, Latch};
use crate::view::line::{Area, Point, at};
use crate::view::look::{Look, is_switch};
use crate::view::motion::Leap;
use crate::view::own;
use crate::view::piece::Piece;
use crate::view::sheet::{ALARM, BOLD, FAINT, INK, MARKS, NAME, PLAIN, SOFT, Shade, Sheet, Side, THIN, TITLE, Theme, UNIT, VALUE, between};

pub(crate) const MARGIN: f32 = 28.0;
const WIDE: f32 = 98.0; // the width of one part
const STEP: f32 = 126.0; // the width up to the next part
pub(crate) const LINE: f32 = 26.0; // the height of one row in an opened list
pub(crate) const HEAD: f32 = 58.0; // the row of the product's name
const TABS: f32 = 54.0; // the row of the page names. Not there if there is only one page
const TALL: f32 = 660.0; // the height up to which everything is shown on one sheet when lined up automatically
pub(crate) const KNOB: f32 = 142.0; // the height of a row of knobs
const ROW: f32 = 58.0; // the height of a row of choices
const PRESS: (f32, f32) = (36.0, 48.0); // the height of a button, and how far to the next row
/// The least width of the name of the sound
pub const SOUNDS_WIDTH: f32 = 124.0;
const NAMED: (f32, f32) = (SOUNDS_WIDTH, 224.0); // how wide the name of the sound may be in the top row, at least and at most
const FOOT: f32 = 8.0;
const CAPTION: f32 = 20.0; // the row of a meter's name
const COLUMNS: usize = 6;
const RING: f32 = 46.0;

const REACH: f32 = 1.5 * std::f32::consts::PI * RING; // the length of a knob's ring
const SLOT: f32 = 26.0; // the length of a switch's line
const UNDER: f32 = 4.0; // the thickness of the line under what is chosen
const LABEL: f32 = 92.0; // where the row of a knob's name begins
const FLAT: f32 = 76.0; // the height of a straight line put in the place of a knob

/// What is set on the side of the paper when drawing
#[derive(Clone, Copy)]
pub(crate) struct Paper {
    pub theme: Theme,
    pub zoom: f32,
    pub shift: Point, // how far to move towards the middle when the shape of the window does not match (pixels at 100 %)
}

/// From where in the window a part grows, and how many times as large it is. The part itself counts as if it were at 100 %
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lens {
    corner: Point,
    scale: f32,
}

impl Lens {
    pub const PLAIN: Lens = Lens { corner: at(0.0, 0.0), scale: 1.0 };

    /// From a place in the window to the same place as the part counts
    pub(crate) fn near(self, p: Point) -> Point {
        if self.scale == 1.0 {
            return p;
        }
        at(self.corner.x + (p.x - self.corner.x) / self.scale, self.corner.y + (p.y - self.corner.y) / self.scale)
    }
    /// The area as it is seen in the window
    pub(crate) fn real(self, area: Area) -> Area {
        let far = |x: f32, corner: f32| corner + (x - corner) * self.scale;
        Area { x0: far(area.x0, self.corner.x), y0: far(area.y0, self.corner.y), x1: far(area.x1, self.corner.x), y1: far(area.y1, self.corner.y) }
    }
    pub(crate) fn paper(self, paper: &Paper) -> Paper {
        if self.scale == 1.0 {
            return *paper;
        }
        let shift = |shift: f32, corner: f32| (corner + shift) / self.scale - corner;
        Paper { zoom: paper.zoom * self.scale, shift: at(shift(paper.shift.x, self.corner.x), shift(paper.shift.y, self.corner.y)), ..*paper }
    }
    pub(crate) fn scale(self) -> f32 {
        self.scale
    }
}

/// A number in the middle of being typed
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Typing {
    pub part: usize,
    pub text: String,
    pub wrong: bool, // it was written in a way that cannot be read
}

/// What decides the look of a part besides its value
#[derive(Clone, Copy)]
pub(crate) struct Mood<'a> {
    pub focus: bool, // the part that the keys move
    pub typing: Option<&'a Typing>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Knob,
    /// Choosing among steps by turning, like a knob
    Turn,
    /// Two steps, Off and On
    Switch,
    /// Choosing from names side by side
    Pick,
    /// Showing only the current one, and opening it to choose
    List,
}

/// One part
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub kind: Kind,
    pub param: usize, // the index in `PluginInfo::params`
    pub page: Option<usize>, // None if it can be seen on every page
    pub area: Area,
    pub lens: Lens,
}

/// Where a measured value is shown, or a part from the code of the product
#[derive(Clone, Debug)]
pub(crate) struct Meter {
    pub shows: Shows,
    pub area: Area, // for a measured value, below the row of the name
    pub page: Option<usize>,
    pub lens: Lens,
}
#[derive(Clone, Debug)]
pub(crate) enum Shows {
    /// The index in `PluginInfo::readouts`
    Readout(usize),
    /// The part, and the knobs it moves (the indexes in `PluginInfo::params`)
    Own(&'static OwnInfo, Vec<usize>),
}
impl Meter {
    /// What reaches it
    pub(crate) fn readout(&self) -> Option<usize> {
        match &self.shows {
            Shows::Readout(readout) => Some(*readout),
            Shows::Own(own, _) => own.readout,
        }
    }
    /// Whether Tab stops at it
    pub(crate) fn takes_keys(&self) -> bool {
        matches!(&self.shows, Shows::Own(own, moves) if !moves.is_empty() || own.takes_keys())
    }
    /// The knobs it moves
    pub(crate) fn moves(&self) -> &[usize] {
        match &self.shows {
            Shows::Readout(_) => &[],
            Shows::Own(_, moves) => moves,
        }
    }
}

/// Where a button is
#[derive(Clone, Debug)]
pub(crate) struct Press {
    pub action: usize, // the index in `PluginInfo::actions`
    pub area: Area,
    pub page: Option<usize>,
    pub lens: Lens,
}

/// How one part is moving
pub(crate) enum Pose {
    /// The standard line
    Leap(Leap),
    /// The look chosen in the settings
    Walk { walk: Walk, wave: Box<Heard> },
    Dial { dial: Dial, turn: Box<Turn> },
    Latch { latch: Latch, flip: Box<Flip> },
}

/// The waveform of the chosen sound. When a knob moves, it goes smoothly from the current shape to the new one
pub(crate) struct Heard {
    now: Wave,
    goal: Wave,
    pub due: bool, // the shape of the sound may have changed
    pub wait: f32, // seconds until it listens next
}

impl Heard {
    const PACE: f32 = 0.05;
    const EVERY: f32 = 1.0 / 15.0; // the gap between listening again while a knob keeps moving

    pub(crate) fn new(wave: Wave) -> Self {
        Heard { now: wave, goal: wave, due: false, wait: 0.0 }
    }
    pub(crate) fn hear(&mut self, wave: Wave) {
        (self.goal, self.due, self.wait) = (wave, false, Self::EVERY);
    }
    pub(crate) fn goal(&self) -> Wave {
        self.goal
    }
    pub(crate) fn is_moving(&self) -> bool {
        self.now != self.goal
    }
    /// true if the picture changes
    pub(crate) fn step(&mut self, seconds: f32) -> bool {
        self.wait = (self.wait - seconds).max(0.0);
        if !self.is_moving() {
            return false;
        }
        let near = 1.0 - (-seconds / Self::PACE).exp();
        let far = self.now.iter().zip(&self.goal).map(|(now, goal)| (goal - now).abs()).fold(0.0, f32::max);
        if far < 0.004 {
            self.now = self.goal;
        } else {
            self.now.iter_mut().zip(&self.goal).for_each(|(now, goal)| *now += (goal - *now) * near);
        }
        true
    }
    fn at(&self, phase: f32) -> f32 {
        let place = phase * CYCLE as f32;
        let i = place as usize;
        let (a, b) = (self.now[i % CYCLE], self.now[(i + 1) % CYCLE]);
        a + (b - a) * place.fract()
    }
}

/// What is in one screen
pub(crate) struct Face {
    info: &'static PluginInfo,
    pub width: f32,
    pub height: f32,
    pub parts: Vec<Part>,
    pub meters: Vec<Meter>,
    pub buttons: Vec<Press>,
    /// The name of the sound. None for a product without knobs
    pub bar: Option<Area>,
    pub bar_lens: Lens,
    /// Where the name of the product begins, and how wide it may get
    title: Option<(Point, f32, Lens)>,
    /// The names of the pages, with their left ends and widths. Empty if there is only one
    pub tabs: Vec<Word>,
    row: (Area, Lens), // where the names of the pages are
    pub list: f32, // where the rows of an opened list begin
}

/// A name put side by side with others, with its left end and width
type Word = (&'static str, f32, f32);

/// The part for a knob with steps, and how many columns it uses. Choices too wide for one use up to two; if still too wide, they open as a list
pub(crate) fn stepped(steps: &[&str]) -> (Kind, usize) {
    match need(steps) {
        _ if is_switch(steps) => (Kind::Switch, 1),
        need if need <= WIDE => (Kind::Pick, 1),
        need if need <= WIDE + STEP && steps.len() <= 4 => (Kind::Pick, 2),
        _ => (Kind::List, 1),
    }
}

/// Can a knob with these steps and this look be given a width? Not those that look the same at any width
pub fn takes_width(steps: &[&str], look: Option<&Look>) -> bool {
    !steps.is_empty() && !is_switch(steps) && !matches!(look, Some(Look::Dial(_)))
}
/// The least width in which all the names can be put side by side
fn need(steps: &[&str]) -> f32 {
    steps.iter().map(|step| font::width(step, NAME)).sum::<f32>() + 14.0 * (steps.len() as f32 - 1.0)
}
/// The part for a knob, and its width and height. `width` is the one that was asked for
fn shape(info: &ParamInfo, width: Option<f32>) -> (Kind, f32, f32) {
    if info.is_bypass() {
        return (Kind::Switch, WIDE, 32.0);
    }
    if info.curve != Curve::Step || turns(info) {
        return (if turns(info) { Kind::Turn } else { Kind::Knob }, WIDE, KNOB - 28.0);
    }
    let (kind, span) = stepped(info.steps);
    match width.filter(|_| kind != Kind::Switch) {
        None => (kind, WIDE + STEP * (span - 1) as f32, ROW - 14.0),
        Some(width) => (if need(info.steps) <= width { Kind::Pick } else { Kind::List }, width, ROW - 14.0),
    }
}
/// The width of a button. Long names use two columns
fn press_width(name: &str) -> f32 {
    if font::width(name, NAME) + 20.0 > WIDE { WIDE + STEP } else { WIDE }
}

/// The size that fits in the width `most`. Never smaller than NAME
fn smaller(text: &str, how: Type, most: f32) -> Type {
    Type { size: (how.size * most / font::width(text, how)).clamp(NAME.size, how.size), ..how }
}

/// Are the steps chosen by turning, in the place of a knob?
fn turns(info: &ParamInfo) -> bool {
    info.curve == Curve::Step && matches!(look_of(info), Some(Look::Dial(_)))
}
/// What goes in the place of knobs, and what is lined up below them
fn sorted(info: &PluginInfo, shown: &[usize]) -> (Vec<usize>, Vec<usize>) {
    shown.iter().partition(|&&i| info.params[i].curve != Curve::Step || turns(&info.params[i]))
}
/// How many columns. If there are several rows, all of them get about the same number
fn columns(info: &PluginInfo, shown: &[usize]) -> usize {
    let (knobs, picks) = sorted(info, shown);
    let even = knobs.len().div_ceil(knobs.len().div_ceil(COLUMNS).max(1));
    even.max(picks.len()).clamp(3, COLUMNS)
}
fn across(columns: usize) -> f32 {
    MARGIN * 2.0 + STEP * columns as f32 - (STEP - WIDE)
}

/// The last row of choices: the next free column, and where the row begins
type Room = Option<(usize, f32)>;

/// Lines up the parts from `top` down. Returns the parts, the bottom edge, and the space left in the last row
fn rows(info: &PluginInfo, shown: &[usize], columns: usize, page: Option<usize>, top: f32) -> (Vec<Part>, f32, Room) {
    let (knobs, picks) = sorted(info, shown);
    let (mut parts, mut y) = (Vec::new(), top);
    for row in knobs.chunks(columns) {
        for (i, &param) in row.iter().enumerate() {
            let kind = if turns(&info.params[param]) { Kind::Turn } else { Kind::Knob };
            parts.push(Part { kind, param, page, area: Area::of(MARGIN + STEP * i as f32, y, WIDE, KNOB - 28.0), lens: Lens::PLAIN });
        }
        y += KNOB;
    }
    let mut column = 0;
    for &param in &picks {
        let (kind, span) = stepped(info.params[param].steps);
        if column + span > columns {
            (column, y) = (0, y + ROW);
        }
        parts.push(Part { kind, param, page, area: Area::of(MARGIN + STEP * column as f32, y, WIDE + STEP * (span - 1) as f32, ROW - 14.0), lens: Lens::PLAIN });
        column += span;
    }
    if picks.is_empty() { (parts, y, None) } else { (parts, y + ROW, Some((column, y))) }
}

/// The least width of a meter. Narrower than this, some of them have no room for what they draw
pub fn least(gauge: &Gauge) -> f32 {
    STEP * span_of(gauge) as f32 - (STEP - WIDE)
}
/// How many columns a meter uses
fn span_of(gauge: &Gauge) -> usize {
    ((gauge.area.1 - gauge.area.0 + STEP - WIDE) / STEP).ceil() as usize
}
/// How many columns it takes to put the meters in one row. If they do not fit, the widest the window can be
fn spread(info: &PluginInfo) -> usize {
    info.readouts.iter().map(|r| span_of(r.look)).sum::<usize>().min(COLUMNS)
}
/// Puts the meters below the product's name, lined up with the columns of the knobs. Returns the meters and the bottom edge
fn shelf(info: &PluginInfo, columns: usize) -> (Vec<Meter>, f32) {
    let (mut meters, mut y, mut readout) = (Vec::new(), HEAD - 6.0, 0);
    let all = info.readouts;
    while readout < all.len() {
        // What goes in this row
        let (from, mut used) = (readout, 0);
        while readout < all.len() && (used == 0 || used + span_of(all[readout].look) <= columns) {
            used += span_of(all[readout].look);
            readout += 1;
        }
        // The free columns go to the rightmost broad one
        let broad = (from..readout).rev().find(|&i| all[i].look.is_broad());
        let (mut column, mut high) = (0, 0.0_f32);
        for (i, it) in all.iter().enumerate().take(readout).skip(from) {
            let span = span_of(it.look) + if broad == Some(i) { columns.saturating_sub(used) } else { 0 };
            let wide = STEP * span as f32 - (STEP - WIDE);
            let h = it.look.gauge(it, wide).size().1;
            let area = Area::of(MARGIN + STEP * column as f32, y + CAPTION, wide, h);
            meters.push(Meter { shows: Shows::Readout(i), area, page: None, lens: Lens::PLAIN });
            (column, high) = (column + span, high.max(CAPTION + h + 8.0));
        }
        y += high;
    }
    (meters, if all.is_empty() { HEAD } else { y + 6.0 })
}

/// Puts the buttons in line with the columns of the knobs. Long names use two columns. Returns the places and the bottom edge.
/// If they all fit to the right of the choices, they go there (the text and the line below it line up). If not, they go in the bottom row
fn bottom(info: &PluginInfo, columns: usize, top: f32, room: Room) -> (Vec<Press>, f32) {
    let span_of = |name| if press_width(name) > WIDE { 2 } else { 1 };
    let need: usize = info.actions.iter().map(|action| span_of(action.name)).sum();
    let room = room.filter(|(column, _)| column + need <= columns);
    let (mut areas, (mut column, mut y)) = (Vec::new(), room.map_or((0, top + 2.0), |(column, y)| (column, y - 4.0)));
    for (i, action) in info.actions.iter().enumerate() {
        let span = span_of(action.name);
        if column + span > columns {
            (column, y) = (0, y + PRESS.1);
        }
        let area = Area::of(MARGIN + STEP * column as f32, y, WIDE + STEP * (span - 1) as f32, PRESS.0);
        areas.push(Press { action: i, area, page: None, lens: Lens::PLAIN });
        column += span;
    }
    (areas, if info.actions.is_empty() || room.is_some() { top } else { y + PRESS.1 + 2.0 })
}

/// Puts names side by side from the left. If they do not fit, each gets the same width
fn side_by_side(names: impl Iterator<Item = &'static str> + Clone, room: f32) -> Vec<Word> {
    let count = names.clone().count() as f32;
    let widths = names.clone().map(|name| font::width(name, NAME)).collect::<Vec<_>>();
    let gap = ((room - widths.iter().sum::<f32>()) / (count - 1.0).max(1.0)).min(26.0);
    if gap < 12.0 {
        let one = room / count;
        return names.enumerate().map(|(i, name)| (name, one * i as f32, widths[i].min(one - 12.0))).collect();
    }
    let mut next = 0.0;
    let place = |(name, wide)| {
        let x = next;
        next += wide + gap;
        (name, x, wide)
    };
    names.zip(widths).map(place).collect()
}

impl Face {
    /// The screen as `[[place]]` says, or the standard one without any
    pub(crate) fn new(info: &'static PluginInfo) -> Self {
        if info.ui.places.is_empty() { Face::standard(info) } else { Face::placed(info) }
    }

    /// The screen in which only what is written stands, just where it is written
    fn placed(info: &'static PluginInfo) -> Self {
        let empty = (Area::of(0.0, 0.0, 0.0, 0.0), Lens::PLAIN);
        let mut face = Face { info, width: 0.0, height: 0.0, parts: Vec::new(), meters: Vec::new(), buttons: Vec::new(), bar: None, bar_lens: Lens::PLAIN, title: None, tabs: Vec::new(), row: empty, list: HEAD };
        let (mut end, mut is_split) = (at(0.0, 0.0), false);
        for place in info.ui.places {
            let PlaceInfo { at: (x, y), scale, width, page, .. } = *place;
            let lens = Lens { corner: at(x, y), scale };
            let area = |wide: f32, high: f32| Area::of(x, y, width.unwrap_or(wide), high);
            let whole = match &place.what {
                What::Param(n) => {
                    let Some(param) = info.params.iter().position(|p| p.n == *n) else { continue };
                    let (kind, wide, high) = shape(&info.params[param], width);
                    let area = Area::of(x, y, wide, high);
                    face.parts.push(Part { kind, param, page, area, lens });
                    area
                }
                What::Readout(readout) => {
                    let look = info.readouts[*readout].look;
                    let wide = width.filter(|_| look.is_broad()).unwrap_or(least(look));
                    let high = look.gauge(&info.readouts[*readout], wide).size().1;
                    face.meters.push(Meter { shows: Shows::Readout(*readout), area: Area::of(x, y + CAPTION, wide, high), page, lens });
                    Area::of(x, y, wide, CAPTION + high)
                }
                What::Own(own) => {
                    let (wide, high) = own::make(info, own).size();
                    let moves = own.params.iter().filter_map(|n| info.params.iter().position(|p| p.n == *n)).collect();
                    let area = Area::of(x, y, wide, high);
                    face.meters.push(Meter { shows: Shows::Own(own, moves), area, page, lens });
                    area
                }
                What::Action(action) => {
                    let area = area(press_width(info.actions[*action].name), PRESS.0);
                    face.buttons.push(Press { action: *action, area, page, lens });
                    area
                }
                What::Title => {
                    let area = area(font::width(info.name.to_str().unwrap_or_default(), TITLE) + 0.5, 24.0);
                    face.title = Some((at(x, y + 18.0), area.x1 - area.x0, lens));
                    area
                }
                What::Sounds => {
                    let area = area(NAMED.1, 34.0);
                    if info.params.iter().any(|p| counts(p.id)) {
                        (face.bar, face.bar_lens) = (Some(area), lens);
                    }
                    area
                }
                What::Pages => {
                    let names = || info.pages.iter().map(|page| page.name);
                    let area = area(names().map(|name| font::width(name, NAME) + 26.0).sum(), 34.0);
                    (face.tabs, face.row) = (side_by_side(names(), area.x1 - area.x0), (area, lens));
                    area
                }
            };
            let whole = lens.real(whole);
            end = at(end.x.max(whole.x1), end.y.max(whole.y1));
            is_split |= whole.y0 < HEAD - 14.0 && whole.y1 > HEAD;
        }
        let (width, height) = info.ui.size.map_or((end.x + MARGIN, end.y + MARGIN), |(width, height)| (width.into(), height.into()));
        // An opened list leaves a row at the top as it is, like in the standard window. If there is none, or no room below it, it covers everything
        let list = if is_split || height - HEAD - 6.0 < LINE * 3.0 { 14.0 } else { HEAD };
        Face { width, height, list, ..face }
    }

    /// The standard screen. Knobs go at the top and choices below, and Bypass goes on the right of the row of the name
    pub(crate) fn standard(info: &'static PluginInfo) -> Self {
        let is_hidden = |i: usize| info.ui.hidden.contains(&info.params[i].n);
        let find = |&n: &u32| info.params.iter().position(|p| p.n == n && !p.is_bypass()).filter(|&i| !is_hidden(i));
        let pages: Vec<Vec<usize>> = info.pages.iter().map(|page| page.params.iter().filter_map(find).collect()).collect();
        let mut every = pages.concat();
        if every.is_empty() {
            let is_shown = |own: bool| move |&i: &usize| info.params[i].slot.is_some() == own && !info.params[i].is_bypass() && !is_hidden(i);
            every = (0..info.params.len()).filter(is_shown(true)).chain((0..info.params.len()).filter(is_shown(false))).collect();
        }
        let own = columns(info, &every);
        let named = info.params.iter().any(|p| counts(p.id));
        // The name of the product, that of the sound and Bypass go side by side
        let title = font::width(info.name.to_str().unwrap_or_default(), TITLE);
        let least = if named { (1..=COLUMNS).find(|&count| across(count) >= MARGIN * 2.0 + title + 32.0 + NAMED.0 + WIDE).unwrap_or(COLUMNS) } else { 1 };
        let mut count = own.max(spread(info)).max(least);
        let (mut meters, mut top) = shelf(info, count);
        let (mut parts, mut height, room) = rows(info, &every, own, None, top);
        let (mut buttons, mut end) = bottom(info, count, height, room);
        let mut tabs = Vec::new();
        // If the pages were only split automatically, everything is shown on one sheet as long as it fits
        if pages.len() > 1 && !(info.auto_pages && end <= TALL) {
            count = pages.iter().map(|page| columns(info, page)).max().unwrap_or(own).max(spread(info)).max(least);
            (meters, top) = shelf(info, count);
            tabs = side_by_side(info.pages.iter().map(|page| page.name), across(count) - MARGIN * 2.0);
            (parts, height) = (Vec::new(), 0.0);
            for (i, page) in pages.iter().enumerate() {
                let (more, bottom, _) = rows(info, page, columns(info, page), Some(i), top + TABS);
                parts.extend(more);
                height = bottom.max(height);
            }
            (buttons, end) = self::bottom(info, count, height, None); // into the row below, so that they are seen in the same place on every page
        }
        let width = across(count);
        if let Some(param) = info.params.iter().position(ParamInfo::is_bypass).filter(|&i| !is_hidden(i)) {
            parts.push(Part { kind: Kind::Switch, param, page: None, area: Area::of(width - MARGIN - WIDE, 14.0, WIDE, 32.0), lens: Lens::PLAIN });
        }
        // In the middle of the window, as long as it does not touch what is on either side
        let (from, till) = (MARGIN + title + 16.0, width - MARGIN - WIDE - 16.0);
        let wide = (till - from).clamp(NAMED.0, NAMED.1);
        let x = (0.5 * (width - wide)).min(till - wide).max(from.min(till - wide));
        let bar = named.then(|| Area::of(x, 14.0, wide, 34.0));
        // The name of the sound is on the right of the title, or else Bypass
        let most = bar.map_or(width - MARGIN * 3.0 - WIDE, |bar| bar.x0 - 16.0 - MARGIN);
        let row = (Area::of(MARGIN, top - 4.0, width - MARGIN * 2.0, 34.0), Lens::PLAIN);
        Face { info, width, height: end + FOOT, parts, meters, buttons, bar, bar_lens: Lens::PLAIN, title: Some((at(MARGIN, 36.0), most, Lens::PLAIN)), tabs, row, list: HEAD }
    }

    /// The size of the window at 100 %: `ui.size`, or what the parts need
    pub(crate) fn size(&self) -> (f32, f32) {
        self.info.ui.size.map_or((self.width, self.height), |(width, height)| (width.into(), height.into()))
    }
    /// How large the parts are drawn at 100 % so that they fit in that size, and how far they are then from the top left, before scaling
    pub(crate) fn fitted(&self) -> (f32, Point) {
        let (width, height) = self.size();
        let scale = (width / self.width).min(height / self.height);
        let spare = |size: f32, own: f32| ((size / scale - own) * 0.5).max(0.0);
        (scale, at(spare(width, self.width), spare(height, self.height)))
    }

    /// The parts of the screen, one after another: knobs, meters and parts of the product, buttons, and then the names (of the product, the sound, the pages)
    pub(crate) fn place(&self, index: usize) -> Option<Place> {
        let (scale, shift) = self.fitted();
        let put = |kind: i32, param: usize, page: Option<usize>, lens: Lens, a: Area| {
            let page = page.map_or(-1, |page| page as i32);
            let (x, y) = ((a.x0 + shift.x) * scale, (a.y0 + shift.y) * scale);
            Place { kind, param: param as u32, page, x, y, width: (a.x1 - a.x0) * scale, height: (a.y1 - a.y0) * scale, scale: scale * lens.scale, ..Place::default() }
        };
        if let Some(part) = self.parts.get(index) {
            let kind = match part.kind {
                Kind::Knob => 0,
                Kind::Switch => 1,
                Kind::Turn | Kind::Pick | Kind::List => 2,
            };
            return Some(put(kind, self.info.params[part.param].n as usize, part.page, part.lens, part.lens.real(part.area)));
        }
        let index = index - self.parts.len();
        if let Some(meter) = self.meters.get(index) {
            let area = meter.lens.real(meter.area);
            return Some(match &meter.shows {
                Shows::Readout(readout) => put(3, *readout, meter.page, meter.lens, Area { y0: area.y0 - CAPTION * meter.lens.scale, ..area }),
                Shows::Own(own, _) => {
                    let which = self.info.ui.places.iter().position(|place| matches!(&place.what, What::Own(other) if std::ptr::eq(other, *own)));
                    let mut place = put(5, which.unwrap_or_default(), meter.page, meter.lens, area);
                    place.count = own.params.len().min(MOVED) as i32;
                    place.params.iter_mut().zip(own.params).for_each(|(to, n)| *to = *n);
                    place
                }
            });
        }
        let index = index - self.meters.len();
        if let Some(press) = self.buttons.get(index) {
            return Some(put(4, press.action, press.page, press.lens, press.lens.real(press.area)));
        }
        let title = self.title.map(|(p, most, lens)| (6, lens, lens.real(Area::of(p.x, p.y - 18.0, most, 24.0))));
        let bar = self.bar.map(|area| (7, self.bar_lens, self.bar_lens.real(area)));
        let row = (!self.tabs.is_empty()).then(|| (8, self.row.1, self.row.1.real(self.row.0)));
        [title, bar, row].into_iter().flatten().nth(index - self.buttons.len()).map(|(kind, lens, area)| put(kind, 0, None, lens, area))
    }

    /// Where the thick line is going (start and end)
    pub(crate) fn goal(&self, part: &Part, values: &[f64]) -> (f32, f32) {
        let (info, value) = (&self.info.params[part.param], values[part.param]);
        match part.kind {
            Kind::Knob => {
                let (zero, value) = (zero_of(info), value.clamp(0.0, 1.0));
                let (from, to) = (value.min(zero) as f32, value.max(zero) as f32);
                // 4 degrees are always painted, so that you can see where it is even at 0
                let least = 4.0 / 270.0;
                let middle = ((from + to) * 0.5).clamp(least * 0.5, 1.0 - least * 0.5);
                let half = ((to - from) * 0.5).max(least * 0.5);
                ((middle - half).max(0.0) * REACH, (middle + half).min(1.0) * REACH)
            }
            Kind::Switch => (0.0, if value >= 0.5 { SLOT } else { 0.0 }),
            Kind::Pick => words(info, part.area).nth(value as usize).map_or((0.0, 0.0), |(_, x, wide)| (x, x + wide)),
            Kind::Turn | Kind::List => (0.0, 0.0),
        }
    }

    /// How it is once it has stopped moving. `wave` is the waveform until the sound has been heard
    pub(crate) fn pose(&self, part: &Part, values: &[f64], wave: impl Fn() -> Wave) -> Pose {
        let (info, value) = (&self.info.params[part.param], values[part.param]);
        match look_of(info) {
            Some(Look::Gait(gait)) if part.kind == Kind::Pick => {
                let places: Vec<Ends> = words(info, part.area).map(|(_, x, wide)| (x, x + wide)).collect();
                Pose::Walk { walk: Walk::new(gait, places, part.area.x1 - part.area.x0, value as usize), wave: Box::new(Heard::new(wave())) }
            }
            Some(Look::Dial(dial)) => Pose::Dial { dial, turn: Box::new(Turn::new(value as f32, zero_of(info) as f32, info.steps.len())) },
            Some(Look::Latch(latch)) => Pose::Latch { latch, flip: Box::new(latch.start(value >= 0.5)) },
            Some(Look::Gait(_)) | None => Pose::Leap(Leap::at(self.goal(part, values))),
        }
    }

    /// For the chosen look of a knob, its size and the place of (0, 0)
    pub(crate) fn fit(&self, index: usize, dial: &Dial) -> (Fit, Point) {
        let area = self.parts[index].area;
        match dial.form {
            Form::Flat => (Fit { size: WIDE, long: WIDE, low: true }, at(area.x0, area.y0 + if dial.steps { FLAT - 12.0 } else { FLAT })),
            Form::Round | Form::Tight => (Fit { size: RING, long: STEP - 10.0, low: true }, middle(area)),
        }
    }

    /// The name of the product
    pub(crate) fn title(&self, paper: &Paper) -> Vec<Mark> {
        let Some((from, most, lens)) = self.title else { return Vec::new() };
        lens.paper(paper).draw(|to| to.fitted(self.info.name.to_str().unwrap_or_default(), from, TITLE, INK, Side::Left, most))
    }

    /// One meter, and its name
    pub(crate) fn meter(&self, index: usize, paper: &Paper, piece: &dyn Piece, focus: bool) -> Vec<Mark> {
        let Meter { shows, area, lens, .. } = &self.meters[index];
        lens.paper(paper).draw(|to| {
            if let Shows::Readout(readout) = shows {
                to.fitted(self.info.readouts[*readout].name, at(area.x0, area.y0 - 6.0), NAME, INK, Side::Left, area.x1 - area.x0);
            }
            let from = self.meter_from(index);
            to.shifted(from.x, from.y, |to| piece.draw(to));
            if focus {
                let (x, y) = (area.x0 - 9.0, (area.y0 + area.y1) * 0.5);
                to.line(at(x, y - 7.0), at(x, y + 7.0), 3.0, INK);
            }
        })
    }
    /// The place of (0, 0) as the meter itself counts
    pub(crate) fn meter_from(&self, index: usize) -> Point {
        let Meter { shows, area, .. } = &self.meters[index];
        match shows {
            Shows::Readout(readout) => at(area.x0 - self.info.readouts[*readout].look.area.0, area.y0),
            Shows::Own(..) => at(area.x0, area.y0),
        }
    }
    /// What the meter is about
    pub(crate) fn reading(&self, index: usize) -> Option<Reading> {
        self.meters[index].readout().map(|readout| self.info.readouts[readout].reading)
    }
    pub(crate) fn piece(&self, index: usize) -> Box<dyn Piece> {
        let Meter { shows, area, .. } = &self.meters[index];
        match shows {
            Shows::Readout(readout) => self.info.readouts[*readout].look.gauge(&self.info.readouts[*readout], area.x1 - area.x0),
            Shows::Own(own, _) => own::make(self.info, own),
        }
    }
    /// The button at that place on that page. It may be off by a little. Of several on top of each other, the last one is at the front
    pub(crate) fn button(&self, page: usize, p: Point, spare: f32) -> Option<usize> {
        self.buttons.iter().rposition(|press| press.page.is_none_or(|own| own == page) && press.lens.real(press.area).grown(spare).has(p))
    }
    /// The meter, or part of the product, at that place on that page. Knobs and buttons stand in front of them
    pub(crate) fn over(&self, page: usize, p: Point) -> Option<usize> {
        if self.hit(page, p, 0.0).is_some() || self.button(page, p, 0.0).is_some() {
            return None;
        }
        self.meters.iter().rposition(|meter| meter.page.is_none_or(|own| own == page) && meter.lens.real(meter.area).has(p))
    }

    /// The list of what to draw for one part. `values` are host values, in the same order as `params`
    pub(crate) fn shapes(&self, index: usize, paper: &Paper, values: &[f64], pose: &Pose, mood: Mood) -> Vec<Mark> {
        let part = &self.parts[index];
        let (info, value) = (&self.info.params[part.param], values[part.param]);
        part.lens.paper(paper).draw(|to| {
            match pose {
                Pose::Leap(leap) => match (part.kind, leap.ends()) {
                    (Kind::Knob | Kind::Turn, ends) => {
                        to.ring(middle(part.area), RING, 0.0, 1.0, THIN, FAINT);
                        to.ring(middle(part.area), RING, ends.0 / REACH, ends.1 / REACH, BOLD, INK);
                        to.figure(part.area, info, value, Form::Round, mood.typing);
                    }
                    (Kind::Switch, ends) if info.is_bypass() => to.bypass(part.area, info, ends),
                    (Kind::Switch, ends) => to.switch(part.area, info, ends),
                    (Kind::Pick, ends) => to.names(part.area, &words(info, part.area).collect::<Vec<_>>(), ends, leap.thick()),
                    (Kind::List, _) => to.list(part.area, info, value),
                },
                Pose::Walk { walk, wave } => {
                    to.shifted(part.area.x0, part.area.y0 + 32.0, |to| walk.draw(to, info.steps, &|phase| wave.at(phase)));
                }
                Pose::Dial { dial, turn } => {
                    let (fit, from) = self.fit(index, dial);
                    to.shifted(from.x, from.y, |to| dial.draw(turn, &fit, to));
                    to.figure(part.area, info, value, dial.form, mood.typing);
                }
                Pose::Latch { latch, flip } => {
                    to.shifted(part.area.x0, part.area.y0 + 14.5, |to| latch.draw(flip, SLOT, to));
                    to.beside(part.area, info, flip.lit());
                }
            }
            if mood.focus {
                to.focus(part, info);
            }
        })
    }

    pub(crate) fn info(&self) -> &'static PluginInfo {
        self.info
    }
    pub(crate) fn param(&self, index: usize) -> &'static ParamInfo {
        &self.info.params[self.parts[index].param]
    }

    /// The part at that place on that page. It may be off by `spare`
    pub(crate) fn hit(&self, page: usize, p: Point, spare: f32) -> Option<usize> {
        self.parts.iter().rposition(|part| part.page.is_none_or(|own| own == page) && part.lens.real(part.area).grown(spare).has(p))
    }
    /// The row of the page names. The thick line is under the current page
    pub(crate) fn tabs(&self, paper: &Paper, line: &Leap) -> Vec<Mark> {
        self.row.1.paper(paper).draw(|to| to.names(self.row.0, &self.tabs, line.ends(), line.thick()))
    }
    pub(crate) fn tab_line(&self, page: usize) -> (f32, f32) {
        self.tabs.get(page).map_or((0.0, 0.0), |(_, x, wide)| (*x, x + wide))
    }
    /// The name of the page at that place
    pub(crate) fn tab(&self, p: Point) -> Option<usize> {
        let (area, lens) = self.row;
        let p = lens.near(p);
        if self.tabs.is_empty() || !(area.y0..area.y1).contains(&p.y) {
            return None;
        }
        self.tabs.iter().position(|(_, x, wide)| (area.x0 + x - 8.0..area.x0 + x + wide + 8.0).contains(&p.x))
    }
    /// Where the name of a page is
    #[cfg(any(windows, target_os = "macos", test))]
    pub(crate) fn tab_area(&self, page: usize) -> Option<Area> {
        let ((area, lens), &(_, x, wide)) = (self.row, self.tabs.get(page)?);
        Some(lens.real(Area { x0: area.x0 + x - 8.0, x1: area.x0 + x + wide + 8.0, ..area }))
    }
    /// Is it the row of a knob's name? Pressing it lets you type a number
    pub(crate) fn is_label(&self, index: usize, p: Point) -> bool {
        let part = &self.parts[index];
        part.kind == Kind::Knob && part.lens.near(p).y > part.area.y0 + LABEL
    }
    /// The nearest of the names side by side
    pub(crate) fn word(&self, index: usize, p: Point) -> usize {
        let Part { area, lens, .. } = self.parts[index];
        let p = lens.near(p);
        let away = |(_, x, wide): (&str, f32, f32)| (p.x - area.x0 - x - wide * 0.5).abs() - wide * 0.5;
        words(self.param(index), area).map(away).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |(i, _)| i)
    }
}

impl Paper {
    pub(crate) fn draw(&self, draw: impl FnOnce(&mut Sheet)) -> Vec<Mark> {
        let mut to = Sheet::new(&self.theme, self.zoom);
        to.shifted(self.shift.x, self.shift.y, draw);
        to.out
    }
}

/// The look chosen in the settings. None if it cannot be used for this knob
fn look_of(info: &ParamInfo) -> Option<Look> {
    info.look.copied().filter(|look| look.suits(info.steps))
}
/// Where the thick line starts to grow. With both minus and plus, it grows from 0
fn zero_of(info: &ParamInfo) -> f64 {
    let both = info.min < 0.0 && info.max > 0.0 && !matches!(info.curve, Curve::Fader | Curve::Step);
    if both { info.to_host(0.0) } else { 0.0 }
}
/// The center of a knob's ring
fn middle(area: Area) -> Point {
    at((area.x0 + area.x1) * 0.5, area.y0 + 49.0)
}

/// The steps shown side by side
fn words(info: &ParamInfo, area: Area) -> impl Iterator<Item = Word> {
    let widths: Vec<f32> = info.steps.iter().map(|step| font::width(step, NAME)).collect();
    let room = (area.x1 - area.x0 - widths.iter().sum::<f32>()) / (widths.len() as f32 - 1.0).max(1.0);
    let mut next = 0.0;
    info.steps.iter().zip(widths).map(move |(step, wide)| {
        let x = next;
        next += wide + room.min(26.0);
        (*step, x, wide)
    })
}

/// Ways of drawing used only on the standard screen
impl Sheet<'_> {
    /// Puts up a short line beside the part that the keys move. On the left, and on the right for Bypass
    fn focus(&mut self, part: &Part, info: &ParamInfo) {
        let y = match part.kind {
            Kind::Knob | Kind::Turn => part.area.y0 + 99.0,
            _ if info.is_bypass() => part.area.y0 + 17.0,
            _ => part.area.y0 + 14.0,
        };
        let x = if info.is_bypass() { part.area.x1 + 8.0 } else { part.area.x0 - 9.0 };
        self.line(at(x, y - 7.0), at(x, y + 7.0), 3.0, INK);
    }

    /// The number and the name of a knob
    fn figure(&mut self, area: Area, info: &ParamInfo, value: f64, form: Form, typing: Option<&Typing>) {
        let mid = middle(area);
        self.fitted(info.name, at(mid.x, mid.y + RING + 9.0), NAME, INK, Side::Middle, STEP - 14.0);
        // The size of the number, the width it may take, and how far the line reaches
        let (how, room, most) = match form {
            Form::Round => (VALUE, 70.0, 74.0),
            Form::Tight => (Type { size: 18.0, ..VALUE }, 36.0, 38.0),
            Form::Flat => (VALUE, 70.0, WIDE),
        };
        if let Some(typing) = typing {
            // While typing, a line is drawn under the number and an upright line at its end. If it cannot be read, the lines take the alarm color
            let shade = if typing.wrong { ALARM } else { INK };
            let wide = font::width(&typing.text, how).min(room);
            let q = how.size / VALUE.size;
            self.fitted(&typing.text, at(mid.x, mid.y + 8.0), how, INK, Side::Middle, room);
            self.line(at(mid.x + wide * 0.5 + 2.5, mid.y + 8.0 - 21.0 * q), at(mid.x + wide * 0.5 + 2.5, mid.y + 10.0), 1.6, shade);
            let half = if form == Form::Tight { 16.0 } else { 24.0 };
            self.line(at(mid.x - half, mid.y + 17.0), at(mid.x + half, mid.y + 17.0), 2.4, shade);
            return;
        }
        let shown = info.format(value);
        if info.curve == Curve::Step {
            return match form {
                Form::Flat => self.fitted(&shown, at(mid.x, mid.y - 7.0), smaller(&shown, how, most), INK, Side::Middle, most),
                _ => self.inside(&shown, mid, how, most),
            };
        }
        // The number and the unit are split, and the unit goes below in small type. % goes right under the number
        let split = shown.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c))).filter(|&i| i > 0);
        let (number, unit) = split.map_or((shown.as_str(), ""), |i| shown.split_at(i));
        let unit = unit.trim();
        if form == Form::Flat {
            // Above the line, with the number and the unit in one row
            let gap = if unit.is_empty() { 0.0 } else { 4.0 + font::width(unit, UNIT) };
            let wide = font::width(number, how).min(most - gap);
            let x = mid.x - (wide + gap) * 0.5;
            self.fitted(number, at(x, mid.y + 8.0), how, INK, Side::Left, most - gap);
            return self.text(unit, at(x + wide + 4.0, mid.y + 8.0), UNIT, SOFT, Side::Left);
        }
        let lower = if form == Form::Tight { 7.0 } else if unit.is_empty() { 9.5 } else { 8.0 };
        self.fitted(number, at(mid.x, mid.y + lower), how, INK, Side::Middle, most);
        let (small, under) = if form == Form::Tight { (MARKS, 20.0) } else { (UNIT, 25.0) };
        self.text(unit, at(mid.x, mid.y + under), small, SOFT, Side::Middle);
    }

    /// The name of a step, inside the ring. If one row would be too small, it is split between words into two
    fn inside(&mut self, name: &str, mid: Point, how: Type, most: f32) {
        let low = most * 0.9; // the width that can be used above and below when there are two rows
        let broad = |(a, b): (&str, &str)| font::width(a, how).max(font::width(b, how));
        let halves = name.match_indices(' ').map(|(i, _)| (&name[..i], &name[i + 1..])).min_by(|a, b| broad(*a).total_cmp(&broad(*b)));
        if font::width(name, how) * 0.78 > most
            && let Some(two) = halves
        {
            let how = Type { size: (how.size * low / broad(two)).clamp(NAME.size, how.size * 0.7), ..how };
            self.fitted(two.0, at(mid.x, mid.y - 2.5), how, INK, Side::Middle, low);
            return self.fitted(two.1, at(mid.x, mid.y + how.size * 1.02 - 2.5), how, INK, Side::Middle, low);
        }
        let how = smaller(name, how, most);
        self.fitted(name, at(mid.x, mid.y + how.size * 0.35), how, INK, Side::Middle, most);
    }

    /// Puts names side by side and makes the line under the chosen one thick. `thick` is how many times as thick
    fn names(&mut self, area: Area, words: &[Word], (from, to): (f32, f32), thick: f32) {
        let y = area.y0 + 19.0;
        self.line(at(area.x0, y + 13.0), at(area.x1, y + 13.0), THIN, FAINT);
        for &(step, x, wide) in words {
            // The more of the line is under it, the darker and bolder it gets
            let on = ((to.min(x + wide) - from.max(x)) / wide).clamp(0.0, 1.0);
            self.fitted(step, at(area.x0 + x, y), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Left, wide + 0.5);
        }
        self.line(at(area.x0 + from, y + 13.0), at(area.x0 + to, y + 13.0), UNDER * thick, INK);
    }

    fn list(&mut self, area: Area, info: &ParamInfo, value: f64) {
        let y = area.y0 + 19.0;
        self.fitted(&info.format(value), at(area.x0, y), NAME, INK, Side::Left, area.x1 - area.x0 - 18.0);
        let mid = at(area.x1 - 6.0, y - 4.0);
        self.path([at(mid.x - 4.2, mid.y - 2.0), at(mid.x, mid.y + 2.2), at(mid.x + 4.2, mid.y - 2.0)], 1.4, INK);
        self.line(at(area.x0, y + 13.0), at(area.x1, y + 13.0), THIN, FAINT);
    }

    fn switch(&mut self, area: Area, info: &ParamInfo, (_, to): (f32, f32)) {
        self.slot(at(area.x0, area.y0 + 14.5), to, INK);
        self.beside(area, info, to / SLOT);
    }
    /// The name on the right of a switch. The more it is on, the darker and bolder
    fn beside(&mut self, area: Area, info: &ParamInfo, on: f32) {
        self.fitted(info.name, at(area.x0 + SLOT + 8.0, area.y0 + 19.0), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Left, WIDE - SLOT - 8.0);
    }

    /// The line of a switch. When turned on, a thick line grows from the left
    fn slot(&mut self, from: Point, to: f32, shade: Shade) {
        self.line(from, at(from.x + SLOT, from.y), THIN, FAINT);
        if to > 0.0 {
            self.line(from, at(from.x + to, from.y), BOLD, shade);
        }
    }

    /// On the right of the row of the name. While it is on, the sound passes straight through, so it takes the alarm color
    fn bypass(&mut self, area: Area, info: &ParamInfo, (_, to): (f32, f32)) {
        let (y, on) = (area.y0 + 22.0, to / SLOT);
        self.text(info.name, at(area.x1, y), between(PLAIN, NAME, on), INK.times(0.6 + 0.4 * on), Side::Right);
        self.slot(at(area.x1 - font::width(info.name, NAME) - 8.0 - SLOT, y - 4.5), to, ALARM);
    }
}
