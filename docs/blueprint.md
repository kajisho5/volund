# How to write a blueprint

A blueprint decides what you are going to make before you make it. This book shows how to write one for a product made with VOLUND, by yourself or together with an AI agent. The design of VOLUND itself is written in the same way.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/blueprint-en-dark.svg">
  <img src="images/figures/blueprint-en-light.svg" width="760" alt="An idea becomes one table. The code, the figure and the tests all read that table. When a bug is found, it goes back to the table, and the cell that was missing is added">
</picture>

## 1. What it is good for

- A line in a blueprint is quickly changed. Code that is built on a wrong decision is not.
- You and an AI agent read the same decisions, so neither of you has to guess.
- Many bugs are a situation that nobody had thought of. A blueprint makes you look at every one of them.

## 2. What goes into it

Keep it in the folder of the product, as `DESIGN.md`. The example is a product that holds the sound while a button is on.

| Part | What to write | Example |
| --- | --- | --- |
| What it is, and for whom | One or two sentences | Holds the last second of sound while a button is on, so that you can play over it |
| When it is finished | What can be checked, with a number where there is one | It passes `volund temper`. Nobody hears a click when it begins or ends |
| What it does not do | What somebody might expect | Nothing is added to what is held already |
| The way of the sound | A figure from the input to the output | Input, memory, fade, output |
| What moves between states | A table with every cell (chapter 4) | The button |
| Numbers | Range, unit, start, and where each one comes from | Length: 0.1 to 4 s, starts at 1 s, chosen by ear |
| What can go wrong | What is heard and seen then | Playback stops, the sample rate changes, the button is pressed twice |
| What you do not know | Questions, and how each will be answered (chapter 7) | How long the fade has to be: try 5, 10 and 20 ms |

## 3. The order of writing

1. Write what it is, for whom, and when it is finished. If you cannot say how to check that it is finished, it is not decided yet.
2. Write what it does not do.
3. Draw the way of the sound.
4. Find everything that moves between states, and write a table for each.
5. Write the numbers, and where they come from.
6. Read it as if you had never heard of the product. Wherever you have to guess, a decision is missing.
7. Only then write code. When the code and the blueprint disagree, stop and correct the blueprint first.

## 4. The table of states

Ask of each thing: if the same happens twice, does it do something else the second time? If so, it has states. A button that is on, a memory that is being filled, a note that is held: all of them have.

Then list what can happen to it. Look for events in five places:

- a person: presses, releases, turns, types, closes the window
- the DAW: playback starts, stops or jumps, the sample rate changes, saved data is loaded
- time: something is full, has faded out, has waited long enough
- another part of the product: a list opens, another button is pressed
- the outside: a device is pulled out, the keys of the keyboard go to another window

Put the states across and the events down the side, and decide every cell. Nothing happens in many of them. Write that down too, because an empty cell does not say whether anybody thought about it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/freeze-en-dark.svg">
  <img src="images/figures/freeze-en-light.svg" width="760" alt="Every cell of a button that holds the sound. Across, three states: off, filling and full. Down the side, four things that happen: pressed, the memory is full, playback stops, released. When playback stops while it is full, it goes back to filling">
</picture>

Look at the cell where playback stops while the memory is full. VOLUND then calls `reset()`, and the memory is empty. If nobody had decided this cell, the button would say that it holds a sound, and there would be silence.

## 5. The table in the code

Write the table once, as a function. The code asks it, so that the code and the blueprint cannot drift apart. Do not write `_` for the rest: without it, a new state or a new event does not build until all of its cells are decided.

```rust
/// What the button that holds the sound is doing
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hold {
    Off,
    Filling,
    Full,
}
/// What can happen
#[derive(Clone, Copy, PartialEq, Debug)]
enum Turn {
    Press,
    Filled,
    Stop,
    Release,
}

/// Every cell. Add a state or an event, and it does not build until all of its cells are decided
const fn next(hold: Hold, turn: Turn) -> Hold {
    match (turn, hold) {
        (Turn::Press, Hold::Off) => Hold::Filling,
        (Turn::Filled, Hold::Filling) => Hold::Full,
        // After a stop the memory is empty. The button is still on, so it listens again
        (Turn::Stop, Hold::Filling | Hold::Full) => Hold::Filling,
        (Turn::Release, Hold::Off | Hold::Filling | Hold::Full) => Hold::Off,
        (Turn::Press, Hold::Filling | Hold::Full) | (Turn::Filled, Hold::Off | Hold::Full) | (Turn::Stop, Hold::Off) => hold,
    }
}
```

## 6. A test that visits everything

There are only so many situations, so a test can visit all of them. Write down what must always be true, and let the test go through every event in every situation. After the first `volund forge`, it runs with `cargo test`.

```rust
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
```

Then break a cell on purpose, and see that the test finds it. If `Turn::Stop` leaves `Hold::Full` as it is, this one says `it plays a memory that is empty: [Press, Filled, Stop]`. A test that has never failed has not shown that it can.

## 7. What you know, and what you do not

- Keep three things apart: what you checked, what you suppose, and what you do not know.
- To a number, add its unit and where it comes from: measured, calculated, or chosen by ear.
- Do not write "etc.", "as needed" or "properly". They hide a decision that is missing.
- For everything you do not know, write how you will find out, and by when you have to.

## 8. Figures

- One figure shows one thing. If you need two sentences to say what it shows, draw two figures.
- Draw the rare cases too. They are the ones that get forgotten.
- It has to be clear without the text around it. Give the same in words in `alt`, for people who cannot see it and for AI agents.
- If you can, let the code draw the figure from the table. In a product, a table in Markdown is enough.

## 9. When a bug is found

1. Find the cell. Which state, and which event in it, was not in the table, or was decided wrongly?
2. Correct the table first. A new state or a new event brings its neighbors with it, so they are thought through as well.
3. Write a test that shows the bug, and see it fail.
4. Correct the code, and see the test pass.

## 10. Before you write code

- You can say how to check that it is finished.
- Every table has all of its cells, also those where nothing happens.
- Every number has a unit, and says where it comes from.
- It says what is heard when playback stops, when the sample rate changes, and when saved data is loaded.
- What you do not know is written down as a question.
- Somebody else, or an AI agent that sees only the blueprint, can explain to you what you are going to make.
