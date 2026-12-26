//! The example of docs/blueprint.md: the table of a button that holds the sound. The text of the document is this file, word for word

/// What the button that holds the sound is doing
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Hold {
    Off,
    Filling,
    Full,
}
/// What can happen
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Turn {
    Press,
    Filled,
    Stop,
    Release,
}

/// Every cell. Add a state or an event, and it does not build until all of its cells are decided
pub(super) const fn next(hold: Hold, turn: Turn) -> Hold {
    match (turn, hold) {
        (Turn::Press, Hold::Off) => Hold::Filling,
        (Turn::Filled, Hold::Filling) => Hold::Full,
        // After a stop the memory is empty. The button is still on, so it listens again
        (Turn::Stop, Hold::Filling | Hold::Full) => Hold::Filling,
        (Turn::Release, Hold::Off | Hold::Filling | Hold::Full) => Hold::Off,
        (Turn::Press, Hold::Filling | Hold::Full) | (Turn::Filled, Hold::Off | Hold::Full) | (Turn::Stop, Hold::Off) => hold,
    }
}

/// Visits every situation there can be, however long the way. If one is wrong, the way to it is shown
#[test]
fn what_is_held_is_really_there() {
    let mut all = vec![(Hold::Off, false, Vec::new())]; // the state, whether the memory is full, and the way there
    let mut n = 0;
    while let Some((hold, is_full, way)) = all.get(n).cloned() {
        for turn in [Turn::Press, Turn::Filled, Turn::Stop, Turn::Release] {
            let is_full = match turn {
                Turn::Filled => is_full || hold == Hold::Filling,
                Turn::Stop => false,
                Turn::Press | Turn::Release => is_full,
            };
            let (to, way) = (next(hold, turn), [&way[..], &[turn]].concat());
            assert!(to != Hold::Full || is_full, "it plays a memory that is empty: {way:?}");
            if all.iter().all(|one| (one.0, one.1) != (to, is_full)) {
                all.push((to, is_full, way));
            }
        }
        n += 1;
    }
}

pub(super) const HOLDS: [Hold; 3] = [Hold::Off, Hold::Filling, Hold::Full];
pub(super) const TURNS: [Turn; 4] = [Turn::Press, Turn::Filled, Turn::Stop, Turn::Release];

/// The document shows the code above, and what it says about it is true
#[test]
fn the_document_is_this_file() {
    let here = include_str!("blueprint.rs").replace("pub(super) ", "");
    for book in [include_str!("../../docs/blueprint.md"), include_str!("../../docs/ja/blueprint.md")] {
        let code: Vec<_> = book.split("```rust\n").skip(1).map(|rest| rest.split("```").next().unwrap()).collect();
        assert_eq!(code.len(), 2);
        assert!(code.iter().all(|code| here.contains(*code)), "{code:?}");
    }
}
