//! How the computing rests (docs/spec.md 7.4). What happens in each case is all in [`next`]

/// What it is doing now
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    /// Calls the processing of the product
    Running,
    /// Bypass has fully taken effect, and the dry sound passes through as it is
    Bypassed,
    /// Rests, because no sound is left
    Silent,
}
/// What can happen
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Turn {
    /// Starting to use it, stopping playback, a jump in the song position
    Start,
    /// The start of a cell has come
    Grid,
    /// At the start of a cell, no sound is arriving and none is left
    Over,
    /// Sound or a note has come
    Sound,
}
/// What to do on the way
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Do {
    Nothing,
    /// Empties the product's audio state and computes from the start of this cell
    Empty,
    /// Empties it, then catches up from the start of the cell
    CatchUp,
    /// Forgets the notes that were sounding
    Forget,
    /// Empties the common frame as well
    Sleep,
}

/// Every case. `bypass` is whether Bypass has fully taken effect.
/// Add a state or an event, and it does not compile until all of its cases are decided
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

        (Turn::Sound, Running, false | true) => (Running, Do::Nothing), // it moves to Bypass at the start of the next cell
        (Turn::Sound, Bypassed, false | true) => (Bypassed, Do::Nothing),
        (Turn::Sound, Silent, false) => (Running, Do::CatchUp),
        (Turn::Sound, Silent, true) => (Bypassed, Do::Nothing),
    }
}
