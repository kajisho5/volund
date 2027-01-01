# A control in a window of your own

[日本語](README.ja.md)

One control, drawn by VOLUND, without a plugin and without a DAW: as a program in Rust, and as a page in a browser. Both use the same file, `src/panel.rs`. All the calls are in chapter 26 of the [specification](../../docs/spec.md).

## As a program

```bash
cd examples/surface
cargo run --release -- pictures
```

It goes through a short story, writes each picture to `pictures/` (PAM files), and says what was painted:

```text
0 the first picture: 200 x 48, painted 200 x 48 at 0, 0
1 pressed and dragged: 200 x 48, painted 176 x 48 at 0, 0
2 the window loses the focus: 200 x 48, painted 32 x 32 at 128, 16
3 a key it does not use: 200 x 48, nothing to paint
```

Add the file of a typeface to use it for letters that VOLUND does not have: `cargo run --release -- pictures some-typeface.ttf`.

There is no window here, because every toolkit has its own. This is what goes where:

| In your window | Call |
| --- | --- |
| The mouse is pressed, moved, released | `touch()`, with the places divided by the zoom, then ask for a picture |
| A key | `key()`. If it returns false, the key is yours |
| The focus is lost, or the system takes the press away | `leave()` |
| Another zoom of the screen, or other colors | `look()`, then make room for `size()` |
| A value changed somewhere else | `change()`, then ask for a picture |
| Time for a picture | `step()`, `paint()`, and show the part that it returns. Ask for the next picture only if `step()` returned true |

## As a page

```bash
rustup target add wasm32-unknown-unknown
cargo build --release --lib --target wasm32-unknown-unknown
mkdir -p page
cp index.html target/wasm32-unknown-unknown/release/surface.wasm page/
python3 -m http.server --directory page
```

Open http://localhost:8000. A browser does not load the file from the disk, so a server is needed. Drag the control, switch the system to dark colors, or choose a typeface.

`src/web.rs` has the functions that `index.html` calls. There is no package and no generated code between them.
