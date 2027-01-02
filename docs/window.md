# Window parts

The knobs, buttons, meters and graphs in a plugin window. Chapter 1 is about picking them. From chapter 2 on, this is how to add a new part to VOLUND. Every part is drawn by formulas in Rust, without images.

## 1. Pick one

Write one line, `look`, in `volund.toml`. Without it, you get the standard look.

```toml
[[param]]
id = "drive"
name = "Drive"
min = 0.0
max = 24.0
default = 6.0
unit = "dB"
look = "coil"

[[readout]]
id = "out"
name = "Output"
kind = "output"
look = "tilt"
```

| Where | What you can pick | Looks |
| --- | --- | --- |
| `[[param]]` | Knobs, switches, rows of names | 27 |
| `[[readout]]` | Meters, graphs, solids, water, fire and light | 88 |
| `[[action]]` | Buttons | 13 |

- What each one shows is in 11.1 of the [specification](spec.md). `[[readout]]` also takes the names in [More window parts](looks.md).
- Only the parts you use go into the finished plugin.
- After `volund forge`, run `volund look` to get images of the window in `build/look/`.
- If none of them fits, draw one yourself: in your product (1.1), or in VOLUND for everyone (chapter 3).

### 1.1 A part of your own, in your product

You can also draw a part in the product itself, and put it where you like. Nothing in VOLUND has to change. Say where it goes in `volund.toml`:

```toml
[[place]]
own    = "parts::pad"
params = ["tone", "volund.mix"]
at     = [260, 70]
```

Write `mod parts;` in `src/lib.rs`, and this in `src/parts.rs`:

```rust
//! A pad that moves two parameters at once: the first one sideways, the second one up and down

use volund::draw::*;

const SIDE: f32 = 160.0;

/// `own = "parts::pad"` in `volund.toml` names this function. `knobs` are its `params`, in that order
pub fn pad(knobs: &[Knob]) -> Box<dyn Piece> {
    Box::new(Pad { knobs: [knobs[0], knobs[1]], goal: [0.0; 2], seen: [Spring::new(0.0); 2] })
}

struct Pad {
    knobs: [Knob; 2],
    goal: [f32; 2],    // where the parameters stand, from 0 to 1
    seen: [Spring; 2], // where the point is drawn. It follows `goal`
}

impl Piece for Pad {
    fn size(&self) -> (f32, f32) {
        (SIDE, SIDE + 24.0)
    }

    fn draw(&self, to: &mut Sheet) {
        let p = at(self.seen[0].at * SIDE, (1.0 - self.seen[1].at) * SIDE);
        to.frame(Area::of(0.0, 0.0, SIDE, SIDE), THIN, HINT);
        to.line(at(p.x, 0.0), at(p.x, SIDE), THIN, FAINT);
        to.line(at(0.0, p.y), at(SIDE, p.y), THIN, FAINT);
        to.dot(p, 6.0, INK);
        to.text(&self.knobs[0].text(self.goal[0]), at(0.0, SIDE + 18.0), UNIT, SOFT, Side::Left);
        to.text(&self.knobs[1].text(self.goal[1]), at(SIDE, SIDE + 18.0), UNIT, SOFT, Side::Right);
    }

    fn step(&mut self, seconds: f32) -> bool {
        let [x, y] = &mut self.seen;
        x.go(self.goal[0], 0.03, 0.001, seconds) | y.go(self.goal[1], 0.03, 0.001, seconds)
    }

    fn touch(&mut self, touch: &Touch) {
        if matches!(touch.phase, Phase::Down | Phase::Move) {
            self.goal = [(touch.at.x / SIDE).clamp(0.0, 1.0), (1.0 - touch.at.y / SIDE).clamp(0.0, 1.0)];
        }
    }

    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.001 } else { 0.01 };
        let (i, by) = match key {
            Key::Right => (0, by),
            Key::Left => (0, -by),
            Key::Up => (1, by),
            Key::Down => (1, -by),
            _ => return false,
        };
        self.goal[i] = (self.goal[i] + by).clamp(0.0, 1.0);
        true
    }

    /// The parameters moved: in the DAW, by a preset, or in another part
    fn set(&mut self, values: &[f32]) {
        self.goal = [values[0], values[1]];
    }

    /// Read after every touch and key. What changed goes to the DAW
    fn values(&self) -> &[f32] {
        &self.goal
    }

    fn says(&self) -> String {
        let one = |i: usize| format!("{} {}", self.knobs[i].name(), self.knobs[i].text(self.goal[i]));
        format!("{}, {}", one(0), one(1))
    }
}
```

- With one `[[place]]`, everything else in the window needs one too. Run `volund look --places` first: it writes them all, just where things are now. Section 11.2 of the [specification](spec.md) has the rest.
- What a part promises (chapter 2), and how to draw, move and touch (chapters 4 to 6), are the same for the parts inside VOLUND and for yours. `use volund::draw::*;` brings in all of it.
- Two functions are only for parts that move parameters: `set(values)` tells where they stand, and `values()` is asked after each touch where they should go. Both use numbers from 0 to 1.
- `volund look` draws it into an image. `volund temper` checks its text like that of every other part (U04).

## 2. What a part promises

A part is what it remembers, plus a function that draws it. Only three things reach it from outside: sound, the finger, and time.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/piece-en-dark.svg">
  <img src="images/figures/piece-en-light.svg" width="760" alt="Sound reaches a part through hear(), the finger through touch() and time through step(), and each changes what the part remembers. draw() lays out lines from that alone, and only the tiles of 16×16 pixels that differ are painted again">
</picture>

Implement `Piece` (`src/view/piece.rs`; in a product, `use volund::draw::*;`). Only `size` and `draw` are required. Write the others when you need them.

| Function | When it is called | What it does |
| --- | --- | --- |
| `size()` | When parts are laid out | Returns width and height |
| `hear(sound)` | When sound arrives | Measures it and remembers |
| `weigh(change)` | When the sound before and after the plugin arrives. Only for `kind = "change"` | Compares and remembers |
| `touch(touch)` | When a finger or the mouse moves | Changes the value |
| `key(key, fine)` | When a key is pressed while it has focus | Returns `true` if it used the key |
| `step(seconds)` | Every frame | Moves on. Returns `true` while it still moves |
| `draw(to)` | Every frame | Lays out lines and text for how it stands |
| `set(values)`, `values()` | Only for a part that moves parameters (1.1) | Takes over where they stand, and says where they should go |
| `reset()` | On a double press, for one | Goes back to the start |
| `twice(at)` | On a double press, before `reset()` | Puts back only what is there and returns `true`. Otherwise everything goes back |
| `says()` | When the value is needed in words | Puts the value now into a sentence |

Rules:

- `draw()` depends only on what the part remembers. It never reads a clock or a random number. The same state always gives the same picture.
- If nothing moves, `step()` returns `false`. Otherwise it keeps drawing for as long as the window is open.
- However it was touched, it can go back to the start.
- Red (`ALARM`) is only for places where a person has to act.

## 3. Make one

The example is `tilt`, a meter that shows which is louder, the low notes or the high notes, by the lean of a balance. It is a real part of VOLUND, and the code below is the whole file.

### 3.1 Write it

Create `src/view/kit/more/tilt.rs`. One part is one file, tests included.

```rust
//! Low notes against high notes. The guide (docs/window.md, chapter 3) prints this file as it is

use crate::view::gauge::{Gauge, Reads};
use crate::view::kit::Entry;
use crate::view::line::{Point, at};
use crate::view::motion::Spring;
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::sheet::{FAINT, INK, MARKS, SOFT, Sheet, Side};
use std::f32::consts::TAU;

/// One line for product windows: name, what it reads, left and right edge of the drawing, how to make it
pub const GAUGE: Gauge = Gauge { name: "tilt", reads: Reads::Sound, area: (16.0, 144.0), make: |_| Box::new(Tilt::default()) };
/// One line for the list of parts: name and description, in English and Japanese
pub const ENTRY: Entry = Entry {
    name: ["Tilt", "…"],
    say: ["The louder half sinks. Hold to freeze", "…"],
    make: || Box::new(Tilt::default()),
};

/// What it remembers
#[derive(Default)]
struct Tilt {
    low: [f32; 2],   // low notes taken from left and right
    power: [f32; 2], // strength of the low and the high notes
    lean: Spring,    // at -1 the left (low) is all the way down, at 1 the right (high)
    held: bool,      // true while pressed
}

impl Piece for Tilt {
    /// Size
    fn size(&self) -> (f32, f32) {
        (160.0, 96.0)
    }

    /// Sound arrived. This is not the audio thread, so there is no rush
    fn hear(&mut self, sound: &Sound) {
        if self.held {
            return;
        }
        let part = 1.0 - (-TAU * 640.0 / sound.rate).exp(); // splits at 640 Hz, halfway between 20 Hz and 20 kHz
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            for (low, x) in self.low.iter_mut().zip([l, r]) {
                *low += part * (x - *low);
                self.power[0] += *low * *low;
                self.power[1] += (x - *low) * (x - *low);
            }
        }
    }

    /// Time passed. Return true while it still moves. After false, nothing is drawn until a touch or sound
    fn step(&mut self, seconds: f32) -> bool {
        if self.held {
            return false;
        }
        let [low, high] = self.power.map(|power| power * (-seconds / 0.3).exp()); // average over about 0.3 seconds
        let sounds = low + high > 1.0e-4;
        self.power = if sounds { [low, high] } else { [0.0; 2] };
        let goal = if sounds { ((high / low).log10() * 10.0 / 12.0).clamp(-1.0, 1.0) } else { 0.0 }; // 12 dB apart is all the way
        self.lean.go(goal, 0.09, 0.002, seconds) || sounds
    }

    /// Draws how it stands. Only what it remembers decides the picture
    fn draw(&self, to: &mut Sheet) {
        let end = |side: f32| at(80.0 + 61.0 * side, 40.0 + 22.0 * self.lean.at * side);
        to.line(at(16.0, 40.0), at(144.0, 40.0), 1.2, FAINT); // where it balances
        to.line(end(-1.0), end(1.0), 6.5, INK);
        to.text("Low", at(16.0, 84.0), MARKS, SOFT, Side::Left);
        to.text("High", at(144.0, 84.0), MARKS, SOFT, Side::Right);
    }

    /// Once pressed here, the finger belongs to this part until it lets go
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => self.held = true,
            Phase::Up | Phase::Leave => self.held = false,
            _ => {}
        }
    }

    /// Back to the start. Every part needs this
    fn reset(&mut self) {
        *self = Tilt { lean: self.lean, ..Tilt::default() };
    }

    /// The value now, in words
    fn says(&self) -> String {
        format!("Tilt {:+.1} dB", self.lean.at * 12.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;

    /// Checked with sounds whose answer is known
    #[test]
    fn the_louder_half_sinks() {
        let hear = |notes: &[f32]| {
            let mut tilt = Tilt::default();
            play(&mut tilt, 2.0, |time| [notes.iter().map(|hertz| (TAU * (hertz * time).fract()).sin() * 0.3).sum(); 2]);
            tilt.lean.at
        };
        assert!(hear(&[100.0]) < -0.95);
        assert!(hear(&[6000.0]) > 0.95);
        assert!(hear(&[100.0, 6000.0]).abs() < 0.05);
    }
}
```

### 3.2 List it

Add the name of the file to `src/view/kit/more/list.rs`, on a line of its own.

```rust
more! {
    tilt
}
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/figures/list-en-dark.svg">
  <img src="images/figures/list-en-light.svg" width="760" alt="One file name in list.rs reaches four places: look in volund.toml, the list of parts that the tests touch at random, the table of names in docs/looks.md, and the files the tool writes into a product">
</picture>

- The file needs a `GAUGE` (one line for product windows) and an `ENTRY` (one line for the list of parts).
- The `name` in `GAUGE` is the name of the file. Only `_` turns into `-`.
- The table of names is written from the code:

```bash
VOLUND_LOOKS=write cargo test --lib tests::kit
```

### 3.3 Use it

Now every product can pick it.

```toml
[[readout]]
id = "out"
name = "Balance"
kind = "output"
look = "tilt"
```

### 3.4 Check it

A part that is on the list goes through these tests without any extra work.

```bash
cargo test --release --lib -- tests::kit tests::gauge
cargo test --release --lib -- kit::more
cargo test --bin volund
```

- However it is touched, painting only what changed gives the same picture as painting everything, to the pixel.
- It goes back to the first picture, whatever was done to it.
- Left alone, it stops drawing.
- It does not spill over its neighbours.
- Its name is not taken, and the table of names matches the code.

```bash
VOLUND_LOOK=tilt cargo test --release --lib look_sheets -- --ignored --nocapture
```

This writes `target/looks/tilt.png`: from the left, silence, a quiet sound, a loud sound, and a loud sound while a finger drags across it. White ground on top, black below. It also prints the time for a frame. Join names with `,` to draw as many as you like.

Whether it measures correctly needs a test of its own, at the end of the same file. Let it hear a sound with a known answer through `play()`, and compare the numbers.

## 4. Draw

`draw()` gets a `Sheet`. Lay things out from the bottom up. Lengths are pixels at normal size. `Sheet` takes care of zooming and of black and white.

| Function | What it draws |
| --- | --- |
| `line`, `path`, `taper` | A straight line, a line through points, a line that changes thickness |
| `ring`, `arc` | A ring, and a part of one. One full turn is 1 |
| `dot`, `dots` | A disc. Use `dots` for many |
| `fill`, `band`, `block`, `frame` | A shape around points, the space between two lines, a rectangle, its outline |
| `text`, `fitted` | Text. `fitted` shrinks it when it does not fit |
| `plate` | A plate where you compute every pixel yourself. Solids, water, fire and light are drawn with it |
| `within`, `faded`, `shifted` | Draw only inside, fade, move |

| Shade | Where it is used |
| --- | --- |
| `INK` | The main thing: the value now |
| `SOFT` | Units, and what is not selected |
| `FAINT` | The thin line for the range |
| `HINT` | Marks on a scale |
| `ALARM` | Where a person has to act |

A bold line is 6.5 thick, a thin one 1.2. Pick text sizes from `NAME`, `VALUE`, `UNIT` and `MARKS`.

## 5. Move

Motion is a formula too. Even if frames take different times, it is in the same place at the same moment.

| Use | Motion |
| --- | --- |
| `Spring::go(goal, pace, fine, seconds)` | To `goal` without overshooting. `pace` is the speed in seconds, `fine` the distance that counts as arrived |
| `Spring::swing(goal, hertz, fade, fine, seconds)` | Overshoots and swings its way to `goal` |
| `Pose` | The two ends of a line. The front reaches out first, and the back catches up |
| `span(t, a, b)`, `ease(x)`, `mix(a, b, t)` | 0 to 1 while `t` goes from `a` to `b`, a smooth 0 to 1, a value between two values |

Both kinds of `Spring` return `true` while they still move, so you can use that as the answer of `step()`.

## 6. Touch

For a part that moves one value, leave it to `Grip` in `src/view/kit/mod.rs`. Dragging, the wheel, arrow keys, fine steps with Shift and the default on a double press all come with it. Use `Push` for a place that acts when you press and let go.

| `touch.phase` | When |
| --- | --- |
| `Over` | Passing over it without pressing. Mouse only |
| `Down` | Pressed. If `touch.taps` is 2, it is the second press in a row |
| `Move` | Moving while pressed |
| `Up` | Let go |
| `Leave` | Left the part. Also comes when a press is taken away halfway |
| `Wheel` | The wheel. The amount is in `touch.turn` |

A press can end with `Leave` and no `Up`. Whatever lasts only while pressed has to end on both.

## 7. Read the sound

`hear()` gets what follows the last piece of sound. You can measure it yourself, or use one of two things that already do.

| Use | What it tells you |
| --- | --- |
| `Ear` in `src/view/kit/ear.rs` | The level (dB) of 96 bands from 20 Hz to 20 kHz, which side each leans to, and how alike left and right are |
| `Field` in `src/view/kit/field.rs` | On top of `Ear`: smoothed levels from 0 to 1, low, middle and high, the 12 notes, and about the last 5 seconds |

Graphs and solids that use `Field` take only one function that decides the shape. A single `show!` stands in for `GAUGE`, `ENTRY` and `Piece` from chapter 3.

```rust
show! { "pendulums" ["Pendulum wave", "…"]
    ["One pendulum for each band, low to high. They all meet again every 40 seconds", "…"]
    Hold draw }
```

| What you get | What to write | Examples |
| --- | --- | --- |
| A graph. It holds still while pressed | `Hold` and a `fn(&mut Plate, &Scene)` | `src/view/kit/more/pendulums.rs`, `src/view/kit/graph.rs` |
| A solid. Drag to turn it | `Turn` and a `fn(&mut Plate, &Scene)` | `src/view/kit/solid.rs` |
| Things like water and fire, where the next moment follows from the last | `Life` and a type that implements `Life` | `src/view/kit/water.rs`, `fire.rs` |

## 8. Knobs, buttons and the line under names

Parts that hold a value are added in other places than meters.

| What you add | File | What to write |
| --- | --- | --- |
| A knob you turn or drag | `src/view/dial.rs` | `Dial`: a function that draws, one that moves on, and how it is dragged |
| A switch for Off and On | `src/view/latch.rs` | `Latch` |
| How the line under a row of names moves | `src/view/gait.rs` | `Gait` |
| A button | `src/view/beat.rs` | `Look`: a name, the seconds until it rests, and a function that draws |

Each one can be picked with `look` once it is in `ALL` of the same file. `every_look` watches the table in the specification.

## 9. Measure the cost

```bash
VOLUND_METER=tilt cargo test --release --lib tests::gauge -- --ignored --nocapture
```

It prints the time to draw one frame, at normal size and at double. If it is heavy, first see whether `step()` comes to rest, then whether you move things that did not change. Only the tiles of 16×16 pixels that differ are painted again, so the smaller the moving area, the lighter it is.
