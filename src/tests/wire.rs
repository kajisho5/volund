//! 音声スレッドから窓へ、音と、製品が見せた値を届ける（docs/spec.md 5.4・11.1）

use super::*;
use crate::effect::GRID;
use crate::glue::{Reading, ReadoutInfo};
use crate::params::Readout;
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use crate::runtime::replay::{Plan, Replay, Use};
use crate::runtime::wire::{Ring, Watch, Wire};
use crate::view::gauge;

const DROP: Readout = Readout::new(0, true);
const TURN: Readout = Readout::new(1, false);
pub(super) const READOUTS: &[ReadoutInfo] = &[
    ReadoutInfo { id: "in", name: "Input", unit: "", reading: Reading::Input, look: &gauge::PEAK },
    ReadoutInfo { id: "gr", name: "Reduction", unit: "dB", reading: Reading::Drop { slot: 0, max: 18.0 }, look: &gauge::REDUCTION },
    ReadoutInfo { id: "turn", name: "Turn", unit: "", reading: Reading::Value { slot: 1, min: -1.0, max: 1.0 }, look: &gauge::TRACE },
    ReadoutInfo { id: "out", name: "Output", unit: "", reading: Reading::Output, look: &gauge::PEAK },
];
static SHOW: PluginInfo = PluginInfo { readouts: READOUTS, replay: true, ..info(false) };

/// 音を半分にして、「下げた分」として音の大きさの 10 倍を、「値」として左の最後の音を見せる
#[derive(Default)]
struct Show;
impl Effect for Show {
    type Params = Params;
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let x = b.both(i);
            b.show(&DROP, x[0].abs().max(x[1].abs()) * 10.0);
            b.show(&TURN, x[0]);
            b.put(i, x.map(|x| x * 0.5));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// 値の一覧で、音がそのまま出る設定
fn plain() -> Vec<f64> {
    let mut values: Vec<_> = SHOW.params.iter().map(|p| if p.unit == "dB" { p.to_host(0.0) } else { 0.0 }).collect();
    values[MIX as usize - 1] = 1.0;
    values
}

struct Deck {
    engine: Engine,
    wire: Arc<Wire>,
    channels: usize,
}
impl Deck {
    fn new(plan: Plan, channels: usize, settings: &[(u32, f64)]) -> Self {
        let mut engine = Engine::new(&SHOW, make::<Show>());
        let wire = Wire::new(&SHOW).unwrap();
        engine.connect(Some(wire.clone()));
        engine.plan(plan);
        let mut values = plain();
        settings.iter().for_each(|&(n, x)| values[n as usize - 1] = x);
        engine.prepare(48000.0, channels, false, &values).unwrap();
        Deck { engine, wire, channels }
    }
    /// 曲の `at` から
    fn run(&mut self, at: usize, input: [&[f32]; 2]) -> [Vec<f32>; 2] {
        let frames = input[0].len();
        let mut out = [vec![9.0; frames], vec![9.0; frames]];
        let (from, to) = (input.map(<[f32]>::as_ptr), out.each_mut().map(|x| x.as_mut_ptr()));
        // SAFETY: どれも frames 個あり、この関数が終わるまで動かない
        let io = unsafe { Io::new(&from[..self.channels], &[], &to[..self.channels]) };
        let transport = Transport { playing: true, tempo: 120.0, beat: at as f64 / 24000.0, ..Transport::default() };
        let watching = NoMemory::new(); // 窓が見ていても、メモリを確保しない
        self.engine.place(&Place { transport, sample: Some(at as i64), has_bar: false });
        self.engine.begin_block(frames);
        assert_eq!(self.engine.run(&io, 0, frames), frames);
        drop(watching);
        out
    }
}

/// 届いたものを、つなげて残す
#[derive(Default)]
struct Heard {
    sound: [[Vec<f32>; 2]; 2],
    shown: [Vec<f32>; 2],
}
impl Heard {
    fn take(&mut self, watch: &mut Watch) {
        let news = watch.read(0.01);
        assert_eq!(news.rate, 48000.0);
        self.sound.iter_mut().flatten().zip(news.sound.iter().flatten()).for_each(|(to, x)| to.extend(x));
        self.shown.iter_mut().zip(&news.shown).for_each(|(to, x)| to.extend(x));
    }
}

fn never() -> Plan {
    Plan { usage: Use::Never, ..Plan::default() }
}

/// 製品が見せるはずの値。32 サンプルごとに 1 つ
fn wanted(input: &Audio) -> [Vec<f32>; 2] {
    let [l, r] = &input.0;
    let deepest = |(l, r): (&[f32; GRID], &[f32; GRID])| l.iter().chain(r).fold(0.0_f32, |most, x| most.max(x.abs() * 10.0));
    let (l, r) = (l.as_chunks::<GRID>().0, r.as_chunks::<GRID>().0);
    [l.iter().zip(r).map(deepest).collect(), l.iter().map(|l| l[GRID - 1]).collect()]
}

#[test]
fn 線_書く人が追い越しても_混ざった分は渡さない() {
    let ring = Ring::new(64);
    let stop = std::sync::atomic::AtomicBool::new(false);
    struct Stop<'a>(&'a std::sync::atomic::AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    std::thread::scope(|scope| {
        let _stop = Stop(&stop); // 途中で落ちても、書くスレッドを止める
        scope.spawn(|| {
            let (mut dice, mut next) = (Dice(3), 0_u64);
            while !stop.load(Ordering::Relaxed) {
                let count = 1 + dice.below(32);
                ring.write(count, |i| (next + i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                next += count as u64;
            }
        });
        let (mut from, mut got, mut lost, mut last) = (0, Vec::new(), 0, None::<u64>);
        let (started, mut read) = (std::time::Instant::now(), 0);
        // 追い越しは、読むスレッドが OS に止められたときに起きる。起きるまで続ける
        while (lost < 1000 || read < 1_000_000) && started.elapsed().as_secs() < 20 {
            let before = from;
            ring.read(&mut from, &mut got);
            // 掛けた数の逆をかけると、何番目に書いたものかが分かる
            let places: Vec<u64> = got.iter().map(|x| x.wrapping_mul(0xF1DE_83E1_9937_733D)).collect();
            assert!(places.windows(2).all(|two| two[1] == two[0] + 1), "{places:?}");
            if let (Some(first), Some(end)) = (places.first(), places.last()) {
                assert_eq!(*end + 1, from, "いちばん新しいものが届いていない");
                assert!(*first >= before && last.is_none_or(|last| *first > last));
                last = Some(*end);
            }
            lost += (from - before) as usize - got.len();
            read += got.len();
        }
        assert!(lost > 0 && read > 0, "試したことにならない：消えた {lost}、届いた {read}");
    });
}

#[test]
fn 線_ホストが渡した音と_製品が見せた値が_そのまま届く() {
    let input = Audio::noise(9600);
    for block in [1, 7, 32, 100, 512, 4096] {
        let mut deck = Deck::new(never(), 2, &[]);
        let (mut watch, mut heard, mut out) = (Watch::new(&deck.wire), Heard::default(), [Vec::new(), Vec::new()]);
        for at in (0..input.len()).step_by(block) {
            let range = at..input.len().min(at + block);
            let made = deck.run(at, input.0.each_ref().map(|x| &x[range.clone()]));
            out.iter_mut().zip(&made).for_each(|(to, x)| to.extend(x));
            heard.take(&mut watch);
        }
        assert!(heard.sound[0] == input.0 && heard.sound[1] == out, "{block}");
        assert!(out[0].iter().zip(&input.0[0]).all(|(y, x)| *y == x * 0.5));
        assert_eq!(heard.shown, wanted(&input), "{block}");
    }
}

/// 前と後を比べるメーターには、同じときの音が、1 サンプルもずれずに届く。窓をいつ開いても、読むのが遅れても
#[test]
fn 線_前と後の音は_いつ読んでもそろっている() {
    static BOTH: PluginInfo = PluginInfo { readouts: &[ReadoutInfo { id: "c", name: "Change", unit: "", reading: Reading::Change, look: &gauge::OVERLAY }], ..SHOW };
    let wire = Wire::new(&BOTH).unwrap();
    drop(Watch::new(&wire)); // 場所を取っておく
    let stop = std::sync::atomic::AtomicBool::new(false);
    struct Stop<'a>(&'a std::sync::atomic::AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    std::thread::scope(|scope| {
        let _stop = Stop(&stop);
        scope.spawn(|| {
            let (mut dice, mut next) = (Dice(5), 0_u32);
            while !stop.load(Ordering::Relaxed) {
                let one: Vec<f32> = (0..1 + dice.below(32) as u32).map(|i| ((next + i) % 60_001) as f32).collect();
                next += one.len() as u32;
                wire.hear(0, &one, &one);
                let after: Vec<f32> = one.iter().map(|x| -x).collect();
                wire.hear(1, &after, &after);
            }
        });
        let (mut dice, mut read, mut late, started) = (Dice(6), 0, 0, std::time::Instant::now());
        while (read < 3_000_000 || late < 20) && started.elapsed().as_secs() < 20 {
            let (mut watch, mut next) = (Watch::new(&wire), None);
            for _ in 0..dice.below(6) {
                if dice.below(8) == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(1)); // その間に、書く人が追い越す
                }
                let news = watch.read(0.01);
                let [before, after] = &news.sound;
                assert_eq!(before[0].len(), after[0].len());
                assert!(before[0].iter().zip(&after[1]).all(|(x, y)| *y == -x), "前と後がずれた");
                read += before[0].len();
                if let (Some(&first), Some(&last)) = (before[0].first(), before[0].last()) {
                    late += usize::from(next.is_some_and(|next| next != first)); // 間が消えた
                    next = Some((last + 1.0) % 60_001.0);
                }
            }
        }
        assert!(read > 100_000 && late >= 20, "試したことにならない：{read}、{late}");
    });
}

/// 計算せずに覚えた音を返している間も、メーターは、その音のときの値を指す
#[test]
fn 線_覚えた音を返すときは_その音の値が届く() {
    let input = Audio::noise(48000);
    let mut deck = Deck::new(Plan { usage: Use::Always, cost: 0.0, pace: 24, reels: 0, direct: true }, 2, &[]);
    let mut watch = Watch::new(&deck.wire);
    for time in 0..3 {
        let mut heard = Heard::default();
        for at in (0..input.len()).step_by(128) {
            deck.run(at, input.0.each_ref().map(|x| &x[at..at + 128]));
            heard.take(&mut watch);
        }
        assert_eq!(heard.shown, wanted(&input), "{time} 回目");
    }
    assert!(deck.engine.replay().map_or(0, Replay::spared) > 1500, "覚えた音を使っていない");
}

#[test]
fn 線_見ている窓がなければ_場所も取らず何も写さない() {
    let input = Audio::noise(512);
    let both = input.0.each_ref().map(|x| &x[..]);
    let mut deck = Deck::new(never(), 2, &[]);
    deck.run(0, both);
    assert!(!deck.wire.has_room() && !deck.wire.is_watched());
    let mut first = Watch::new(&deck.wire);
    let mut second = Watch::new(&deck.wire);
    second.read(0.0);
    deck.run(512, both);
    assert_eq!((first.read(0.0).sound[0][0].len(), second.read(0.0).sound[0][0].len()), (512, 512)); // 窓が 2 つでも、両方に届く
    drop(first);
    assert!(deck.wire.is_watched());
    drop(second);
    assert!(!deck.wire.is_watched());
    deck.run(1024, both);
    assert_eq!(Watch::new(&deck.wire).read(0.0).sound[1][0].len(), 0, "開く前の音が残っている");
}

/// 製品が知らされることを、全部、音と値に出す
#[derive(Default)]
struct Diary(f64);
impl Effect for Diary {
    type Params = Params;
    fn control(&mut self, p: &Params, cx: &Context) {
        let t = cx.transport();
        self.0 = (self.0 * 0.5 + cx.grid as f64 * 0.001 + t.beat * 0.01 + t.bar * 0.1 + f64::from(p.gain.now())) % 1.0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.put(i, b.both(i).map(|x| x + self.0 as f32));
        }
    }
    fn tail(&self, p: &Params) -> f64 {
        0.002 + f64::from(p.gain.target()) * 1.0e-6
    }
}

/// Bypass・Mix・Output・Auto gain のない製品。Auto gain があると、いつも音の大きさを測るので、短い手順では進めない
static LEAN: PluginInfo = PluginInfo { params: SHOW.params.split_at(4).1, ..SHOW };

/// 窓が見ている間は、いつもの道で計算する。見ていなければ、何も起きない所を短い手順で進む。音は 1 ビットも違わない
#[test]
fn 線_窓が見ていても見ていなくても_同じ音になる() {
    for (channels, known, block) in [(2, true, 512), (2, false, 480), (1, true, 64), (2, true, 97), (1, false, 4096)] {
        let input = Audio::bursts(60_000, 3000, 3000, 21);
        let events = moves(60_000, 4000, &[GAIN], 22);
        let heard = [false, true].map(|watched| {
            let mut engine = Engine::new(&LEAN, make::<Diary>());
            let wire = Wire::new(&LEAN).unwrap();
            let _watch = watched.then(|| Watch::new(&wire));
            engine.connect(Some(wire.clone()));
            engine.plan(never());
            engine.prepare(48000.0, channels, false, &plain()[4..]).unwrap();
            let (mut out, mut tails, mut events) = ([vec![9.0; input.len()], vec![9.0; input.len()]], Vec::new(), events.iter().peekable());
            for at in (0..input.len()).step_by(block) {
                let to = input.len().min(at + block);
                while let Some(&(_, param, x)) = events.next_if(|e| e.0 < to) {
                    engine.set(param as usize - 5, x);
                }
                let beat = at as f64 / 24000.0;
                let transport = Transport { playing: true, tempo: 120.0, beat, bar: beat.floor(), numerator: 1, denominator: 4 }; // 1 拍で 1 小節
                engine.place(&Place { transport, sample: known.then_some(at as i64), has_bar: known });
                engine.begin_block(to - at);
                let (from, into) = (input.0.each_ref().map(|x| x[at..].as_ptr()), out.each_mut().map(|x| x[at..].as_mut_ptr()));
                // SAFETY: どれも to - at 個あり、この文が終わるまで動かない
                let io = unsafe { Io::new(&from[..channels], &[], &into[..channels]) };
                assert_eq!(engine.run(&io, 0, to - at), to - at);
                tails.push(engine.tail());
            }
            (out, tails, engine.short)
        });
        assert!((&heard[0].0, &heard[0].1) == (&heard[1].0, &heard[1].1), "{channels} ch、{block} ずつ");
        // 1,875 個のうち、何かが起きる格子だけが、いつもの道を通る。音が止んでから休むまでも、短い手順
        let [(.., [short, dozed]), (.., watched)] = [&heard[0], &heard[1]];
        assert!(block % GRID != 0 || short + dozed >= 1700, "{channels} ch、{block} ずつ：{short} ＋ {dozed}");
        assert_eq!(*watched, [0, 0]);
        let left = &heard[0].0[0];
        assert!(left.iter().any(|&y| y != 0.0) && left.iter().filter(|&&y| y == 0.0).count() > 3000, "休みも音も通っていない");
    }
}

/// 製品の音が出ていない間、下げた分は 0、ほかの値は前のまま（NaN）
#[test]
fn 線_休みと_bypass_の間は_下げた分が_0_になる() {
    let (sound, silence) = (Audio::noise(3200), Audio::new(3200));
    for (settings, input, rests) in [(&[][..], &silence, 90), (&[(BYPASS, 1.0)][..], &sound, 100)] {
        let mut deck = Deck::new(never(), 2, settings);
        let (mut watch, mut heard) = (Watch::new(&deck.wire), Heard::default());
        let out = deck.run(0, input.0.each_ref().map(|x| &x[..]));
        heard.take(&mut watch);
        assert!(heard.sound[0] == input.0 && heard.sound[1] == out);
        assert_eq!(heard.shown[0], [0.0; 100]);
        assert!(heard.shown[1].iter().filter(|x| x.is_nan()).count() >= rests);
        assert_eq!(deck.engine.dropping(), Some(0.0));
    }
}

#[test]
fn 線_モノの製品では_左右に同じ音が届く() {
    let input = Audio::noise(640);
    let mut deck = Deck::new(never(), 1, &[]);
    let (mut watch, mut heard) = (Watch::new(&deck.wire), Heard::default());
    let out = deck.run(0, input.0.each_ref().map(|x| &x[..]));
    heard.take(&mut watch);
    assert_eq!(heard.sound, [[input.0[0].clone(), input.0[0].clone()], [out[0].clone(), out[0].clone()]]);
}

/// ホストが音を止めても、針は途中で止まらずに下がる
#[test]
fn 線_音が来なくなったら_無音が届く() {
    let input = Audio::noise(512);
    let mut deck = Deck::new(never(), 2, &[]);
    let mut watch = Watch::new(&deck.wire);
    deck.run(0, input.0.each_ref().map(|x| &x[..]));
    assert_eq!(watch.read(0.016).sound[1][0].len(), 512);
    for _ in 0..6 {
        assert_eq!(watch.read(0.016).sound[1][0].len(), 0); // 次のブロックを待っているだけかもしれない
    }
    let news = watch.read(0.016);
    assert_eq!((&news.sound[1][0], &news.shown[0]), (&vec![0.0; 768], &vec![0.0; 24]));
    assert!(news.shown[1].is_empty());
}

/// 壊れた値を渡しても、窓にもホストにも出さない
#[test]
fn 線_有限でない値は捨てる() {
    #[derive(Default)]
    struct Wild;
    impl Effect for Wild {
        type Params = Params;
        fn process(&mut self, _: &Params, b: &mut Block) {
            for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                [3.0, bad].iter().for_each(|x| b.show(&DROP, *x));
                [0.25, bad].iter().for_each(|x| b.show(&TURN, *x));
            }
            (0..b.frames()).for_each(|i| b.put(i, [0.1; 2]));
        }
    }
    let mut engine = Engine::new(&SHOW, make::<Wild>());
    let wire = Wire::new(&SHOW).unwrap();
    engine.connect(Some(wire.clone()));
    engine.plan(never());
    engine.prepare(48000.0, 2, false, &plain()).unwrap();
    let mut deck = Deck { engine, wire, channels: 2 };
    let mut watch = Watch::new(&deck.wire);
    let input = Audio::noise(64);
    deck.run(0, input.0.each_ref().map(|x| &x[..]));
    assert_eq!(watch.read(0.0).shown, [[3.0; 2], [0.25; 2]]);
    assert_eq!(deck.engine.dropping(), Some(3.0));
}

/// 読むのが遅れて途中が消えても、値の並びはずれない
#[test]
fn 線_長く読まなくても_値が入れ替わらない() {
    let input = Audio::noise(48000);
    let mut deck = Deck::new(never(), 2, &[]);
    let (mut watch, mut heard) = (Watch::new(&deck.wire), Heard::default());
    deck.run(0, input.0.each_ref().map(|x| &x[..]));
    heard.take(&mut watch);
    let all = wanted(&input);
    for i in 0..2 {
        assert_eq!(heard.sound[0][i], input.0[i][48000 - 16384..]);
        assert_eq!(heard.shown[i], all[i][1500 - 512..]);
    }
}

#[test]
fn 線_clap_のホストにも_下げた分が見える() {
    let input = Audio::make(320, |_, _| 0.6);
    let mut show = Rig::new(product_of::<Show>(&SHOW), &[], 48000.0, 2);
    let metering: &abi::GainMetering = show.find(abi::GAIN_METERING);
    // SAFETY: plugin は、show が消えるまで生きている
    let now = |show: &Rig| unsafe { (metering.get)(show.plugin) };
    assert_eq!(now(&show), 0.0);
    show.run(&input);
    assert!((now(&show) + 6.0).abs() < 1e-5, "{}", now(&show));
    let plain = rig::<Gain>(&[]); // 下げた分を見せない製品には、この口がない
    // SAFETY: 同じ
    assert!(unsafe { ((*plain.plugin).get_extension)(plain.plugin, abi::GAIN_METERING.as_ptr()) }.is_null());
}
