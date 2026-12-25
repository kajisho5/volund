//! 部品の動き。どの部品も、太い線の 2 つの端が、それぞれ行き先へ向かうだけ。
//! 先の端が先に伸びて、後ろの端があとから追いつく。間隔がばらばらの画面でも、同じ時刻には同じ形になる

pub(crate) const LEAD: f32 = 0.028; // 先の端の速さ（秒）。この 4 倍ほどで、ほとんど着く
pub(crate) const TRAIL: f32 = 0.062; // 後ろの端の速さ（秒）

/// 行き先へ向かう数 1 つ
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub at: f32,
    pub speed: f32,
}

impl Spring {
    pub const fn new(at: f32) -> Self {
        Spring { at, speed: 0.0 }
    }

    /// 行き過ぎずに `goal` へ。`pace` は速さ（秒）、`fine` は着いたことにする差。まだ動いていれば true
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

    /// 行き過ぎて、揺れながら `goal` へ。`hertz` は揺れる速さ、`fade` は揺れが 1/e になる秒数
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

/// 着いたことにする差（画素）
const FINE: f32 = 0.02;

/// 太い線の、始まりと終わり。等倍での画素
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
    /// `goal` へ `seconds` だけ進む。着いていて、何も変わらなければ false
    pub fn step(&mut self, goal: (f32, f32), seconds: f32) -> bool {
        self.step_at(goal, (LEAD, TRAIL), FINE, seconds)
    }
    /// 先の端と後ろの端の速さ、着いたことにする差を決めて進む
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

/// 部品 1 つの太い線。選ぶ部品では、押した瞬間に太くなり、力をためてから動く
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Leap {
    pose: Pose,
    goal: (f32, f32),
    base: (f32, f32), // ためている間、いる所
    swell: Spring, // 1 で、いちばん太い
    wait: f32,     // 動き出すまでの秒数
}

impl Leap {
    const HOLD: f32 = 0.085; // ためる時間（秒）
    const SWELL: f32 = 0.018; // 太くなる速さと、戻る速さ（秒）
    const FALL: f32 = 0.05;
    const MOST: f32 = 2.375; // いちばん太いとき、何倍か
    const NEAR: f32 = 6.0; // 着いたも同じとみなす差（画素）。残りは、ためている間に進む

    pub(crate) const fn at(goal: (f32, f32)) -> Self {
        Leap { pose: Pose::at(goal), goal, base: goal, swell: Spring::new(0.0), wait: 0.0 }
    }
    pub(crate) fn ends(&self) -> (f32, f32) {
        self.pose.ends()
    }
    /// 太さが何倍か
    pub(crate) fn thick(&self) -> f32 {
        mix(1.0, Self::MOST, self.swell.at)
    }
    /// `goal` へ `seconds` だけ進む。`gathers` なら、ためてから出る。まだ動いている途中なら、ためずにそのまま向きを変える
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
        // どちらも必ず進める
        let (went, fell) = (self.pose.step(goal, left), self.swell.go(0.0, Self::FALL, 0.001, left));
        held || went || fell
    }
}

/// 0〜1 の中で、始まりと終わりがゆるやかな進み方
pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// `a` から `b` までのうち、`t` がどこにいるか（0〜1）
pub fn span(t: f32, a: f32, b: f32) -> f32 {
    if b - a < 1.0e-6 { f32::from(t >= b) } else { ((t - a) / (b - a)).clamp(0.0, 1.0) }
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
