# More window parts

Names for `look` in `[[readout]]`, on top of the tables in 11.1 of the [specification](spec.md). [Window parts](window.md), chapter 3, shows how to make one.

This page is written from the code, so do not edit it by hand: `VOLUND_LOOKS=write cargo test --lib tests::kit`

## 1. For sound (`input`, `output`)

| `look` | Name | How it is shown |
| --- | --- | --- |
| `pendulums` | Pendulum wave | One pendulum for each band, low to high. They all meet again every 40 seconds |
| `tilt` | Tilt | The louder half sinks. Hold to freeze |
