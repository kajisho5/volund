//! The finger and the mouse on the window. What to do in which situation is all written in [`next`]

/// What it is doing now
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Hand {
    /// Pressing nothing
    Idle,
    /// Holding a knob. The host has been told too that it is being moved
    Drag,
    /// Pressing something that counts on release (a choice, a switch, a name, a page, an opened list)
    Press,
    /// Pressing a meter or a button. The part decides how it moves
    Pass,
}
/// What is where it was pressed
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Spot {
    Empty,
    Knob,
    /// A knob, twice in a row
    Twice,
    /// Something that counts on release
    Press,
    /// A meter or a button
    Pass,
}
/// What happens
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Turn {
    Down(Spot),
    Move,
    Up,
    /// The window was hidden or closed, or the mouse now goes to another window. No release will come any more
    Lost,
    Wheel,
    Key,
}
/// What to do
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Do {
    Nothing,
    /// Take away the current one, then press again
    Again,
    /// Tell the host that it was grabbed
    Grab,
    /// Back to the default value
    Default,
    /// Move the knob by as much as it was dragged
    Pull,
    /// Tell the host that it was released
    Free,
    /// In an opened list, mark the row under the finger
    Follow,
    /// If the finger is on the same thing, it counts
    Decide,
    /// Hand it to the part as it is
    Pass,
    /// Tell the part that something passed over it without pressing
    Hover,
    /// Move by just one step
    Nudge,
    /// Move with a key
    Keys,
}

/// Every cell of the table. If a state or an event is added, it does not build until all of its cells are decided
pub(crate) const fn next(hand: Hand, turn: Turn) -> (Hand, Do) {
    use Hand::{Drag, Idle, Pass, Press};
    match (turn, hand) {
        (Turn::Down(Spot::Empty), Idle) => (Idle, Do::Nothing),
        (Turn::Down(Spot::Knob), Idle) => (Drag, Do::Grab),
        (Turn::Down(Spot::Twice), Idle) => (Idle, Do::Default),
        (Turn::Down(Spot::Press), Idle) => (Press, Do::Follow),
        (Turn::Down(Spot::Pass), Idle) => (Pass, Do::Pass),
        // The release never arrived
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

        // If the wheel or a key also moved it during a press, what the host is told would get out of order
        (Turn::Wheel, Idle) => (Idle, Do::Nudge),
        (Turn::Key, Idle) => (Idle, Do::Keys),
        (Turn::Wheel | Turn::Key, Drag | Press | Pass) => (hand, Do::Nothing),
    }
}
