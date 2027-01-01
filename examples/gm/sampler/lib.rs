//! A content-addressed library. File access ends before the first audio block.
#![forbid(unsafe_code)]
#![allow(dead_code)]
mod bank;
mod hash;
mod library;
mod map;
mod player;
mod wave;
use library::{Id, Library, Sound as Source};
use volund::Steps;
use volund::prelude::*;
volund::params!();
const DEFAULT: Id = *include_bytes!("../default.id");

#[derive(Default)]
struct Sampler {
    library: Library,
    active: Option<usize>,
    missing: bool,
    invalid: bool,
    rate: f64,
}
impl Sampler {
    fn choose(&mut self, slot: Option<usize>) {
        if self.active != slot {
            if let Some(a) = self.asset() {
                a.reset();
            }
            self.active = slot;
            self.missing = false;
        }
        self.invalid = false;
    }
    fn asset(&mut self) -> Option<&mut library::Asset> {
        self.library.slots.get_mut(self.active?)?.as_mut()
    }
}
impl Effect for Sampler {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.rate = s.rate;
        self.active = None;
        self.library = library::home()
            .map(|d| Library::prepare(&d, s.rate))
            .unwrap_or_default();
    }
    fn reset(&mut self) {
        if let Some(a) = self.asset() {
            a.reset();
        }
        self.missing = false;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        if p.identity.changed() {
            let id = p.identity.now().map(|x| x as u8);
            let wanted = if id == [0; 32] { DEFAULT } else { id };
            self.choose(self.library.find(wanted));
        }
        if cx.pressed(&p.use_slot) {
            let slot = p.slot.now().index();
            if let Some(Some(asset)) = self.library.slots.get(slot) {
                cx.keep(&p.identity, &asset.id.map(f32::from));
                self.choose(Some(slot));
            } else {
                self.invalid = true;
            }
        }
    }
    fn note(&mut self, p: &Params, _: &Context, n: &Note) {
        let rate = self.rate;
        let Some(a) = self.asset() else {
            return;
        };
        let ch = n.channel;
        let key = n.key;
        let velocity = (n.force * 127.0).round().clamp(1.0, 127.0) as u8;
        let played = match &mut a.sound {
            Source::Sf2(player) => {
                if !n.on {
                    player.release(ch, key);
                    return;
                }
                let (address, number) = if n.program.selected {
                    (n.program.bank, n.program.number)
                } else {
                    let high = p.msb.now().index() as u16;
                    let low = p.lsb.now().index() as u16;
                    ((high << 7) | low, p.sound.now().index() as u8)
                };
                map::resolve(&a.mapping, p.mode.now().index(), ch, address)
                    .is_some_and(|bank| player.press_preset(ch, key, velocity, (bank, number)))
            }
            Source::Wav(w) => {
                if !n.on {
                    w.release(ch, key, rate);
                    return;
                }
                let root = if p.pitch.now().index() == 0 {
                    w.root
                } else {
                    p.root.now().index() as u8
                };
                w.press(ch, key, velocity, root, rate);
                true
            }
        };
        self.missing = !played;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        b.show(&p.active, self.active.map_or(0.0, |i| (i + 1) as f32));
        b.show(
            &p.unlinked,
            f32::from(self.active.is_none() || self.invalid),
        );
        b.show(&p.missing, f32::from(self.missing));
        if let Some(a) = self.asset() {
            for i in 0..b.frames() {
                let bend = b.bend(i);
                let sample = match &mut a.sound {
                    Source::Sf2(s) => s.next(bend),
                    Source::Wav(w) => w.next(bend),
                };
                b.put(i, sample);
            }
        } else {
            for c in 0..b.channels() {
                b.output(c).fill(0.0);
            }
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        10.1
    }
    /// Never rests, so that Use slot takes effect and is saved even if nothing is played.
    fn memory(&self, _: &Params) -> f64 {
        3600.0
    }
}
volund::plugin!(Sampler);
