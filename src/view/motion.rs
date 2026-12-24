//! 部品の動き。どの部品も、太い線の 2 つの端が、それぞれ行き先へ向かうだけ。
//! 先の端が先に伸びて、後ろの端があとから追いつく。間隔がばらばらの画面でも、同じ時刻には同じ形になる

const LEAD: f32 = 0.028; // 先の端の速さ（秒）。この 4 倍ほどで、ほとんど着く
const TRAIL: f32 = 0.062; // 後ろの端の速さ（秒）

/// 線の端 1 つ。行き過ぎない、ばね
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct End {
    at: f32,
    speed: f32,
}

impl End {
    fn step(&mut self, goal: f32, pace: f32, seconds: f32) {
        let (off, w) = (self.at - goal, 1.0 / pace);
        let push = self.speed + w * off;
        let fall = (-w * seconds).exp();
        self.at = goal + (off + push * seconds) * fall;
        self.speed = (self.speed - w * push * seconds) * fall;
        // 1/50 画素まで来たら、着いたことにする
        if (self.at - goal).abs() < 0.02 && self.speed.abs() < 1.0 {
            *self = End { at: goal, speed: 0.0 };
        }
    }
}

/// 太い線の、始まりと終わり。等倍での画素
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Pose {
    from: End,
    to: End,
}

impl Pose {
    pub(crate) fn at((from, to): (f32, f32)) -> Self {
        Pose { from: End { at: from, speed: 0.0 }, to: End { at: to, speed: 0.0 } }
    }
    pub(crate) fn ends(&self) -> (f32, f32) {
        (self.from.at, self.to.at)
    }
    /// `goal` へ `seconds` だけ進む。着いていて、何も変わらなければ false
    pub(crate) fn step(&mut self, goal: (f32, f32), seconds: f32) -> bool {
        if *self == Pose::at(goal) {
            return false;
        }
        let ahead = goal.0 + goal.1 >= self.from.at + self.to.at;
        let (from, to) = if ahead { (TRAIL, LEAD) } else { (LEAD, TRAIL) };
        self.from.step(goal.0, from, seconds);
        self.to.step(goal.1, to, seconds);
        true
    }
}
