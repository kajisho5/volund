//! ホストとのやり取り：困ったホスト、困った製品、サイドチェーン、曲の位置

use super::*;
use crate::effect::GRID;
use std::cell::RefCell;

/// mode が B の間、壊れた値を出す。level は、変わったときだけ読む
#[derive(Default)]
pub(super) struct Crack {
    size: f32,
    ready: bool,
}
impl Effect for Crack {
    type Params = Params;
    fn reset(&mut self) {
        (self.size, self.ready) = (0.0, false);
    }
    fn control(&mut self, p: &Params, _: &Context) {
        if p.level.changed() {
            self.size = p.level.now();
        }
        self.ready = true;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        assert!(self.ready, "reset() のあと、control() なしで process() が呼ばれた");
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.iter_mut().zip(x).for_each(|(y, x)| *y = if p.mode == Mode::B { f32::NAN } else { x * self.size });
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// 曲の位置を音にする。左が今の小節の頭、右が格子の何番目か
#[derive(Default)]
struct Clock;
impl Effect for Clock {
    type Params = Params;
    fn process(&mut self, _: &Params, b: &mut Block) {
        let (bar, offset) = (b.transport().bar as f32, b.offset());
        b.output(0).fill(bar);
        b.output(1).iter_mut().enumerate().for_each(|(i, y)| *y = (offset + i) as f32);
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// 8 拍ぶん残る
#[derive(Default)]
struct Beats {
    tempo: f64,
}
impl Effect for Beats {
    type Params = Params;
    fn control(&mut self, _: &Params, cx: &Context) {
        self.tempo = cx.transport().tempo;
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn tail(&self, _: &Params) -> f64 {
        if self.tempo > 0.0 { 480.0 / self.tempo } else { 1.0 }
    }
}

/// 始めるときに、決めたことをする
#[derive(Default)]
struct Hooked;
thread_local! {
    static HOOK: Cell<Option<fn()>> = const { Cell::new(None) };
    static LATE: Cell<usize> = const { Cell::new(0) };
}
impl Effect for Hooked {
    type Params = Params;
    fn prepare(&mut self, _: &Params, _: &Setup) {
        HOOK.get().into_iter().for_each(|hook| hook());
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn latency(&self, _: &Params) -> usize {
        LATE.get()
    }
}

/// 作れない
pub(super) struct Refuses;
impl Default for Refuses {
    fn default() -> Self {
        panic!("作りたくない")
    }
}
impl Effect for Refuses {
    type Params = Params;
    fn process(&mut self, _: &Params, _: &mut Block) {}
}

/// mode が B になると、途中で止まる
#[derive(Default)]
pub(super) struct Trips(Gain);
impl Effect for Trips {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        assert!(p.mode != Mode::B, "つまずいた");
        self.0.process(p, b);
    }
}

/// 言われたときに、言われた値を write() する
#[derive(Default)]
pub(super) struct Pen {
    grid: usize,
}
thread_local! { pub(super) static PLAN: RefCell<Vec<(usize, f32)>> = const { RefCell::new(Vec::new()) }; } // 何番目の格子で、いくつに
impl Effect for Pen {
    type Params = Params;
    fn reset(&mut self) {
        self.grid = 0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        PLAN.with_borrow(|plan| {
            for (_, value) in plan.iter().filter(|x| x.0 == self.grid) {
                cx.write(&p.level, *value);
                cx.write(&p.mode, Mode::C);
            }
        });
        self.grid += 1;
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

#[test]
fn ホスト_製品が壊れた値を出したらその格子の残りを無音にし次の格子の頭からやり直す() {
    let input = Audio::noise(640);
    let good = Audio::make(640, |c, i| if (128..320).contains(&i) { 0.0 } else { f64::from(input.0[c][i] * 0.5) });
    for cut in [1, 7, 32, 37, 640, -3] {
        let mut rig = rig::<Crack>(&[(LEVEL, 0.5)]);
        assert_eq!(rig.play(&input, &[(100, MODE, 1.0), (300, MODE, 0.0)], cut).differs_at(&good), None, "{cut} ずつ");
        assert!(rig.callbacks() > 0);
        rig.on_main_thread();
        assert!(rig.take_log().contains("壊れた値"));
    }
}

#[test]
fn ホスト_作る途中や始める途中で_panic_が起きてもホストへは漏らさない() {
    let mut hooked = rig::<Hooked>(&[]);
    hooked.stop();
    HOOK.set(Some(|| panic!("始めたくない")));
    assert!(!hooked.start(48000.0));
    hooked.on_main_thread();
    let log = hooked.take_log();
    assert!(log.contains("音を始められなかった") && log.contains("始めたくない") && log.contains("host.rs"), "{log}");
    HOOK.set(None);
    LATE.set(480_001);
    assert!(!hooked.start(48000.0));
    hooked.on_main_thread();
    let log = hooked.take_log();
    assert!(log.contains("10 秒"), "{log}");
    LATE.set(0);
    assert!(hooked.start(48000.0));

    let factory = factory_of(Product::of::<Refuses>());
    // SAFETY: factory は、いつまでもある。host は、作るのに失敗するので、すぐあとで使われない
    unsafe { assert!(((*factory).create)(factory, &raw const (*hooked.desk).host, INFO.id.as_ptr()).is_null()) };
}

#[test]
fn ホスト_音の計算の途中で_panic_が起きたら無音にして止め入れ直すとまた鳴る() {
    let (mut trips, input, none) = (rig::<Trips>(&[]), Audio::noise(64), Audio::new(64));
    assert_eq!(trips.run(&input), input);
    assert_eq!(trips.play(&input, &[(0, MODE, 1.0)], 64), none);
    assert_eq!(trips.failures, 1);
    assert_eq!(trips.run(&input), none);
    assert_eq!(std::mem::take(&mut trips.failures), 2);
    trips.on_main_thread();
    let log = trips.take_log();
    assert!(log.contains("途中で異常が起きた") && log.contains("つまずいた"), "{log}");
    trips.stop();
    assert!(trips.start(48000.0));
    assert_eq!(trips.play(&input, &[(0, MODE, 0.0)], 64), input);
}

#[test]
fn ホスト_曲の位置を教えなくなったら止まっているものとして扱う() {
    let mut rig = rig::<Key>(&[]);
    rig.tempo = 120.0;
    rig.run(&Audio::noise(64));
    assert!(HEARD.get().unwrap().playing);
    rig.tempo = 0.0;
    rig.run(&Audio::noise(64));
    assert_eq!(HEARD.get(), Some(Transport::default()));
}

#[test]
fn ホスト_知らせの置き場が足りなければ残りを次のブロックで続きから送る() {
    PLAN.set(vec![(1, 0.25), (9, 0.5), (20, 0.75)]);
    for room in [1, 2, 3, 5] {
        let mut rig = rig::<Pen>(&[]);
        rig.room = room;
        rig.run(&Audio::new(6400));
        assert_eq!(rig.value(LEVEL), 0.75); // 伝え終わっていなくても、値はもう変わっている
        for (param, value) in [(LEVEL, 0.75), (MODE, 2.0)] {
            let (mut open, mut last) = (false, None);
            for told in rig.told.iter().filter(|x| x.param == param) {
                assert_eq!(open, told.kind != abi::GESTURE_BEGIN, "始め・値・終わりの順でない：{:?}", rig.told);
                open = told.kind != abi::GESTURE_END;
                last = if told.kind == abi::PARAM_VALUE { Some(told.value) } else { last };
            }
            assert_eq!((open, last), (false, Some(value)), "{room} つずつ");
        }
    }
}

#[test]
fn ホスト_止める直前に製品が決めた値も失わない() {
    PLAN.set(vec![(1, 0.25)]);
    let mut rig = rig::<Pen>(&[]);
    rig.play(&Audio::new(40), &[], 40); // 効くのは 64 サンプル目なので、まだ伝えていない
    assert_eq!(rig.told, []);
    rig.stop();
    assert_eq!(rig.value(LEVEL), 0.25);
    assert!(rig.start(48000.0));
    PLAN.take();
    rig.run(&Audio::new(64));
    assert_eq!(rig.told.len(), 6);
}

#[test]
fn ホスト_同じ値を_write_し続けても伝えるのは_1_回だけ() {
    PLAN.set((0..100).map(|grid| (grid, 0.5)).collect());
    let mut rig = rig::<Pen>(&[]);
    rig.play(&Audio::new(3200), &[], 100);
    assert_eq!(rig.told.len(), 6); // level と mode が、3 つずつ
}

#[test]
fn ホスト_サイドチェーンは切られている間は_none_になる() {
    let (mut rig, input) = (side_rig::<Key>(&[]), Audio::noise(64));
    let (front, ports) = (rig.front, rig.find::<abi::PortsActivation>(abi::PORTS_ACTIVATION));
    // SAFETY: plugin は、rig が消えるまで生きている
    let set = |input, index, on, size| unsafe { (ports.set_active)(front.plugin, input, index, on, size) };
    // SAFETY: 同じ
    assert!(unsafe { (ports.while_processing)(front.plugin) });
    rig.side = Some(Audio::noise_of(64, 0.5, 2));
    rig.run(&input);
    assert!(CONNECTED.get()); // CLAP の口は、はじめは全部つながっている
    assert!(set(true, 1, false, 32));
    assert_eq!(rig.run(&input), input);
    assert!(!CONNECTED.get());
    assert!(set(true, 1, true, 0));
    rig.run(&input);
    assert!(CONNECTED.get());
    assert!(!set(true, 2, true, 32)); // ない口
    assert!(!set(false, 1, true, 32));
    assert!(!set(true, 0, true, 64)); // 64 ビットの音は受け取れない
}

#[test]
fn ホスト_主がモノでサイドチェーンがステレオなら左右の平均が届き壊れた値は_0_になる() {
    let mut key = Audio::noise_of(640, 0.5, 2);
    key.0[1][100] = f32::NAN;
    let mut rig = Rig::new(product_of::<Key>(&SIDE_INFO), &[], 48000.0, 1);
    (rig.side, rig.side_channels) = (Some(key.clone()), Some(2));
    let out = rig.play(&Audio::new(640), &[], 37);
    key.0[1][100] = 0.0;
    let average = Audio::make(640, |c, i| if c == 0 { 0.5 * (f64::from(key.0[0][i]) + f64::from(key.0[1][i])) } else { 0.0 });
    assert!(out.worst_db(&average) < -140.0);
}

#[test]
fn ホスト_できない並びをできると答えない() {
    let mut rig = rig::<Gain>(&[]);
    rig.stop();
    let (front, ports) = (rig.front, rig.find::<abi::ConfigurablePorts>(abi::CONFIGURABLE_PORTS));
    let can = |wanted: &[(bool, u32, u32, Option<&CStr>)]| {
        let port = |&(input, index, channels, kind): &(_, _, _, Option<&CStr>)| abi::PortRequest { input, index, channels, kind: kind.map_or(null(), CStr::as_ptr), details: null() };
        let requests: Vec<_> = wanted.iter().map(port).collect();
        // SAFETY: plugin は rig が消えるまで、requests は呼び終わるまで生きている
        unsafe { (ports.can_apply)(front.plugin, requests.as_ptr(), requests.len() as u32) }
    };
    let (mono, stereo, other) = (Some(c"mono"), Some(c"stereo"), Some(c"ambisonic"));
    assert!(can(&[(true, 0, 1, mono), (false, 0, 1, mono)]));
    assert!(can(&[(true, 0, 2, None)]));
    assert!(!can(&[(true, 0, 1, mono)])); // 出力は 2 のまま
    assert!(!can(&[(true, 0, 0, None), (false, 0, 2, stereo)]));
    assert!(!can(&[(true, 0, 2, other), (false, 0, 2, other)]));
    assert!(!can(&[(true, 1, 2, stereo)])); // サイドチェーンはない
    assert!(rig.start(48000.0));
}

#[test]
fn ホスト_ブロックの途中で小節が替わると_bar_も進む() {
    let expected = Audio::make(48000, |c, i| if c == 0 { i / 12000 * 4 } else { i % GRID } as f64);
    for cut in [32, 64, 37, 4096, -3] {
        let mut rig = rig::<Clock>(&[]);
        rig.tempo = 960.0; // 12,000 サンプルで 4 拍。小節の頭が、ちょうど格子の頭になる
        assert_eq!(rig.play(&Audio::new(48000), &[], cut).differs_at(&expected), None, "{cut} ずつ");
    }
}

#[test]
fn ホスト_テンポだけが変わっても残響の長さを読み直す() {
    let mut rig = rig::<Beats>(&[]);
    for (tempo, seconds) in [(120.0, 4), (60.0, 8)] {
        rig.tempo = tempo;
        rig.run(&Audio::new(64));
        assert_eq!(rig.tail(), seconds * 48000);
    }
}

#[test]
fn ホスト_打ち込まれた文字がだめなら元の値を変えない() {
    let rig = rig::<Gain>(&[]);
    let read = |text: &CStr| {
        let mut x = 0.125;
        // SAFETY: どれも、呼び終わるまで生きている
        let ok = unsafe { (rig.params.from_text)(rig.plugin, GAIN, text.as_ptr(), &mut x) };
        assert!(ok || x == 0.125);
        ok.then_some(x)
    };
    assert_eq!(read(c"-24 dB"), Some(0.5));
    for bad in [c"", c"abc", c"\xEF", c"\xEF\xBC", c"\xE2\x88", c"\xFF\xFE", c"3\xFF"] {
        assert_eq!(read(bad), None, "{bad:?}");
    }
    // SAFETY: 同じ
    unsafe {
        assert!(!(rig.params.from_text)(rig.plugin, GAIN, null(), &mut 0.0));
        assert!(!(rig.params.from_text)(rig.plugin, 99, c"0".as_ptr(), &mut 0.0));
        assert!(!(rig.params.value)(rig.plugin, 99, &mut 0.0));
    }
}
