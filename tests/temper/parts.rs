//! A pad that moves two parameters at once: the first one sideways, the second one up and down

use volund::draw::*;

const SIDE: f32 = 160.0;

/// `own = "parts::pad"` in `volund.toml` names this function. `knobs` are its `params`, in that order
pub fn pad(knobs: &[Knob]) -> Box<dyn Piece> {
    Box::new(Pad { knobs: [knobs[0], knobs[1]], goal: [0.0; 2], seen: [Spring::new(0.0); 2] })
}

struct Pad {
    knobs: [Knob; 2],
    goal: [f32; 2],    // where the parameters stand, from 0 to 1
    seen: [Spring; 2], // where the point is drawn. It follows `goal`
}

impl Piece for Pad {
    fn size(&self) -> (f32, f32) {
        (SIDE, SIDE + 24.0)
    }

    fn draw(&self, to: &mut Sheet) {
        let p = at(self.seen[0].at * SIDE, (1.0 - self.seen[1].at) * SIDE);
        to.frame(Area::of(0.0, 0.0, SIDE, SIDE), THIN, HINT);
        to.line(at(p.x, 0.0), at(p.x, SIDE), THIN, FAINT);
        to.line(at(0.0, p.y), at(SIDE, p.y), THIN, FAINT);
        to.dot(p, 6.0, INK);
        to.text(&self.knobs[0].text(self.goal[0]), at(0.0, SIDE + 18.0), UNIT, SOFT, Side::Left);
        to.text(&self.knobs[1].text(self.goal[1]), at(SIDE, SIDE + 18.0), UNIT, SOFT, Side::Right);
    }

    fn step(&mut self, seconds: f32) -> bool {
        let [x, y] = &mut self.seen;
        x.go(self.goal[0], 0.03, 0.001, seconds) | y.go(self.goal[1], 0.03, 0.001, seconds)
    }

    fn touch(&mut self, touch: &Touch) {
        if matches!(touch.phase, Phase::Down | Phase::Move) {
            self.goal = [(touch.at.x / SIDE).clamp(0.0, 1.0), (1.0 - touch.at.y / SIDE).clamp(0.0, 1.0)];
        }
    }

    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.001 } else { 0.01 };
        let (i, by) = match key {
            Key::Right => (0, by),
            Key::Left => (0, -by),
            Key::Up => (1, by),
            Key::Down => (1, -by),
            _ => return false,
        };
        self.goal[i] = (self.goal[i] + by).clamp(0.0, 1.0);
        true
    }

    /// The parameters moved: in the DAW, by a preset, or in another part
    fn set(&mut self, values: &[f32]) {
        self.goal = [values[0], values[1]];
    }

    /// Read after every touch and key. What changed goes to the DAW
    fn values(&self) -> &[f32] {
        &self.goal
    }

    fn says(&self) -> String {
        let one = |i: usize| format!("{} {}", self.knobs[i].name(), self.knobs[i].text(self.goal[i]));
        format!("{}, {}", one(0), one(1))
    }
}
