//! 窓の上の、指とマウス。どの場面で何をするかは、全部 [`next`] に書いてある

/// 今していること
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Hand {
    /// 何も押していない
    Idle,
    /// つまみをつかんでいる。ホストにも、動かしている途中だと伝わっている
    Drag,
    /// 離すと決まるもの（選ぶもの、入り切り、名前、ページ、開いた一覧）を押している
    Press,
    /// メーターやボタンを押している。どう動くかは、その部品が決める
    Pass,
}
/// 押した所にあるもの
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Spot {
    Empty,
    Knob,
    /// つまみを、続けて 2 回
    Twice,
    /// 離すと決まるもの
    Press,
    /// メーターやボタン
    Pass,
}
/// 起こること
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Turn {
    Down(Spot),
    Move,
    Up,
    /// 窓が隠れた、閉じた、マウスの行き先がほかの窓へ移った。離した知らせは、もう来ない
    Lost,
    Wheel,
    Key,
}
/// すること
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Do {
    Nothing,
    /// 今のものを取り上げてから、もう一度押す
    Again,
    /// つかんだと、ホストに伝える
    Grab,
    /// 既定の値に戻す
    Default,
    /// 引いた分だけ、つまみを動かす
    Pull,
    /// 離したと、ホストに伝える
    Free,
    /// 開いた一覧なら、指の下の行に印を付ける
    Follow,
    /// 指が同じものの上にあれば、決まる
    Decide,
    /// そのまま、部品に渡す
    Pass,
    /// 押さずに上を通ったことを、部品に渡す
    Hover,
    /// 1 段だけ動かす
    Nudge,
    /// キーで動かす
    Keys,
}

/// 全部のマス。様子や出来事を足すと、そのマスを全部決めるまで、組み立てが通らない
pub(crate) const fn next(hand: Hand, turn: Turn) -> (Hand, Do) {
    use Hand::{Drag, Idle, Pass, Press};
    match (turn, hand) {
        (Turn::Down(Spot::Empty), Idle) => (Idle, Do::Nothing),
        (Turn::Down(Spot::Knob), Idle) => (Drag, Do::Grab),
        (Turn::Down(Spot::Twice), Idle) => (Idle, Do::Default),
        (Turn::Down(Spot::Press), Idle) => (Press, Do::Follow),
        (Turn::Down(Spot::Pass), Idle) => (Pass, Do::Pass),
        // 離した知らせが、届かなかった
        (Turn::Down(Spot::Empty | Spot::Knob | Spot::Twice | Spot::Press | Spot::Pass), Drag | Press | Pass) => (Idle, Do::Again),

        (Turn::Move, Idle) => (Idle, Do::Hover),
        (Turn::Move, Drag) => (Drag, Do::Pull),
        (Turn::Move, Press) => (Press, Do::Follow),
        (Turn::Move, Pass) => (Pass, Do::Pass),

        (Turn::Up, Idle) => (Idle, Do::Nothing),
        (Turn::Up, Drag) => (Idle, Do::Free),
        (Turn::Up, Press) => (Idle, Do::Decide),
        (Turn::Up, Pass) => (Idle, Do::Pass),

        (Turn::Lost, Idle | Press) => (Idle, Do::Nothing),
        (Turn::Lost, Drag) => (Idle, Do::Free),
        (Turn::Lost, Pass) => (Idle, Do::Pass),

        // 押している間に、ホイールやキーでも動かすと、ホストへの知らせの順が乱れる
        (Turn::Wheel, Idle) => (Idle, Do::Nudge),
        (Turn::Key, Idle) => (Idle, Do::Keys),
        (Turn::Wheel | Turn::Key, Drag | Press | Pass) => (hand, Do::Nothing),
    }
}
