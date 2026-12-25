//! The budget for weight: the number of instructions it takes to process one block (docs/design.md 7.8).
//! Time changes by as much as 2 times with how busy the machine is. The number of instructions does not, so even a little more weight is found.
//! How it counts: a child process runs the product and, only while it processes, goes one instruction at a time and counts (Linux on x86-64 only).
//! The inside of the functions of the OS (memcpy and so on) is not counted, because each CPU gets a different version and the number changes

/// The 3 things that happen in a song
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Case {
    /// Sound is playing and the knobs are still
    Still,
    /// A knob keeps moving
    Moving,
    /// There is no sound
    Silent,
}
/// The most instructions for one block, for each format. Lower it when things get lighter. To raise it, write in the PR what the extra is for
pub(super) const BUDGET: [(&str, [(Case, u64); 3]); 3] = [
    ("CLAP", [(Case::Still, 1590), (Case::Moving, 1890), (Case::Silent, 840)]),
    ("VST3", [(Case::Still, 1600), (Case::Moving, 2200), (Case::Silent, 850)]),
    ("AU", [(Case::Still, 2290), (Case::Moving, 2490), (Case::Silent, 1540)]),
];

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod count {
    use super::super::*;
    use super::{BUDGET, Case};
    use crate::tests::alloc::stops;
    use std::ffi::c_long;

    /// The length of one block. Stereo, 48 kHz
    const BLOCK: usize = 64;

    unsafe extern "C" {
        fn fork() -> i32;
        fn waitpid(child: i32, status: *mut i32, options: i32) -> i32;
        fn ptrace(request: i32, child: i32, address: *mut c_void, data: *mut c_void) -> c_long;
        fn _exit(code: i32) -> !;
    }
    const TRACE_ME: i32 = 0;
    const PEEK: i32 = 3;
    const NEXT: *mut c_void = std::ptr::without_provenance_mut(16 * 8); // where the address of the next instruction is kept (rip)
    const GO_ON: i32 = 7;
    const STEP: i32 = 9;
    const STOP: i32 = 19; // SIGSTOP
    const TRAP: i32 = 5; // SIGTRAP

    /// Where the instructions of this executable are
    fn own() -> std::ops::Range<c_long> {
        let place = std::env::current_exe().unwrap();
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        let line = maps.lines().find(|line| line.ends_with(place.to_str().unwrap()) && line.contains(" r-xp ")).expect("cannot tell where the executable is");
        let (from, to) = line.split_once(' ').unwrap().0.split_once('-').unwrap();
        c_long::from_str_radix(from, 16).unwrap()..c_long::from_str_radix(to, 16).unwrap()
    }

    /// The number of instructions for each block in `work`, after the first `skip` blocks
    fn counts(skip: usize, work: impl FnOnce()) -> Vec<u64> {
        let own = own(); // it is at the same place in the child too
        // SAFETY: the child has only this thread. It does the work it was given and ends right away
        let child = unsafe { fork() };
        assert!(child >= 0, "cannot make a child process");
        if child == 0 {
            // SAFETY: only has the parent watch it
            let seen = unsafe { ptrace(TRACE_ME, 0, null_mut(), null_mut()) } == 0;
            stops(skip);
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_ok();
            // SAFETY: ends here, so that it does not go back to the rest of the tests
            unsafe { _exit(if seen && done { 0 } else { 1 }) };
        }
        let (mut all, mut now) = (Vec::new(), None);
        loop {
            let mut status = 0;
            // SAFETY: child is the one made above
            assert_eq!(unsafe { waitpid(child, &mut status, 0) }, child);
            if status & 0x7f == 0 {
                assert_eq!(status >> 8, 0, "the work of the child failed");
                return all;
            }
            assert_eq!(status & 0xff, 0x7f, "the child was killed: {status:#x}");
            match (status >> 8, &mut now) {
                // SAFETY: the child is stopped and waiting
                (TRAP, Some(n)) => *n += u64::from(own.contains(&unsafe { ptrace(PEEK, child, NEXT, null_mut()) })),
                (STOP, None) => now = Some(0),
                (STOP, Some(n)) => {
                    all.push(*n);
                    now = None;
                }
                (signal, _) => panic!("unexpected signal {signal}"),
            }
            // SAFETY: the child is stopped and waiting
            assert_eq!(unsafe { ptrace(if now.is_some() { STEP } else { GO_ON }, child, null_mut(), null_mut()) }, 0);
        }
    }

    /// The smallest product, with only Bypass of the common frame
    const fn plain_params() -> [ParamInfo; 5] {
        let [bypass, _, _, _, _, gain, level, mode, size] = params();
        [bypass, gain, level, mode, size]
    }
    static PLAIN: PluginInfo = PluginInfo { params: &const { plain_params() }, ..info(false) };

    /// The number of instructions for one block, after everything done at first use is over. Takes the block with the most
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

    /// Stops at more than 1 % over the budget. Also stops when it gets more than 3 % lighter, so that the budget is lowered
    #[test]
    #[ignore = "only means something when built the way a product is: cargo test --profile weight --lib weight_ -- --ignored"]
    fn weight_stays_within_the_budget() {
        let place = std::env::current_exe().unwrap();
        assert!(place.iter().any(|part| part == "weight"), "built in another way. Run it with cargo test --profile weight --lib weight_ -- --ignored");
        let empty = counts(0, || drop(NoMemory::new()))[0]; // the part for starting and ending the count
        let mut wrong = Vec::new();
        for (format, cases) in BUDGET {
            for (case, budget) in cases {
                let n = cost(format, case) - empty;
                println!("{format:<5} {case:<7?} {n:>5} instructions (budget {budget})");
                if n * 100 > budget * 101 || n * 100 < budget * 97 {
                    wrong.push(format!("{format} {case:?}: {n} (budget {budget})"));
                }
            }
        }
        assert!(wrong.is_empty(), "differs from the budget: {wrong:#?}");
    }
}
