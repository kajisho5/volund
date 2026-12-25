//! 計算の休み方（docs/spec.md 7.4）。どの場面で何をするかは、全部 [`next`] に書いてある

/// 今していること
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    /// 製品の処理を呼んでいる
    Running,
    /// Bypass が効ききって、原音をそのまま通している
    Bypassed,
    /// 音が何も残っていないので、休んでいる
    Silent,
}
/// 起こること
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Turn {
    /// 使い始める、再生を止める、曲の位置が飛ぶ
    Start,
    /// 格子の頭に来た
    Grid,
    /// 格子の頭で、届く音も、残っている音も、もうない
    Over,
    /// 音か音符が来た
    Sound,
}
/// 移るときにすること
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Do {
    Nothing,
    /// 製品の音の記憶を空にして、この格子の頭から計算する
    Empty,
    /// 空にしてから、格子の頭までさかのぼって計算する
    CatchUp,
    /// 鳴っていた音符を忘れる
    Forget,
    /// 共通の枠も空にする
    Sleep,
}

/// 全部のマス。`bypass` は、Bypass が効ききっているか。
/// 様子や出来事を足すと、そのマスを全部決めるまで、組み立てが通らない
#[inline(always)]
pub(crate) const fn next(state: State, bypass: bool, turn: Turn) -> (State, Do) {
    use State::{Bypassed, Running, Silent};
    match (turn, state, bypass) {
        (Turn::Start, Running | Bypassed | Silent, false) => (Running, Do::Empty),
        (Turn::Start, Running | Bypassed | Silent, true) => (Bypassed, Do::Empty),

        (Turn::Grid, Running, false) => (Running, Do::Nothing),
        (Turn::Grid, Running, true) => (Bypassed, Do::Forget),
        (Turn::Grid, Bypassed, false) => (Running, Do::Empty),
        (Turn::Grid, Bypassed, true) => (Bypassed, Do::Nothing),
        (Turn::Grid, Silent, false | true) => (Silent, Do::Nothing),

        (Turn::Over, Running | Bypassed, false | true) => (Silent, Do::Sleep),
        (Turn::Over, Silent, false | true) => (Silent, Do::Nothing),

        (Turn::Sound, Running, false | true) => (Running, Do::Nothing), // Bypass には、次の格子の頭で移る
        (Turn::Sound, Bypassed, false | true) => (Bypassed, Do::Nothing),
        (Turn::Sound, Silent, false) => (Running, Do::CatchUp),
        (Turn::Sound, Silent, true) => (Bypassed, Do::Nothing),
    }
}
