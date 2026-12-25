//! A button of the window. All it holds is where it was pressed and three clocks. The formulas in `beat` decide the shape

use crate::view::beat::{Beat, Look};
use crate::view::line::{Area, Point, at};
use crate::view::motion::Spring;
use crate::view::piece::{Phase, Touch};
use crate::view::sheet::{INK, Sheet};

const HOLD: f32 = 0.9; // seconds until a hold counts
const SPILL: f32 = 24.0; // this far outside while pressed calls it off
const DONE: f32 = 0.995; // it is over once the progress is this far
const LEAST: f32 = 0.055; // however quick the press, it sinks for this long before it lets go (seconds). So that the press can be seen
const AFTER: f32 = 1.0; // the length of the movement after it ends (seconds)

/// How it is pressed
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feel {
    /// Counts when it is pressed and released
    Press,
    /// Counts when it is held to the end
    Hold,
    /// Counts when released at once, and also when held. For showing both movements in the list of parts
    Either,
}

impl Feel {
    /// The seconds from the press until the line of the hold starts to move on
    fn wait(self) -> f32 {
        match self {
            Feel::Press => f32::INFINITY,
            Feel::Hold => 0.0,
            Feel::Either => 0.32,
        }
    }
}

/// How it is being pressed. What to do in which situation is all written in [`next`]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Push {
    /// Released
    Rest,
    /// Pressed with a finger
    Down,
    /// Held with a finger, and the line of the hold is moving on
    Filling,
    /// The line of a hold started with Enter moves on by itself
    Alone,
}
/// What happens
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    Down,
    Enter,
    /// It was held until the line of the hold started to move on
    Wait,
    /// Released on the button
    Up,
    /// Moved outside, was taken away, or Escape was pressed
    Lost,
    /// The line of the hold reached the end
    Full,
    /// The work of the product ended
    Done,
}
/// What to do
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Do {
    Nothing,
    /// Start to sink
    Sink,
    /// Sink and count at once
    Tap,
    /// Count
    Fire,
    /// Count, and show the movement at the end
    Complete,
    /// Show only the movement at the end
    Finish,
}

/// Every cell of the table. If a state or an event is added, it does not build until all of its cells are decided
pub(crate) const fn next(push: Push, feel: Feel, turn: Turn) -> (Push, Do) {
    use Feel::{Either, Hold, Press};
    use Push::{Alone, Down, Filling, Rest};
    match (turn, push, feel) {
        (Turn::Down, Rest | Down | Filling | Alone, Press | Hold | Either) => (Down, Do::Sink),

        (Turn::Enter, Rest, Press | Either) => (Rest, Do::Tap),
        (Turn::Enter, Rest, Hold) => (Alone, Do::Sink),
        (Turn::Enter, Down | Filling | Alone, Press | Hold | Either) => (push, Do::Nothing),

        (Turn::Wait, Down, Hold | Either) => (Filling, Do::Nothing),
        (Turn::Wait, Down, Press) => (Down, Do::Nothing),
        (Turn::Wait, Rest | Filling | Alone, Press | Hold | Either) => (push, Do::Nothing),

        (Turn::Up, Down, Press | Either) => (Rest, Do::Fire),
        (Turn::Up, Down, Hold) => (Rest, Do::Nothing),
        (Turn::Up, Filling, Press | Hold | Either) => (Rest, Do::Nothing),
        (Turn::Up, Rest | Alone, Press | Hold | Either) => (push, Do::Nothing),

        (Turn::Lost, Rest | Down | Filling | Alone, Press | Hold | Either) => (Rest, Do::Nothing),

        (Turn::Full, Filling | Alone, Press | Hold | Either) => (Rest, Do::Complete),
        (Turn::Full, Rest | Down, Press | Hold | Either) => (push, Do::Nothing),

        (Turn::Done, Rest, Press | Hold | Either) => (Rest, Do::Finish),
        // If it is in the middle of a press, that press is not cleared
        (Turn::Done, Down | Filling | Alone, Press | Hold | Either) => (push, Do::Nothing),
    }
}

/// How one button is moving
pub(crate) struct Button {
    name: &'static str,
    feel: Feel,
    look: &'static Look,
    push: Push,
    beat: Beat,
    lap: f32, // how much of the hold is done
    goal: f32, // the progress the product showed
    way: Spring,
}

impl Button {
    pub(crate) fn new(name: &'static str, look: &'static Look, feel: Feel, area: Area) -> Self {
        Button { name, feel, look, push: Push::Rest, beat: Beat::still(area), lap: 0.0, goal: 0.0, way: Spring::new(0.0) }
    }

    /// Changes how it is being pressed to match what happened. Returns whether it counted
    fn turn(&mut self, turn: Turn, at: Point) -> bool {
        let act;
        (self.push, act) = next(self.push, self.feel, turn);
        match act {
            Do::Nothing => {}
            Do::Sink => self.sink(at),
            Do::Tap => {
                self.sink(at);
                self.beat.fired = true;
            }
            Do::Fire => self.beat.fired = true,
            Do::Complete | Do::Finish => self.finish(),
        }
        matches!(act, Do::Tap | Do::Fire | Do::Complete)
    }
    fn sink(&mut self, Point { x, y }: Point) {
        let Beat { area, .. } = self.beat;
        let start = self.beat.push(0.0, 0.0, 0.05).clamp(0.0, 1.0);
        self.beat = Beat { from: at(x.clamp(area.x0, area.x1), y.clamp(area.y0, area.y1)), held: 1.0e-4, start, gone: -1.0, fired: false, full: -1.0, ..self.beat };
    }
    /// Reached the end
    fn finish(&mut self) {
        self.lap = 0.0;
        self.beat = Beat { held: 0.0, start: 0.0, gone: -1.0, fired: false, full: 0.0, ..self.beat };
    }

    /// true if it counted. A hold counts not here but in `step`
    pub(crate) fn touch(&mut self, touch: &Touch) -> bool {
        let out = !self.beat.area.grown(SPILL).has(touch.at);
        let turn = match touch.phase {
            Phase::Down => Turn::Down,
            Phase::Up if !out => Turn::Up,
            Phase::Up | Phase::Leave => Turn::Lost,
            Phase::Move if out => Turn::Lost,
            Phase::Move | Phase::Over | Phase::Wheel => return false,
        };
        self.turn(turn, touch.at)
    }
    /// Calls it off
    pub(crate) fn leave(&mut self) {
        self.turn(Turn::Lost, self.beat.from);
    }
    /// Pressed with Enter. true if it counted. For a hold, the line starts to move on by itself
    pub(crate) fn enter(&mut self) -> bool {
        let Area { x0, y0, x1, y1 } = self.beat.area;
        self.turn(Turn::Enter, at((x0 + x1) * 0.5, (y0 + y1) * 0.5))
    }

    /// The progress the product showed. When it falls after having reached 1, the work is taken as ended
    pub(crate) fn hear(&mut self, shown: &[f32]) {
        for x in shown.iter().filter(|x| !x.is_nan()).map(|x| x.clamp(0.0, 1.0)) {
            if self.goal >= DONE && x < DONE {
                self.way = Spring::new(0.0);
                self.turn(Turn::Done, self.beat.from);
            }
            self.goal = x;
        }
    }

    /// Moves time on. Returns whether the picture changed, and whether a hold counted
    pub(crate) fn step(&mut self, seconds: f32) -> (bool, bool) {
        let mut moving = self.way.go(self.goal, 0.05, 0.002, seconds);
        let before = self.lap;
        if self.push == Push::Down && self.beat.held >= self.feel.wait() {
            self.turn(Turn::Wait, self.beat.from);
        }
        if matches!(self.push, Push::Filling | Push::Alone) {
            self.lap += seconds / HOLD;
        } else {
            self.lap = (self.lap - seconds * (1.2 + 3.0 * self.lap)).max(0.0);
        }
        let done = self.lap >= 1.0 && self.turn(Turn::Full, self.beat.from);
        moving |= self.lap != before;
        let b = &mut self.beat;
        b.hold = self.lap > 0.0;
        b.way = self.way.at.max(self.lap).clamp(0.0, 1.0);
        if b.full >= 0.0 {
            b.full += seconds;
            if b.full > AFTER {
                b.full = -1.0;
            }
            moving = true;
        }
        if b.gone >= 0.0 {
            b.gone += seconds;
            moving = true;
            if b.gone > self.look.life {
                (b.held, b.start, b.gone, b.fired) = (0.0, 0.0, -1.0, false);
            }
        } else if b.held > 0.0 {
            // Only while it is fully sunk and still pressed is the picture still
            let down = self.push != Push::Rest;
            moving |= b.held < 0.35 || !down;
            b.held += seconds;
            if !down && b.held >= LEAST {
                b.gone = (b.held - LEAST).min(seconds);
                b.held -= b.gone;
            }
        }
        (moving, done)
    }

    pub(crate) fn draw(&self, to: &mut Sheet, focus: bool) {
        (self.look.draw)(&self.beat, self.name, to);
        if focus {
            let area = self.beat.area;
            let (x, y) = (area.x0 - 9.0, (area.y0 + area.y1) * 0.5);
            to.line(at(x, y - 7.0), at(x, y + 7.0), 3.0, INK);
        }
    }
}
