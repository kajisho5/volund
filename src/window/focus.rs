//! Where the keys go. In a DAW, the window takes them only while something is being typed or a screen
//! reader has brought them, and gives them back. In a program of its own, it has
//! them whenever the frame around it would. What to do in which situation is all written in [`next`]

/// What is around the window
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Home {
    Daw,
    /// The frame of a program without a DAW
    Frame,
}
/// How it stands now
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Keys {
    /// This window is not shown
    Out,
    /// The same, and the frame has the keys already
    Early,
    /// They go to another window of the DAW, or to another program
    Away,
    /// They go to this window
    Here,
}
/// What happens
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Turn {
    /// The frame gets the keys. It has no use for them, and what is in it has
    #[cfg_attr(not(any(test, volund_app)), expect(dead_code, reason = "a plugin has no frame"))]
    Frame,
    /// This window is shown in its place
    Show,
    /// They are wanted: something is being typed, or a screen reader brought them
    Write,
    /// They are not wanted any more
    Rest,
    /// A screen reader asked for something, and for that the system has brought the keys to this window by itself
    Brought,
    /// This window has lost the keys, and does not have them now either
    Gone,
    /// This window is hidden, closed, or moved to another place
    Leave,
}
/// What to do
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Do {
    Nothing,
    /// Bring the keys to this window
    Take,
    /// Give them back to where they went before
    Back,
    /// Give up what was being typed. The keys are somewhere else already
    Stop,
    /// Give up what was being typed, and give the keys back to where they went before
    Quit,
}

/// Every cell of the table. If a state or an event is added, it does not build until all of its cells are decided
pub(crate) const fn next(home: Home, keys: Keys, turn: Turn) -> (Keys, Do) {
    use Home::{Daw, Frame};
    use Keys::{Away, Early, Here, Out};
    match (turn, home, keys) {
        // A frame may get the keys before there is anything in it. They are handed over once there is
        (Turn::Frame, Frame, Out | Early) => (Early, Do::Nothing),
        (Turn::Frame, Frame, Away | Here) => (Here, Do::Take),
        (Turn::Show, Frame, Early) => (Here, Do::Take),
        (Turn::Show, Frame | Daw, Out) | (Turn::Show, Daw, Early) => (Away, Do::Nothing),
        // Only a DAW has a use of its own for the keys
        (Turn::Write, Daw, Away) => (Here, Do::Take),
        (Turn::Rest, Daw, Here) => (Away, Do::Back),
        // They are here now. If nobody needs them, Rest gives them back
        (Turn::Brought, Daw | Frame, Away) => (Here, Do::Nothing),
        (Turn::Gone, Daw | Frame, Away | Here) => (Away, Do::Stop),
        (Turn::Leave, Daw | Frame, Here) => (Out, Do::Quit),
        (Turn::Leave, Daw | Frame, Away) => (Out, Do::Stop),
        (Turn::Frame, Daw, Out | Early | Away | Here)
        | (Turn::Show, Daw | Frame, Away | Here)
        | (Turn::Write | Turn::Rest, Frame, Out | Early | Away | Here)
        | (Turn::Write, Daw, Out | Early | Here)
        | (Turn::Rest, Daw, Out | Early | Away)
        | (Turn::Brought, Daw | Frame, Out | Early | Here)
        // If the frame has them, that must not be forgotten, neither by late news of this window nor because the window goes away
        | (Turn::Gone | Turn::Leave, Daw | Frame, Out | Early) => (keys, Do::Nothing),
    }
}
