//! A GM instrument using a user-supplied SoundFont.
#![forbid(unsafe_code)]
mod bank;
#[allow(dead_code)]
mod hash;
mod player;
use player::Player;
use volund::Steps;
use volund::prelude::*;
volund::params!();

#[derive(Default)]
struct Instrument {
    player: Option<Player>,
    missing: bool,
}
impl Effect for Instrument {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        let expected = include_str!("../bank.sha256").trim();
        self.player = std::env::var_os("VOLUND_GM_SF2")
            .and_then(|path| bank::Bank::open(std::path::Path::new(&path), Some(expected)).ok())
            .map(|bank| Player::new(bank, s.rate as f32));
    }
    fn reset(&mut self) {
        self.missing = false;
        if let Some(player) = &mut self.player {
            player.reset();
        }
    }
    fn note(&mut self, p: &Params, _: &Context, n: &Note) {
        let Some(player) = &mut self.player else { return };
        if n.on {
            let program = if n.program.selected {
                n.program.number
            } else if n.channel == 9 {
                0
            } else {
                p.sound.now().index() as u8
            };
            let velocity = (n.force * 127.0).round().clamp(1.0, 127.0) as u8;
            self.missing = !player.press(n.channel, n.key, velocity, n.program.bank, program);
        } else {
            player.release(n.channel, n.key);
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        b.show(&p.missing, f32::from(self.missing));
        b.show(&p.bank_error, f32::from(self.player.is_none()));
        if let Some(player) = &mut self.player {
            for i in 0..b.frames() {
                let sample = player.next(b.bend(i));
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
}
volund::plugin!(Instrument);
