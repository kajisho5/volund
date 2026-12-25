//! 音声スレッドから窓へ、鳴った音と、製品が見せた値を届ける。音声スレッドは、待つこともメモリを確保することもない。
//! 窓が見ていない間は、何も写さない。ピークや周波数の計算は、全部、窓の側でする

use crate::effect::GRID;
use crate::glue::{PluginInfo, Reading};
use crate::runtime::atom::{AtomicU32, AtomicU64, fence};
use crate::runtime::core::readings;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

pub(crate) const SOUND: usize = 1 << 14; // 48 kHz で 0.34 秒。窓が 1 秒に 60 回読むので、ふつうは 1/20 しか使わない
const QUIET: f32 = 0.1; // これだけの秒数、何も届かなければ、ホストが止まったとみなす

/// 1 人が書き、1 人が読む輪。読むのが遅れたら、古い分から消える
pub(crate) struct Ring {
    begun: AtomicU64, // ここまで書き始めた
    done: AtomicU64,  // ここまで書き終えた
    cells: Box<[AtomicU64]>,
}

impl Ring {
    pub(crate) fn new(size: usize) -> Self {
        // 0 で作ると、OS は触るまでメモリを割り当てない。音声スレッドで初めて触ることにならないように、0 でない数で埋める
        Ring { begun: AtomicU64::new(0), done: AtomicU64::new(0), cells: (0..size).map(|_| AtomicU64::new(1)).collect() }
    }
    /// 試験で、読み書きの場所を見分ける。手順（src/tests/order.rs）の番号の順
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.begun.place(), self.done.place(), self.cells[0].place()]
    }
    fn cell(&self, i: u64) -> &AtomicU64 {
        &self.cells[(i % self.cells.len() as u64) as usize]
    }

    /// 音声スレッドだけが呼ぶ
    pub(crate) fn write(&self, count: usize, of: impl Fn(usize) -> u64) {
        let from = self.done.load(Ordering::Relaxed);
        let to = from + count as u64;
        self.begun.store(to, Ordering::Relaxed);
        fence(Ordering::Release); // 新しい中身が見えた人には、上の知らせも見える
        for i in 0..count {
            self.cell(from + i as u64).store(of(i), Ordering::Relaxed);
        }
        self.done.store(to, Ordering::Release);
    }

    /// `from` から先の、まだ読んでいない分。`from` は、読んだ所まで進む
    pub(crate) fn read(&self, from: &mut u64, to: &mut Vec<u64>) {
        self.read_to(self.done.load(Ordering::Acquire), from, to);
    }
    /// 前の輪に書いてから、うしろの輪に同じ数だけ書く 2 本を、同じ所まで読む。うしろに書き終えた所までは、前にも必ず書いてある
    pub(crate) fn read_pair([a, b]: [&Ring; 2], [m, n]: [&mut u64; 2], [x, y]: [&mut Vec<u64>; 2]) {
        let done = b.done.load(Ordering::Acquire);
        a.read_to(done, m, x);
        b.read_to(done, n, y);
        // 読み始めた所がずれているときと、遅れて片方だけ多く消えたとき。終わりは同じなので、短いほうに合わせる
        let kept = x.len().min(y.len());
        for to in [x, y] {
            to.drain(..to.len() - kept);
        }
    }
    fn read_to(&self, done: u64, from: &mut u64, to: &mut Vec<u64>) {
        let size = self.cells.len() as u64;
        let first = (*from).max(done.saturating_sub(size));
        to.clear();
        to.extend((first..done).map(|i| self.cell(i).load(Ordering::Relaxed)));
        fence(Ordering::Acquire);
        // 読んでいる間に上書きされた分は、新しい音と混ざっているので捨てる
        let kept = self.begun.load(Ordering::Relaxed).saturating_sub(size);
        to.drain(..(kept.saturating_sub(first) as usize).min(to.len()));
        *from = done;
    }
}

/// 1 個のプラグインの、音から窓への線
pub(crate) struct Wire {
    readings: Vec<Reading>, // 製品が見せる値。slot の順
    hears: [bool; 2],       // 入る音と出る音を、使うか
    eyes: AtomicU32,        // 見ている窓の数
    rate: AtomicU32,        // f32 のビット
    late: AtomicU32,        // 出る音が、入る音から遅れるサンプル数
    rings: OnceLock<[Ring; 3]>, // 入る音、出る音、値。初めて窓を開いたときに作る
}

impl Wire {
    /// 窓に出す値がなければ None
    pub(crate) fn new(info: &PluginInfo) -> Option<Arc<Self>> {
        // slot は 0 から順に付いている
        let of = |slot| readings(info).find(|r| r.slot() == Some(slot));
        let count = readings(info).count();
        let readings = (0..count).map_while(of).collect();
        let hears = [Reading::Input, Reading::Output].map(|sound| info.readouts.iter().any(|r| r.reading == sound || r.reading == Reading::Change));
        (count > 0).then(|| {
            Arc::new(Wire { readings, hears, eyes: AtomicU32::new(0), rate: AtomicU32::new(48000.0_f32.to_bits()), late: AtomicU32::new(0), rings: OnceLock::new() })
        })
    }
    /// 音声スレッドを始める前に
    pub(crate) fn prepare(&self, rate: f64, late: usize) {
        self.rate.store((rate as f32).to_bits(), Ordering::Relaxed);
        self.late.store(late as u32, Ordering::Relaxed);
    }

    // ---- 音声スレッド ----

    /// 窓が見ているか
    #[inline]
    pub(crate) fn is_watched(&self) -> bool {
        self.eyes.load(Ordering::Relaxed) > 0
    }
    #[cfg(test)]
    pub(crate) fn has_room(&self) -> bool {
        self.rings.get().is_some()
    }
    #[cfg(test)]
    pub(crate) fn reading(&self, slot: usize) -> Reading {
        self.readings[slot]
    }
    /// 音を届ける。`which` は、0 が入る音、1 が出る音
    pub(crate) fn hear(&self, which: usize, left: &[f32], right: &[f32]) {
        if let Some(rings) = self.rings.get().filter(|_| self.hears[which]) {
            rings[which].write(left.len().min(right.len()), |i| u64::from(left[i].to_bits()) << 32 | u64::from(right[i].to_bits()));
        }
    }
    /// 1 格子の値を届ける。`of` は、鳴っていなければ None
    pub(crate) fn show(&self, of: impl Fn(usize) -> Option<f32>) {
        if let Some(rings) = self.rings.get().filter(|_| !self.readings.is_empty()) {
            rings[2].write(self.readings.len(), |i| {
                // 音を下げていないときの下げ幅は 0。ほかの値は、前のまま
                let rest = if matches!(self.readings[i], Reading::Drop { .. }) { 0.0 } else { f32::NAN };
                u64::from(of(i).unwrap_or(rest).to_bits())
            });
        }
    }
}

/// 窓の側。これがある間だけ、音声スレッドが届ける
pub(crate) struct Watch {
    wire: Arc<Wire>,
    from: [u64; 3],
    raw: Vec<u64>,
    more: Vec<u64>,
    news: News,
    idle: f32,
}

/// 前に読んでから届いたもの
#[derive(Default)]
pub(crate) struct News {
    pub rate: f32,
    /// 出る音が、入る音から遅れるサンプル数
    pub late: usize,
    /// 入る音と出る音の、左右
    pub sound: [[Vec<f32>; 2]; 2],
    /// 製品が見せた値。slot ごとに、格子の順。NaN は、前のまま
    pub shown: Vec<Vec<f32>>,
}

impl Watch {
    /// メインスレッド
    pub(crate) fn new(wire: &Arc<Wire>) -> Self {
        let count = wire.readings.len();
        let rings = wire.rings.get_or_init(|| {
            let of = |used: bool, size: usize| Ring::new(if used { size } else { 1 });
            [of(wire.hears[0], SOUND), of(wire.hears[1], SOUND), of(count > 0, SOUND / GRID * count)]
        });
        let from = rings.each_ref().map(|ring| ring.done.load(Ordering::Acquire));
        wire.eyes.fetch_add(1, Ordering::Release);
        let news = News { shown: vec![Vec::new(); count], ..News::default() };
        Watch { wire: Arc::clone(wire), from, raw: Vec::new(), more: Vec::new(), news, idle: 0.0 }
    }

    /// `seconds` は、前に呼んでからの時間
    pub(crate) fn read(&mut self, seconds: f32) -> &News {
        let Watch { wire, from, raw, more, news, idle } = self;
        news.rate = f32::from_bits(wire.rate.load(Ordering::Relaxed));
        news.late = wire.late.load(Ordering::Relaxed) as usize;
        news.shown.iter_mut().chain(news.sound.iter_mut().flatten()).for_each(Vec::clear);
        let Some(rings) = wire.rings.get() else { return news };
        let before = *from;
        let [a, b, _] = &mut *from;
        let [input, output, shown] = rings;
        if wire.hears == [true; 2] {
            Ring::read_pair([input, output], [a, b], [raw, more]);
        } else {
            input.read(a, raw);
            output.read(b, more);
        }
        for ([left, right], raw) in news.sound.iter_mut().zip([&*raw, &*more]) {
            left.extend(raw.iter().map(|&x| f32::from_bits((x >> 32) as u32)));
            right.extend(raw.iter().map(|&x| f32::from_bits(x as u32)));
        }
        shown.read(&mut from[2], raw);
        // 途中が消えていても、1 格子ぶんの区切りで読む
        let count = news.shown.len();
        if count > 0 {
            let whole = raw.len() - raw.len() % count;
            for one in raw[raw.len() - whole..].chunks_exact(count) {
                news.shown.iter_mut().zip(one).for_each(|(to, &x)| to.push(f32::from_bits(x as u32)));
            }
        }
        *idle = if *from == before { *idle + seconds } else { 0.0 };
        if *idle > QUIET {
            // ホストが音を止めている。針が途中で止まらないように、無音を聞かせる
            let frames = (seconds * news.rate) as usize;
            news.sound.iter_mut().flatten().for_each(|x| x.resize(frames, 0.0));
            for (to, reading) in news.shown.iter_mut().zip(&wire.readings) {
                if matches!(reading, Reading::Drop { .. }) {
                    to.resize(frames.div_ceil(GRID), 0.0);
                }
            }
        }
        news
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.wire.eyes.fetch_sub(1, Ordering::Release);
    }
}
