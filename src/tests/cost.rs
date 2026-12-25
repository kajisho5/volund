//! 重さの予算：1 ブロックを処理するのに要る、命令の数（docs/design.md 7.8）。
//! 時間は、機械の込み具合で 2 倍も変わる。命令の数は変わらないので、少し重くなっただけでも見つかる。
//! 数え方：子のプロセスで製品を動かし、処理の間だけ、1 命令ずつ進めて数える（Linux の x86-64 だけ）。
//! OS の道具（memcpy など）の中は数えない。CPU ごとに違う書き方が選ばれて、数が変わるため

/// 曲の中で起こる 3 つ
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Case {
    /// 音が鳴っていて、つまみは止まっている
    Still,
    /// つまみが動き続けている
    Moving,
    /// 音がない
    Silent,
}
/// 形式ごとの、1 ブロックの命令の数の上限。軽くしたら下げる。上げるときは、何のために増えたのかを PR に書く
pub(super) const BUDGET: [(&str, [(Case, u64); 3]); 3] = [
    ("CLAP", [(Case::Still, 1590), (Case::Moving, 1870), (Case::Silent, 840)]),
    ("VST3", [(Case::Still, 1600), (Case::Moving, 2200), (Case::Silent, 850)]),
    ("AU", [(Case::Still, 2290), (Case::Moving, 2490), (Case::Silent, 1540)]),
];

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod count {
    use super::super::*;
    use super::{BUDGET, Case};
    use crate::tests::alloc::stops;
    use std::ffi::c_long;

    /// 1 ブロックの長さ。ステレオ、48 kHz
    const BLOCK: usize = 64;

    unsafe extern "C" {
        fn fork() -> i32;
        fn waitpid(child: i32, status: *mut i32, options: i32) -> i32;
        fn ptrace(request: i32, child: i32, address: *mut c_void, data: *mut c_void) -> c_long;
        fn _exit(code: i32) -> !;
    }
    const TRACE_ME: i32 = 0;
    const PEEK: i32 = 3;
    const NEXT: *mut c_void = std::ptr::without_provenance_mut(16 * 8); // 次の命令の場所が入っている所（rip）
    const GO_ON: i32 = 7;
    const STEP: i32 = 9;
    const STOP: i32 = 19; // SIGSTOP
    const TRAP: i32 = 5; // SIGTRAP

    /// この実行ファイルの、命令がある所
    fn own() -> std::ops::Range<c_long> {
        let place = std::env::current_exe().unwrap();
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        let line = maps.lines().find(|line| line.ends_with(place.to_str().unwrap()) && line.contains(" r-xp ")).expect("実行ファイルの場所が分からない");
        let (from, to) = line.split_once(' ').unwrap().0.split_once('-').unwrap();
        c_long::from_str_radix(from, 16).unwrap()..c_long::from_str_radix(to, 16).unwrap()
    }

    /// `work` の中の、初めの `skip` ブロックのあとの、ブロックごとの命令の数
    fn counts(skip: usize, work: impl FnOnce()) -> Vec<u64> {
        let own = own(); // 子でも同じ場所にある
        // SAFETY: 子は、このスレッドだけを持つ。渡された仕事をして、すぐ終わる
        let child = unsafe { fork() };
        assert!(child >= 0, "子のプロセスを作れない");
        if child == 0 {
            // SAFETY: 親に見てもらうだけ
            let seen = unsafe { ptrace(TRACE_ME, 0, null_mut(), null_mut()) } == 0;
            stops(skip);
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_ok();
            // SAFETY: 試験の続きに戻らないように、ここで終わる
            unsafe { _exit(if seen && done { 0 } else { 1 }) };
        }
        let (mut all, mut now) = (Vec::new(), None);
        loop {
            let mut status = 0;
            // SAFETY: child は、上で作った子
            assert_eq!(unsafe { waitpid(child, &mut status, 0) }, child);
            if status & 0x7f == 0 {
                assert_eq!(status >> 8, 0, "子の仕事が失敗した");
                return all;
            }
            assert_eq!(status & 0xff, 0x7f, "子が止められた：{status:#x}");
            match (status >> 8, &mut now) {
                // SAFETY: 子は、止まって待っている
                (TRAP, Some(n)) => *n += u64::from(own.contains(&unsafe { ptrace(PEEK, child, NEXT, null_mut()) })),
                (STOP, None) => now = Some(0),
                (STOP, Some(n)) => {
                    all.push(*n);
                    now = None;
                }
                (signal, _) => panic!("思わぬ合図 {signal}"),
            }
            // SAFETY: 子は、止まって待っている
            assert_eq!(unsafe { ptrace(if now.is_some() { STEP } else { GO_ON }, child, null_mut(), null_mut()) }, 0);
        }
    }

    /// 共通の枠は Bypass だけの、いちばん小さい製品
    const fn plain_params() -> [ParamInfo; 5] {
        let [bypass, _, _, _, _, gain, level, mode, size] = params();
        [bypass, gain, level, mode, size]
    }
    static PLAIN: PluginInfo = PluginInfo { params: &const { plain_params() }, ..info(false) };

    /// 使い始めの準備が済んだあとの、1 ブロックの命令の数。いちばん多いブロックで見る
    fn cost(format: &str, case: Case) -> u64 {
        const WARM: usize = 400;
        const SEEN: usize = 8;
        let frames = (WARM + SEEN) * BLOCK;
        let input = if case == Case::Silent { Audio::new(frames) } else { Audio::noise(frames) };
        let events: Vec<Event> = match case {
            Case::Moving => (0..WARM + SEEN).map(|k| (k * BLOCK, GAIN, -0.01 * k as f64)).collect(),
            Case::Still | Case::Silent => Vec::new(),
        };
        let product = product_of::<Gain>(&PLAIN);
        let long = BLOCK as isize;
        let all = match format {
            "CLAP" => {
                let mut rig = Rig::new(product, &[], 48000.0, 2);
                counts(WARM, || drop(rig.play(&input, &events, long)))
            }
            "VST3" => {
                let mut play = vst3::player(product);
                counts(WARM, || play(&input, &events, long))
            }
            _ => {
                let mut play = au::player(product);
                counts(WARM, || play(&input, &events, long))
            }
        };
        assert_eq!(all.len(), SEEN);
        all.into_iter().max().unwrap()
    }

    /// 予算を 1 % 超えたら止める。3 % より軽くなったときも、予算を下げるために止める
    #[test]
    #[ignore = "製品と同じ組み立て方でだけ、意味がある：cargo test --profile weight --lib 重さ_ -- --ignored"]
    fn 重さ_予算のとおり() {
        let place = std::env::current_exe().unwrap();
        assert!(place.iter().any(|part| part == "weight"), "組み立て方が違う。cargo test --profile weight --lib 重さ_ -- --ignored で流す");
        let empty = counts(0, || drop(NoMemory::new()))[0]; // 数え始めと終わりの分
        let mut wrong = Vec::new();
        for (format, cases) in BUDGET {
            for (case, budget) in cases {
                let n = cost(format, case) - empty;
                println!("{format:<5} {case:<7?} {n:>5} 命令（予算 {budget}）");
                if n * 100 > budget * 101 || n * 100 < budget * 97 {
                    wrong.push(format!("{format} {case:?}：{n}（予算 {budget}）"));
                }
            }
        }
        assert!(wrong.is_empty(), "予算と違う：{wrong:#?}");
    }
}
