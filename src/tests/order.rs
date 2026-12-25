//! スレッドの受け渡しを小さな模型に写し、CPU が許す順番を全部試す。
//! 運よく追い越しが起きるのを待つ試験では、手元の CPU（x86）で起きない間違いが見つからないため。
//!
//! 模型の決まり：1 本のスレッドの中の読み書きは、前後を止める印（Acquire・Release・フェンス）がなければ入れ替わる。
//! 同じ場所の読み書きは入れ替わらない。`swap()` や `fetch_or()` は、読みと書きの間に、ほかの人の書き込みが入らない。
//! 見ていないもの：自分の書いた値を、ほかの人より先に読むこと。値から次の場所を決める読み方。
//! 手順が本物のコードと同じかは、本物を動かして、した読み書きを書き留めて（src/runtime/atom.rs）比べる

use super::Late;
use super::au::mac;
use super::press::{Louder, SHORT};
use crate::formats::au::{Struck, Turned, rehearse};
use crate::runtime::atom::watched::{Act, seen};
use crate::runtime::core::make;
use crate::runtime::instance::{ASK_REPORT, Instance, Product};
use crate::runtime::keys::Message;
use crate::runtime::reels::Pipe;
use crate::runtime::room::Room;
use crate::runtime::wire::Ring;
use std::collections::HashSet;
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Chip {
    X86, // 書いたものが、あとの読みより遅れて届くことだけがある
    Arm,
}

/// 前後を止める印
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Stop {
    Relaxed,
    Acquire,
    Release,
    Both,
}
use Stop::{Acquire, Both, Relaxed, Release};

/// 書く値
#[derive(Clone, Copy, Debug)]
pub(super) enum What {
    Is(u8),
    Or(u8),
    And(u8),
    Add(u8),
}
use What::{Add, And, Is, Or};

type Place = usize;
type Kept = usize; // 読んだ値を残す番号

#[derive(Clone, Copy, Debug)]
pub(super) enum Do {
    Read(Place, Kept, Stop),
    Write(Place, u8, Stop),
    Swap(Place, What, Kept, Stop),
    Fence(Stop),
}

/// `Some((番号, 値))` なら、残した値がそうだったときだけする
pub(super) type Step = (Option<(Kept, u8)>, Do);

/// 模型の中での 1 つの動き。`Swap` は、読みと書きの 2 つになる
#[derive(Clone, Copy, Debug)]
pub(super) struct Move {
    when: Option<(Kept, u8)>,
    pub reads: Option<(Place, Kept)>,
    pub writes: Option<(Place, What)>,
    fence: bool,
    stop: Stop,
    pub pair: bool, // Swap の片方
}

pub(super) fn moves(steps: &[Step]) -> Vec<Move> {
    let one = |when, reads, writes, fence, stop, pair| Move { when, reads, writes, fence, stop, pair };
    let split = |&(when, what): &Step| match what {
        Do::Read(place, kept, stop) => vec![one(when, Some((place, kept)), None, false, stop, false)],
        Do::Write(place, x, stop) => vec![one(when, None, Some((place, Is(x))), false, stop, false)],
        Do::Swap(place, x, kept, stop) => vec![one(when, Some((place, kept)), None, false, stop, true), one(when, None, Some((place, x)), false, stop, true)],
        Do::Fence(stop) => vec![one(when, None, None, true, stop, false)],
    };
    steps.iter().flat_map(split).collect()
}

/// `a` が、あとに書いてある `b` より必ず先か
fn is_kept(chip: Chip, a: &Move, b: &Move) -> bool {
    let place = |m: &Move| m.reads.map(|r| r.0).or(m.writes.map(|w| w.0));
    let same = place(a).is_some() && place(a) == place(b);
    // 読んだ値で決めた書き込みは、読む前には届かない。読みは、先に済ませておくことがある
    let waits = b.writes.is_some() && a.reads.is_some_and(|(_, kept)| b.when.is_some_and(|(on, _)| on == kept));
    let gets = |stop| matches!(stop, Acquire | Both);
    let gives = |stop| matches!(stop, Release | Both);
    let chip = match chip {
        // 書きが、あとの別の場所の読みに追い越されるだけ。Swap は追い越されない
        Chip::X86 => !(a.writes.is_some() && !a.pair && b.reads.is_some() && !b.pair),
        Chip::Arm => {
            (a.reads.is_some() && gets(a.stop) && !a.fence)
                || (b.writes.is_some() && gives(b.stop) && !b.fence)
                || (a.fence && (gets(a.stop) || (gives(a.stop) && b.writes.is_some())))
                || (b.fence && (gives(b.stop) || (gets(b.stop) && a.reads.is_some())))
        }
    };
    same || waits || chip
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Now {
    memory: Vec<u8>,
    kept: Vec<u8>,
    done: Vec<u32>,             // スレッドごとの、済んだ動き
    held: Vec<Option<usize>>, // その場所の Swap の、読みと書きの間にいるスレッド
    way: Way,
}

/// ありうる終わり方を全部作り、`good(場所の値, 残した値)` が成り立たないものを返す
fn wrong(chip: Chip, memory: &[u8], threads: &[&[Step]], good: impl Fn(&[u8], &[u8]) -> bool) -> Option<(Vec<u8>, Vec<u8>)> {
    let (mut bad, mut ends) = (None, 0);
    search(chip, memory, threads, true, &mut |end| {
        ends += 1;
        if bad.is_none() && !good(&end.memory, &end.kept) {
            bad = Some((end.memory.clone(), end.kept.clone()));
        }
    });
    assert!(ends > 0, "終わりまで行けない書き方になっている");
    bad
}

/// 届いた順の、（スレッド, 何番目の動きか, 届いたあとの場所の値）
pub(super) type Way = Vec<(usize, usize, Vec<u8>)>;

/// `wanted` になる道筋のうち、スレッドの入れ替わりと、追い越しがいちばん少ないもの。図に使う
pub(super) fn way(chip: Chip, memory: &[u8], threads: &[&[Step]], wanted: impl Fn(&[u8], &[u8]) -> bool) -> Way {
    let mut best: Option<([usize; 2], Way)> = None;
    search(chip, memory, threads, false, &mut |end| {
        let late = (0..end.way.len()).flat_map(|k| end.way[k + 1..].iter().map(move |b| (k, b))).filter(|(k, b)| end.way[*k].0 == b.0 && end.way[*k].1 > b.1).count();
        let turns = end.way.windows(2).filter(|pair| pair[0].0 != pair[1].0).count();
        if wanted(&end.memory, &end.kept) && best.as_ref().is_none_or(|old| [late, turns] < old.0) {
            best = Some(([late, turns], end.way.clone()));
        }
    });
    best.expect("この終わり方になる道筋はない").1
}

/// 終わりまで行くたびに `ended` を呼ぶ。`once` なら、同じ途中を通る道筋は 1 つにまとめる
fn search(chip: Chip, memory: &[u8], threads: &[&[Step]], once: bool, ended: &mut dyn FnMut(&Now)) {
    let threads: Vec<Vec<Move>> = threads.iter().map(|steps| moves(steps)).collect();
    let before: Vec<Vec<u32>> = threads.iter().map(|t| (0..t.len()).map(|b| (0..b).filter(|&a| is_kept(chip, &t[a], &t[b])).map(|a| 1 << a).sum()).collect()).collect();
    let kept = 1 + threads.iter().flatten().filter_map(|m| m.reads.map(|r| r.1)).max().unwrap_or(0);
    let first = Now { memory: memory.into(), kept: vec![0; kept], done: vec![0; threads.len()], held: vec![None; memory.len()], way: Vec::new() };
    let (mut seen, mut left) = (HashSet::from([first.clone()]), vec![first]);
    while let Some(now) = left.pop() {
        let mut is_end = true;
        for (t, moves) in threads.iter().enumerate() {
            for (i, m) in moves.iter().enumerate() {
                if now.done[t] >> i & 1 != 0 {
                    continue;
                }
                is_end = false;
                let blocked = |place: Place| now.held[place].is_some_and(|who| who != t);
                if before[t][i] & !now.done[t] != 0 || m.writes.is_some_and(|(place, _)| blocked(place)) || (m.pair && m.reads.is_some_and(|(place, _)| blocked(place))) {
                    continue;
                }
                let mut next = now.clone();
                next.done[t] |= 1 << i;
                let on = m.when.is_none_or(|(kept, x)| now.kept[kept] == x);
                match (m.reads, m.writes) {
                    // しないことになる読みも、先に済ませておくことがある。残しても、だれも見ない
                    (Some((place, kept)), _) if on || !m.pair => {
                        next.kept[kept] = if on || before_is_open(moves, i, now.done[t]) { now.memory[place] } else { 0 };
                        if m.pair {
                            next.held[place] = Some(t);
                        }
                    }
                    (_, Some((place, what))) if on => {
                        let x = now.memory[place];
                        next.memory[place] = match what {
                            Is(x) => x,
                            Or(bits) => x | bits,
                            And(bits) => x & bits,
                            Add(n) => x.wrapping_add(n),
                        };
                        if m.pair {
                            next.held[place] = None;
                        }
                    }
                    _ => {}
                }
                if once {
                    if seen.insert(next.clone()) {
                        left.push(next);
                    }
                } else {
                    next.way.push((t, i, next.memory.clone()));
                    left.push(next);
                }
            }
        }
        if is_end {
            ended(&now);
        }
    }
}

/// するかどうかを決める読みが、まだ済んでいない（先に読んでおくところ）
fn before_is_open(moves: &[Move], i: usize, done: u32) -> bool {
    let Some((on, _)) = moves[i].when else { return false };
    moves[..i].iter().enumerate().any(|(j, m)| m.reads.is_some_and(|(_, kept)| kept == on) && done >> j & 1 == 0)
}

/// 間違えた形：（どこを間違えたか、スレッドごとの手順、崩れる CPU）
type Slip<'a> = (&'a str, &'a [&'a [Step]], &'a [Chip]);

/// 正しい形は、どちらの CPU でも成り立つ。間違えた形は、書いた CPU で崩れる（崩れなければ、模型が見ていない）
fn check(name: &str, memory: &[u8], right: &[&[Step]], slips: &[Slip], good: impl Fn(&[u8], &[u8]) -> bool) {
    for chip in [Chip::X86, Chip::Arm] {
        assert_eq!(wrong(chip, memory, right, &good), None, "{name}：{chip:?}");
        for (slip, threads, fails) in slips {
            assert_eq!(wrong(chip, memory, threads, &good).is_some(), fails.contains(&chip), "{name}（{slip}）：{chip:?}");
        }
    }
}

/// 本物のコードを 1 度動かして、した読み書きが手順と同じかを確かめる。`spots` は、手順の場所の番号ごとの、本物の場所。
/// そこに載せない場所（スレッドをまたがないもの、別の受け渡しのもの）は、比べない
fn same(name: &str, steps: &[Step], spots: &[usize], run: impl FnOnce()) {
    type Line = (Act, Option<Place>, Ordering);
    let order = |stop| match stop {
        Relaxed => Ordering::Relaxed,
        Acquire => Ordering::Acquire,
        Release => Ordering::Release,
        Both => Ordering::AcqRel,
    };
    let line = |step: &Step| match step.1 {
        Do::Read(place, _, stop) => (Act::Read, Some(place), order(stop)),
        Do::Write(place, _, stop) => (Act::Write, Some(place), order(stop)),
        Do::Swap(place, _, _, stop) => (Act::Swap, Some(place), order(stop)),
        Do::Fence(stop) => (Act::Fence, None, order(stop)),
    };
    let written: Vec<Line> = steps.iter().map(line).filter(|line| line.1.is_none_or(|place| place < spots.len())).collect();
    let place = |at: usize| spots.iter().position(|&spot| spot == at);
    let done: Vec<Line> = seen(run).into_iter().map(|(act, at, order)| (act, place(at), order)).filter(|line| line.0 == Act::Fence || line.1.is_some()).collect();
    assert_eq!(done, written, "{name}：本物のコード（左）と、手順（右）が違う");
}

const fn read(place: Place, kept: Kept, stop: Stop) -> Step {
    (None, Do::Read(place, kept, stop))
}
const fn write(place: Place, x: u8, stop: Stop) -> Step {
    (None, Do::Write(place, x, stop))
}
const fn swap(place: Place, what: What, kept: Kept, stop: Stop) -> Step {
    (None, Do::Swap(place, what, kept, stop))
}
const fn fence(stop: Stop) -> Step {
    (None, Do::Fence(stop))
}
/// 残した値がそうだったときだけ
const fn when(kept: Kept, x: u8, step: Step) -> Step {
    (Some((kept, x)), step.1)
}

const BOTH: &[Chip] = &[Chip::X86, Chip::Arm];
const ARM: &[Chip] = &[Chip::Arm];

/// 模型そのものを、答えの知られている形で確かめる
#[test]
fn 順番_模型が_知られている答えになる() {
    let ends = |chip, threads: &[&[Step]], bad: [u8; 2]| wrong(chip, &[0, 0], threads, |_, kept| kept[..2] != bad).is_some();
    // 中身を書いてから知らせる：知らせだけが先に見えるか
    let tell = |give, get| [vec![write(0, 1, Relaxed), write(1, 1, give)], vec![read(1, 0, get), read(0, 1, Relaxed)]];
    let two = |[a, b]: &[Vec<Step>; 2], chip, bad| ends(chip, &[a, b], bad);
    assert!(two(&tell(Relaxed, Acquire), Chip::Arm, [1, 0]) && two(&tell(Release, Relaxed), Chip::Arm, [1, 0]));
    assert!(!two(&tell(Release, Acquire), Chip::Arm, [1, 0]) && !two(&tell(Relaxed, Relaxed), Chip::X86, [1, 0]));
    // 自分の分を書いてから、相手の分を読む：どちらも前の値を読むか
    let cross = |stop| [vec![write(0, 1, stop), read(1, 0, Acquire)], vec![write(1, 1, stop), read(0, 1, Acquire)]];
    assert!(two(&cross(Release), Chip::X86, [0, 0]) && two(&cross(Release), Chip::Arm, [0, 0]));
    // 読んでから書く：どちらも、相手があとで書いた値を読むか
    let later = |stop| [vec![read(0, 0, Relaxed), write(1, 1, stop)], vec![read(1, 1, Relaxed), write(0, 1, stop)]];
    assert!(two(&later(Relaxed), Chip::Arm, [1, 1]) && !two(&later(Release), Chip::Arm, [1, 1]) && !two(&later(Relaxed), Chip::X86, [1, 1]));
    // 2 人が同時に足しても、1 つも消えない
    let add: &[Step] = &[swap(0, Add(1), 0, Relaxed)];
    for chip in [Chip::X86, Chip::Arm] {
        assert_eq!(wrong(chip, &[0], &[add, &[swap(0, Add(1), 1, Relaxed)]], |memory, _| memory[0] == 2), None);
    }
}

// ---- 受け渡し。手順は、本物のコードと 1 行ずつ同じ順に書く ----

/// au.rs の `Turned`。場所：印（0）、印があるという知らせ（1）、値（2）
pub(super) const TURN: &[Step] = &[write(2, 7, Relaxed), swap(0, Or(1), 0, Release), swap(1, Is(1), 1, Release)];
pub(super) const TAKE: &[Step] = &[read(1, 2, Relaxed), when(2, 1, swap(1, Is(0), 3, Acquire)), when(2, 1, swap(0, Is(0), 4, Acquire)), when(4, 3, read(2, 5, Relaxed))];
/// 前の書き方
pub(super) const OLD_TURN: &[Step] = &[write(2, 7, Relaxed), swap(0, Or(1), 0, Release), write(1, 1, Release)];
pub(super) const OLD_TAKE: &[Step] = &[read(1, 2, Relaxed), when(2, 1, write(1, 0, Relaxed)), when(2, 1, swap(0, Is(0), 4, Acquire)), when(4, 3, read(2, 5, Relaxed))];
/// 前に回した別のつまみ（印の 2）の分を、受け取るところ
pub(super) const TURNED: [u8; 3] = [2, 1, 0];

/// 印が残っているのに、知らせだけが消えてはいけない。印を取ったら、新しい値が見える
#[test]
fn 順番_回したつまみの印が_残されない() {
    check("回したつまみ", &TURNED, &[TURN, TAKE], &[("知らせを、書くだけで先に消す", &[OLD_TURN, OLD_TAKE], ARM)], |memory, kept| {
        (memory[0] & 1 == 0 || memory[1] == 1) && (kept[4] != 3 || kept[5] == 7)
    });
    let turned = Turned::new(2);
    let (it, mut stage) = Instance::new(Product::of::<Late>());
    same("回す", TURN, &turned.spots(), || turned.set(0, 0.5));
    same("受け取る", TAKE, &turned.spots(), || turned.take(&mut stage, &it, &mut Vec::new()));
}

/// au.rs の `Struck`。場所：受け取れなかった音符があるという印（0）、部屋に入っているか（1）、押した音符が列にあるか（2。ふつうの変数）。
/// 押したあと、列がいっぱいで、離した知らせを受け取れなかった。押した音符が次のブロックに残るなら、印も残っていないと、鳴り続ける
#[test]
fn 順番_なくした音符の印が_押した音符より先に消えない() {
    let press = [swap(1, Is(1), 0, Acquire), when(0, 0, write(2, 1, Relaxed)), when(0, 0, write(1, 0, Release))];
    let lose = [swap(1, Is(1), 1, Acquire), when(1, 0, swap(0, Is(1), 2, Relaxed)), when(1, 0, write(1, 0, Release))];
    let shut = [swap(0, Is(1), 2, Relaxed)]; // だれかが長く部屋にいて、入れなかった
    let enter = swap(1, Is(1), 3, Acquire);
    let empty = [when(3, 0, read(2, 4, Relaxed)), when(3, 0, write(2, 0, Relaxed))];
    let find = [when(3, 0, read(0, 5, Relaxed)), when(5, 1, swap(0, Is(0), 6, Relaxed))];
    let leave = when(3, 0, write(1, 0, Release));
    let take = [&[enter][..], &empty, &find, &[leave]].concat();
    // 前の書き方：部屋を出てから印を見る。入れなかったときも見る
    let late = [&[enter][..], &empty, &[leave, read(0, 5, Relaxed), when(5, 1, swap(0, Is(0), 6, Relaxed))]].concat();
    let full = [&press[..], &lose].concat();
    let out = [&press[..], &shut].concat();
    // 押すときか、離すときに部屋へ入れなければ（本物は、空くまで待つ）、この話は始まらない
    let good = |memory: &[u8], kept: &[u8]| kept[0] != 0 || kept[1] != 0 || memory[2] == 0 || memory[0] == 1;
    let slips: &[Slip] = &[("印を、部屋を出てから見る", &[&full, &late], BOTH)];
    check("あふれた音符", &[0, 0, 0], &[&full, &take], slips, good);
    check("入れなかった音符", &[0, 0, 0], &[&out, &take], &[("印を、部屋を出てから見る", &[&out, &late], BOTH)], good);

    let struck = Struck::new(true);
    let bend = || struck.push(0, Message::Bend(0.0));
    same("弾く", &press, &struck.spots(), bend);
    (1..Struck::list(true).capacity()).for_each(|_| bend());
    same("なくす", &lose, &struck.spots(), bend);
    same("見つける", &take, &struck.spots(), || {
        let mut played = Struck::list(true);
        struck.take(&mut played);
        assert!(matches!(played[0].2, Message::Cut { channel: None, key: None }) && played.len() == 17);
    });
}

/// instance.rs の `ask()`・`takes()`。場所：起きたこと（0）、頼みごと（1）。頼みを受け取ったら、起きたことも見える
#[test]
fn 順番_頼まれたら_理由も見える() {
    let threads = |give, get| {
        let take = vec![read(1, 1, Relaxed), when(1, 2, swap(1, And(1), 2, get)), when(2, 2, swap(0, Is(0), 3, Relaxed))];
        [vec![write(0, 1, Relaxed), swap(1, Or(2), 0, give)], take]
    };
    let [ask, take] = threads(Release, Acquire);
    let [loose_ask, loose_take] = threads(Relaxed, Relaxed);
    let slips: &[Slip] = &[("印なし", &[&loose_ask, &loose_take], ARM), ("頼む側だけ", &[&ask, &loose_take], ARM), ("受ける側だけ", &[&loose_ask, &take], ARM)];
    check("頼みごと", &[0, 0], &[&ask, &take], slips, |_, kept| kept[2] & 2 == 0 || kept[3] == 1);
    let (it, mut stage) = Instance::new(Product::of::<Late>());
    let [spots, ..] = it.spots();
    same("頼む", &ask, &spots, || it.fail(&mut stage));
    same("受け取る", &take, &spots, || assert!(it.takes(ASK_REPORT) && it.report().is_some()));
}

/// au.rs の `ring_if_asked()`・`serve()`。場所：頼みごと（0）、もう鳴らしたか（1）。鳴らさなかったなら、片付ける側が見つける
const RING: &[Step] = &[swap(0, Or(1), 0, Release), read(0, 1, Relaxed), when(1, 1, swap(1, Is(1), 2, Both))];
/// 頼みごとは 2 種類ある。始め直し（溜まっていない）と、不具合の知らせ（ここで頼んだもの）
const SERVE: &[Step] = &[swap(1, Is(0), 3, Both), read(0, 4, Relaxed), read(0, 5, Relaxed), when(5, 1, swap(0, And(0), 6, Acquire))];
#[test]
fn 順番_呼び鈴が_鳴り損ねない() {
    let old: &[Step] = &[write(1, 0, Release), read(0, 4, Relaxed), read(0, 5, Relaxed), when(5, 1, swap(0, And(0), 6, Acquire))];
    // 前の頼みで、もう鳴らしてある
    check("呼び鈴", &[0, 1], &[RING, SERVE], &[("書くだけで消す", &[RING, old], BOTH)], |memory, _| memory[0] == 0 || memory[1] == 1);
    rehearse(Product::of::<Late>(), mac(), |spots, ask, serve| {
        same("鳴らす", RING, spots, ask);
        same("片付ける", SERVE, spots, serve);
    });
}

/// wire.rs の `Ring`。場所：書き始めた数（0）、書き終えた数（1）、1 個ぶんの場所（2）。1 個目を読む間に 2 個目が上書きしたら、必ず捨てる
#[test]
fn 順番_輪の混ざった分は_必ず捨てる() {
    let put: &[Step] = &[read(1, 4, Relaxed), write(0, 2, Relaxed), fence(Release), write(2, 20, Relaxed), write(1, 2, Release)];
    let look: &[Step] = &[read(1, 0, Acquire), read(2, 1, Relaxed), fence(Acquire), read(0, 2, Relaxed)];
    let no_give: &[Step] = &[write(0, 2, Relaxed), write(2, 20, Relaxed), write(1, 2, Release)];
    let no_get: &[Step] = &[read(1, 0, Acquire), read(2, 1, Relaxed), read(0, 2, Relaxed)];
    let slips: &[Slip] = &[("書く側のフェンスなし", &[no_give, look], ARM), ("読む側のフェンスなし", &[put, no_get], ARM)];
    // 2 個目まで書き始めていないと見えたら、読んだものは、書き終えた数のとおり
    check("輪", &[1, 1, 10], &[put, look], slips, |_, kept| kept[2] > kept[0] || kept[1] == 10 * kept[0]);
    let ring = Ring::new(1);
    same("書く", put, &ring.spots(), || ring.write(1, |_| 5));
    let mut to = Vec::new();
    same("読む", look, &ring.spots(), || ring.read(&mut 0, &mut to));
    assert_eq!(to, [5]);
}

/// wire.rs の `Ring::read_pair()`。前の輪、うしろの輪の順に書く。うしろに書き終えた数だけを見て、前の輪の中身を読む。
/// 場所：前の輪に書き始めた数（0）、うしろの輪に書き終えた数（1）、前の輪の 1 個ぶんの場所（2）
#[test]
fn 順番_うしろの輪に書き終えた所までは_前の輪にも書いてある() {
    let put: &[Step] = &[write(0, 2, Relaxed), fence(Release), write(2, 20, Relaxed), read(1, 4, Relaxed), fence(Release), write(1, 2, Release)];
    let look: &[Step] = &[read(1, 0, Acquire), read(2, 1, Relaxed), fence(Acquire), read(0, 2, Relaxed), fence(Acquire)];
    let no_mark: &[Step] = &[write(0, 2, Relaxed), fence(Release), write(2, 20, Relaxed), read(1, 4, Relaxed), write(1, 2, Relaxed)];
    let no_wait: &[Step] = &[read(1, 0, Relaxed), read(2, 1, Relaxed), fence(Acquire), read(0, 2, Relaxed), fence(Acquire)];
    let slips: &[Slip] = &[("書く側の印なし", &[no_mark, look], ARM), ("読む側の印なし", &[put, no_wait], ARM)];
    check("2 本の輪", &[1, 1, 10], &[put, look], slips, |_, kept| kept[2] > kept[0] || kept[1] == 10 * kept[0]);
    let (a, b) = (Ring::new(1), Ring::new(1));
    let spots = [a.spots()[0], b.spots()[1], a.spots()[2]];
    same("書く", put, &spots, || {
        a.write(1, |_| 5);
        b.write(1, |_| 6);
    });
    let (mut x, mut y) = (Vec::new(), Vec::new());
    same("読む", look, &spots, || Ring::read_pair([&a, &b], [&mut 0, &mut 0], [&mut x, &mut y]));
    assert_eq!((x, y), (vec![5], vec![6]));
}

/// instance.rs の `load()` と `begin()`。場所：読み込んだ回数の 2 倍（0）、2 つの値（1・2）。2 つの設定が混ざったものを使わない
#[test]
fn 順番_読み込んだ設定が_混ざらない() {
    let load: &[Step] = &[swap(0, Add(1), 0, Relaxed), swap(1, Is(7), 1, Release), swap(2, Is(7), 2, Release), swap(0, Add(1), 3, Release)];
    let receive = &[read(0, 4, Acquire), read(1, 5, Acquire), read(2, 6, Acquire), fence(Acquire), read(0, 7, Relaxed)];
    let loose: &[Step] = &[swap(0, Add(1), 0, Relaxed), swap(1, Is(7), 1, Relaxed), swap(2, Is(7), 2, Relaxed), swap(0, Add(1), 3, Release)];
    let blind: &[Step] = &[read(0, 4, Acquire), read(1, 5, Relaxed), read(2, 6, Relaxed), read(0, 7, Relaxed)];
    let slips: &[Slip] = &[("値の印なし", &[loose, receive], ARM), ("確かめる前のフェンスなし", &[load, blind], ARM)];
    check("読み込み", &[0, 3, 3], &[load, receive], slips, |_, kept| {
        let used = kept[4] == kept[7] && kept[4].is_multiple_of(2);
        !used || (kept[5] == kept[6] && (kept[5] == 7) == (kept[4] == 2))
    });
    let (it, mut stage) = Instance::new(Product::of::<Late>());
    let ([_, spots, ..], data) = (it.spots(), it.save());
    same("読み込む", load, &spots, || assert!(it.load(&data)));
    same("受け取る", receive, &spots, || stage.begin(&it, 32));
}

/// instance.rs の `turn()` と `follow()`。場所：つまみごとの様子（0）、どれかが変わった（1）、値（2）。様子の 2 は、値を変えた印
#[test]
fn 順番_窓で動かした値が_残されない() {
    let turn = |mark| [swap(2, Is(7), 0, Relaxed), swap(0, Or(2), 1, mark), write(1, 1, mark)];
    let follow = |stop| {
        [read(1, 2, Relaxed), when(2, 1, swap(1, Is(0), 3, stop)), when(3, 1, read(0, 4, Relaxed)), when(4, 2, swap(0, And(1), 5, stop)), when(5, 2, read(2, 6, Relaxed))]
    };
    let slips: &[Slip] = &[("書く側の印なし", &[&turn(Relaxed), &follow(Acquire)], ARM), ("読む側の印なし", &[&turn(Release), &follow(Relaxed)], ARM)];
    check("窓で動かした値", &[0, 1, 0], &[&turn(Release), &follow(Acquire)], slips, |memory, kept| {
        (memory[0] & 2 == 0 || memory[1] == 1) && (kept[5] != 2 || kept[6] == 7)
    });
    let (it, mut stage) = Instance::new(Product::of::<Late>());
    let [_, _, spots, _] = it.spots();
    same("動かす", &turn(Release), &spots, || it.turn(0, 0.5));
    same("受け取る", &follow(Acquire), &spots, || stage.begin(&it, 32));
}

/// 場所：0 押した回数、1 窓が何かをした印、2 つまみの値、3 つまみを動かした印
#[test]
fn 順番_ボタンを押した分と_その前に動かしたつまみが_一緒に届く() {
    let turn = [swap(2, Is(7), 0, Relaxed), swap(3, Or(2), 1, Release), write(1, 1, Release)];
    let press = |mark| [swap(0, Add(1), 2, mark), write(1, 1, mark)];
    let count = |stop| [read(1, 3, Relaxed), when(3, 1, swap(1, Is(0), 4, Acquire)), when(4, 1, read(0, 5, stop))];
    let knobs = [when(4, 1, read(3, 6, Relaxed)), when(6, 2, swap(3, And(1), 7, Acquire)), when(7, 2, read(2, 8, Relaxed))];
    let window = |mark| [&turn[..], &press(mark)].concat();
    let sound = |stop| [&count(stop)[..], &knobs].concat();
    let late = [&count(Acquire)[..2], &knobs, &count(Acquire)[2..]].concat(); // つまみのほうを先に見る
    let slips: &[Slip] = &[
        ("書く側の印なし", &[&window(Relaxed), &sound(Acquire)], ARM), ("読む側の印なし", &[&window(Release), &sound(Relaxed)], ARM),
        ("つまみを先に見る", &[&window(Release), &late], BOTH),
    ];
    check("押したボタン", &[0, 1, 0, 0], &[&window(Release), &sound(Acquire)], slips, |memory, kept| {
        (memory[1] == 1 || kept[5] == 1) && (kept[5] != 1 || (kept[7] == 2 && kept[8] == 7))
    });
    let (it, mut stage) = Instance::new(Product { info: &SHORT, create: make::<Louder> });
    let [.., spots] = it.spots();
    let spots = [spots[0], spots[2]]; // 1 つ目のボタンと、印
    same("押す", &press(Release), &spots, || it.press(0));
    same("受け取る", &count(Acquire), &spots, || stage.begin(&it, 32));
}

/// room.rs の `Room`。場所：入っているか（0）、中身（1。ふつうの変数なので、本物とは比べない）。2 人が同時に触らず、前の人の書いたものが必ず見える
#[test]
fn 順番_部屋には_1_人だけ入り_前の人の続きが見える() {
    let visit = |kept: Kept, give| {
        [swap(0, Is(1), kept, Acquire), when(kept, 0, read(1, kept + 1, Relaxed)), when(kept, 0, write(1, 10 + kept as u8, Relaxed)), when(kept, 0, write(0, 0, give))]
    };
    let slips: &[Slip] = &[("出るときの印なし", &[&visit(0, Relaxed), &visit(2, Relaxed)], ARM)];
    check("部屋", &[0, 0], &[&visit(0, Release), &visit(2, Release)], slips, |_, kept| {
        !(kept[0] == 0 && kept[2] == 0) || (kept[1] == 0 && kept[3] == 10) || (kept[1] == 12 && kept[3] == 0)
    });
    let room = Room::new(0);
    same("入って出る", &visit(0, Release), &room.spots(), || *room.try_enter().unwrap() += 1);
}

/// reels.rs の `Pipe`。場所：渡した数（0）、置き場（1）、受け取った数（2）。渡したと分かったら、その中身が見える
#[test]
fn 順番_渡されたものの_中身が見える() {
    let push = |give| [read(0, 3, Acquire), read(2, 4, Acquire), read(0, 5, Relaxed), write(1, 9, give), write(0, 1, give)];
    let pop: &[Step] = &[read(2, 0, Relaxed), read(0, 1, Acquire), when(1, 1, swap(1, Is(0), 2, Acquire)), when(1, 1, write(2, 1, Release))];
    check("受け渡し", &[0, 0, 0], &[&push(Release), pop], &[("渡した数の印なし", &[&push(Relaxed), pop], ARM)], |_, kept| kept[1] == 0 || kept[2] == 9);
    let pipe = Pipe::<u8, 2>::new();
    same("渡す", &push(Release), &pipe.spots(), || assert!(pipe.push(Box::new(5)).is_ok()));
    same("受け取る", pop, &pipe.spots(), || assert_eq!(pipe.pop().as_deref(), Some(&5)));
}
