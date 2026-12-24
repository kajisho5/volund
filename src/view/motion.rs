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
