# More window parts

Names for `look` in `[[readout]]`, on top of the tables in 11.1 of the [specification](spec.md). [Window parts](window.md), chapter 3, shows how to make one.

This page is written from the code, so do not edit it by hand: `VOLUND_LOOKS=write cargo test --lib tests::kit`

## 1. For sound (`input`, `output`)

| `look` | Name | How it is shown |
| --- | --- | --- |
| `black-hole` | Black hole | The hole grows with the last 3 seconds of loudness. The bass lights the disc. Drag to see it from above |
| `cracked-ice` | Cracked ice | One crack for each time the sound clips. They stay until you press twice. Press for a crack that heals |
| `ferrofluid` | Ferrofluid | 31 bands, low on the left. A spike jumps up only where a band is strong. Your finger is a magnet |
| `field-lines` | Field lines | Left and right are two poles. Lines join where the two sides agree, and push apart where they would cancel. Drag a pole |
| `glowbugs` | Glowbugs | Sixty lights, each on its own time, that fall in step with the hits. The steadier the beat, the sooner. Tap to light the ones nearby |
| `hourglass` | Hourglass | The sand runs while a sound dies away, and the last grain falls when it is 60 dB down. That is the length of the reverb. Press to turn it over |
| `pendulums` | Pendulum wave | One pendulum for each band, low to high. They all meet again every 40 seconds |
| `rock-garden` | Rock garden | Ten stones, one for each octave, low on the left. The sand parts around the loud ones. Drag a stone to move it |
| `sediment` | Sediment | The whole song so far, laid down a second at a time. Thick is loud, black is bass, and the past is pressed thin. Hold a layer to read it |
| `snow-crystal` | Snow crystal | It grows one step on every hit, and no two songs grow the same one. Press to melt it and start again |
| `tilt` | Tilt | The louder half sinks. Hold to freeze |

## 2. For `gain-reduction`

| `look` | Name | How it is shown |
| --- | --- | --- |
| `windfall` | Windfall | The floor is the threshold. Each time the level is turned down, the apple is thrown that high, then falls and bounces. Hold to freeze |
