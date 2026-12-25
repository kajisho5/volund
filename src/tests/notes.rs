//! 音符が製品に届くまで（docs/spec.md 5.6）：時刻、離した知らせ、ペダル、休み、ブロックの長さ

use super::*;
use crate::effect::Note;
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use crate::runtime::keys::{Event, Key, Keys, Message, Now, Tell, next};

/// 楽器の枠は、Bypass と Output だけ
const fn synth_params() -> [ParamInfo; 6] {
    let [bypass, _, output, _, _, gain, level, mode, size] = params();
    [bypass, output, gain, level, mode, size]
}
pub(super) static SYNTH: PluginInfo = PluginInfo { notes: true, instrument: true, params: &const { synth_params() }, ..info(false) };
/// 音と音符の両方を受け取るエフェクト
static BOTH: PluginInfo = PluginInfo { notes: true, params: &const { synth_params() }, ..info(false) };

/// 押している鍵ごとに、高さの違う波を足す。離すと、10 ms で消える
#[derive(Default)]
pub(super) struct Chimes {
    rate: f32,
    voices: Vec<(u8, bool, f32, f32)>, // 鍵、押している、位置、大きさ
}
impl Effect for Chimes {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.rate = s.rate as f32;
        self.voices = Vec::with_capacity(4096);
    }
    fn reset(&mut self) {
        self.voices.clear();
    }
    fn note(&mut self, _: &Params, _: &Context, note: &Note) {
        if note.on {
            self.voices.push((note.key, true, 0.0, 0.1 * note.force));
        } else {
            self.voices.iter_mut().filter(|v| v.0 == note.key).for_each(|v| v.1 = false);
        }
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let mut sum = 0.0;
            for (key, held, turn, size) in &mut self.voices {
                let hz = 440.0 * 2.0_f32.powf((f32::from(*key) - 69.0 + b.bend(i)) / 12.0);
                *turn = (*turn + hz / self.rate).fract();
                sum += (*turn - 0.5) * *size * (1.0 + b.wheel(i));
                if !*held {
                    *size *= 0.99;
                }
            }
            self.voices.retain(|v| v.3 > 1e-6);
            b.put(i, [sum; 2]);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.02
    }
    fn memory(&self, _: &Params) -> f64 {
        0.05
    }
}

const fn on(key: u8) -> Message {
    Message::On { channel: 0, key, force: 1.0 }
}
const fn off(key: u8) -> Message {
    Message::Off { channel: Some(0), key: Some(key), force: 0.5 }
}

/// 値は、どの形式でもちょうど表せるもの
pub(super) const SONG: &[(usize, Message)] = &[
    (5, on(60)), (5, on(64)), (700, Message::Bend(-0.5)), (803, off(60)), (1500, Message::Wheel(1.0)), (1601, Message::Pedal { channel: 0, down: true }),
    (1700, off(64)), (1800, on(67)), (2400, off(67)), (3001, Message::Pedal { channel: 0, down: false }), (3100, Message::Bend(0.0)),
    (30011, on(72)), (30640, off(72)), (60000, on(48)), (60000, off(48)), (60000, on(50)),
];
/// 形式を通さずに鳴らした音
pub(super) fn plain_song() -> Vec<f32> {
    Deck::new().play(64000, SONG, 64000)
}

struct Deck {
    engine: Engine,
    at: usize,
}
impl Deck {
    fn new() -> Self {
        Self::with::<Chimes>(&SYNTH)
    }
    fn with<E: Effect>(info: &'static PluginInfo) -> Self {
        let mut engine = Engine::new(info, make::<E>());
        engine.prepare(48000.0, 2, false, &SYNTH.params.iter().map(|p| p.default_host()).collect::<Vec<_>>()).unwrap();
        Deck { engine, at: 0 }
    }
    /// 出る音を見ないで、`frames` 進める。`x` は、入れ続ける音の大きさ
    fn go(&mut self, frames: usize, x: f32) {
        let (mut out, input) = ([[0.0_f32; 1024]; 2], [[x; 1024]; 2]);
        let to = out.each_mut().map(|x| x.as_mut_ptr());
        let from = input.each_ref().map(|x| x.as_ptr());
        // SAFETY: 1024 までで、この関数が終わるまで動かない
        let io = unsafe { Io::new(if x == 0.0 { &[] } else { &from }, &[], &to) };
        self.engine.begin_block(frames);
        self.run(&io, 0, frames);
    }
    /// `frames` 進める。`notes` は、頭からの時刻と知らせ。ブロックは `length` ずつ
    fn play(&mut self, frames: usize, notes: &[(usize, Message)], length: usize) -> Vec<f32> {
        let mut out = [vec![9.0; frames], vec![9.0; frames]];
        let to = out.each_mut().map(|x| x.as_mut_ptr());
        // SAFETY: どちらも同じ長さで、この関数が終わるまで動かない
        let io = unsafe { Io::new(&[], &[], &to) };
        let _watching = NoMemory::new();
        let mut from = 0;
        while from < frames {
            let end = (from + length).min(frames);
            self.engine.place(&Place { transport: Transport { playing: true, tempo: 120.0, ..Transport::default() }, sample: Some((self.at + from) as i64), has_bar: false });
            self.engine.begin_block(end - from);
            let mut at = from;
            for (time, message) in notes.iter().filter(|(time, _)| (from..end).contains(time)) {
                at = self.run(&io, at, *time);
                self.engine.note(*message);
            }
            from = self.run(&io, at, end);
        }
        self.at += frames;
        out[0].clone()
    }
    fn run(&mut self, io: &Io, mut at: usize, to: usize) -> usize {
        while at < to {
            at = self.engine.run(io, at, to);
        }
        at
    }
}

fn told(messages: &[Message]) -> Vec<(u8, bool)> {
    let (mut keys, mut out) = (Keys::new(), Vec::new());
    messages.iter().for_each(|m| keys.take(*m, false, |note| out.push((note.key, note.on))));
    assert_eq!(keys.sounding() as usize, out.iter().filter(|n| n.1).count() - out.iter().filter(|n| !n.1).count());
    out
}

// ---- 設計の表 ----

pub(super) const EVENTS: [Event; 8] = [Event::Press, Event::Lift, Event::PedalDown, Event::PedalUp, Event::Cut, Event::Stop, Event::Bypass, Event::Return];

/// ありうる様子の全部。ペダルで伸びているのはペダルを踏んでいる間だけで、Bypass の間は何も鳴っていない
pub(super) fn situations() -> Vec<Now> {
    let all = [false, true].into_iter().flat_map(|bypass| [Key::Free, Key::Held, Key::Kept].into_iter().flat_map(move |key| [false, true].map(|pedal| Now { key, pedal, bypass })));
    all.filter(|now| (now.key != Key::Kept || now.pedal) && (!now.bypass || now.key == Key::Free)).collect()
}

/// どのマスも、約束を守っているか。表そのものの書き間違いを見つける
#[test]
fn 音符_表の約束() {
    let all = situations();
    assert_eq!(all.len(), 7);
    for now in all.iter().copied() {
        for event in EVENTS {
            let (to, tell) = next(now, event);
            let what = format!("{now:?} で {event:?} → {to:?} {tell:?}");
            assert!(all.contains(&to), "ありえない様子になる：{what}");
            let (was, is) = (now.key != Key::Free, to.key != Key::Free);
            // 製品が覚えている鍵と、いつも合っている。Stop と Bypass では、製品も忘れる
            let told = match tell {
                Tell::Nothing => was == is || (!is && matches!(event, Event::Stop | Event::Bypass)),
                Tell::On => !was && is,
                Tell::Off => was && !is,
                Tell::Again => was && is,
            };
            assert!(told, "製品の思っている鍵とずれる：{what}");
            assert!(!now.bypass || tell == Tell::Nothing, "Bypass の間に知らせる：{what}");
            // 指もペダルも離れていれば、必ず静か。どちらかが残っていれば、勝手に切らない
            let pedal = match event {
                Event::PedalDown => true,
                Event::PedalUp | Event::Stop => false,
                _ => now.pedal,
            };
            assert_eq!(to.pedal, pedal, "ペダルを見失う：{what}");
            let keeps = matches!(event, Event::PedalDown | Event::Return) || (event == Event::PedalUp && now.key == Key::Held) || (event == Event::Lift && now.pedal);
            assert!(!keeps || was == is, "勝手に切れる：{what}");
        }
    }
}

/// 押していると思っている鍵の数と、届いた知らせを覚えるだけの製品
#[derive(Default)]
struct Listener;
thread_local! {
    static HEARD: std::cell::RefCell<(i32, Vec<bool>)> = const { std::cell::RefCell::new((0, Vec::new())) };
}
impl Effect for Listener {
    type Params = Params;
    fn reset(&mut self) {
        HEARD.with_borrow_mut(|heard| heard.0 = 0);
    }
    fn note(&mut self, _: &Params, _: &Context, note: &Note) {
        HEARD.with_borrow_mut(|heard| {
            heard.0 += if note.on { 1 } else { -1 };
            heard.1.push(note.on);
        });
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        (0..b.frames()).for_each(|i| b.put(i, [0.0; 2]));
    }
}

/// 5 つの出来事の、全部の順番（32,768 通り）を本物に通して、どの一歩でも表のとおりか
#[test]
fn 音符_全部の順番で_表のとおり() {
    // 音が入り続けると、Bypass の間も休まない。休むときとは、通る道が違う
    std::thread::scope(|s| {
        s.spawn(|| every_order(&SYNTH, 0.0));
        s.spawn(|| every_order(&BOTH, 0.1));
    });
}
fn every_order(info: &'static PluginInfo, x: f32) {
    const LONG: u32 = 5;
    let bypass = SYNTH.params.iter().position(|p| p.id == "volund.bypass").unwrap();
    HEARD.with_borrow_mut(|heard| heard.1.reserve(1 << 10));
    let mut deck = Deck::with::<Listener>(info);
    let count = EVENTS.len() as u32;
    for order in 0..count.pow(LONG) {
        let mut now = Now { key: Key::Free, pedal: false, bypass: false };
        deck.engine.set(bypass, 0.0);
        deck.go(64, x);
        deck.engine.reset();
        let events = (0..LONG).map(|i| EVENTS[(order / count.pow(i) % count) as usize]);
        for (i, event) in events.clone().enumerate() {
            HEARD.with_borrow_mut(|heard| heard.1.clear());
            match event {
                Event::Press => deck.engine.note(on(60)),
                Event::Lift => deck.engine.note(off(60)),
                Event::PedalDown | Event::PedalUp => deck.engine.note(Message::Pedal { channel: 0, down: event == Event::PedalDown }),
                Event::Cut => deck.engine.note(Message::Cut { channel: Some(0), key: None }),
                Event::Stop => deck.engine.reset(),
                Event::Bypass | Event::Return => deck.engine.set(bypass, f64::from(u8::from(event == Event::Bypass))),
            }
            deck.go(if event == Event::Bypass { 1024 } else { 32 }, x); // Bypass は、なめらかに入りきってから
            let (to, tell) = next(now, event);
            let told: &[bool] = match tell {
                Tell::Nothing => &[],
                Tell::On => &[true],
                Tell::Off => &[false],
                Tell::Again => &[false, true],
            };
            HEARD.with_borrow(|heard| {
                let what = || format!("{:?} の {} つ目、{now:?}", events.clone().collect::<Vec<_>>(), i + 1);
                assert_eq!(heard.1, told, "知らせが違う：{}", what());
                // 計算を休んでいる間（Bypass と、音がないとき）は、製品は前のまま。計算に戻るときに、忘れさせる
                let asleep = to.bypass || deck.engine.is_resting();
                assert!(asleep || heard.0 == i32::from(to.key != Key::Free), "製品の鍵が、押したまま残るか、勝手に切れた：{}", what());
            });
            now = to;
        }
    }
}

#[test]
fn 音符_離した知らせは_押した分だけ() {
    assert_eq!(told(&[off(60), on(60), off(60), off(60)]), [(60, true), (60, false)]);
    assert_eq!(told(&[on(60), on(60), off(60)]), [(60, true), (60, false), (60, true), (60, false)]);
    let all = Message::Off { channel: None, key: None, force: 0.0 };
    assert_eq!(told(&[on(64), on(60), all, all]), [(64, true), (60, true), (60, false), (64, false)]);
}

#[test]
fn 音符_ペダル() {
    let pedal = |down| Message::Pedal { channel: 0, down };
    assert_eq!(told(&[pedal(true), on(60), on(62), off(60), pedal(false), off(62)]), [(60, true), (62, true), (60, false), (62, false)]);
    // 踏んだまま押し直す。ほかのチャンネルのペダルは、関係ない
    assert_eq!(told(&[pedal(true), on(60), off(60), on(60), pedal(false)]), [(60, true), (60, false), (60, true)]);
    assert_eq!(told(&[Message::Pedal { channel: 1, down: true }, on(60), off(60)]), [(60, true), (60, false)]);
    let cut = Message::Cut { channel: Some(0), key: None };
    assert_eq!(told(&[pedal(true), on(60), off(60), cut, pedal(false)]), [(60, true), (60, false)]);
    assert_eq!(told(&[pedal(true), on(60), off(60), Message::Calm { channel: 0 }, on(61), off(61)]), [(60, true), (60, false), (61, true), (61, false)]);
}

#[test]
fn 音符_midi_から読む() {
    assert_eq!(Message::from_midi([0x93, 60, 127]), Some(Message::On { channel: 3, key: 60, force: 1.0 }));
    assert_eq!(Message::from_midi([0x90, 60, 0]), Some(Message::Off { channel: Some(0), key: Some(60), force: 0.0 }));
    assert_eq!([[0xe0, 0, 64], [0xe0, 0, 0], [0xe0, 127, 127]].map(Message::from_midi), [0.0, -1.0, 1.0].map(|x| Some(Message::Bend(x))));
    assert_eq!(Message::from_midi([0xb0, 64, 63]), Some(Message::Pedal { channel: 0, down: false }));
    assert_eq!([[0xf8, 0, 0], [0xa0, 60, 1], [0xc0, 1, 0], [0xb0, 7, 100], [0, 0, 0]].map(Message::from_midi), [None; 5]);
    // どんな 3 バイトでも落ちない。鳴っている数は、いつも 0 以上
    let mut keys = Keys::new();
    for i in 0..1_u32 << 20 {
        let x = i.wrapping_mul(0x9e37_79b1).rotate_left(9);
        if let Some(message) = Message::from_midi([(x >> 16) as u8 | 0x80, (x >> 8) as u8, x as u8]) {
            keys.take(message, false, |note| assert!(note.key < 128 && note.channel < 16 && (0.0..=1.0).contains(&note.force)));
        }
    }
    keys.take(Message::Cut { channel: None, key: None }, false, |_| {});
    assert_eq!(keys.sounding(), 0);
}

/// 音は、音符の時刻ちょうどから始まる
#[test]
fn 音符_時刻ちょうど() {
    for time in [0, 1, 31, 32, 33, 500, 1023] {
        let y = Deck::new().play(2048, &[(time, on(69))], 512);
        assert_eq!(y.iter().position(|x| *x != 0.0), Some(time), "{time}");
    }
}

/// ブロックの長さが違っても、1 ビットも違わない。長く休んだあとに押しても同じ
#[test]
fn 音符_ブロックの長さで変わらない() {
    let whole = Deck::new().play(64000, SONG, 64000);
    assert!(whole[40000..60000].iter().all(|x| *x == 0.0) && whole[60000..].iter().any(|x| *x != 0.0));
    for length in [1, 7, 32, 480, 511, 4096] {
        let y = Deck::new().play(64000, SONG, length);
        let first = y.iter().zip(&whole).position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(first, None, "{length}");
    }
}

/// 鍵を押している間は休まず、離して鳴り終わったら休む
#[test]
fn 音符_休み() {
    let mut deck = Deck::new();
    deck.play(9600, &[], 480);
    assert!(deck.engine.is_resting());
    deck.play(96000, &[(100, on(60))], 480);
    assert!(!deck.engine.is_resting());
    deck.play(4800, &[(100, off(60))], 480);
    assert!(deck.engine.is_resting());
    // 消したあとは、離した知らせが来なくても休める
    deck.play(480, &[(0, on(60))], 480);
    deck.engine.reset();
    deck.play(9600, &[], 480);
    assert!(deck.engine.is_resting());
}

/// 1 サンプルに何千個来ても、メモリを確保せず、なくさない
#[test]
fn 音符_一度にたくさん() {
    let many: Vec<(usize, Message)> = (0..16).flat_map(|channel| (0..128).map(move |key| (40, Message::On { channel, key, force: 0.5 }))).collect();
    let mut deck = Deck::new();
    deck.play(9600, &[], 480); // 休んでいるところから
    let y = deck.play(480, &many, 480);
    assert!(y[..40].iter().all(|x| *x == 0.0) && y[40..].iter().all(|x| x.is_finite()) && y[40] != 0.0);
    deck.play(9600, &[(3, Message::Off { channel: None, key: None, force: 0.0 })], 480);
    assert!(deck.engine.is_resting());
}

/// ベンドは、5 ms かけてなめらかに動く。幅は 2 半音
#[test]
fn 音符_ベンドの動き() {
    let mut wheels = crate::runtime::keys::Wheels::default();
    wheels.take(Message::Bend(1.0), 48000.0);
    let all: Vec<f32> = (0..300).map(|i| wheels.bend.at(i)).collect();
    assert!(all.windows(2).all(|x| (0.0..0.01).contains(&(x[1] - x[0]))) && all[0] == 0.0 && all[240] == 2.0 && all[299] == 2.0, "{:?}", &all[..4]);
    wheels.take(Message::Bend(f32::NAN), 48000.0);
    assert!(wheels.bend.at(240) == 0.0);
}

// ---- CLAP -------------------------------------------------------------------

/// どの種類の知らせでも入る箱
#[repr(C, align(8))]
struct Slot([u8; 64]);
impl Slot {
    fn of<T>(event: T) -> Self {
        let mut slot = Slot([0; 64]);
        assert!(size_of::<T>() <= 64);
        // SAFETY: 入る大きさで、並びも合っている
        unsafe { slot.0.as_mut_ptr().cast::<T>().write(event) };
        slot
    }
    fn head<T>(time: usize, kind: u16) -> abi::Header {
        abi::Header { size: size_of::<T>() as u32, time: time as u32, space: abi::CORE_SPACE, kind, flags: 0 }
    }
    fn note(time: usize, kind: u16, key: i16, channel: i16, velocity: f64) -> Self {
        Slot::of(abi::NoteEvent { header: Slot::head::<abi::NoteEvent>(time, kind), note: -1, port: 0, channel, key, velocity })
    }
    fn midi(time: usize, data: [u8; 3]) -> Self {
        Slot::of(abi::MidiEvent { header: Slot::head::<abi::MidiEvent>(time, abi::MIDI), port: 0, data })
    }
    fn message(time: usize, message: Message) -> Self {
        match message {
            Message::On { channel, key, force } => Slot::note(time, abi::NOTE_ON, key.into(), channel.into(), force.into()),
            Message::Off { key, force, .. } => Slot::note(time, abi::NOTE_OFF, key.map_or(-1, Into::into), 0, force.into()),
            Message::Pedal { channel, down } => Slot::midi(time, [0xb0 | channel, 64, if down { 127 } else { 0 }]),
            Message::Bend(x) => Slot::midi(time, [0xe0, 0, (64.0 + 64.0 * x) as u8]),
            Message::Wheel(x) => Slot::midi(time, [0xb0, 1, (x * 127.0) as u8]),
            _ => unreachable!(),
        }
    }
}

/// 入力のない製品として、`events` を鳴らす
fn play_clap(rig: &mut Rig, frames: usize, events: &[(usize, &dyn Fn(usize) -> Slot)], length: usize) -> Vec<f32> {
    unsafe extern "C" fn size(list: *const abi::InputEvents) -> u32 {
        // SAFETY: ctx は、下で渡した slots
        unsafe { (&(*(*list).ctx.cast::<Vec<Slot>>())).len() as u32 }
    }
    unsafe extern "C" fn get(list: *const abi::InputEvents, i: u32) -> *const abi::Header {
        // SAFETY: 同じ
        unsafe { (&(*(*list).ctx.cast::<Vec<Slot>>()))[i as usize].0.as_ptr().cast() }
    }
    unsafe extern "C" fn push(_: *const abi::OutputEvents, _: *const abi::Header) -> bool {
        true
    }
    let mut out = Audio::new(frames);
    for at in (0..frames).step_by(length) {
        let size_now = length.min(frames - at);
        let mut slots: Vec<Slot> = events.iter().filter(|(time, _)| (at..at + size_now).contains(time)).map(|(time, make)| make(time - at)).collect();
        let mut to = out.0.each_mut().map(|c| c[at..].as_mut_ptr());
        let mut output = abi::AudioBuffer { data32: to.as_mut_ptr(), data64: null_mut(), channels: 2, latency: 0, constant_mask: 0 };
        let process = abi::Process {
            steady_time: at as i64, frames: size_now as u32, transport: null(), inputs: null(), outputs: &raw mut output, input_count: 0, output_count: 1,
            in_events: &abi::InputEvents { ctx: (&raw mut slots).cast(), size: Some(size), get: Some(get) },
            out_events: &abi::OutputEvents { ctx: null_mut(), try_push: Some(push) },
        };
        let _guard = NoMemory::new();
        // SAFETY: どれも、呼び終わるまで生きている
        let status = unsafe { ((*rig.plugin).process)(rig.plugin, &process) };
        rig.failures += usize::from(status == abi::PROCESS_ERROR);
    }
    out.0[0].clone()
}
fn synth() -> Rig {
    Rig::new(product_of::<Chimes>(&SYNTH), &[], 48000.0, 2)
}
pub(super) fn first_difference(a: &[f32], b: &[f32]) -> Option<usize> {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).position(|(a, b)| a.to_bits() != b.to_bits())
}

/// 間につまみの動きが挟まっても、音符は遅れない
#[test]
fn 音符_clap_で届く() {
    let turned = |time| Slot::of(super::turn((time, GAIN, 0.3), 0));
    let turned: &dyn Fn(usize) -> Slot = &turned;
    let notes: Vec<_> = SONG.iter().map(|&(at, message)| (at, move |time| Slot::message(time, message))).collect();
    let mut events: Vec<(usize, &dyn Fn(usize) -> Slot)> = notes.iter().map(|(at, make)| (*at, make as &dyn Fn(usize) -> Slot)).collect();
    events.extend([1, 690, 1590, 2399, 59999].map(|time| (time, turned)));
    events.sort_by_key(|e| e.0);
    let whole = plain_song();
    for length in [1, 64, 511, 4096] {
        assert_eq!(first_difference(&play_clap(&mut synth(), 64000, &events, length), &whole), None, "{length}");
    }
}

#[test]
fn 音符_clap_の口() {
    let rig = synth();
    let (sound, notes): (&abi::AudioPorts, &abi::NotePorts) = (rig.find(abi::AUDIO_PORTS), rig.find(abi::NOTE_PORTS));
    // SAFETY: plugin は生きている。info は、true のときだけ読む
    unsafe {
        assert_eq!([(sound.count)(rig.plugin, true), (sound.count)(rig.plugin, false), (notes.count)(rig.plugin, true), (notes.count)(rig.plugin, false)], [0, 1, 1, 0]);
        let mut port = std::mem::zeroed::<abi::NotePortInfo>();
        assert!((notes.get)(rig.plugin, 0, true, &mut port) && !(notes.get)(rig.plugin, 0, false, &mut port) && !(notes.get)(rig.plugin, 1, true, &mut port));
        assert_eq!((port.dialects, port.preferred), (3, 1));
        let mut info = std::mem::zeroed::<abi::PortInfo>();
        assert!(!(sound.get)(rig.plugin, 0, true, &mut info) && (sound.get)(rig.plugin, 0, false, &mut info));
        assert_eq!((info.channels, info.in_place_pair), (2, abi::NOTHING));
        // 音符を受け取らない製品には、音符の口がない
        let plain = self::rig::<Gain>(&[]);
        assert!(((*plain.plugin).get_extension)(plain.plugin, abi::NOTE_PORTS.as_ptr()).is_null());
    }
}

/// −1 は「全部」。ない鍵や、頭より短い知らせは無視する
#[test]
fn 音符_clap_のおかしな知らせ() {
    let mut rig = synth();
    let short = |time| Slot::of(abi::NoteEvent { header: abi::Header { size: 20, ..Slot::head::<abi::NoteEvent>(time, abi::NOTE_ON) }, note: -1, port: 0, channel: 0, key: 60, velocity: 1.0 });
    let events: [(usize, &dyn Fn(usize) -> Slot); 5] = [
        (0, &short), (1, &|t| Slot::note(t, abi::NOTE_ON, 128, 0, 1.0)), (2, &|t| Slot::note(t, abi::NOTE_ON, -1, 0, 1.0)),
        (3, &|t| Slot::note(t, abi::NOTE_ON, 60, 16, 1.0)), (4, &|t| Slot::midi(t, [0xff, 0xff, 0xff])),
    ];
    assert!(play_clap(&mut rig, 512, &events, 512).iter().all(|x| *x == 0.0));
    let events: [(usize, &dyn Fn(usize) -> Slot); 3] =
        [(0, &|t| Slot::note(t, abi::NOTE_ON, 60, 3, f64::NAN)), (9, &|t| Slot::note(t, abi::NOTE_ON, 64, 5, 1.0)), (4000, &|t| Slot::note(t, abi::NOTE_CHOKE, -1, -1, 0.0))];
    let out = play_clap(&mut rig, 9600, &events, 480);
    assert!(out[9] != 0.0 && out[8000..].iter().all(|x| *x == 0.0));
}
