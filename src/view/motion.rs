//! How parts move. In every part, all that happens is that the two ends of a thick line each head for their goal.
//! The front end reaches out first and the back end catches up. Even on screens with uneven intervals, the shape is the same at the same time

pub(crate) const LEAD: f32 = 0.028; // how fast the front end is (seconds). It is almost there after about 4 times this
pub(crate) const TRAIL: f32 = 0.062; // how fast the back end is (seconds)

/// One number on its way to a goal
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub at: f32,
    pub speed: f32,
}

impl Spring {
    pub const fn new(at: f32) -> Self {
        Spring { at, speed: 0.0 }
    }

    /// Goes to `goal` without overshooting. `pace` is how fast (seconds), `fine` is the difference that counts as arrived. true if it is still moving
    pub fn go(&mut self, goal: f32, pace: f32, fine: f32, seconds: f32) -> bool {
        if *self == Spring::new(goal) {
            return false;
        }
        let (off, w) = (self.at - goal, 1.0 / pace);
        let push = self.speed + w * off;
        let fall = (-w * seconds).exp();
        self.at = goal + (off + push * seconds) * fall;
        self.speed = (self.speed - w * push * seconds) * fall;
        self.settle(goal, fine)
    }

    /// Goes to `goal`, overshooting and swinging. `hertz` is how fast it swings, `fade` is the seconds until the swing is 1/e
    pub fn swing(&mut self, goal: f32, hertz: f32, fade: f32, fine: f32, seconds: f32) -> bool {
        if *self == Spring::new(goal) {
            return false;
        }
        let (off, w, c) = (self.at - goal, std::f32::consts::TAU * hertz, 1.0 / fade);
        let side = (self.speed + c * off) / w;
        let ((sin, cos), fall) = ((w * seconds).sin_cos(), (-c * seconds).exp());
        self.at = goal + fall * (off * cos + side * sin);
        self.speed = fall * ((side * w - c * off) * cos - (off * w + c * side) * sin);
        self.settle(goal, fine)
    }

    fn settle(&mut self, goal: f32, fine: f32) -> bool {
        if (self.at - goal).abs() < fine && self.speed.abs() < fine * 50.0 {
            *self = Spring::new(goal);
        }
        true
    }
}

/// The difference that counts as arrived (pixels)
const FINE: f32 = 0.02;

/// The start and end of a thick line. Pixels at 100 %
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub from: Spring,
    pub to: Spring,
}

impl Pose {
    pub const fn at((from, to): (f32, f32)) -> Self {
        Pose { from: Spring::new(from), to: Spring::new(to) }
    }
    pub fn ends(&self) -> (f32, f32) {
        (self.from.at, self.to.at)
    }
    /// Moves on by `seconds` towards `goal`. false if it has arrived and nothing changes
    pub fn step(&mut self, goal: (f32, f32), seconds: f32) -> bool {
        self.step_at(goal, (LEAD, TRAIL), FINE, seconds)
    }
    /// Moves on with the given speeds for the front and back ends, and the given difference that counts as arrived
    pub fn step_at(&mut self, goal: (f32, f32), pace: (f32, f32), fine: f32, seconds: f32) -> bool {
        if *self == Pose::at(goal) {
            return false;
        }
        let ahead = goal.0 + goal.1 >= self.from.at + self.to.at;
        let (from, to) = if ahead { (pace.1, pace.0) } else { pace };
        self.from.go(goal.0, from, fine, seconds);
        self.to.go(goal.1, to, fine, seconds);
        true
    }
}

/// The thick line of one part. In parts for choosing, it swells the moment it is pressed, and gathers itself before it moves
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Leap {
    pose: Pose,
    goal: (f32, f32),
    base: (f32, f32), // where it stays while it gathers
    swell: Spring, // thickest at 1
    wait: f32,     // seconds until it starts to move
}

impl Leap {
    const HOLD: f32 = 0.085; // how long it gathers (seconds)
    const SWELL: f32 = 0.018; // how fast it swells, and how fast it goes back (seconds)
    const FALL: f32 = 0.05;
    const MOST: f32 = 2.375; // how many times as thick it is at its thickest
    const NEAR: f32 = 6.0; // the difference that counts as good as arrived (pixels). The rest is covered while it gathers

    pub(crate) const fn at(goal: (f32, f32)) -> Self {
        Leap { pose: Pose::at(goal), goal, base: goal, swell: Spring::new(0.0), wait: 0.0 }
    }
    pub(crate) fn ends(&self) -> (f32, f32) {
        self.pose.ends()
    }
    /// How many times as thick it is
    pub(crate) fn thick(&self) -> f32 {
        mix(1.0, Self::MOST, self.swell.at)
    }
    /// Moves on by `seconds` towards `goal`. With `gathers`, it gathers before it leaves. If it is still moving, it changes direction without gathering
    pub(crate) fn step(&mut self, goal: (f32, f32), gathers: bool, seconds: f32) -> bool {
        if goal != self.goal {
            let (from, to) = self.pose.ends();
            if gathers && (from - self.goal.0).abs().max((to - self.goal.1).abs()) < Self::NEAR {
                (self.wait, self.base) = (Self::HOLD, self.goal);
            }
            self.goal = goal;
        }
        let hold = self.wait.min(seconds);
        self.wait -= hold;
        let held = hold > 0.0;
        if held {
            self.pose.step(self.base, hold);
            self.swell.go(1.0, Self::SWELL, 0.001, hold);
        }
        let left = seconds - hold;
        if left <= 0.0 {
            return held;
        }
        // Both are always moved on
        let (went, fell) = (self.pose.step(goal, left), self.swell.go(0.0, Self::FALL, 0.001, left));
        held || went || fell
    }
}

/// A way of going from 0 to 1 with a gentle start and end
pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Where `t` is between `a` and `b` (0 to 1)
pub fn span(t: f32, a: f32, b: f32) -> f32 {
    if b - a < 1.0e-6 { f32::from(t >= b) } else { ((t - a) / (b - a)).clamp(0.0, 1.0) }
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
