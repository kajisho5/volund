//! Draws the figures of the design document with the same lines and typeface as the window parts (SVG). Only one path per figure is bold, the rest is thin.
//! The figure of the order is made from the result of running the steps in order.rs, so when the steps change, the figure changes too

use super::blueprint::{HOLDS, Hold, TURNS as PUSHED};
use super::button::{PUSHES, TURNS as PRESSES};
use super::cost::{BUDGET, Case};
use super::focus::TURNS as MOVES;
use super::hand::{HANDS, TURNS as TOUCHES};
use super::notes::fingers::{AXES, LIVES, ROLES, TURNS as FINGERS};
use super::notes::sending::{CALLS, TONES};
use super::note::{STATES as NOTES, TURNS as POINTING};
use super::notes::{EVENTS, situations};
use super::order::{self, Chip, Step, Way};
use super::rest::{STATES, TURNS};
use super::sounds::{STANDS, TURNS as BAR};
use crate::GRID;
use crate::dsp::convolution::{PIECES, Stage, fades, next as goes_on};
use crate::runtime::keys::{Event, Key, Now, Tell, next};
use crate::runtime::rest::{self, Do, State, Turn};
use crate::runtime::sending::{Call, Say as Heard, Tone};
use crate::runtime::touch::{self as finger, Axis, Life, Reach, Role, reach};
use crate::view::bar::{self, Stand};
use crate::view::button::{self, Feel, Push};
use crate::view::font::{self, Type, letters, outline, width};
use crate::view::foot;
use crate::window::focus::{self, Home, Keys};
use crate::view::hand::{self, Hand, Spot};
use crate::view::line::{Point, at};
use crate::view::note;
use crate::view::parts;
use crate::view::sheet::Side::{Left, Middle, Right};
use crate::view::sheet::{self, BOLD, Side, THIN, VALUE};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;

const HEAD: Type = Type { size: 15.0, weight: 600.0, gap: 0.0 };
const BODY: Type = Type { size: 13.0, weight: 480.0, gap: 0.0 };
const WIDE: f32 = 760.0;
const EDGE: f32 = 20.0;

/// Japanese and English
#[derive(Clone, Copy)]
struct Say(&'static str, &'static str);

struct Paper {
    english: bool,
    tall: f32,
    body: String,
    timed: String,
    mark: usize,
    style: String,
    shapes: BTreeMap<String, String>, // the shapes of the letters that were used. The same letter is placed only once and used again
}

impl Paper {
    fn new(english: bool, tall: f32) -> Self {
        Paper { english, tall, body: String::new(), timed: String::new(), mark: 0, style: String::new(), shapes: BTreeMap::new() }
    }
    fn pick(&self, text: Say) -> &'static str {
        if self.english { text.1 } else { text.0 }
    }

    fn line(&mut self, path: &str, thick: f32, shade: f32) {
        let tone = if shade < 1.0 { format!(" stroke-opacity=\"{shade}\"") } else { String::new() };
        writeln!(self.body, "<path d=\"{path}\" stroke=\"currentColor\" stroke-width=\"{thick}\"{tone}/>").unwrap();
    }
    fn alarm(&mut self, path: &str) {
        self.red(path, BOLD, 1.0);
    }
    fn red(&mut self, path: &str, thick: f32, shade: f32) {
        let tone = if shade < 1.0 { format!(" stroke-opacity=\"{shade}\"") } else { String::new() };
        writeln!(self.body, "<path d=\"{path}\" stroke=\"var(--alarm)\" stroke-width=\"{thick}\"{tone}/>").unwrap();
    }
    fn block(&mut self, x: f32, y: f32, wide: f32, tall: f32) {
        writeln!(self.body, "<rect x=\"{x}\" y=\"{y}\" width=\"{wide}\" height=\"{tall}\" fill=\"currentColor\"/>").unwrap();
    }
    fn dot(&mut self, p: Point, r: f32) {
        writeln!(self.body, "<circle cx=\"{}\" cy=\"{}\" r=\"{r}\" fill=\"currentColor\"/>", p.x, p.y).unwrap();
    }

    /// One line for each line break. `p` is the baseline of the first line
    fn text(&mut self, text: Say, p: Point, how: Type, shade: f32, from: Side) {
        let step = (how.size * 1.42).round();
        for (i, line) in self.pick(text).split('\n').enumerate() {
            let p = at(p.x, p.y + step * i as f32);
            let wide = width(line, how) - how.gap;
            let left = p.x - match from {
                Left => 0.0,
                Middle => wide * 0.5,
                Right => wide,
            };
            let tone = if shade < 1.0 { format!(" fill-opacity=\"{shade}\"") } else { String::new() };
            // Latin letters and digits go in as outlines. The typeface is then the same on whatever PC it is seen
            if let Some(letters) = letters(line, how) {
                let round = |x: f32| (x * 100.0).round() / 100.0;
                write!(self.body, "<g transform=\"translate({} {})scale({})\" fill=\"currentColor\"{tone}>", round(left), round(p.y), how.size / 1000.0).unwrap();
                for (glyph, x) in letters {
                    let name = format!("{}{glyph}", ["n", "b"][usize::from(how.weight > 500.0)]);
                    let shape = self.shapes.entry(name.clone()).or_insert_with(|| outline(glyph, how.weight));
                    if !shape.is_empty() {
                        write!(self.body, "<use href=\"#{name}\" x=\"{x}\"/>").unwrap();
                    }
                }
                self.body += "</g>\n";
            } else {
                let anchor = match from {
                    Left => "start",
                    Middle => "middle",
                    Right => "end",
                };
                let weight = if how.weight > 550.0 { 600 } else { 400 };
                writeln!(self.body, "<text x=\"{}\" y=\"{}\" font-size=\"{}\" font-weight=\"{weight}\" text-anchor=\"{anchor}\" fill=\"currentColor\"{tone}>{line}</text>", p.x, p.y, how.size).unwrap();
            }
        }
    }
    fn head(&mut self, text: Say, p: Point, from: Side) {
        self.text(text, p, HEAD, 1.0, from);
    }
    fn note(&mut self, text: Say, p: Point, from: Side) {
        self.text(text, p, BODY, 0.6, from);
    }

    /// From here to close(), everything appears from left to right as time goes on
    fn open(&mut self) {
        self.mark = self.body.len();
    }
    fn close(&mut self) {
        let part = self.body.split_off(self.mark);
        self.timed += &part;
    }

    /// A dot that flows along a path
    fn flow(&mut self, path: &str, r: f32, seconds: f32, delay: f32) {
        writeln!(self.body, "<circle class=\"go\" r=\"{r}\" fill=\"currentColor\" style=\"offset-path:path('{path}');animation-duration:{seconds}s;animation-delay:-{delay}s\"/>").unwrap();
        if self.style.is_empty() {
            self.style = "@keyframes go{to{offset-distance:100%}}.go{offset-rotate:0deg;animation:go linear infinite}@media(prefers-reduced-motion:reduce){.go{display:none}}".into();
        }
    }

    fn end(mut self, dark: bool, title: Say) -> String {
        if !self.timed.is_empty() {
            // A transparent rectangle makes the whole figure the basis of the percentage that is clipped
            let all = format!("<path d=\"M0 0H{WIDE}V{}H0Z\"/>", self.tall);
            write!(self.body, "<use href=\"#all\" opacity=\".16\"/>\n<g class=\"now\">{all}<g id=\"all\">\n{}</g></g>\n", self.timed).unwrap();
            self.style += "@keyframes now{0%,4%{clip-path:inset(0 81% 0 0)}62%,100%{clip-path:inset(0)}}.now{animation:now 8s linear infinite}@media(prefers-reduced-motion:reduce){.now{animation:none}}";
        }
        let theme = if dark { sheet::DARK } else { sheet::LIGHT };
        let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let shapes: String = self.shapes.iter().filter(|(_, d)| !d.is_empty()).map(|(name, d)| format!("<path id=\"{name}\" d=\"{d}\"/>\n")).collect();
        let Paper { tall, body, style, .. } = &self;
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {WIDE} {tall}\" width=\"{WIDE}\" height=\"{tall}\" fill=\"none\" color=\"{}\" style=\"--alarm:{}\" font-family=\"Geist,'Hiragino Sans','Noto Sans JP','Noto Sans CJK JP','Yu Gothic UI',sans-serif\" role=\"img\">\n<title>{}</title>\n<style>{style}</style>\n<defs>\n{shapes}</defs>\n{body}</svg>\n",
            hex(theme.ink),
            hex(theme.alarm),
            self.pick(title),
        )
    }
}

// ---- The path of each grid cell (docs/design.md 7.4) ----

fn paths(english: bool) -> (Paper, Say) {
    let (mut to, mid) = (Paper::new(english, 348.0), 176.0);
    let (fork, join, end) = (232.0, 628.0, WIDE - EDGE);
    // A line cut into pieces of 32 samples
    let step = 26.0;
    let mut x = fork - 8.0 * step;
    while x < fork {
        to.line(&format!("M{x} {mid}H{}", x + step - 3.0), BOLD, 1.0);
        x += step;
    }
    to.line(&format!("M{fork} {mid}H{end}"), BOLD, 1.0);
    let side = |y: f32| {
        let (a, b, d) = (fork, join, 58.0);
        format!("M{a} {mid}C{} {mid} {} {y} {} {y}H{}C{} {y} {} {mid} {b} {mid}", a + d * 0.6, a + d * 0.4, a + d, b - d, b - d * 0.4, b - d * 0.6)
    };
    let (up, down) = (side(56.0), side(296.0));
    to.line(&up, THIN, 0.5);
    to.line(&down, THIN, 0.5);
    let middle = 0.5 * (fork + join);
    to.head(Say("何かが起きた", "Something happens"), at(middle, 44.0), Middle);
    to.note(Say("枠のつまみ、曲の飛び、記憶、見ている窓。\n全部を確かめながら進む", "A frame knob, a jump in the song,\nthe memory, an open window.\nEvery check runs"), at(middle, 78.0), Middle);
    to.head(Say("何も起きていない", "Nothing happens"), at(middle, 160.0), Middle);
    to.note(Say("製品の計算と、壊れた値の確かめだけ", "Only your code, and a check for broken values"), at(middle, 200.0), Middle);
    to.head(Say("休んでいて、無音", "Resting, and silent"), at(middle, 284.0), Middle);
    to.note(Say("計算しない", "Nothing is computed"), at(middle, 318.0), Middle);
    to.head(Say("DAW から来た音", "Sound from the DAW"), at(fork - 8.0 * step, 160.0), Left);
    to.note(Say("32 サンプルずつに分ける", "Cut into steps\nof 32 samples"), at(fork - 8.0 * step, 200.0), Left);
    to.head(Say("出る音", "Sound out"), at(end, 160.0), Right);
    to.note(Say("どの道でも\n1 ビットも違わない", "Bit for bit the same\non every path"), at(end, 200.0), Right);
    let main = format!("M{} {mid}H{end}", fork - 8.0 * step);
    for i in 0..5 {
        to.flow(&main, 7.5, 7.0, i as f32 * 1.4);
    }
    let start = fork - 8.0 * step;
    for (path, delay) in [(&up, 0.7), (&down, 4.2)] {
        to.flow(&format!("M{start} {mid}H{fork}{}H{end}", &path[path.find('C').unwrap()..]), 5.0, 7.0, delay);
    }
    (to, Say("1 格子（32 サンプル）ごとに、3 つの道のどれかを通る", "Each step of 32 samples takes one of three paths"))
}

// ---- From the sound to the window (docs/design.md 11.1) ----

fn meters(english: bool) -> (Paper, Say) {
    let (mut to, mid, r) = (Paper::new(english, 372.0), at(380.0, 176.0), 104.0);
    let (top, low) = (mid.y - r, mid.y + r + 24.0);
    // One line comes in from the left, gets onto the ring and leaves to the right
    let turn = 44.0;
    let way = format!(
        "M{EDGE} {top}H{}A{r} {r} 0 0 1 {} {}V{}C{} {} {} {low} {} {low}H{}",
        mid.x, mid.x + r, mid.y, low - turn, mid.x + r, low - turn * 0.4, mid.x + r + turn * 0.4, mid.x + r + turn, WIDE - EDGE
    );
    to.line(&format!("M{} {}A{r} {r} 0 1 1 {} {top}", mid.x + r, mid.y, mid.x), THIN, 0.5);
    // Turn by one mark at a time. The last digit of sin() differs by OS, and that would change the figure
    let (mut sin, mut cos) = (0.0_f64, 1.0_f64);
    for i in 0..48 {
        if i > 12 {
            let (sin, cos) = (sin as f32, cos as f32);
            let (a, b) = (r - 10.0, r - 5.0);
            to.line(&format!("M{:.1} {:.1}L{:.1} {:.1}", mid.x + sin * a, mid.y - cos * a, mid.x + sin * b, mid.y - cos * b), THIN, 0.5);
        }
        let (s, c) = (0.13052619222005157, 0.9914448613738104); // 1/48 of 360 degrees
        (sin, cos) = (sin * c + cos * s, cos * c - sin * s);
    }
    to.line(&way, BOLD, 1.0);
    let size = crate::runtime::wire::SOUND;
    let number: &'static str = format!("{},{:03}", size / 1000, size % 1000).leak();
    to.text(Say(number, number), at(mid.x, mid.y + 6.0), VALUE, 1.0, Middle);
    to.note(Say("サンプルの輪", "samples, in a ring"), at(mid.x, mid.y + 28.0), Middle);
    to.head(Say("音のスレッド", "Audio thread"), at(EDGE, top - 16.0), Left);
    to.note(Say("待たない。メモリを確保しない", "Never waits, never allocates"), at(EDGE, top + 24.0), Left);
    to.note(Say("書くもの：入った音、出た音、\nb.show() の値", "Writes the sound in, the sound out,\nand the values from b.show()"), at(EDGE, top + 52.0), Left);
    to.head(Say("窓のスレッド", "Window thread"), at(WIDE - EDGE, low - 16.0), Right);
    to.note(Say("1 秒に 60 回読んで、ピークや周波数を計算し、\n変わった所だけを塗る", "Reads 60 times a second, works out peaks\nand spectrum, paints only what changed"), at(WIDE - EDGE, low + 24.0), Right);
    to.note(Say("読むのが遅れたら、古い分から消える。\n窓を閉じている間は、何も書かない", "Read too late, and the oldest part is gone.\nWith the window closed, nothing is written"), at(EDGE, low + 24.0), Left);
    for i in 0..4 {
        to.flow(&way, 7.5, 6.0, i as f32 * 1.5);
    }
    (to, Say("音のスレッドから窓へ、待たずに音を渡す輪", "The ring that hands sound to the window without waiting"))
}

// ---- Comparing before and after the product (docs/design.md 11.1) ----

fn change(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 284.0);
    let (up, down, fork, meet) = (76.0, 212.0, 166.0, 606.0);
    let (a, b) = (304.0, 456.0); // the start and the end of the latency
    let middle = 0.5 * (a + b);
    let main = format!("M{EDGE} {down}H{}", WIDE - EDGE);
    let side = format!("M{EDGE} {down}H{fork}C{} {down} {} {up} {} {up}H{}", fork + 40.0, fork + 28.0, fork + 68.0, WIDE - EDGE);
    to.line(&side, THIN, 0.5); // hidden under the bold line until they part
    for x in [a, b] {
        for y in [up, down] {
            to.line(&format!("M{x} {}V{}", y - 7.0, y + 7.0), THIN, 0.5);
        }
    }
    to.line(&main, BOLD, 1.0);
    to.line(&format!("M{meet} {up}V{down}"), THIN, 1.0);
    to.dot(at(meet, up), 5.0);
    to.dot(at(meet, down), 7.5);
    to.head(Say("DAW から来た音", "Sound from the DAW"), at(EDGE, down - 16.0), Left);
    to.head(Say("待たせる", "Wait"), at(middle, up - 16.0), Middle);
    to.note(Say("窓の側で、同じ数のサンプルだけ", "On the window's side,\nthe same number of samples"), at(middle, up + 26.0), Middle);
    to.head(Say("製品", "Your plugin"), at(middle, down - 16.0), Middle);
    to.note(Say("先読みなどで遅れる。\n遅れは latency() で分かる", "Look-ahead and the like make it late.\nlatency() says by how much"), at(middle, down + 28.0), Middle);
    to.head(Say("比べる", "Compare"), at(meet + 16.0, 140.0), Left);
    to.note(Say("同じ瞬間どうし", "The same moment"), at(meet + 16.0, 162.0), Left);
    to.head(Say("前", "Before"), at(WIDE - EDGE, up - 16.0), Right);
    to.head(Say("後", "After"), at(WIDE - EDGE, down + 30.0), Right);
    for i in 0..4 {
        to.flow(&main, 7.5, 6.0, i as f32 * 1.5);
        to.flow(&side, 5.0, 6.0, i as f32 * 1.5);
    }
    (to, Say("入った音を製品の遅れの分だけ待たせて、出た音と比べる", "The sound going in waits as long as the plugin is late, then meets the sound coming out"))
}

// ---- Heavy computing behind the sound (docs/spec.md, 6.6) ----

fn job(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 372.0);
    let (from, asked, turn) = (188.0, 236.0, 118.0); // where time begins, where the question is asked, and the length of TURN
    let ms = |ms: f32| asked + turn * ms / (1000.0 * crate::job::TURN as f32);
    let (due, over) = (ms(20.0), ms(40.0));
    for (x, says, bottom) in [(asked, Say("つまみが\n動く", "The knob\nmoves"), 204.0), (due, Say("20 ms", "20 ms"), 332.0), (over, Say("40 ms", "40 ms"), 204.0)] {
        to.text(says, at(x, 24.0), BODY, 1.0, Middle);
        to.line(&format!("M{x} 56V{bottom}"), THIN, 0.3);
    }
    // the answer that was there is low, the new one is high
    let sound = |to: &mut Paper, y: f32, arrives: f32| {
        let path = format!("M{from} {}H{arrives}L{} {}H{}", y + 14.0, arrives + turn, y - 14.0, WIDE - EDGE);
        to.line(&path, BOLD, 1.0);
        to.flow(&path, 7.5, 6.0, 0.0);
        to.flow(&path, 7.5, 6.0, 3.0);
    };
    let work = |to: &mut Paper, y: f32, ends: f32| {
        to.line(&format!("M{from} {y}H{}", WIDE - EDGE), THIN, 0.3);
        let waves = ((ends - asked) / 12.0).floor() as usize;
        to.line(&format!("M{asked} {y}{}", "q6 -14 12 0t12 0".repeat(waves / 2)), 2.6, 1.0);
        to.dot(at(asked + (waves / 2 * 24) as f32, y), 5.0);
    };
    to.head(Say("裏", "Background"), at(EDGE, 95.0), Left);
    work(&mut to, 90.0, ms(13.0));
    to.head(Say("音", "Sound"), at(EDGE, 155.0), Left);
    to.note(Say("前の答えから新しい答えへ、\n20 ms かけて移る", "Goes over from the old answer\nto the new one in 20 ms"), at(over + 18.0, 164.0), Left);
    sound(&mut to, 150.0, due);
    to.line(&format!("M{EDGE} 216H{}", WIDE - EDGE), THIN, 0.5);
    let late = ms(34.0);
    to.head(Say("計算が長い", "Takes longer"), at(EDGE, 255.0), Left);
    work(&mut to, 250.0, late);
    to.note(Say("書き出しでは、ここで終わるのを\n待つ。だから、いつも上の音になる", "A bounce waits here until it is done,\nso it always gives the sound above"), at(due + 10.0, 278.0), Left);
    to.head(Say("再生中の音", "While playing"), at(EDGE, 345.0), Left);
    sound(&mut to, 340.0, late);
    (to, Say("重い計算は裏で行い、答えは 20 ms あとに届き、20 ms かけて移る", "Heavy computing runs in the background, its answer arrives after 20 ms, and the sound goes over to it in 20 ms"))
}

// ---- A long sound as a filter (docs/design.md, 7.9) ----

fn thousands(n: usize) -> &'static str {
    match n {
        32 => "32",
        256 => "256",
        512 => "512",
        2048 => "2,048",
        4096 => "4,096",
        8192 => "8,192",
        16384 => "16,384",
        _ => panic!("write {n} here"),
    }
}
/// The pieces of the long sound, and when the work for one of them is done
fn pieces(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 470.0);
    // each piece is as wide as the others, though each is much longer than the one before
    let step = (WIDE - 2.0 * EDGE) / 5.0;
    let left = |n: usize| EDGE + step * n as f32;
    let (sound, row) = (86.0, 172.0);
    let wave: String = (0..=360).map(|i| {
        let t = i as f32 / 360.0;
        let y = 40.0 * (1.0 - t).powi(2) * ((i * i * 7 % 23) as f32 / 11.0 - 1.0);
        format!("{}{} {}", if i == 0 { "M" } else { "L" }, EDGE + (WIDE - 2.0 * EDGE) * t, sound - y)
    }).collect();
    to.head(Say("長い音（部屋の響きなど）", "The long sound, such as a room"), at(EDGE, 24.0), Left);
    to.line(&wave, THIN, 1.0);
    for n in 0..5 {
        let x = left(n);
        to.line(&format!("M{x} 44V{}", row + 34.0), THIN, 0.3);
        to.note(match n { 0 => Say("0", "0"), _ => { let from = thousands(PIECES[n - 1].0); Say(from, from) } }, at(x + 6.0, 142.0), Left);
        if n == 0 {
            to.block(x + 4.0, row - 6.0, step - 8.0, 12.0);
            continue;
        }
        let (from, size) = PIECES[n - 1];
        let count = PIECES.get(n).map_or(6, |next| (next.0 - from) / size);
        let wide = (step - 8.0) / count as f32;
        (0..count).for_each(|i| to.block(x + 4.0 + wide * i as f32, row - 6.0, (wide - 2.0).max(1.4), 12.0));
        to.text(Say(thousands(size), thousands(size)), at(x + 4.0, row + 30.0), BODY, 1.0, Left);
    }
    to.text(Say("そのまま掛ける", "as it is"), at(left(0) + 4.0, row + 30.0), BODY, 1.0, Left);
    to.note(Say("区間の長さ（サンプル）。後ろへ行くほど長い", "The length of a stretch in samples. The later, the longer"), at(left(1) + 4.0, row + 54.0), Left);
    to.line(&format!("M{EDGE} 252H{}", WIDE - EDGE), THIN, 0.5);
    // one stretch of the second piece on its way
    let (_, size) = PIECES[1];
    let (from, long, lines) = (224.0, 168.0, [306.0, 356.0, 406.0]);
    let names = [Say("1 区間が届く", "A stretch arrives"), Say("次の区間のあいだに計算", "Computed during the next"), Say("その次から聞こえる", "Heard after that")];
    for (i, (y, name)) in lines.into_iter().zip(names).enumerate() {
        to.head(name, at(EDGE, y + 5.0), Left);
        to.line(&format!("M{from} {y}H{}", from + 3.0 * long), THIN, 0.3);
        let x = from + long * i as f32;
        match i {
            1 => (0..size / GRID).for_each(|g| to.block(x + long * (g * GRID) as f32 / size as f32 + 1.5, y - 7.0, long * GRID as f32 / size as f32 - 3.0, 14.0)),
            _ => to.line(&format!("M{x} {y}H{}", x + long), BOLD, 1.0),
        }
    }
    for i in 0..4 {
        let x = from + long * i as f32;
        to.line(&format!("M{x} 284V428"), THIN, 0.3);
        to.note(match i { 0 => Say("0", "0"), 1 => Say("256", "256"), 2 => Say("512", "512"), _ => Say("768", "768") }, at(x, 446.0), Middle);
    }
    (to, Say("長い音を 5 つの部分に分ける。はじめの 32 サンプルはそのまま掛ける。残りは、区間の長さが 32・256・2,048・8,192 と、後ろへ行くほど長い。下は 256 の部分の例：区間が届き、次の区間のあいだに 8 つに等しく分けて計算し、その次から聞こえる。この部分は 512 サンプル目から始まるので、ちょうど間に合う", "The long sound is divided into 5 parts. The first 32 samples are multiplied as they are. The rest has stretches of 32, 256, 2,048 and 8,192 samples, longer toward the end. Below, the part with 256 as an example: a stretch arrives, is computed in 8 equal shares during the next one, and is heard after that. This part begins at sample 512, so it is just in time"))
}
/// How each piece goes over to a new sound, by asking the table of the real code
fn over(english: bool) -> (Paper, Say) {
    let (from, top, row) = (150.0, 96.0, 56.0);
    let mut to = Paper::new(english, top + row * 5.0 + 10.0);
    let ms = |samples: usize| from + (WIDE - EDGE - from) * samples as f32 / 44000.0;
    to.head(Say("区間の長さ", "Stretch"), at(EDGE, 48.0), Left);
    // the new sound arrives in the middle of a long stretch
    let arrives = 3000;
    to.text(Say("新しい音ができる", "The new sound is ready"), at(ms(arrives) + 8.0, 30.0), BODY, 1.0, Left);
    to.line(&format!("M{} 18V{}", ms(arrives), top + row * 4.0 + 24.0), THIN, 0.3);
    for (j, size) in [GRID].into_iter().chain(PIECES.map(|piece| piece.1)).enumerate() {
        let y = top + row * j as f32;
        let name = match j {
            0 => Say("そのまま", "As it is"),
            _ => Say(thousands(size), thousands(size)),
        };
        to.head(name, at(EDGE, y + 5.0), Left);
        // The direct part and the first piece are heard at once, the others one stretch after they were computed
        let late = if j < 2 { 0 } else { size };
        let (mut stage, mut at_sample, mut line) = (Stage::Old, arrives.next_multiple_of(size), vec![(0, 9.0)]);
        while stage != Stage::New {
            stage = goes_on(stage, true, fades(size));
            if let Stage::Fade(left) = stage {
                let done = f32::from(fades(size) - left) / f32::from(fades(size));
                line.push((at_sample + late, 9.0 - 18.0 * done));
            }
            at_sample += size;
        }
        line.push((at_sample - size + late, -9.0));
        line.push((44000, -9.0));
        let path: String = line.iter().enumerate().map(|(i, (x, up))| format!("{}{} {}", if i == 0 { "M" } else { "L" }, ms(*x), y + up)).collect();
        to.line(&path, 4.0, 1.0);
        to.flow(&path, 6.5, 6.0, 0.4 * j as f32);
    }
    to.note(Say("上の線が新しい音、下が前の音", "The high line is the new sound, the low one the old"), at(WIDE - EDGE, 48.0), Right);
    (to, Say("長い音が替わるときの、5 つの部分の動き。どの部分も、自分の区間の頭で、前の音から新しい音へまっすぐに移る。区間が短いほど早く、いちばん長い 8,192 の部分は最後に移る", "How the 5 parts go over when the long sound changes. Each goes over in a straight line from the old sound to the new one, at the beginning of a stretch of its own. The shorter the stretch, the sooner. The part with the longest, 8,192, is the last"))
}

// ---- The sound in another language (docs/spec.md, 6.9) ----

fn other(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 384.0);
    let (top, sound, ours, yours, edge) = (70.0, 284.0, 200.0, 590.0, 395.0); // edge: where the calls go over to the other language
    let bend = 40.0;
    // volund.toml becomes two files, and each ends up on its side of the edge
    let ours_way = format!("M{EDGE} {top}H{}Q{ours} {top} {ours} {}V{sound}", ours - bend, top + bend);
    let yours_way = format!("M{EDGE} {top}H{}Q{yours} {top} {yours} {}V{sound}", yours - bend, top + bend);
    to.line(&yours_way, THIN, 1.0);
    to.line(&format!("M{} {top}Q{ours} {top} {ours} {}V{sound}", ours - bend, top + bend), THIN, 1.0);
    to.head(Say("volund.toml", "volund.toml"), at(EDGE, 54.0), Left);
    to.head(Say("build/core.h", "build/core.h"), at(300.0, 54.0), Left);
    to.note(Say("型、つまみと段階の名前、番号", "Types, names of knobs and steps, a number"), at(300.0, 92.0), Left);
    to.head(Say("build/volund.rs", "build/volund.rs"), at(ours + 16.0, 144.0), Left);
    to.note(Say("同じつまみと、同じ番号", "The same knobs, the same number"), at(ours + 16.0, 164.0), Left);
    to.head(Say("src/core.c", "src/core.c"), at(yours + 16.0, 144.0), Left);
    to.note(Say("C、C++、Zig など。\nbuild.rs が組み立てる", "C, C++, Zig and so on.\nbuild.rs compiles it"), at(yours + 16.0, 164.0), Left);
    to.line(&format!("M{edge} 246V318"), THIN, 0.5);
    to.note(Say("番号が違えば始まらず、\n理由を知らせる", "If the numbers differ, it does\nnot start and says why"), at(edge, 216.0), Middle);
    let way = format!("M{EDGE} {sound}H{}", WIDE - EDGE);
    to.line(&way, BOLD, 1.0);
    for (path, r, seconds, late) in [(&way, 7.5, 5.0, 0.0), (&way, 7.5, 5.0, 2.5), (&ours_way, 4.0, 5.0, 1.0), (&yours_way, 4.0, 7.0, 1.0)] {
        to.flow(path, r, seconds, late);
    }
    [ours, yours].into_iter().for_each(|x| to.dot(at(x, sound), 8.0));
    to.head(Say("VOLUND", "VOLUND"), at(ours, 326.0), Middle);
    to.note(Say("格子、つまみ、保存、\nBypass、窓、形式", "Grid, knobs, saving,\nBypass, window, formats"), at(ours, 346.0), Middle);
    to.head(Say("あなたの関数", "Your functions"), at(yours, 326.0), Middle);
    to.note(Say("32 サンプルごとの control() と、\n音を作る process()", "control() every 32 samples, and\nprocess(), which makes the sound"), at(yours, 346.0), Middle);
    (to, Say("volund.toml から core.h と volund.rs ができる。音は VOLUND を通り、ほかの言語の関数へ渡る。2 つの番号が違えば始まらない", "volund.toml becomes core.h and volund.rs. The sound goes through VOLUND and on to the functions of the other language. If the numbers in the two differ, the product does not start"))
}

// ---- The parts in other programs (docs/spec.md, chapter 24) ----

fn library(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 440.0);
    let (from, turn, out, wave) = (152.0, 238.0, 540.0, 580.0);
    let (rows, middle) = ([70.0, 196.0, 322.0], 196.0);
    // the same fading wave at the end of every way. Turned step by step, because the last digit of sin() differs by OS
    let sound = |y: f32| -> String {
        let (s, c) = (0.248_689_887_164_854_8, 0.968_583_161_128_631_1); // 1/25 of 360 degrees
        let (mut sin, mut cos, mut size) = (0.0_f64, 1.0_f64, 26.0_f64);
        (0..=80).map(|i| {
            let now = format!("{}{} {:.1}", if i == 0 { "M" } else { "L" }, wave + 2.0 * i as f32, f64::from(y) - size * sin);
            (sin, cos, size) = (sin * c + cos * s, cos * c - sin * s, size * 0.965);
            now
        }).collect()
    };
    let texts = [
        (Say("Rust で書いた製品", "A product in Rust"), Say("volund::dsp", "volund::dsp")),
        (Say("動かすときに読み込む", "Loaded when the program runs"), Say("libvolund.so、libvolund.dylib、volund.dll\nPython など、C を呼べる言語なら何でも", "libvolund.so, libvolund.dylib, volund.dll\nPython, or any language that can call C")),
        (Say("プログラムに組み込む", "Built into the program"), Say("libvolund.a、volund.lib\nC、C++、Swift など", "libvolund.a, volund.lib\nC, C++, Swift and so on")),
    ];
    for (i, (y, (head, note))) in rows.into_iter().zip(texts).enumerate() {
        let way = if y == middle { format!("M{from} {y}H{out}") } else { format!("M{from} {middle}C{turn} {middle} {} {y} {turn} {y}H{out}", from + 20.0) };
        to.line(&way, THIN, 1.0);
        to.flow(&way, 5.0, 4.0, i as f32 * 1.3);
        to.dot(at(out, y), 6.0);
        to.line(&sound(y), BOLD, 1.0);
        to.head(head, at(turn + 8.0, y - 14.0), Left);
        to.note(note, at(turn + 8.0, y + 24.0), Left);
    }
    to.dot(at(from, middle), 9.0);
    to.head(Say("音の部品", "The DSP parts"), at(EDGE, middle + 5.0), Left);
    to.note(Say("コードは\n1 つだけ", "One and the\nsame code"), at(EDGE, middle + 28.0), Left);
    to.note(Say("中の名前は、全部 volund_ で始まる。\nプログラムの sin は、そのまま", "Every name inside begins with volund_.\nThe sin of your program stays yours"), at(turn + 8.0, 398.0), Left);
    to.note(Say("どれも、1 ビットも違わない", "The same, down to the bit"), at(wave, 398.0), Left);
    (to, Say("音の部品のコードは 1 つだけ。Rust の製品からも、読み込むライブラリからも、組み込むライブラリからも、1 ビットも違わない音が出る", "There is one code for the DSP parts. A product in Rust, the library that is loaded and the library that is built in all make the same sound, down to the bit"))
}

// ---- A control in a window of another program (docs/spec.md, chapter 26) ----

fn surface(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 430.0);
    let (left, right, end) = (150.0, 430.0, 590.0);
    let (rows, top, low) = ([90.0, 200.0, 310.0], 56.0, 350.0);
    to.line(&format!("M{left} {top}V{low}"), THIN, 1.0); // your program
    to.line(&format!("M{right} {top}V{low}"), BOLD, 1.0); // the surface
    let texts = [
        (Say("何かが起きた", "Something happened"), Say("touch()、key()、leave()、change()", "touch(), key(), leave(), change()")),
        (Say("まだ動くか？", "Does it still move?"), Say("step()\nはい：次のコマで、もう 1 度\nいいえ：何かが起きるまで、何もしない", "step()\nYes: once more for the next picture\nNo: wait until something happens")),
        (Say("変わった所だけ", "Only what changed"), Say("paint()", "paint()")),
    ];
    for (i, (y, (head, note))) in rows.into_iter().zip(texts).enumerate() {
        let (from, to_x) = if i == 1 { (right, left) } else { (left, right) };
        let way = format!("M{from} {y}H{to_x}");
        to.line(&way, THIN, 1.0);
        to.flow(&way, 5.0, 4.0, i as f32 * 1.3);
        to.dot(at(to_x, y), 6.0);
        to.head(head, at(left + 20.0, y - 14.0), Left);
        to.note(note, at(left + 20.0, y + 24.0), Left);
    }
    // where the pixels go
    for (i, (y, text)) in [(rows[2] - 50.0, Say("自分の窓", "A window of yours")), (rows[2] + 50.0, Say("ブラウザの canvas", "A browser canvas"))].into_iter().enumerate() {
        let way = format!("M{right} {}C{} {} {} {y} {} {y}H{end}", rows[2], right + 50.0, rows[2], right + 50.0, right + 100.0);
        to.line(&way, THIN, 1.0);
        to.flow(&way, 5.0, 4.0, 2.6 + i as f32 * 0.6);
        to.dot(at(end, y), 6.0);
        to.head(text, at(end + 16.0, y + 5.0), Left);
    }
    to.note(Say("同じ絵", "The same\npicture"), at(end + 16.0, rows[2] - 4.0), Left);
    to.head(Say("自分の\nプログラム", "Your\nprogram"), at(EDGE, 90.0), Left);
    to.note(Say("窓、時計、\n出来事", "The window,\nthe clock,\nthe events"), at(EDGE, 140.0), Left);
    to.head(Say("Surface", "Surface"), at(right + 20.0, 90.0), Left);
    to.note(Say("部品と、その絵", "The part and its picture"), at(right + 20.0, 112.0), Left);
    to.note(Say("静かなあいだは、計算も塗り直しもない", "While nothing moves, nothing is computed and nothing is painted"), at(left + 20.0, 404.0), Left);
    (to, Say("窓と時計と出来事は、自分のプログラムが持つ。何かが起きたら Surface に渡す。まだ動くかを聞き、はいなら次のコマでもう 1 度、いいえなら、何かが起きるまで何もしない。塗るのは、変わった所だけ。自分の窓でも、ブラウザの canvas でも、同じ絵になる", "Your program has the window, the clock and the events. When something happens, it tells the surface. It asks whether the part still moves: if so, once more for the next picture, and if not, there is nothing to do until something happens. Only what changed is painted. A window of yours and a canvas in a browser show the same picture"))
}

// ---- Several products in one file (docs/spec.md, chapter 13) ----

fn suite(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 376.0);
    let (start, left, spine, right, end) = (190.0, 300.0, 380.0, 460.0, 570.0);
    let (rows, top, low) = ([112.0, 192.0, 272.0], 62.0, 322.0);
    let names = [Say("first-blade", "first-blade"), Say("second-blade", "second-blade"), Say("my-synth", "my-synth")];
    let listed = [Say("First Blade", "First Blade"), Say("Second Blade", "Second Blade"), Say("My Synth", "My Synth")];
    to.line(&format!("M{left} {top}H{right}V{low}H{left}Z"), THIN, 1.0); // the file
    to.line(&format!("M{spine} {}V{}", top + 22.0, low - 22.0), BOLD, 1.0); // VOLUND, which all of them share
    for (i, (y, (name, shown))) in rows.into_iter().zip(names.into_iter().zip(listed)).enumerate() {
        let way = format!("M{start} {y}H{end}");
        to.line(&way, THIN, 1.0);
        to.flow(&way, 5.0, 4.0, i as f32 * 1.3);
        to.dot(at(start, y), 9.0);
        to.dot(at(end, y), 6.0);
        to.head(name, at(EDGE, y + 5.0), Left);
        to.head(shown, at(end + 18.0, y + 5.0), Left);
    }
    to.note(Say("製品のフォルダ", "The product folders"), at(EDGE, 40.0), Left);
    to.note(Say("1 つのファイル", "One file"), at(spine, 40.0), Middle);
    to.note(Say("DAW の一覧", "The list in the DAW"), at(end + 18.0, 40.0), Left);
    to.note(Say("番号も、録音した曲も、\n製品ごとのまま", "Each keeps its own numbers\nand recorded songs"), at(EDGE, 322.0), Left);
    to.note(Say("VOLUND は 1 つだけ入る", "VOLUND is in there once"), at(spine, 350.0), Middle);
    to.note(Say("音は、1 つずつ作った\nときと同じ", "Each sounds the way\nit does on its own"), at(end + 18.0, 322.0), Left);
    (to, Say("製品のフォルダは 1 つずつ別のまま、1 つのファイルに入る。VOLUND はその中に 1 つだけで、DAW の一覧には全部の製品が出る。音は、1 つずつ作ったときと同じ", "The products stay in their own folders and go into one file. VOLUND is in there once, and the DAW lists every product. Each sounds the way it does on its own"))
}

fn named(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 290.0);
    let (start, compiled, renamed, left, right) = (196.0, 300.0, 430.0, 516.0, 732.0);
    to.line(&format!("M{left} 62H{right}V246H{left}Z"), THIN, 1.0); // the file
    let products = [(Say("first-blade", "first-blade"), Say("volund_p0_mix", "volund_p0_mix")), (Say("second-blade", "second-blade"), Say("volund_p1_mix", "volund_p1_mix"))];
    for (i, (y, (product, name))) in [112.0, 196.0].into_iter().zip(products).enumerate() {
        let way = format!("M{start} {y}H{}", left + 28.0);
        to.line(&way, THIN, 1.0);
        to.flow(&way, 5.0, 4.0, i as f32 * 1.3);
        to.dot(at(start, y), 9.0);
        to.dot(at(compiled, y), 6.0);
        to.dot(at(renamed, y), 9.0);
        to.head(product, at(EDGE, y), Left);
        to.note(Say("src/core.c の mix", "mix in src/core.c"), at(EDGE, y + 20.0), Left);
        to.head(name, at(left + 42.0, y + 5.0), Left);
    }
    to.note(Say("製品のフォルダ", "The product folders"), at(EDGE, 40.0), Left);
    to.note(Say("build.rs", "build.rs"), at(compiled, 40.0), Middle);
    to.note(Say("forge", "forge"), at(renamed, 40.0), Middle);
    to.note(Say("1 つのファイル", "One file"), at(left, 40.0), Left);
    to.note(Say("1 つずつ\n組み立てる", "Compiles each\nby itself"), at(compiled, 246.0), Middle);
    to.note(Say("名前の前に\n印を付ける", "Marks each\nname"), at(renamed, 246.0), Middle);
    (to, Say("C で書いた 2 つの製品が、どちらも mix という名前の関数を持つ。build.rs が 1 つずつ別に組み立てる。forge が、1 つめの名前の前に volund_p0_、2 つめの前に volund_p1_ を付けるので、互いにじゃまをせず、1 つのファイルに入る", "Two products in C each have a function with the name mix. build.rs compiles each of them by itself. forge puts volund_p0_ before the names of the first and volund_p1_ before those of the second, and both go into one file without getting in each other's way"))
}

// ---- For another program that runs the plugin (docs/spec.md, chapter 13) ----

fn guard(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 384.0);
    let (start, wall, end) = (236.0, 380.0, 560.0);
    let rows = [96.0, 176.0, 256.0, 336.0];
    to.line(&format!("M{wall} 62V370"), BOLD, 1.0);
    for (row, y) in rows.into_iter().enumerate() {
        let inside = match row {
            // scrambled: the line goes on, but nobody can follow it at a glance
            1 => "h18c30 0 44 -30 26 -38s-30 44 -4 52s58 -46 34 -56s-34 52 -4 58s60 -50 38 -58s-20 42 30 42H560",
            3 => "h180",
            _ => "",
        };
        let way = format!("M{start} {y}H{wall}{inside}");
        to.line(&way, THIN, 1.0);
        to.flow(&way, 5.0, if inside.is_empty() { 2.4 } else { 5.0 }, row as f32 * 0.7);
        to.dot(at(start, y), 6.0);
        if !inside.is_empty() {
            to.dot(at(end, y), 6.0);
        }
    }
    to.dot(at(wall, rows[1]), 10.0); // the secret number
    let left = [
        (Say("式の求め方と調整", "How the formula was found"), Say("手元に残る", "Stays with the maker")),
        (Say("大事な関数", "An important function"), Say("秘密の数で崩す", "Scrambled by a secret number")),
        (Say("ソースのファイル名", "Names of source files"), Say("戻す表は手元に残る", "The table stays with the maker")),
        (Say("プラグインにできること", "What it is able to do"), Say("隠さない", "Never hidden")),
    ];
    let right = [
        Say("入っていない", "Not in there"),
        Say("読みにくい。\n音は同じ", "Hard to follow.\nThe same sound"),
        Say("入っていない", "Not in there"),
        Say("だれでも読める", "Anyone can read it"),
    ];
    for (y, ((name, how), seen)) in rows.into_iter().zip(left.into_iter().zip(right)) {
        to.head(name, at(EDGE, y), Left);
        to.note(how, at(EDGE, y + 20.0), Left);
        to.note(seen, at(end + 20.0, y + 5.0), Left);
    }
    to.note(Say("作る人の手元", "With the maker"), at(EDGE, 40.0), Left);
    to.note(Say("forge", "forge"), at(wall, 40.0), Middle);
    to.note(Say("ファイルの中", "In the file"), at(end + 20.0, 40.0), Left);
    (to, Say("作る人からファイルへ入るとき、式の求め方と、ソースのファイル名は、作る人の手元に残る。大事な関数は、秘密の数で崩した形で入り、音は同じ。プラグインにできることは、だれでも読めるまま入る", "On its way from the maker into the file, how a formula was found and the names of the source files stay with the maker. An important function goes in scrambled by a secret number, and gives the same sound. What the plugin is able to do goes in as it is, for everyone to read"))
}
fn alone(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 452.0);
    let (start, supply, body, out, wave) = (216.0, 268.0, 392.0, 512.0, 580.0);
    for (row, y) in [104.0, 300.0].into_iter().enumerate() {
        to.line(&format!("M{start} {y}H{}M{} {y}H{out}", body - 50.0, body + 50.0), THIN, 1.0);
        to.flow(&format!("M{start} {y}H{}", body - 50.0), 5.0, 2.0, 0.0);
        to.flow(&format!("M{} {y}H{out}", body + 50.0), 5.0, 2.0, 0.0);
        [start, out].into_iter().for_each(|x| to.dot(at(x, y), 6.0));
        // the window of the product around it: the same in both
        to.line(&format!("M{} {}H{}V{}H{}Z", body - 50.0, y - 44.0, body + 50.0, y + 44.0, body - 50.0), THIN, 1.0);
        to.line(&format!("M{} {}A20 20 0 1 1 {} {}", body - 14.0, y + 14.0, body + 14.0, y + 14.0), BOLD, 1.0);
        // the same sound comes out. 40 steps, going up and down by a rule without sin(), whose last digit differs by OS
        let sound: String = (0..=40).map(|i| {
            let (turn, side) = ((i % 10) as f32 / 10.0, if i / 10 % 2 == 0 { -1.0 } else { 1.0 });
            format!("{}{} {:.1}", if i == 0 { "M" } else { "L" }, wave + 4.0 * i as f32, y + side * 4.0 * turn * (1.0 - turn) * (24.0 - 0.5 * i as f32))
        }).collect();
        to.line(&sound, BOLD, 1.0);
        if row == 0 {
            // the DAW is around everything
            to.line(&format!("M{} {}H{}V{}H{}Z", start - 26.0, y - 76.0, out + 26.0, y + 76.0, start - 26.0), THIN, 1.0);
        } else {
            // the supply between two clocks: full marks, and one more that may be left out or played twice
            (0..5).for_each(|i| to.line(&format!("M{} {}v28", supply + 9.0 * i as f32, y - 14.0), if i == 4 { BOLD } else { 2.5 }, 1.0));
            // keys come in from below, and what was set goes down into a file
            to.line(&format!("M{start} {}H{}V{}", y + 84.0, body - 24.0, y + 44.0), THIN, 1.0);
            to.dot(at(start, y + 84.0), 6.0);
            to.line(&format!("M{} {}V{}", body + 24.0, y + 44.0, y + 84.0), THIN, 1.0);
            to.dot(at(body + 24.0, y + 84.0), 6.0);
        }
    }
    to.head(Say("DAW の中", "In a DAW"), at(EDGE, 109.0), Left);
    to.note(Say("DAW が機器を開き、\n設定を残す", "The DAW opens the\ndevices and keeps\nwhat you set"), at(EDGE, 132.0), Left);
    to.head(Say("プログラムとして", "As a program"), at(EDGE, 305.0), Left);
    to.note(Say("どちらも自分で行う", "It does both by itself"), at(EDGE, 328.0), Left);
    to.note(Say("入力", "Input"), at(start - 4.0, 280.0), Left);
    to.note(Say("予備", "Supply"), at(supply, 336.0), Left);
    to.note(Say("出力", "Output"), at(out - 4.0, 280.0), Left);
    to.note(Say("鍵盤", "Keyboard"), at(start - 4.0, 408.0), Left);
    to.note(Say("設定のファイル", "The file with what you set"), at(body + 38.0, 389.0), Left);
    to.note(Say("どちらも、1 ビットも違わない", "The same, down to the bit"), at(wave + 160.0, 206.0), Right);
    (to, Say("製品は、DAW の中でも、1 つのプログラムとしても、同じ窓で、同じ音を出す。プログラムは、音の機器と鍵盤を自分で開き、設定を自分のファイルに残す。入力と出力が別の機器のときは、時計の進み方の違いを、あいだの小さな予備で受ける", "A product has the same window and makes the same sound in a DAW and as a program. The program opens the sound devices and the keyboard by itself, and keeps what you set in a file of its own. If the input and the output are two devices, a small supply between them takes up the difference between their clocks"))
}
// ---- How to write a blueprint (docs/blueprint.md) ----

fn blueprint(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 286.0);
    let (x, y, wide, tall) = (232.0, 62.0, 32.0, 26.0); // the table: 4 columns and 4 rows
    let (right, middle, turn, end) = (x + 4.0 * wide, y + 2.0 * tall, 470.0, 548.0);
    let idea = format!("M{EDGE} {middle}H{x}");
    to.line(&idea, BOLD, 1.0);
    to.head(Say("考え", "An idea"), at(EDGE, middle - 16.0), Left);
    to.head(Say("表", "The table"), at(x, y - 18.0), Left);
    for i in 0..5 {
        to.line(&format!("M{} {y}V{}", x + i as f32 * wide, y + 4.0 * tall), THIN, 1.0);
        to.line(&format!("M{x} {}H{right}", y + i as f32 * tall), THIN, 1.0);
    }
    // every cell is decided: either something happens, or it is written down that nothing does
    for cell in 0..15 {
        let (across, down) = (x + ((cell % 4) as f32 + 0.5) * wide, y + ((cell / 4) as f32 + 0.5) * tall);
        if cell % 3 == 0 { to.dot(at(across, down), 4.0) } else { to.line(&format!("M{} {down}h8", across - 4.0), THIN, 0.5) }
    }
    let missing = (right - 0.5 * wide, y + 3.5 * tall);
    to.red(&format!("M{} {}h{}v{}h-{}z", missing.0 - 0.5 * wide, missing.1 - 0.5 * tall, wide, tall, wide), 2.5, 1.0);
    for (row, what, how) in [
        (44.0, Say("コード", "The code"), Say("表を引く", "asks the table")),
        (middle, Say("図", "The figure"), Say("表から描く", "is drawn from it")),
        (184.0, Say("試験", "The tests"), Say("全部のマスをたどる", "go through every cell")),
    ] {
        let path = format!("M{right} {middle}C{turn} {middle} {} {row} {end} {row}", turn - 60.0);
        to.line(&path, THIN, 1.0);
        to.head(what, at(end + 16.0, row - 2.0), Left);
        to.note(how, at(end + 16.0, row + 17.0), Left);
        to.flow(&path, 5.0, 4.0, row / 60.0);
    }
    let back = format!("M{end} 252H{}C{} 252 {} 252 {} {}", missing.0 + 90.0, missing.0 + 30.0, missing.0, missing.0, y + 4.0 * tall + 6.0);
    to.red(&back, THIN, 1.0);
    to.head(Say("不具合が見つかった", "A bug is found"), at(end + 16.0, 250.0), Left);
    to.note(Say("先に、無かったマスを足す", "add the missing cell first"), at(end + 16.0, 269.0), Left);
    to.flow(&idea, 7.5, 4.0, 0.0);
    (to, Say("考えが 1 つの表になり、コード・図・試験が、同じ表を読む。不具合が見つかったら、表に戻って、無かったマスを足す", "An idea becomes one table. The code, the figure and the tests all read that table. When a bug is found, it goes back to the table, and the cell that was missing is added"))
}

/// The example in the same book: every cell of the button that holds the sound (src/tests/blueprint.rs)
fn freeze(english: bool) -> (Paper, Say) {
    let (row, top) = (54.0, 118.0);
    let mut to = Paper::new(english, top + row * 4.0 - 14.0);
    let left = |i: usize| 300.0 + 160.0 * i as f32;
    let mark = |to: &mut Paper, hold: Hold, x: f32, y: f32, shade: f32| {
        let quarters = |n: usize| {
            let ends = [(11.0, 0.0), (0.0, 11.0), (-11.0, 0.0), (0.0, -11.0)];
            ends[..n].iter().fold(format!("M{} {}", x + 11.0, y - 16.0), |path, (across, down)| format!("{path}A11 11 0 0 1 {} {}", x + 11.0 + across, y - 5.0 + down))
        };
        to.line(&quarters(4), THIN, shade * 0.5);
        match hold {
            Hold::Off => {}
            Hold::Filling => to.line(&quarters(2), 4.0, shade),
            Hold::Full => to.line(&quarters(4), 4.0, shade),
        }
    };
    for (i, hold) in HOLDS.iter().enumerate() {
        mark(&mut to, *hold, left(i), 42.0, 1.0);
        let name = match hold {
            Hold::Off => Say("切れている", "Off"),
            Hold::Filling => Say("ためている", "Filling"),
            Hold::Full => Say("いっぱい", "Full"),
        };
        to.head(name, at(left(i), 74.0), Left);
    }
    to.line(&format!("M{EDGE} 88H{}", WIDE - EDGE), THIN, 0.5);
    for (j, turn) in PUSHED.iter().enumerate() {
        let y = top + row * j as f32;
        let name = match turn {
            super::blueprint::Turn::Press => Say("ボタンを押す", "The button is pressed"),
            super::blueprint::Turn::Filled => Say("いっぱいになる", "The memory is full"),
            super::blueprint::Turn::Stop => Say("再生が止まる", "Playback stops"),
            super::blueprint::Turn::Release => Say("ボタンを離す", "The button is released"),
        };
        to.text(name, at(EDGE, y + 5.0), BODY, 1.0, Left);
        for (i, hold) in HOLDS.iter().enumerate() {
            let next = super::blueprint::next(*hold, *turn);
            mark(&mut to, next, left(i), y + 5.0, if next == *hold { 0.3 } else { 1.0 });
            if (*hold, *turn) == (Hold::Full, super::blueprint::Turn::Stop) {
                to.note(Say("記憶は空。\nためなおす", "Empty now,\nso it fills again"), at(left(i) + 36.0, y - 4.0), Left);
            }
        }
    }
    (to, Say("音をためるボタンの、全部のマス。横は 3 つの様子：切れている、ためている、いっぱい。縦は 4 つの出来事：押す、いっぱいになる、再生が止まる、離す。いっぱいのときに再生が止まると、またためるところから始まる", "Every cell of a button that holds the sound. Across, three states: off, filling and full. Down the side, four things that happen: pressed, the memory is full, playback stops, released. When playback stops while it is full, it goes back to filling"))
}

/// Where the keys go: every cell of its table (src/window/focus.rs)
fn focus(english: bool) -> (Paper, Say) {
    let (side, row, top) = (196.0, 36.0, 122.0);
    let mut to = Paper::new(english, top + row * 7.0 + 4.0);
    // The states that are possible in each home
    let columns = [(Home::Daw, Keys::Away), (Home::Daw, Keys::Here), (Home::Frame, Keys::Out), (Home::Frame, Keys::Early), (Home::Frame, Keys::Away), (Home::Frame, Keys::Here)];
    let left = |i: usize| EDGE + side + 86.0 * i as f32 + if i >= 2 { 14.0 } else { 0.0 };
    // A frame with the window in it, and a dot where the keys go: outside, on the frame, or in the window
    let mark = |to: &mut Paper, keys: Keys, x: f32, y: f32, shade: f32| {
        to.line(&format!("M{x} {y}h20v-16h-20z"), 1.0, shade);
        if matches!(keys, Keys::Away | Keys::Here) {
            to.line(&format!("M{} {}h11v-8h-11z", x + 4.5, y - 4.0), 1.0, shade);
        }
        let at = match keys {
            Keys::Out | Keys::Away => return,
            Keys::Early => (x + 10.0, y - 1.0),
            Keys::Here => (x + 10.0, y - 8.0),
        };
        to.line(&format!("M{} {}a1.8 1.8 0 1 0 3.6 0a1.8 1.8 0 1 0 -3.6 0", at.0 - 1.8, at.1), 3.6, shade);
    };
    to.head(Say("DAW の中", "In a DAW"), at(left(0), 24.0), Left);
    to.head(Say("1 つのプログラムとして", "As a program of its own"), at(left(2), 24.0), Left);
    for (i, (_, keys)) in columns.iter().enumerate() {
        mark(&mut to, *keys, left(i), 58.0, 1.0);
        let name = match keys {
            Keys::Out => Say("窓は\nまだない", "No window\nyet"),
            Keys::Early => Say("枠が\n先に持つ", "The frame\nhas them"),
            Keys::Away => Say("ほかの\n窓にある", "Elsewhere"),
            Keys::Here => Say("この窓に\nある", "Here"),
        };
        to.note(name, at(left(i), 76.0), Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 22.0, WIDE - EDGE), THIN, 0.5);
    for (j, turn) in MOVES.iter().enumerate() {
        let y = top + row * j as f32;
        let name = match turn {
            focus::Turn::Frame => Say("枠にキーが来る", "The frame gets the keys"),
            focus::Turn::Show => Say("窓が出る", "The window is shown"),
            focus::Turn::Write => Say("窓がキーを使う", "The window needs them"),
            focus::Turn::Rest => Say("もう使わない", "It needs them no more"),
            focus::Turn::Brought => Say("読み上げのため OS が渡す", "A reader brings them"),
            focus::Turn::Gone => Say("キーがほかへ移った", "The keys have gone elsewhere"),
            focus::Turn::Leave => Say("窓が隠れる、移る、閉じる", "It is hidden, moved or closed"),
        };
        to.text(name, at(EDGE, y + 1.0), BODY, 1.0, Left);
        for (i, (home, keys)) in columns.iter().enumerate() {
            let (next, act) = focus::next(*home, *keys, *turn);
            mark(&mut to, next, left(i), y + 4.0, if next == *keys && act == focus::Do::Nothing { 0.3 } else { 1.0 });
            let act = match act {
                focus::Do::Nothing => continue,
                focus::Do::Take => Say("受け取る", "takes"),
                focus::Do::Back => Say("返す", "returns"),
                focus::Do::Stop => Say("やめる", "stops"),
                focus::Do::Quit => Say("やめて\n返す", "stops,\nreturns"),
            };
            let lift = if act.1.contains('\n') { -8.0 } else { 0.0 };
            to.note(act, at(left(i) + 27.0, y + lift), Left);
        }
    }
    (to, Say(
        "キーボードのキーがどこへ行くか。横は、DAW の中の 2 つの様子と、1 つのプログラムとしての 4 つの様子。縦は、起こること 7 つ。DAW の中では、文字を打つあいだと、読み上げソフトがキーを持ってきたあいだだけ受け取って、返す。プログラムとしては、枠に来たキーをいつも受け取る。枠に先に来ていたら、窓が出たときに受け取る。読み上げのために OS が渡してきて、要らないときも返す。窓が閉じるときは、打ちかけのものをやめて返す",
        "Where the keys of the keyboard go. Across, two situations in a DAW and four as a program of its own. Down the side, seven things that happen. In a DAW, the window takes the keys only while something is typed or a screen reader has brought them, and returns them. As a program, it takes all that the frame gets. If the frame had them first, it takes them once it is shown. If the system brought the keys for a screen reader that does not need them, it returns them too. When the window is closed, it stops the typing and returns the keys",
    ))
}
/// The row of the devices: every cell of its table (src/view/foot.rs)
fn foot(english: bool) -> (Paper, Say) {
    let (side, step, row, top) = (300.0, 210.0, 34.0, 92.0);
    let mut to = Paper::new(english, top + row * 4.0 + 10.0);
    // The window, small: with its ring, or with the rows of a list in its place, and the row of the devices below
    let mark = |to: &mut Paper, stand: foot::Stand, x: f32, y: f32, shade: f32| {
        to.line(&format!("M{x} {y}h18v-13h-18z M{x} {}h18", y - 4.0), 1.0, shade);
        match stand {
            foot::Stand::Shut => to.line(&format!("M{} {}a2.5 2.5 0 1 1 4 0", x + 7.0, y - 6.0), 1.2, shade),
            foot::Stand::Open => to.line(&format!("M{} {}h7M{} {}h7M{} {}h6", x + 3.0, y - 10.5, x + 3.0, y - 7.0, x + 3.0, y - 1.5), 1.2, shade),
        }
    };
    let stands = [foot::Stand::Shut, foot::Stand::Open];
    for (i, stand) in stands.iter().enumerate() {
        let x = EDGE + side + step * i as f32;
        mark(&mut to, *stand, x, 34.0, 1.0);
        let name = match stand {
            foot::Stand::Shut => Say("つまみが見える", "The knobs\ncan be seen"),
            foot::Stand::Open => Say("一覧が開いている", "The list of a\ncolumn is open"),
        };
        to.text(name, at(x + 28.0, 28.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 26.0, WIDE - EDGE), THIN, 0.5);
    for (j, turn) in [foot::Turn::Column, foot::Turn::Same, foot::Turn::Row, foot::Turn::Away].iter().enumerate() {
        let y = top + row * j as f32;
        let name = match turn {
            foot::Turn::Column => Say("段の列を押す", "Presses a column of the row"),
            foot::Turn::Same => Say("一覧が開いている列を押す", "Presses the column of the open list"),
            foot::Turn::Row => Say("一覧から選ぶ", "Chooses in the list"),
            foot::Turn::Away => Say("Escape か、ほかの所を押す", "Presses Escape, or elsewhere"),
        };
        to.text(name, at(EDGE, y + 1.0), BODY, 1.0, Left);
        for (i, now) in stands.iter().enumerate() {
            let x = EDGE + side + step * i as f32;
            let (next, act) = foot::next(*now, *turn);
            let still = act == foot::Do::Nothing;
            mark(&mut to, next, x, y + 3.0, if still { 0.3 } else { 1.0 });
            let act = match act {
                foot::Do::Nothing => continue,
                foot::Do::Unfold => Say("その列の一覧を開く", "opens its list"),
                foot::Do::Fold => Say("閉じる。何も変わらない", "closes it, no change"),
                foot::Do::Take => Say("その機器で鳴らす", "plays through it"),
            };
            to.text(act, at(x + 28.0, y + 1.0), BODY, 1.0, Left);
        }
    }
    (to, Say("窓の下の段で、何をすると何が起きるか。列を押すと、つまみの場所に、その列の一覧が開く。選ぶと、その機器で鳴る。Escape か、ほかの所を押すと、何も変えずに閉じる", "What each action does in the row below the window. Pressing a column opens its list in the place of the knobs. Choosing a device plays through it. Escape, or a press elsewhere, closes the list and changes nothing"))
}
fn windowless(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 404.0);
    let (start, body, back, out, wave) = (206.0, 330.0, 470.0, 540.0, 580.0);
    for (row, y) in [176.0, 332.0].into_iter().enumerate() {
        let way = format!("M{start} {y}H{out}");
        to.line(&way, THIN, 1.0);
        to.flow(&way, 5.0, 4.0, 0.0);
        to.dot(at(body, y), 9.0);
        to.dot(at(out, y), 6.0);
        // the same sound at the end of both. 40 steps, going up and down by a rule without sin(), whose last digit differs by OS
        let sound: String = (0..=40).map(|i| {
            let (turn, side) = ((i % 10) as f32 / 10.0, if i / 10 % 2 == 0 { -1.0 } else { 1.0 });
            format!("{}{} {:.1}", if i == 0 { "M" } else { "L" }, wave + 4.0 * i as f32, y + side * 4.0 * turn * (1.0 - turn) * (24.0 - 0.5 * i as f32))
        }).collect();
        to.line(&sound, BOLD, 1.0);
        // the replay memory, with a switch in its way
        let (low, left) = (y + 34.0, body + 50.0);
        to.line(&format!("M{left} {y}V{low}H{}M{back} {y}V{low}H{}", left + 26.0, back - 26.0), THIN, 1.0);
        let arm = if row == 0 { low } else { low - 20.0 };
        to.line(&format!("M{} {low}L{} {arm}", back - 26.0, left + if row == 0 { 26.0 } else { 32.0 }), BOLD, 1.0);
        [left + 26.0, back - 26.0].into_iter().for_each(|x| to.dot(at(x, low), 4.0));
    }
    // the window hangs on the product only in the first row
    to.line(&format!("M{body} 167V108"), THIN, 1.0);
    to.line(&format!("M{} 24H{}V108H{}Z", body - 56.0, body + 56.0, body - 56.0), THIN, 1.0);
    to.line(&format!("M{} 82A22 22 0 1 1 {} 82", body - 14.0, body + 14.0), BOLD, 1.0);
    to.note(Say("窓", "The window"), at(body + 72.0, 70.0), Left);
    to.note(Say("再生の記憶", "The replay memory"), at(back + 12.0, 214.0), Left);
    to.head(Say("ふつうの組み立て", "The usual build"), at(EDGE, 181.0), Left);
    to.head(Say("--no-window", "--no-window"), at(EDGE, 337.0), Left);
    to.note(Say("記憶は、呼ぶ側が止める", "The memory, turned off\nby the program outside"), at(EDGE, 360.0), Left);
    to.note(Say("どちらも、1 ビットも違わない", "The same, down to the bit"), at(wave + 160.0, 392.0), Right);
    (to, Say("窓を入れない組み立ては、ふつうの組み立てから窓だけを除いたもの。再生の記憶は、プラグインを動かすプログラムが止められる。どちらでも、音は 1 ビットも違わない", "A build without the window leaves out the window and nothing else. The program that runs the plugin can turn off the replay memory. Either way the sound is the same, down to the bit"))
}

// ---- Numbers that are not knobs (docs/spec.md, 6.6) ----

fn saved(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 336.0);
    let cell = |i: usize| 188.0 + 110.0 * i as f32;
    let (kept, block, opened) = (cell(1) + 36.0, cell(1) + 78.0, cell(3) + 40.0);
    let (own, project) = (130.0, 240.0); // the heights of the two rows
    for i in 0..=5 {
        to.line(&format!("M{} 84V160", cell(i)), THIN, 0.3);
    }
    to.text(Say("製品が覚える\ncx.keep()", "The product keeps\ncx.keep()"), at(kept, 24.0), BODY, 1.0, Middle);
    to.note(Say("格子", "Grid cell"), at((cell(4) + cell(5)) / 2.0, 76.0), Middle);
    to.head(Say("製品が読む数", "The product reads"), at(EDGE, own + 5.0), Left);
    to.head(Say("プロジェクト", "The project"), at(EDGE, project + 5.0), Left);
    // three levels: what was there, what the product kept, what the opened project holds
    to.line(&format!("M{} {}H{}V{}H{}V{own}H{}", cell(0), own + 18.0, cell(2), own - 18.0, cell(4), WIDE - EDGE), BOLD, 1.0);
    to.line(&format!("M{} {}H{block}V{}H{opened}V{project}H{}", cell(0), project + 18.0, project - 18.0, WIDE - EDGE), BOLD, 1.0);
    for (path, dot, late) in [(format!("M{kept} {}V{}Q{kept} {project} {block} {}", own + 18.0, own + 62.0, project), at(kept, own + 18.0), 0.0), (format!("M{opened} {project}V{}Q{opened} {own} {} {own}", project - 48.0, cell(4)), at(opened, project), 1.5)] {
        to.line(&path, THIN, 1.0);
        to.dot(dot, 6.0);
        to.flow(&path, 6.0, 3.0, late);
    }
    to.note(Say("ブロックの終わりに入る。\n保存すると、この数が残る", "Arrives at the end of the block.\nThis is what gets saved"), at(block, project + 48.0), Middle);
    to.note(Say("プロジェクトを開くか、音色を選ぶ。\n次の格子から変わる", "A project is opened or a sound chosen.\nIt changes from the next grid cell"), at(opened + 56.0, project + 48.0), Middle);
    (to, Say("製品が覚えた数は次の格子から使え、プロジェクトに入る。開いたプロジェクトや選んだ音色の数も、次の格子から使える", "What the product keeps is there from the next grid cell and goes into the project, and what an opened project or a chosen sound holds is there from the next grid cell"))
}

// ---- How volund listen tells a fault from a good sound (docs/spec.md 16.1) ----

/// How two finished sounds lie over each other when `volund listen` compares them
fn laid(english: bool) -> (Paper, Say) {
    let (bars, words, top, row) = (150.0, 540.0, 100.0, 112.0);
    let mut to = Paper::new(english, top + row * 5.0 - 30.0);
    to.head(Say("2 つを重ねる", "The two laid over each other"), at(bars, 32.0), Left);
    to.note(Say("上が 1 つ目、下が 2 つ目のファイル", "The first file above, the second below"), at(bars, 54.0), Left);
    to.head(Say("何と答えるか", "What is said"), at(words, 32.0), Left);
    // The name; the first and the second file, from where to where; what is said in two lines
    let rows = [
        (Say("遅れて来る", "Later"), [(40.0, 340.0), (0.0, 340.0)], Say("前の分が、ずれ", "What comes before is the shift"), Say("そのほかは同じ", "Otherwise the same")),
        (Say("早く終わる", "Ends earlier"), [(0.0, 340.0), (0.0, 200.0)], Say("重なる所は同じ", "The same in what both have"), Say("後ろの分が足りない", "The rest is missing")),
        (Say("数でない値", "Not a number"), [(0.0, 340.0), (0.0, 340.0)], Say("両方とも 0 として比べる", "Taken as 0 in both"), Say("いくつあるかも知らせる", "How many there are is told")),
        (Say("空", "Empty"), [(0.0, 340.0), (0.0, 0.0)], Say("比べられる所がない", "Nothing to compare"), Say("似かたは null", "alike is null")),
        (Say("1 ビットの差", "One bit"), [(0.0, 340.0), (0.0, 340.0)], Say("最初の違いは first_bit", "The first one is first_bit"), Say("ずらす前に、そのまま比べる", "Before anything is moved")),
    ];
    for (k, (name, [first, second], one, two)) in rows.into_iter().enumerate() {
        let y = top + row * k as f32;
        to.head(name, at(EDGE, y + 15.0), Left);
        for ((from, end), y) in [(first, y), (second, y + 20.0)] {
            if end > from {
                to.line(&format!("M{} {y}H{}", bars + from, bars + end), BOLD, 1.0);
            } else {
                to.line(&format!("M{bars} {}v12", y - 6.0), THIN, 1.0);
            }
        }
        // What is there in both
        let (from, end) = (bars + first.0.max(second.0), bars + first.1.min(second.1));
        if end > from {
            to.line(&format!("M{from} {}v10M{end} {}v10M{from} {}H{end}", y + 34.0, y + 34.0, y + 39.0), THIN, 0.5);
        }
        if k == 0 {
            to.note(Say("両方にある所", "In both"), at((from + end) / 2.0, y + 60.0), Middle);
        }
        if k == 2 || k == 4 {
            to.red(&format!("M{} {}v28", bars + 220.0, y + 6.0), 3.0, 1.0);
        }
        to.text(one, at(words, y + 5.0), BODY, 1.0, Left);
        to.note(two, at(words, y + 28.0), Left);
    }
    (to, Say(
        "2 つのファイルの重なり方 5 つ。2 つ目が遅れて来るとき、1 つ目が始まる前の分が、ずれ。早く終わるときは、1 つ目の残りが足りない分。数でない値は、どちらのファイルでも 0 として比べ、あることを知らせる。空のファイルには、比べられる所がない。同じでない最初のビットは、このどれよりも前に、ファイルのままで探す。",
        "Two files laid over each other in five ways. When the second comes later, what it has before the first begins is the shift. When it ends earlier, the rest of the first is missing. A value that is not a number counts as 0, in both files, and is told. An empty file has nothing to compare. The first different bit is looked for before all this, in the files as they are.",
    ))
}

fn listen(english: bool) -> (Paper, Say) {
    const STEPS: usize = 250; // one for each pixel from left to right
    let (fault, fine, top, row) = (170.0, 490.0, 84.0, 104.0);
    let mut to = Paper::new(english, top + row * 5.0 - 32.0);
    to.head(Say("見つける傷", "A fault that is found"), at(fault, 28.0), Left);
    to.head(Say("似ているが、正常な音", "Similar, but a good sound"), at(fine, 28.0), Left);
    // `turns` waves over the whole width. Turned step by step, because the last digit of sin() differs by OS
    let wave = |turns: usize| -> Vec<f64> {
        let (s, c) = (0.025130095443337482, 0.9996841892832999); // 1/250 of 360 degrees
        let (mut sin, mut cos) = (0.0_f64, 1.0_f64);
        let all: Vec<f64> = (0..STEPS).map(|_| {
            let now = sin;
            (sin, cos) = (sin * c + cos * s, cos * c - sin * s);
            now
        }).collect();
        (0..=STEPS).map(|i| all[i * turns % STEPS]).collect()
    };
    let path = |x: f32, y: f32, of: &dyn Fn(usize) -> f64, from: usize, to: usize| -> String {
        (from..=to).map(|i| format!("{}{} {:.1}", if i == from { "M" } else { "L" }, x + i as f32, f64::from(y) - 22.0 * of(i))).collect()
    };
    let (quick, slow) = (wave(5), wave(1));
    let fade = |i: usize| (1.0 - i as f64 / 200.0).max(0.0);
    let rows = [
        (Say("段差", "Step"), Say("両側がつながらない", "The two sides do not join"), Say("太鼓の始まりは、折れ曲がるだけ", "The start of a drum only bends")),
        (Say("音切れ", "Gap"), Say("大きいまま止まる", "Stops at full level"), Say("音の終わりは、消えていく", "The end of a note fades")),
        (Say("振り切れ", "Clipping"), Say("平らな所にぶつかる", "Runs into a flat top"), Say("ゆっくりした波は、曲がって戻る", "A slow wave turns around")),
        (Say("直流", "DC"), Say("どの 1 秒でも、同じ側に寄る", "On the same side in every second"), Say("低い音は、両側に行き来する", "A low note goes to both sides")),
        (Say("ずれ", "Shift"), Say("2 つを重ねると、合わない", "The two files do not cover each other"), Say("戻して重なれば、同じ音", "Moved back, they are the same sound")),
    ];
    for (k, (name, why, good)) in rows.into_iter().enumerate() {
        let y = top + row * k as f32;
        to.head(name, at(EDGE, y + 5.0), Left);
        to.note(why, at(fault, y + 48.0), Left);
        to.note(good, at(fine, y + 48.0), Left);
        for x in [fault, fine] {
            to.line(&format!("M{x} {y}h{STEPS}"), THIN, 0.3);
        }
        match k {
            0 => {
                let after = |i: usize| quick[(i + 28) % STEPS];
                let (old, new) = (y - 22.0 * quick[112] as f32, y - 22.0 * after(112) as f32);
                to.line(&path(fault, y, &|i| quick[i], 0, 112), 2.5, 1.0);
                to.line(&path(fault, y, &after, 112, STEPS), 2.5, 1.0);
                to.red(&format!("M{} {old:.1}V{new:.1}", fault + 112.0), 2.5, 1.0);
                to.line(&path(fine, y, &|i| if i < 100 { 0.0 } else { quick[i - 100] * fade(i - 100) }, 0, STEPS), 2.5, 1.0);
            }
            1 => {
                to.line(&path(fault, y, &|i| quick[i], 0, 87), 2.5, 1.0);
                to.red(&format!("M{} {:.1}V{y}h50V{:.1}", fault + 87.0, y - 22.0 * quick[87] as f32, y - 22.0 * quick[137] as f32), 2.5, 1.0);
                to.line(&path(fault, y, &|i| quick[i], 137, STEPS), 2.5, 1.0);
                to.line(&path(fine, y, &|i| quick[i] * fade(i), 0, STEPS), 2.5, 1.0);
            }
            2 => {
                let cut = |i: usize| (quick[i] * 1.7).clamp(-1.0, 1.0);
                to.line(&path(fault, y, &cut, 0, STEPS), 2.5, 1.0);
                let is_flat = |i: usize| i <= STEPS && cut(i).abs() == 1.0;
                for from in (1..STEPS).filter(|&i| is_flat(i) && !is_flat(i - 1)) {
                    let long = (from..=STEPS).take_while(|&i| is_flat(i)).count() - 1;
                    to.red(&format!("M{} {:.1}h{long}", fault + from as f32, y - 22.0 * cut(from) as f32), 2.5, 1.0);
                }
                to.line(&path(fine, y, &|i| slow[i], 0, STEPS), 2.5, 1.0);
            }
            3 => {
                to.line(&path(fault, y, &|i| 0.55 + 0.45 * quick[i], 0, STEPS), 2.5, 1.0);
                to.red(&format!("M{fault} {:.1}h{STEPS}", y - 22.0 * 0.55), THIN, 1.0);
                to.line(&path(fine, y, &|i| 0.6 * slow[i] + 0.4 * quick[i], 0, STEPS), 2.5, 1.0);
            }
            _ => {
                to.line(&path(fault, y, &|i| quick[i], 0, STEPS), 2.5, 1.0);
                to.red(&path(fault, y, &|i| if i < 12 { 0.0 } else { quick[i - 12] }, 0, STEPS), THIN, 1.0);
                to.line(&path(fine, y, &|i| quick[i], 0, STEPS), 2.5, 1.0);
            }
        }
    }
    let title = Say(
        "5 つの傷と、正常な音との見分け方。段差はつながらないが、太鼓の始まりは折れ曲がるか、大きくなるだけ。音切れは大きいまま止まるが、音の終わりは消えていく。振り切れは平らな所にぶつかるが、ゆっくりした波は曲がって戻る。直流は、どの 1 秒でも同じ側に寄っている。ずれは、2 つのファイルを重ねると分かる。",
        "Five faults and how each is told from a good sound. A step does not join, while the start of a drum only bends or gets louder. A gap stops at full level, while the end of a note fades. Clipping runs into a flat top, while a slow wave turns around. DC stays on one side in every second. A shift shows when the two files are laid over each other.",
    );
    (to, title)
}

// ---- What volund listen sends through the product, and what it reads from what comes out (docs/spec.md 16.1) ----

fn probe(english: bool) -> (Paper, Say) {
    const STEPS: usize = 180;
    let (sent, out, read, top, row) = (150.0_f32, 372.0_f32, 590.0, 92.0, 92.0);
    let wide = STEPS as f32;
    let mut to = Paper::new(english, top + row * 6.0 - 40.0);
    to.head(Say("入れる音", "What goes in"), at(sent, 28.0), Left);
    to.head(Say("製品から出る音", "What comes out"), at(out, 28.0), Left);
    to.head(Say("読み取るもの", "What it tells"), at(read, 28.0), Left);
    // 4 waves over the whole width, turned step by step: the last digit of sin() differs by OS
    let (s, c) = (0.13917310096006544_f64, 0.9902680687415704_f64); // 1/45 of 360 degrees
    let (mut sin, mut cos) = (0.0_f64, 1.0_f64);
    let wave: Vec<f64> = (0..=STEPS).map(|_| {
        let now = sin;
        (sin, cos) = (sin * c + cos * s, cos * c - sin * s);
        now
    }).collect();
    let path = |x: f32, y: f32, of: &dyn Fn(usize) -> f64| -> String {
        (0..=STEPS).map(|i| format!("{}{} {:.1}", if i == 0 { "M" } else { "L" }, x + i as f32, f64::from(y) - 24.0 * of(i))).collect()
    };
    let bars = |x: f32, y: f32, all: &[(f32, f32)]| -> String { all.iter().map(|(at, tall)| format!("M{:.1} {y}v{:.1}", x + at, -tall)).collect() };
    let rows = [
        (Say("1 kHz", "1 kHz"), Say("音量、歪み、倍音", "Level, distortion,\nharmonics")),
        (Say("31 の高さ", "31 pitches"), Say("周波数特性", "Frequency response")),
        (Say("高い音", "A high tone"), Say("折り返し雑音：半分のレート\nから、戻ってくる倍音", "Aliasing: harmonics that\ncome back at half the rate")),
        (Say("1 サンプル", "One sample"), Say("遅延、残響", "Latency, reverb")),
        (Say("小、大、小", "Quiet, loud,\nquiet"), Say("アタック、リリース", "Attack and release")),
        (Say("無音", "Silence"), Say("雑音", "Noise")),
    ];
    for (k, (name, what)) in rows.into_iter().enumerate() {
        let y = top + row * k as f32;
        // A wave has its middle on the line, and a bar stands on it
        let line = if matches!(k, 1..=3) { y + 20.0 } else { y };
        let lines = |text: Say, english: bool| if english { text.1 } else { text.0 }.matches('\n').count() as f32;
        to.head(name, at(EDGE, y + 5.0 - 10.0 * lines(name, english)), Left);
        to.note(what, at(read, y + 5.0 - 9.0 * lines(what, english)), Left);
        for x in [sent, out] {
            to.line(&format!("M{x} {line}h{STEPS}"), THIN, 0.3);
        }
        to.line(&format!("M{} {y}h14m-5 -5l5 5l-5 5", (sent + wide + out) / 2.0 - 7.0), THIN, 0.6);
        match k {
            0 => {
                to.line(&path(sent, y, &|i| 0.9 * wave[i]), 2.5, 1.0);
                to.line(&path(out, y, &|i| (1.7 * wave[i]).clamp(-0.9, 0.9)), 2.5, 1.0);
            }
            1 => {
                let places = (0..16).map(|i| 6.0 + 11.2 * i as f32);
                let tall = |i: usize| match i {
                    0..=3 => [10.0, 18.0, 24.0, 28.0][i],
                    4..=10 => 30.0,
                    _ => [28.0, 25.0, 20.0, 14.0, 8.0][i - 11],
                };
                to.line(&bars(sent, line, &places.clone().map(|x| (x, 30.0)).collect::<Vec<_>>()), 4.0, 1.0);
                to.line(&bars(out, line, &places.enumerate().map(|(i, x)| (x, tall(i))).collect::<Vec<_>>()), 4.0, 1.0);
            }
            2 => {
                to.line(&bars(sent, line, &[(50.0, 38.0)]), 4.0, 1.0);
                to.line(&bars(out, line, &[(50.0, 38.0), (100.0, 26.0), (150.0, 18.0)]), 4.0, 1.0);
                to.red(&bars(out, line, &[(160.0, 13.0), (110.0, 9.0), (60.0, 6.0)]), 4.0, 1.0);
                to.line(&format!("M{} {}v52", out + wide, line - 46.0), THIN, 0.6); // half the sample rate
            }
            3 => {
                to.line(&bars(sent, line, &[(8.0, 38.0)]), 4.0, 1.0);
                let echoes: Vec<(f32, f32)> = (0..9).map(|i| (30.0 + 17.0 * i as f32, [38.0, 28.0, 20.5, 15.0, 11.0, 8.0, 6.0, 4.3, 3.0][i])).collect();
                to.line(&bars(out, line, &echoes), 4.0, 1.0);
                to.line(&format!("M{} {}h22m0 -4v8m-22 -8v8", out + 8.0, line + 10.0), THIN, 0.6); // how late
            }
            4 => {
                let is_loud = |i: usize| (60..120).contains(&i);
                to.line(&path(sent, y, &|i| wave[i * 5 % STEPS] * if is_loud(i) { 0.95 } else { 0.25 }), 1.8, 1.0);
                let mut gain = 1.0_f64;
                let size: Vec<f64> = (0..=STEPS).map(|i| {
                    gain += if is_loud(i) { (0.45 - gain) * 0.12 } else { (1.0 - gain) * 0.06 };
                    gain * if is_loud(i) { 0.95 } else { 0.25 }
                }).collect();
                to.line(&path(out, y, &|i| wave[i * 5 % STEPS] * size[i]), 1.8, 1.0);
            }
            _ => {
                let mut dice = 1_u32;
                let hiss: Vec<f64> = (0..=STEPS).map(|_| {
                    dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    f64::from(dice as i32) / 2_147_483_648.0 * 0.16
                }).collect();
                to.line(&path(sent, y, &|_| 0.0), 2.5, 1.0);
                to.line(&path(out, y, &|i| hiss[i]), 1.8, 1.0);
            }
        }
    }
    let title = Say(
        "製品に入れる 6 つの音と、出た音から読み取るもの。1 kHz からは音量・歪み・倍音。31 の高さの音からは周波数特性。高い音からは、サンプルレートの半分で戻ってくる倍音、つまり折り返し雑音。1 サンプルの音からは、遅延と残響。小さい音から大きい音、また小さい音からは、アタックとリリース。無音からは、製品が出す雑音。",
        "Six sounds that go into the product, and what is read from what comes out. 1 kHz tells the level, the distortion and the harmonics. 31 pitches tell the frequency response. A high tone tells the aliasing, which is harmonics that come back at half the sample rate. One sample tells the latency and the reverb. A sound that is quiet, loud and quiet again tells attack and release. Silence tells the noise that the product makes itself.",
    );
    (to, title)
}

// ---- What --install does with what is already there (docs/spec.md, chapter 13) ----

/// The results of several systems side by side (docs/spec.md 16.4)
fn gather(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 268.0);
    let (left, join, first) = (150.0, 190.0, 230.0);
    let (top, step) = (64.0, 44.0);
    let middle = top + step;
    to.note(Say("環境ごとの報告", "A report from each system"), at(EDGE, 30.0), Left);
    for (i, name) in ["Linux", "macOS", "Windows"].into_iter().enumerate() {
        let y = top + step * i as f32;
        to.text(Say(name, name), at(EDGE, y + 5.0), BODY, 1.0, Left);
        let way = format!("M{left} {y}H{join}V{middle}H{first}");
        to.line(&way, BOLD, 1.0);
        to.flow(&way, 7.5, 3.0, i as f32 * 0.6);
    }
    let asks = [
        (first, Say("落ちた検査は", "Did a check fail?"), Say("", ""), Say("ある", "Yes"), Say("不合格", "Failed")),
        (first + 150.0, Say("そろっているか", "All there, all the same?"), Say("ソース、曲、環境、形式", "source, songs, systems, formats"), Say("いいえ", "No"), Say("決められない", "Undecided")),
        (first + 352.0, Say("曲は完全に同じか", "Songs to the bit?"), Say("", ""), Say("いいえ", "No"), Say("許した差の中", "Within the limit")),
    ];
    let low = middle + 92.0;
    for (x, ask, more, no, end) in asks {
        to.dot(at(x, middle), 7.5);
        to.head(ask, at(x, middle - 34.0), Left);
        to.note(more, at(x, middle - 16.0), Left);
        to.line(&format!("M{x} {middle}V{low}"), THIN, 0.6);
        to.note(no, at(x + 12.0, middle + 50.0), Left);
        to.head(end, at(x, low + 24.0), Left);
    }
    let last = asks[2].0;
    let end = last + 150.0;
    to.line(&format!("M{first} {middle}H{end}"), BOLD, 1.0);
    to.dot(at(end, middle), 7.5);
    to.head(Say("1 ビットも違わない", "Bit-identical"), at(end, middle + 30.0), Right);
    to.note(Say("曲を見ていないときも、「決められない」", "If the songs were skipped, it is undecided too"), at(asks[1].0, low + 46.0), Left);
    (to, Say("いくつもの環境の結果を並べる", "The results of several systems side by side"))
}

/// How far before a place to start (docs/spec.md 8.4)
fn history(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 268.0);
    let (song, place, end) = (190.0, 540.0, 732.0);
    let start = place - 130.0;
    let (first, second) = (74.0, 158.0);
    to.head(Say("曲の初めから", "From the start"), at(EDGE, first + 5.0), Left);
    to.head(Say("途中から", "From the middle"), at(EDGE, second + 5.0), Left);
    to.note(Say("曲の初め", "Start of the song"), at(song, 34.0), Left);
    to.note(Say("ほしい場所", "The place"), at(place, 34.0), Middle);
    to.line(&format!("M{place} 46V{}", second + 46.0), THIN, 0.5);
    to.line(&format!("M{song} {first}H{place}M{start} {second}H{place}"), THIN, 1.0);
    to.line(&format!("M{place} {first}H{end}M{place} {second}H{end}"), BOLD, 1.0);
    to.dot(at(song, first), 7.5);
    to.dot(at(start, second), 7.5);
    to.note(Say("reset() のあとの状態", "The state after reset()"), at(start - 16.0, second + 5.0), Right);
    let low = second + 40.0;
    to.line(&format!("M{start} {}V{}M{start} {low}H{place}", low - 6.0, low + 6.0), THIN, 1.0);
    to.head(Say("history() サンプル", "history() samples"), at((start + place) * 0.5, low + 26.0), Middle);
    to.note(Say("1 ビットも違わない", "The same to the last bit"), at((place + end) * 0.5, (first + second) * 0.5 + 5.0), Middle);
    (to, Say("曲の途中から始める", "Starting in the middle of a song"))
}

/// Where the sound of each drum goes (docs/spec.md 5.8)
fn outputs(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 262.0);
    let (left, right, end) = (210.0, 470.0, 560.0);
    let (top, step) = (64.0, 48.0);
    let main = top + 3.2 * step;
    to.note(Say("製品", "The product"), at(EDGE, 30.0), Left);
    to.note(Say("DAW が開いている出力", "What the DAW has opened"), at(right, 30.0), Left);
    for (i, (name, is_on)) in [("Kick", true), ("Snare", true), ("Hat", false)].into_iter().enumerate() {
        let y = top + step * i as f32;
        to.head(Say(name, name), at(EDGE, y + 5.0), Left);
        to.note(Say("add_to()", "add_to()"), at(left - 16.0, y + 5.0), Right);
        to.dot(at(left, y), 7.5);
        if is_on {
            let way = format!("M{left} {y}H{end}");
            to.line(&way, BOLD, 1.0);
            to.flow(&way, 7.5, 3.0, i as f32 * 0.6);
            to.dot(at(right, y), 7.5);
            to.note(Say("別のトラック", "A track of its own"), at(end + 14.0, y + 5.0), Left);
        } else {
            to.line(&format!("M{right} {y}H{end}"), THIN, 0.5);
            to.note(Say("切ってある", "Switched off"), at(end + 14.0, y + 5.0), Left);
            let way = format!("M{left} {y}H{}V{main}H{end}", (left + right) * 0.5);
            to.line(&way, BOLD, 1.0);
            to.flow(&way, 7.5, 3.0, i as f32 * 0.6);
        }
    }
    to.dot(at(right, main), 7.5);
    to.head(Say("本線", "The main output"), at(end + 14.0, main + 5.0), Left);
    (to, Say("切ってある出力の音は本線へ行く", "The sound of an output that is off goes to the main one"))
}

/// A kept sound, played again (docs/design.md 12)
fn repeat(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 340.0);
    let (left, join, product, out) = (196.0, 236.0, 300.0, 470.0);
    let (top, step) = (64.0, 44.0);
    let middle = top + step;
    to.note(Say("フォルダ", "In the folder"), at(EDGE, 30.0), Left);
    for (i, name) in [Say("保存した状態", "The saved state"), Say("通す音", "The sound that goes in"), Say("つまみの動き・音符", "Moves and notes")].into_iter().enumerate() {
        let y = top + step * i as f32;
        to.text(name, at(EDGE, y + 5.0), BODY, 1.0, Left);
        let way = format!("M{left} {y}H{join}V{middle}H{product}");
        to.line(&way, BOLD, 1.0);
        to.flow(&way, 7.5, 3.0, i as f32 * 0.6);
    }
    to.note(Say("新しいプロセス", "A new process"), at(product, 30.0), Left);
    to.dot(at(product, middle), 7.5);
    to.head(Say("製品", "The product"), at(product + 18.0, middle - 14.0), Left);
    to.line(&format!("M{product} {middle}H{out}"), BOLD, 1.0);
    to.dot(at(out, middle), 7.5);
    to.head(Say("出た音", "What comes out"), at(out, middle - 14.0), Left);
    to.line(&format!("M{out} {middle}h98"), THIN, 0.5);
    to.head(Say("フォルダの音と比べる", "Compare"), at(out + 110.0, middle + 5.0), Left);
    to.note(Say("", "with the sound in the folder"), at(out + 110.0, middle + 25.0), Left);
    // the second time
    let low = middle + 2.5 * step;
    to.line(&format!("M{product} {middle}V{low}H{out}"), BOLD, 1.0);
    to.dot(at(out, low), 7.5);
    to.line(&format!("M{out} {low}V{}", middle + 12.0), THIN, 0.5);
    to.note(Say("別の設定で鳴らし、", "Plays with other settings,"), at(product + 18.0, low + 26.0), Left);
    to.note(Say("状態を読み直して、もう 1 度", "loads the state again, and repeats it"), at(product + 18.0, low + 46.0), Left);
    to.head(Say("1 回目と比べる", "Compare with the first time"), at(out + 18.0, low + 5.0), Left);
    (to, Say("残した音を鳴らし直す流れ", "How a kept sound is played again"))
}

/// What decides the number of the sound, and what does not (docs/design.md 14.2)
fn engine(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 440.0);
    let (left, join, number, files) = (256.0, 306.0, 356.0, 510.0);
    let (top, step) = (64.0, 44.0);
    let middle = top + step * 1.5;
    to.note(Say("音を決めるもの", "What decides the sound"), at(EDGE, 30.0), Left);
    let counts = [
        Say("製品のソースと、それが読むファイル", "The source, and the files it reads"), Say("音に届く設定", "The settings that reach the sound"),
        Say("ほかのライブラリ", "Other libraries"), Say("VOLUND の音の部分", "The sound part of VOLUND"),
    ];
    for (i, name) in counts.into_iter().enumerate() {
        let y = top + step * i as f32;
        to.text(name, at(EDGE, y + 5.0), BODY, 1.0, Left);
        let way = format!("M{left} {y}H{join}V{middle}H{number}");
        to.line(&way, BOLD, 1.0);
        to.flow(&way, 7.5, 3.0, i as f32 * 0.6);
    }
    to.dot(at(number, middle), 7.5);
    to.head(Say("engine", "engine"), at(number + 18.0, middle + 5.0), Left);
    to.line(&format!("M{} {middle}H{}M{files} {}V{}", number + 92.0, files, middle - 44.0, middle + 44.0), THIN, 0.5);
    for (y, name) in [(middle - 44.0, "Windows, x86"), (middle + 44.0, "macOS, ARM")] {
        to.line(&format!("M{files} {y}h20"), THIN, 0.5);
        to.head(Say(name, name), at(files + 32.0, y - 2.0), Left);
        to.note(Say("別のファイル、同じ engine", "Another file, the same engine"), at(files + 32.0, y + 18.0), Left);
    }
    let under = top + step * 4.0 + 36.0;
    to.note(Say("数に入らないもの", "What does not count"), at(EDGE, under - 34.0), Left);
    for (i, name) in [Say("名前・説明文・バージョン", "Names, help texts, the version"), Say("窓の見た目", "The look of the window"), Say("OS と CPU", "The system and the CPU")].into_iter().enumerate() {
        let y = under + step * i as f32;
        to.text(name, at(EDGE, y + 5.0), BODY, 1.0, Left);
        to.line(&format!("M{left} {y}H{}", join - 20.0), THIN, 0.5);
        to.line(&format!("M{} {}v24", join - 20.0, y - 12.0), THIN, 1.0);
    }
    (to, Say("音の番号に入るものと、入らないもの", "What goes into the number of the sound, and what does not"))
}

fn install(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 356.0);
    let (left, right, top, step) = (292.0, 470.0, 96.0, 68.0);
    to.note(Say("DAW が探すフォルダの、同じ名前の所に", "In the folder the DAW looks in,\nunder the same name"), at(EDGE, 30.0), Left);
    to.note(Say("volund forge --install がすること", "What volund forge --install does"), at(right + 24.0, 30.0), Left);
    let rows = [
        (Say("何もない", "Nothing"), Say("", ""), Say("置く", "Copies"), Say("", "")),
        (Say("前に置いたもの", "Put there before"), Say("build/installed.txt に残っている", "It is in build/installed.txt"), Say("置き替える", "Replaces"), Say("名前を変えていたら、前のものは取り除く", "One under an earlier name goes")),
        (Say("同じ製品", "The same plugin"), Say("plugin.id が同じ", "It has the same plugin.id"), Say("置き替える", "Replaces"), Say("", "")),
        (Say("ほかの人のもの", "Someone else's"), Say("どちらでもない", "It is neither"), Say("触らない", "Does not touch it"), Say("何も置かずに知らせる", "Copies nothing, and tells you")),
    ];
    for (i, (there, why, done, more)) in rows.into_iter().enumerate() {
        let y = top + step * i as f32;
        let lift = |more: &Say| if more.0.is_empty() { 5.0 } else { -4.0 };
        to.head(there, at(EDGE, y + lift(&why)), Left);
        to.head(done, at(right + 24.0, y + lift(&more)), Left);
        to.note(why, at(EDGE, y + 17.0), Left);
        to.note(more, at(right + 24.0, y + 17.0), Left);
        if i == 3 {
            // it stops before the folder
            let stop = right - 40.0;
            to.line(&format!("M{left} {y}H{stop}"), THIN, 0.5);
            to.alarm(&format!("M{stop} {}v24", y - 12.0));
        } else {
            let way = format!("M{left} {y}H{right}");
            to.line(&way, BOLD, 1.0);
            to.dot(at(right, y), 7.5);
            to.flow(&way, 7.5, 3.0, i as f32 * 0.6);
        }
    }
    (to, Say("volund forge --install が、もうあるものをどう扱うか", "What volund forge --install does with what is already there"))
}

// ---- Where the shape of a letter comes from (docs/spec.md 11.6) ----

fn letters_from(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 330.0);
    let (down, end, top, step) = (56.0, 330.0, 110.0, 84.0);
    to.head(Say("名前の中の 1 文字", "One letter of a name"), at(EDGE, 32.0), Left);
    let inside = font::count();
    let inside = Say(format!("VOLUND の中に形がある（{inside} 文字）").leak(), format!("VOLUND has the shape ({inside} letters)").leak());
    let rows = [
        (Say("ラテン文字・キリル文字・記号", "Latin, Cyrillic, signs"), inside, Say("どのパソコンでも同じ形", "The same on every computer")),
        (Say("日本語・中国語・韓国語・ギリシャ語", "Japanese, Chinese, Korean, Greek"), Say("このパソコンの書体から取る", "Taken from a typeface of the computer"), Say("Windows と macOS には初めからある", "Windows and macOS come with one")),
        (Say("絵文字・アラビア文字・タイ文字など", "Emoji, Arabic, Thai and others"), Say("□ になる", "Shown as □"), Say("volund check が知らせる（U04）", "volund check tells you (U04)")),
    ];
    let last = top + step * 2.0;
    to.line(&format!("M{down} 48V{last}"), THIN, 0.5);
    for (i, (which, done, more)) in rows.into_iter().enumerate() {
        let y = top + step * i as f32;
        to.note(which, at(down + 18.0, y - 12.0), Left);
        if i == 2 {
            to.line(&format!("M{down} {y}H{end}"), THIN, 0.5);
            to.alarm(&format!("M{end} {}v24", y - 12.0));
        } else {
            to.line(&format!("M{down} {y}H{end}"), BOLD, 1.0);
            to.dot(at(end, y), 7.5);
            to.flow(&format!("M{down} 48V{y}H{end}"), 7.5, 3.0, i as f32 * 1.5);
        }
        to.head(done, at(end + 26.0, y - 4.0), Left);
        to.note(more, at(end + 26.0, y + 17.0), Left);
    }
    (to, Say("窓の文字の形を、どこから取るか", "Where the shape of a letter in the window comes from"))
}

// ---- From a button in the window to the sound (docs/design.md 11.1) ----

fn button(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 330.0);
    let (wide, tall, high, low, turn) = (126.0, 34.0, 88.0, 226.0, 44.0);
    let (a, b) = (EDGE + wide, WIDE - EDGE - wide); // the right edge of the left button and the left edge of the right button
    let frame = |x: f32| format!("M{x} {}h{wide}v{tall}h-{wide}Z", high - tall * 0.5);
    let grid = f32::from(u8::try_from(crate::GRID).unwrap()); // one sample is drawn as one pixel
    let (from, till) = (a + 2.0 * turn + 20.0, b - 2.0 * turn - 20.0);
    to.line(&format!("M{EDGE} {low}H{}", WIDE - EDGE), THIN, 0.5);
    let ticks = ((WIDE - 2.0 * EDGE) / grid) as usize;
    let land = (0..=ticks).map(|i| EDGE + grid * i as f32).find(|x| *x >= from).unwrap(); // the start of a cell
    for i in 0..=ticks {
        to.line(&format!("M{} {}v10", EDGE + grid * i as f32, low - 5.0), THIN, 0.5);
    }
    to.line(&frame(EDGE), THIN, 0.5);
    to.line(&frame(b), THIN, 0.5);
    // The place that was pressed. The bold line on the frame has gathered under the finger
    to.block(EDGE + wide * 0.5 - 14.0, high + tall * 0.5 - 9.0, 28.0, 9.0);
    let way = format!(
        "M{a} {high}H{}C{} {high} {} {low} {land} {low}H{till}C{} {low} {} {high} {b} {high}",
        land - 2.0 * turn, land - turn, land - turn, till + turn, till + turn
    );
    to.line(&way, BOLD, 1.0);
    // The progress. It runs along the frame, clockwise from the middle of the bottom
    to.line(&format!("M{} {}H{b}v-{tall}h{}", b + wide * 0.62, high + tall * 0.5, wide * 0.6), BOLD, 1.0);
    to.head(Say("Learn", "Learn"), at(EDGE + wide * 0.5, high - 28.0), Middle);
    to.head(Say("Learn", "Learn"), at(b + wide * 0.5, high - 28.0), Middle);
    to.head(Say("窓のスレッド", "Window thread"), at(EDGE, 26.0), Left);
    to.note(Say("離すと、押した回数が\n1 つ増える", "Let go, and the count\nof presses goes up by 1"), at(EDGE, high + 42.0), Left);
    to.note(Say("聴いている間、\n線が枠を回る", "While it listens, a line\nruns around the frame"), at(WIDE - EDGE, high + 42.0), Right);
    to.head(Say("音のスレッド", "Audio thread"), at(EDGE, low + 32.0), Left);
    to.note(Say("32 サンプルの格子", "Grid of 32 samples"), at(EDGE, low + 54.0), Left);
    to.head(Say("cx.pressed()", "cx.pressed()"), at(land, low + 32.0), Left);
    to.note(Say("次の格子の頭で、1 度だけ true", "True once, at the start\nof the next grid cell"), at(land, low + 54.0), Left);
    to.head(Say("cx.show()", "cx.show()"), at(till + 10.0, low + 32.0), Left);
    to.note(Say("進み具合を、0 から 1 で渡す", "Hands over a progress\nof 0 to 1"), at(till + 10.0, low + 54.0), Left);
    for i in 0..3 {
        to.flow(&way, 7.5, 4.5, i as f32 * 1.5);
    }
    (to, Say("窓のボタンを押してから、製品が動き、進み具合が窓へ戻るまで", "From a press in the window to the product, and the progress back to the window"))
}

// ---- How a note reaches the product (docs/design.md 7.7) ----

fn notes(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 292.0);
    let (key, pedal, sound) = (66.0, 108.0, 196.0);
    let one = 4.0; // the width of one sample
    let cell = one * f32::from(u8::try_from(crate::GRID).unwrap());
    let right = WIDE - EDGE - 2.0 * cell; // the start of the two cells on the right. What lies between them and the two on the left is left out
    let (press, lift) = (EDGE + cell + 20.0 * one, right + 12.0 * one);
    let (step, away) = (press + 88.0, press + 164.0); // where the pedal goes down, and where the finger leaves the key
    for start in [EDGE, right] {
        for i in 0..3 {
            to.line(&format!("M{} {}v12", start + cell * i as f32, sound - 6.0), THIN, 0.5);
        }
    }
    to.line(&format!("M{EDGE} {sound}H{}", WIDE - EDGE), THIN, 0.5);
    to.line(&format!("M{press} {sound}H{lift}"), BOLD, 1.0);
    to.line(&format!("M{press} {key}H{away}"), BOLD, 1.0);
    to.line(&format!("M{away} {key}H{lift}"), THIN, 0.5);
    to.line(&format!("M{step} {pedal}H{lift}"), BOLD, 1.0);
    to.line(&format!("M{press} {key}V{sound}M{lift} {key}V{sound}"), THIN, 0.5);
    to.dot(at(press, sound), 7.5);
    to.dot(at(lift, sound), 7.5);
    to.head(Say("DAW から", "From the DAW"), at(EDGE, key + 5.0), Left);
    to.head(Say("鍵", "Key"), at(press + 2.0, key - 16.0), Left);
    to.note(Say("指を離す", "Finger off"), at(away, key - 16.0), Middle);
    to.head(Say("ペダル", "Pedal"), at(step + 2.0, pedal + 26.0), Left);
    to.note(Say("ペダルを踏んでいる間は、\n離しても知らせない", "With the pedal down,\nletting go is not passed on"), at(lift + 16.0, key + 5.0), Left);
    for (from, wide) in [(EDGE, 32), (EDGE + cell, 20), (press, 12), (right, 12), (lift, 20), (right + cell, 32)] {
        let size: &'static str = wide.to_string().leak();
        to.note(Say(size, size), at(from + one * wide as f32 * 0.5, sound - 14.0), Middle);
    }
    to.head(Say("process()", "process()"), at(EDGE, sound + 34.0), Left);
    to.note(Say("数字は、1 回に渡す\nサンプルの数", "The numbers are samples\nin one call"), at(EDGE, sound + 56.0), Left);
    to.head(Say("note()", "note()"), at(press, sound + 34.0), Left);
    to.note(Say("押された。ちょうど、\nこのサンプルから鳴る", "Pressed. Sounds from\nexactly this sample"), at(press, sound + 56.0), Left);
    to.head(Say("note()", "note()"), at(lift, sound + 34.0), Left);
    to.note(Say("離れた。余韻が消えて、\n次の音符を待つ", "Released. It rings out\nand waits for the next"), at(lift, sound + 56.0), Left);
    let way = format!("M{press} {key}V{sound}H{lift}");
    for i in 0..3 {
        to.flow(&way, 5.0, 4.5, i as f32 * 1.5);
    }
    (to, Say("鍵とペダルが、サンプルちょうどの所で製品に届く", "Keys and the pedal reach the product on the exact sample"))
}

/// The same key and pedal for two products. What each of them hears comes from the real code
fn pedals(english: bool) -> (Paper, Say) {
    use crate::runtime::feet::{Feet, Said};
    use crate::runtime::keys::{Keys, Message};
    use crate::{Note, PedalKind};
    let mut to = Paper::new(english, 262.0);
    let (key, floor, plain, own) = (40.0, 104.0, 156.0, 214.0);
    let foot = |to| Message::Pedal { channel: 0, kind: PedalKind::Sustain, to };
    let steps = [(190.0, Message::On { channel: 0, key: 60, force: 1.0, id: -1 }), (290.0, foot(64)), (400.0, foot(127)), (510.0, Message::Off { channel: Some(0), key: Some(60), force: 0.0 }), (650.0, foot(0))];
    let (end, mut keys, mut bare, mut feet) = (WIDE - EDGE, Keys::new(), Keys::new(), Feet::default());
    let mut told: Vec<(f32, f32, Said)> = Vec::new();
    for (x, message) in steps {
        keys.take(message, false, |note| told.push((x, plain, Said::Note(note))));
        if !matches!(message, Message::Pedal { .. }) {
            bare.take(message, false, |note| told.push((x, own, Said::Note(note))));
        }
        feet.take(message, |said| told.push((x, own, said)));
    }
    for (x, _) in steps {
        to.line(&format!("M{x} {key}V{own}"), THIN, 0.35);
    }
    to.line(&format!("M190 {key}H510"), BOLD, 1.0);
    to.line(&format!("M190 {floor}H290V{}H400V{}H650V{floor}H{end}", floor - 16.0, floor - 32.0), BOLD, 1.0);
    for y in [plain, own] {
        to.line(&format!("M190 {y}H{end}"), THIN, 0.5);
    }
    to.head(Say("鍵", "Key"), at(EDGE, key + 5.0), Left);
    to.head(Say("ペダル", "Pedal"), at(EDGE, floor - 8.0), Left);
    to.head(Say("ふつうの製品", "Ordinary product"), at(EDGE, plain + 5.0), Left);
    to.head(Say("audio.pedals", "audio.pedals"), at(EDGE, own + 5.0), Left);
    for (x, y, said) in told {
        to.dot(at(x, y), 7.5);
        let words = match said {
            Said::Note(Note { on: true, .. }) => Say("押された", "Pressed"),
            Said::Note(_) => Say("離れた", "Released"),
            Said::Pedal(pedal) => match (pedal.depth * 127.0).round() as u8 {
                0 => Say("ペダル 0", "Pedal 0"),
                64 => Say("ペダル 64", "Pedal 64"),
                _ => Say("ペダル 127", "Pedal 127"),
            },
            Said::Cut(_) => unreachable!(),
        };
        if y == plain {
            to.note(words, at(x + 10.0, y - 9.0), Left); // beside the line that goes on down
        } else {
            to.note(words, at(x, y + 27.0), Middle);
        }
    }
    (to, Say("ペダルを製品が受け持つとき", "When the product takes care of the pedals"))
}

// ---- Everything that can happen to a key (docs/design.md 7.7) ----

fn assets(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 162.0);
    for (x, title, detail) in [
        (117.0, Say("音源を選ぶ", "Choose a file"), Say("SF2 と対応表 / WAV", "SF2 and map / WAV")),
        (380.0, Say("音源を照合", "Check identity"), Say("SHA-256", "SHA-256")),
        (643.0, Say("同じ音源を鳴らす", "Play the same sound"), Say("別の番号でもよい", "Any matching slot")),
    ] {
        to.head(title, at(x, 40.0), Middle);
        to.note(detail, at(x, 66.0), Middle);
    }
    to.line("M224 44h49m-7 -6l7 6l-7 6 M487 44h49m-7 -6l7 6l-7 6", THIN, 1.0);
    to.red("M380 79v31m-6 -7l6 7l6 -7", THIN, 1.0);
    to.head(Say("見つからない、または中身が違うときは無音", "Missing or changed file or map stays silent"), at(380.0, 140.0), Middle);
    (to, Say("音源の照合", "Restoring a sound"))
}

fn program(english: bool) -> (Paper, Say) {
    use crate::runtime::keys::{Select, select};
    let mut to = Paper::new(english, 136.0);
    let mut now = crate::Program::default();
    to.note(Say("次のバンク", "Pending bank"), at(EDGE, 78.0), Left);
    to.head(Say("バンク / 音色", "Bank / program"), at(EDGE, 111.0), Left);
    let steps = [(Select::High(1), "CC0 = 1"), (Select::Low(2), "CC32 = 2"), (Select::Sound(5), "Program Change 5")];
    for (i, (change, label)) in steps.into_iter().enumerate() {
        now = select(now, change);
        let x = 230.0 + 197.0 * i as f32;
        to.head(Say(label, label), at(x, 32.0), Middle);
        if i < 2 {
            to.line(&format!("M{} 27h32m-6 -5l6 5l-6 5", x + 72.0), THIN, 1.0);
        }
        let pending = match now.pending { 128 => "128", 130 => "130", _ => unreachable!() };
        let active = match (now.bank, now.number) { (0, 0) => "0 / 0", (130, 5) => "130 / 5", _ => unreachable!() };
        to.note(Say(pending, pending), at(x, 78.0), Middle);
        to.head(Say(active, active), at(x, 111.0), Middle);
    }
    to.line("M20 50H740", THIN, 0.5);
    (to, Say("次のバンクと今の音色", "Preparing a bank and choosing a sound"))
}

/// All of it comes from the table that the real code looks up (next() in src/runtime/keys.rs)
fn keys(english: bool) -> (Paper, Say) {
    let events = [
        (Event::Press, Say("鍵を\n押す", "Key\ndown")),
        (Event::Lift, Say("鍵を\n離す", "Key\nup")),
        (Event::PedalDown, Say("ペダルを\n踏む", "Pedal\ndown")),
        (Event::PedalUp, Say("ペダルを\n上げる", "Pedal\nup")),
        (Event::Cut, Say("音を\n切る", "Sound\noff")),
        (Event::Stop, Say("再生を\n止める", "Playback\nstops")),
        (Event::Bypass, Say("Bypass を\n入れる", "Bypass\non")),
        (Event::Return, Say("Bypass を\n切る", "Bypass\noff")),
    ];
    assert_eq!(events.map(|e| e.0), EVENTS);
    let all = situations();
    let (side, step, row, top) = (186.0, 68.5, 40.0, 92.0);
    let mut to = Paper::new(english, top + row * all.len() as f32 + 44.0);
    // The upper line is the key, the lower line the pedal. Bold means pressed. A thin line for the key is a sound held by the pedal
    let icon = |to: &mut Paper, now: Now, x: f32, y: f32, shade: f32| {
        const LONG: f32 = 26.0;
        let line = |to: &mut Paper, y: f32, on: bool, faint: f32| to.line(&format!("M{x} {y}h{LONG}"), if on { 5.0 } else { THIN }, if on { shade } else { faint });
        if now.bypass {
            to.line(&format!("M{x} {}l{LONG} -8", y - 1.0), THIN, shade);
        } else {
            line(to, y - 5.0, now.key == Key::Held, if now.key == Key::Kept { shade } else { shade * 0.2 });
        }
        line(to, y + 6.0, now.pedal, shade * 0.2);
    };
    let ring = |to: &mut Paper, x: f32, y: f32| to.line(&format!("M{} {y}a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0 -7 0", x - 3.5), THIN, 1.0);
    let name = |now: Now| match (now.bypass, now.key, now.pedal) {
        (true, _, false) => Say("Bypass", "Bypass"),
        (true, _, true) => Say("Bypass、ペダル", "Bypass, pedal"),
        (false, Key::Free, false) => Say("静か", "Quiet"),
        (false, Key::Free, true) => Say("静か、ペダル", "Quiet, pedal"),
        (false, Key::Held, false) => Say("鍵", "Key"),
        (false, Key::Held, true) => Say("鍵、ペダル", "Key and pedal"),
        (false, Key::Kept, _) => Say("ペダルで伸びる", "Pedal holds it"),
    };
    to.head(Say("今の様子", "Now"), at(EDGE, 32.0), Left);
    for (i, (_, what)) in events.iter().enumerate() {
        to.text(*what, at(EDGE + side + step * i as f32, 32.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 28.0, WIDE - EDGE), THIN, 0.5);
    for (j, now) in all.into_iter().enumerate() {
        let y = top + row * j as f32;
        icon(&mut to, now, EDGE, y, 1.0);
        to.text(name(now), at(EDGE + 40.0, y + 5.0), BODY, 1.0, Left);
        for (i, (event, _)) in events.iter().enumerate() {
            let x = EDGE + side + step * i as f32;
            let (next, tell) = next(now, *event);
            icon(&mut to, next, x, y, if next == now { 0.3 } else { 1.0 });
            match tell {
                Tell::Nothing => {}
                Tell::On => to.dot(at(x + 38.0, y), 4.0),
                Tell::Off => ring(&mut to, x + 38.0, y),
                Tell::Again => {
                    ring(&mut to, x + 38.0, y);
                    to.dot(at(x + 49.0, y), 4.0);
                }
            }
        }
    }
    let y = to.tall - 18.0;
    to.dot(at(EDGE + 4.0, y - 4.0), 4.0);
    to.note(Say("押されたと知らせる", "Tells: pressed"), at(EDGE + 16.0, y), Left);
    ring(&mut to, EDGE + 190.0, y - 4.0);
    to.note(Say("離れたと知らせる", "Tells: released"), at(EDGE + 202.0, y), Left);
    to.note(Say("薄いものは、様子が変わらない", "Faint ones stay as they are"), at(WIDE - EDGE, y), Right);
    (to, Say("鍵 1 つに起こりうることの全部。空いたマスはない", "Everything that can happen to a key. No cell is empty"))
}

// ---- The notes that a product sends (docs/design.md 7.7) ----

/// Where the notes go in a product that sends some, and the table for one key (src/runtime/sending.rs)
fn sending(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 454.0);
    // Three rows on the same clock: the keys, what the product sends, and what goes straight through during Bypass
    let (left, long) = (EDGE + 170.0, WIDE - EDGE - 170.0 - EDGE - 6.0);
    let x = |part: f32| left + long * part;
    let (stop, on, off) = (x(0.36), x(0.58), x(0.86));
    let note = |to: &mut Paper, from: f32, end: f32, y: f32| {
        to.line(&format!("M{from} {y}H{end}"), 5.0, 1.0);
        to.line(&format!("M{from} {}v12", y - 6.0), THIN, 1.0);
    };
    let (keys, sent) = (72.0, 142.0);
    to.text(Say("届いた鍵", "Keys that arrive"), at(EDGE, keys - 5.0), BODY, 1.0, Left);
    to.text(Say("製品が出す音符", "Notes that go out"), at(EDGE, sent - 5.0), BODY, 1.0, Left);
    for (i, y) in [keys - 20.0, keys - 10.0, keys].into_iter().enumerate() {
        note(&mut to, x(0.02) + 3.0 * i as f32, stop + 28.0, y);
    }
    note(&mut to, on + 34.0, on + 92.0, keys - 10.0);
    let step = x(0.09) - x(0.0);
    for i in 0..4_u8 {
        let from = x(0.02) + 6.0 + step * f32::from(i);
        // the last one is cut by the stop. It is VOLUND that lets go of it
        note(&mut to, from, if i == 3 { stop } else { from + step * 0.6 }, sent - 10.0 * f32::from(i % 3));
    }
    note(&mut to, on + 34.0, on + 92.0, sent - 10.0);
    to.dot(at(stop, sent), 7.5);
    for (at_x, name) in [(stop, Say("再生が止まる", "Playback stops")), (on, Say("Bypass に入る", "Bypass goes on")), (off, Say("切る", "off"))] {
        to.line(&format!("M{at_x} 34V{}", sent + 14.0), THIN, 0.35);
        to.note(name, at(at_x + 6.0, 34.0), Left);
    }
    to.flow(&format!("M{} {}V{}", on + 34.0, keys + 2.0, sent - 22.0), 5.0, 2.4, 0.0);
    let y = sent + 38.0;
    to.note(Say("製品が 1 音ずつ弾く", "The product plays them one by one"), at(x(0.0), y), Left);
    to.note(Say("鍵がそのまま通る", "Keys go straight through"), at(on + 6.0, y), Left);
    let y = y + 26.0;
    to.dot(at(x(0.0) + 5.0, y - 4.0), 5.0);
    to.note(Say("製品が忘れた音符を、VOLUND が離す", "VOLUND lets go of a note that the product forgot"), at(x(0.0) + 18.0, y), Left);

    let (side, wide, row, top) = (170.0, 184.0, 44.0, 322.0);
    to.head(Say("出した音符の、鍵 1 つ", "One key of the notes sent"), at(EDGE, top - 76.0), Left);
    let calls = [
        (Call::Press, Say("製品が押す", "The product\npresses it")),
        (Call::Lift, Say("製品が離す", "The product\nreleases it")),
        (Call::Forget, Say("止まる、飛ぶ、\nBypass、壊れた", "Stop, jump, Bypass,\nor a broken product")),
    ];
    assert_eq!(calls.map(|x| x.0), CALLS);
    for (i, (_, what)) in calls.iter().enumerate() {
        to.text(*what, at(EDGE + side + wide * i as f32, top - 50.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 20.0, WIDE - EDGE), THIN, 0.5);
    let ring = |to: &mut Paper, tone: Tone, x: f32, y: f32| match tone {
        Tone::Ringing => to.line(&format!("M{x} {y}h27"), 5.0, 1.0),
        Tone::Silent => to.line(&format!("M{x} {y}h27"), THIN, 0.4),
    };
    for (j, (tone, what)) in [(Tone::Silent, Say("静か", "Silent")), (Tone::Ringing, Say("鳴っている", "Ringing"))].into_iter().enumerate() {
        assert_eq!(tone, TONES[j]);
        let y = top + 12.0 + row * j as f32;
        ring(&mut to, tone, EDGE, y);
        to.text(what, at(EDGE + 40.0, y + 5.0), BODY, 1.0, Left);
        for (i, (call, _)) in calls.iter().enumerate() {
            let x = EDGE + side + wide * i as f32;
            let (after, say) = crate::runtime::sending::next(tone, *call);
            ring(&mut to, after, x, y);
            let what = match say {
                Heard::Nothing => Say("何も言わない", "Nothing is said"),
                Heard::On => Say("押す", "Press"),
                Heard::Off => Say("離す", "Release"),
                Heard::Again => Say("離して、押す", "Release, then press"),
            };
            to.note(what, at(x + 38.0, y + 5.0), Left);
        }
    }
    let y = to.tall - 18.0;
    to.note(Say("太い線は鳴っている鍵。文字は、次の楽器に伝えること", "A bold line is a key that rings. The words are what the next instrument is told"), at(EDGE, y), Left);
    (to, Say("音符を出す製品。出した音符は、必ず 1 回ずつ離れる", "A product that sends notes. Each one it sends is released, once"))
}

// ---- What a finger does to a single note (docs/design.md 7.7) ----

/// All of it comes from the two tables that the real code looks up (reach() and next() in src/runtime/touch.rs)
fn fingers(english: bool) -> (Paper, Say) {
    let (side, row, top) = (246.0, 40.0, 78.0);
    let mut to = Paper::new(english, 526.0);
    // Six notes. The first two share a channel, and the first four belong to one hand
    let notes = |to: &mut Paper, whom: Reach, x: f32, y: f32| {
        let count = match whom {
            Reach::Named => 1,
            Reach::Channel => 2,
            Reach::Hand => 4,
            Reach::All => 6,
        };
        for (i, at) in [0.0, 6.0, 16.0, 26.0, 42.0, 48.0].into_iter().enumerate() {
            to.line(&format!("M{} {}v13", x + at, y - 7.0), if i < count { 4.0 } else { THIN }, if i < count { 1.0 } else { 0.35 });
        }
    };
    let name = |whom| match whom {
        Reach::Named => Say("その音", "That note"),
        Reach::Channel => Say("チャンネル", "That channel"),
        Reach::Hand => Say("その手", "That hand"),
        Reach::All => Say("製品の全部", "Everything"),
    };
    to.head(Say("だれに届くか", "Whom it reaches"), at(EDGE, 28.0), Left);
    let wide = 164.0;
    for (i, (axis, what)) in [(Axis::Bend, Say("曲げる", "Bend")), (Axis::Press, Say("押し込む", "Press")), (Axis::Slide, Say("すべらせる", "Slide"))].into_iter().enumerate() {
        assert_eq!(axis, AXES[i]);
        to.text(what, at(EDGE + side + wide * i as f32, 28.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} 44H{}", WIDE - EDGE), THIN, 0.5);
    let from = [
        (Say("音を名指ししている", "The message names a note"), Role::Shared, true),
        (Say("ふつうのチャンネル", "An ordinary channel"), Role::Shared, false),
        (Say("指 1 本のチャンネル", "The channel of one finger"), Role::Finger, false),
        (Say("手のチャンネル", "The channel of the hand"), Role::Hand, false),
    ];
    assert_eq!(from.iter().skip(1).map(|x| x.1).collect::<Vec<_>>(), ROLES);
    for (j, (what, role, is_named)) in from.into_iter().enumerate() {
        let y = top + row * j as f32;
        to.text(what, at(EDGE, y + 5.0), BODY, 1.0, Left);
        for (i, axis) in AXES.into_iter().enumerate() {
            let x = EDGE + side + wide * i as f32;
            let whom = reach(axis, role, is_named);
            assert!(!is_named || ROLES.iter().all(|role| reach(axis, *role, true) == whom)); // a name counts more than the channel
            notes(&mut to, whom, x + 2.0, y);
            to.note(name(whom), at(x + 64.0, y + 5.0), Left);
        }
    }
    to.note(Say("線は音。左の 2 本は同じチャンネル、左の 4 本は同じ手", "Lines are notes. The first 2 share a channel, the first 4 a hand"), at(WIDE - EDGE, top + row * 3.0 + 36.0), Right);

    let turns = [
        (finger::Turn::Press, Say("押す", "Pressed")),
        (finger::Turn::Move, Say("指が動く", "The finger\nmoves")),
        (finger::Turn::Lift, Say("離す", "Released")),
        (finger::Turn::Leave, Say("同じ指で\n次の音", "The finger\nplays on")),
        (finger::Turn::Forget, Say("止まる、\n飛ぶ", "Playback\nstops")),
    ];
    assert_eq!(turns.map(|x| x.0), FINGERS);
    let (step, top) = (99.0, 350.0);
    to.head(Say("1 つの音に起こること", "What happens to one note"), at(EDGE, top - 62.0), Left);
    for (i, (_, what)) in turns.iter().enumerate() {
        to.text(*what, at(EDGE + side + step * i as f32, top - 62.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 28.0, WIDE - EDGE), THIN, 0.5);
    // Bold is held, a line that gets thinner is ringing, and a faint one is not followed
    let icon = |to: &mut Paper, life: Life, x: f32, y: f32, shade: f32| match life {
        Life::Held => to.line(&format!("M{x} {y}h27"), 5.0, shade),
        Life::Ringing => {
            to.line(&format!("M{x} {y}h9"), 4.0, shade);
            to.line(&format!("M{} {y}h9", x + 9.0), 2.4, shade);
            to.line(&format!("M{} {y}h9", x + 18.0), THIN, shade);
        }
        Life::Unknown => to.line(&format!("M{x} {y}h27"), THIN, shade * 0.4),
    };
    let glide = |to: &mut Paper, x: f32, y: f32| to.line(&format!("M{x} {}q7 0 9 -5t9 -5", y + 5.0), THIN, 1.0);
    for (j, (life, what)) in [(Life::Unknown, Say("知らない", "Not followed")), (Life::Held, Say("押されている", "Held")), (Life::Ringing, Say("離れて、鳴り残っている", "Released, still ringing"))].into_iter().enumerate() {
        assert_eq!(life, LIVES[j]);
        let y = top + row * j as f32;
        icon(&mut to, life, EDGE, y, 1.0);
        to.text(what, at(EDGE + 40.0, y + 5.0), BODY, 1.0, Left);
        for (i, (turn, _)) in turns.iter().enumerate() {
            let x = EDGE + side + step * i as f32;
            let (next, act) = finger::next(life, *turn);
            icon(&mut to, next, x, y, if next == life && act == finger::Act::Nothing { 0.3 } else { 1.0 });
            match act {
                finger::Act::Nothing => {}
                finger::Act::Begin => to.dot(at(x + 40.0, y), 4.0),
                finger::Act::Glide => glide(&mut to, x + 34.0, y),
            }
        }
    }
    let y = to.tall - 18.0;
    to.dot(at(EDGE + 4.0, y - 4.0), 4.0);
    to.note(Say("指のある所から始まる", "Begins where the finger is"), at(EDGE + 16.0, y), Left);
    glide(&mut to, EDGE + 246.0, y - 4.0);
    to.note(Say("5 ms で、そこへ動く", "Goes there in 5 ms"), at(EDGE + 272.0, y), Left);
    to.note(Say("薄いものは、様子が変わらない", "Faint ones stay as they are"), at(WIDE - EDGE, y), Right);
    (to, Say("1 音だけの動きが、だれに届くか。空いたマスはない", "Whom the movement of one finger reaches. No cell is empty"))
}

// ---- Every way the computation rests (docs/design.md 7.4) ----

/// All of it comes from the table that the real code looks up (next() in src/runtime/rest.rs)
fn rests(english: bool) -> (Paper, Say) {
    let turns = [
        (Turn::Start, Say("始める、\n止める、飛ぶ", "Start,\nstop, jump")),
        (Turn::Grid, Say("格子の頭に\n来る", "The next\ngrid begins")),
        (Turn::Over, Say("音が何も\n残っていない", "No sound\nis left")),
        (Turn::Sound, Say("音か音符が\n来る", "Sound or a\nnote arrives")),
    ];
    assert_eq!(turns.map(|t| t.0), TURNS);
    let (side, step, row, top) = (212.0, 130.0, 38.0, 92.0);
    let mut to = Paper::new(english, top + row * 6.0 + 68.0);
    // A wave is computing, a slanted line is passing through, a straight line is resting
    let icon = |to: &mut Paper, state: State, x: f32, y: f32, shade: f32| match state {
        State::Running => to.line(&format!("M{x} {y}q4.5 -14 9 0t9 0t9 0"), 2.6, shade),
        State::Bypassed => to.line(&format!("M{x} {}l27 -9", y + 4.5), THIN, shade),
        State::Silent => to.line(&format!("M{x} {y}h27"), THIN, shade),
    };
    for (i, (_, what)) in turns.iter().enumerate() {
        to.text(*what, at(EDGE + side + step * i as f32, 32.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 28.0, WIDE - EDGE), THIN, 0.5);
    for (j, (bypass, state)) in [false, true].iter().flat_map(|b| STATES.map(|s| (*b, s))).enumerate() {
        let y = top + row * j as f32 + if bypass { 16.0 } else { 0.0 };
        if j % 3 == 0 {
            to.head(if bypass { Say("Bypass", "Bypass") } else { Say("ふだん", "Normal") }, at(EDGE, y + 5.0), Left);
        }
        icon(&mut to, state, EDGE + 72.0, y, 1.0);
        let name = match state {
            State::Running => Say("計算する", "Running"),
            State::Bypassed => Say("素通し", "Passing"),
            State::Silent => Say("休み", "Resting"),
        };
        to.text(name, at(EDGE + 110.0, y + 5.0), BODY, 1.0, Left);
        for (i, (turn, _)) in turns.iter().enumerate() {
            let x = EDGE + side + step * i as f32;
            let (next, act) = rest::next(state, bypass, *turn);
            icon(&mut to, next, x, y, if next == state && act == Do::Nothing { 0.3 } else { 1.0 });
            let act = match act {
                Do::Nothing => continue,
                Do::Empty => Say("空から", "from empty"),
                Do::CatchUp => Say("さかのぼる", "catching up"),
                Do::Forget => Say("音符を忘れる", "drops notes"),
                Do::Sleep => Say("枠も空に", "clears up"),
            };
            to.text(act, at(x + 38.0, y + 5.0), BODY, 1.0, Left);
        }
    }
    // An example of what happens on the way back from passing to running.
    let y = top + row * 6.0 + 36.0;
    to.line(&format!("M{EDGE} {}H{}", y - 22.0, WIDE - EDGE), THIN, 0.5);
    to.head(Say("遅延 33 サンプル", "33 samples late"), at(EDGE, y + 5.0), Left);
    to.text(Say("Bypass を切る", "Bypass off"), at(EDGE + side, y + 5.0), BODY, 1.0, Left);
    let mut left = 33_usize.div_ceil(GRID);
    for i in 1..=3 {
        let x = EDGE + side + step * i as f32;
        to.line(&format!("M{} {y}h18m-6 -5l6 5l-6 5", x - 28.0), THIN, 1.0);
        let label = match crate::runtime::frame::fill_after_bypass(false, left) {
            Some(n) => {
                left = n;
                Say("原音 32 サンプル", "32 dry samples")
            }
            None => Say("戻し始める", "Fade back"),
        };
        to.text(label, at(x, y + 5.0), BODY, 1.0, Left);
    }
    (to, Say("計算の休み方の全部。空いたマスはない", "Every way of resting. No cell is empty"))
}

// ---- Everything a finger can do on the window (docs/design.md 11.1) ----

/// All of it comes from the table that the real code looks up (next() in src/view/hand.rs)
fn touch(english: bool) -> (Paper, Say) {
    let (side, step, row, top) = (214.0, 128.0, 32.0, 78.0);
    let mut to = Paper::new(english, top + row * 10.0 + 14.0);
    // A dot while pressed, a ring while not
    let mark = |to: &mut Paper, hand: Hand, x: f32, y: f32, shade: f32| {
        if hand == Hand::Idle {
            to.line(&format!("M{} {y}a4.5 4.5 0 1 0 9 0a4.5 4.5 0 1 0 -9 0", x - 4.5), THIN, shade);
        } else {
            to.line(&format!("M{} {y}a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0", x - 2.5), 5.0, shade); // a filled disc
        }
    };
    for (i, hand) in HANDS.iter().enumerate() {
        let x = EDGE + side + step * i as f32;
        mark(&mut to, *hand, x + 5.0, 26.0, 1.0);
        let name = match hand {
            Hand::Idle => Say("何も\n押していない", "Nothing\nis pressed"),
            Hand::Drag => Say("つまみを\nつかんでいる", "Holding\na knob"),
            Hand::Press => Say("選ぶもの、名前、\nページを押した", "On a choice,\nname or page"),
            Hand::Pass => Say("メーターか\nボタンを押した", "On a meter\nor a button"),
        };
        to.text(name, at(x + 18.0, 30.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 22.0, WIDE - EDGE), THIN, 0.5);
    for (j, turn) in TOUCHES.iter().enumerate() {
        let y = top + row * j as f32;
        let name = match turn {
            hand::Turn::Down(Spot::Knob) => Say("つまみを押す", "Presses a knob"),
            hand::Turn::Down(Spot::Twice) => Say("つまみを続けて 2 回押す", "Presses a knob twice"),
            hand::Turn::Down(Spot::Press) => Say("選ぶもの、名前、ページを押す", "Presses a choice, name or page"),
            hand::Turn::Down(Spot::Pass) => Say("メーターかボタンを押す", "Presses a meter or a button"),
            hand::Turn::Down(Spot::Empty) => Say("空いた所を押す", "Presses an empty place"),
            hand::Turn::Move => Say("動かす", "Moves"),
            hand::Turn::Up => Say("離す", "Lets go"),
            hand::Turn::Lost => Say("窓が隠れる、閉じる", "The window hides or closes"),
            hand::Turn::Wheel => Say("ホイールを回す", "Turns the wheel"),
            hand::Turn::Key => Say("キーを押す", "Presses a key"),
        };
        to.text(name, at(EDGE, y + 5.0), BODY, 1.0, Left);
        for (i, now) in HANDS.iter().enumerate() {
            let x = EDGE + side + step * i as f32;
            let (next, act) = hand::next(*now, *turn);
            let still = act == hand::Do::Nothing;
            mark(&mut to, next, x + 5.0, y, if still { 0.3 } else { 1.0 });
            let act = match act {
                hand::Do::Nothing => continue,
                hand::Do::Again => Say("押し直す", "starts over"),
                hand::Do::Grab => Say("つかむ", "grabs"),
                hand::Do::Default => Say("既定に戻す", "back to default"),
                hand::Do::Pull => Say("つまみを動かす", "turns the knob"),
                hand::Do::Free => Say("離したと伝える", "tells the DAW"),
                hand::Do::Follow => Say("行に印", "marks the row"),
                hand::Do::Decide => Say("上なら決まる", "decides if on it"),
                hand::Do::Pass => Say("部品に渡す", "tells the part"),
                hand::Do::Hover => Say("通ったと渡す", "tells the part"),
                hand::Do::Nudge => Say("1 段動かす", "moves one step"),
                hand::Do::Keys => Say("キーで動かす", "moves by key"),
            };
            to.text(act, at(x + 18.0, y + 5.0), BODY, 1.0, Left);
        }
    }
    (to, Say("窓の上の指とマウスの全部。空いたマスはない", "Every way of touching the window. No cell is empty"))
}

// ---- The name of the sound in the top row (docs/spec.md 10.3) ----

/// All of it comes from the table that the real code looks up (next() in src/view/bar.rs)
fn sounds(english: bool) -> (Paper, Say) {
    let (side, step, row, top) = (236.0, 121.0, 32.0, 92.0);
    let mut to = Paper::new(english, top + row * 11.0 + 14.0);
    // The top row, small: the name alone, with the list under it, with a cursor, and with a red line
    let mark = |to: &mut Paper, stand: Stand, x: f32, y: f32, shade: f32| match stand {
        Stand::Shut => to.line(&format!("M{x} {y}h12"), THIN, shade),
        Stand::Open => to.line(&format!("M{x} {}h12M{x} {y}h8M{x} {}h8", y - 4.5, y + 4.5), THIN, shade),
        Stand::Write => to.line(&format!("M{x} {}h12M{} {}v9", y + 4.5, x + 6.0, y - 6.5), THIN, shade),
        Stand::Ask => to.red(&format!("M{x} {}h12M{} {}v9", y + 4.5, x + 6.0, y - 6.5), 2.0, shade),
    };
    for (i, stand) in STANDS.iter().enumerate() {
        let x = EDGE + side + step * i as f32;
        mark(&mut to, *stand, x, 26.0, 1.0);
        let name = match stand {
            Stand::Shut => Say("名前だけ", "Only\nthe name"),
            Stand::Open => Say("一覧が\n開いている", "The list\nis open"),
            Stand::Write => Say("名前を\n書いている", "Writing\na name"),
            Stand::Ask => Say("入れ替えるか\n聞いている", "Asking to\nreplace"),
        };
        to.text(name, at(x + 20.0, 30.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 24.0, WIDE - EDGE), THIN, 0.5);
    for (j, turn) in BAR.iter().enumerate() {
        let y = top + row * j as f32;
        let name = match turn {
            bar::Turn::Name => Say("名前を押す", "Presses the name"),
            bar::Turn::Arrow => Say("矢印を押す", "Presses an arrow"),
            bar::Turn::Sound => Say("一覧の音色を選ぶ", "Chooses a sound in the list"),
            bar::Turn::Back => Say("「Back to …」を選ぶ", "Chooses Back to …"),
            bar::Turn::Save => Say("「Save as…」を選ぶ", "Chooses Save as…"),
            bar::Turn::Type => Say("文字を打つ、消す", "Types or erases"),
            bar::Turn::New => Say("決める：新しい名前", "Finishes: a new name"),
            bar::Turn::Taken => Say("決める：もうある名前", "Finishes: a name already there"),
            bar::Turn::Unfit => Say("決める：使えない名前", "Finishes: not a possible name"),
            bar::Turn::Escape => Say("Escape を押す", "Presses Escape"),
            bar::Turn::Away => Say("ほかの所を押す、窓を離れる", "Presses elsewhere, or leaves"),
        };
        to.text(name, at(EDGE, y + 5.0), BODY, 1.0, Left);
        for (i, now) in STANDS.iter().enumerate() {
            let x = EDGE + side + step * i as f32;
            let (next, act) = bar::next(*now, *turn);
            let still = act == bar::Do::Nothing;
            mark(&mut to, next, x, y, if still { 0.3 } else { 1.0 });
            let act = match act {
                bar::Do::Nothing => continue,
                bar::Do::Unfold => Say("一覧を開く", "opens the list"),
                bar::Do::Fold => Say("一覧を閉じる", "closes the list"),
                bar::Do::Step => Say("隣の音色へ", "to the next"),
                bar::Do::Load => Say("その音色に", "loads it"),
                bar::Do::Back => Say("元に戻す", "goes back"),
                bar::Do::Begin => Say("書き始める", "starts to write"),
                bar::Do::Edit => Say("文字が変わる", "changes it"),
                bar::Do::Ask => Say("聞く", "asks"),
                bar::Do::Resume => Say("名前に戻る", "back to name"),
                bar::Do::Refuse => Say("赤い線で断る", "refuses"),
                bar::Do::Save => Say("保存する", "saves"),
                bar::Do::Drop => Say("書くのをやめる", "gives it up"),
            };
            to.text(act, at(x + 20.0, y + 5.0), BODY, 1.0, Left);
        }
    }
    (to, Say("いちばん上の行の音色の名前。空いたマスはない", "The name of the sound in the top row. No cell is empty"))
}

// ---- Every way of pressing a button (docs/design.md 11.1) ----

/// All of it comes from the table that the real code looks up (next() in src/view/button.rs)
fn press(english: bool) -> (Paper, Say) {
    let (side, step, row, top) = (170.0, 92.0, 34.0, 100.0);
    let mut to = Paper::new(english, top + row * 7.0 + 14.0);
    // The states that are possible for each way of pressing
    let columns: Vec<(Feel, Push)> = [Feel::Press, Feel::Hold]
        .into_iter()
        .flat_map(|feel| PUSHES.into_iter().filter(move |push| feel == Feel::Hold || matches!(push, Push::Rest | Push::Down)).map(move |push| (feel, push)))
        .collect();
    let left = |i: usize| EDGE + side + step * i as f32 + if i >= 2 { 16.0 } else { 0.0 };
    // A thin line when let go, a bold line when pressed. For a hold, bold only as far as it has got
    let mark = |to: &mut Paper, push: Push, x: f32, y: f32, shade: f32| {
        to.line(&format!("M{x} {y}h18"), THIN, shade);
        match push {
            Push::Rest => {}
            Push::Down => to.line(&format!("M{} {y}h6", x + 6.0), BOLD, shade),
            Push::Filling | Push::Alone => to.line(&format!("M{x} {y}h12"), BOLD, shade),
        }
    };
    to.head(Say("離すと決まる", "Decides on release"), at(left(0), 24.0), Left);
    to.head(Say("長押しで決まる（hold = true）", "Decides when held (hold = true)"), at(left(2), 24.0), Left);
    for (i, (_, push)) in columns.iter().enumerate() {
        mark(&mut to, *push, left(i), 46.0, 1.0);
        let name = match push {
            Push::Rest => Say("離れている", "At rest"),
            Push::Down => Say("押した", "Pressed"),
            Push::Filling => Say("押し続ける", "Held"),
            Push::Alone => Say("Enter で進む", "By Enter"),
        };
        to.text(name, at(left(i), 68.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 20.0, WIDE - EDGE), THIN, 0.5);
    for (j, turn) in PRESSES.iter().enumerate() {
        let y = top + row * j as f32;
        let name = match turn {
            button::Turn::Down => Say("指で押す", "Pressed"),
            button::Turn::Enter => Say("Enter を押す", "Enter is pressed"),
            button::Turn::Wait => Say("押したまま待つ", "Kept pressed"),
            button::Turn::Up => Say("離す", "Released"),
            button::Turn::Lost => Say("外へ出る、窓が隠れる", "Leaves, or window hides"),
            button::Turn::Full => Say("0.9 秒たつ", "0.9 seconds pass"),
            button::Turn::Done => Say("製品の作業が終わる", "The product finishes"),
        };
        to.text(name, at(EDGE, y + 5.0), BODY, 1.0, Left);
        for (i, (feel, push)) in columns.iter().enumerate() {
            let (next, act) = button::next(*push, *feel, *turn);
            mark(&mut to, next, left(i), y, if next == *push && act == button::Do::Nothing { 0.3 } else { 1.0 });
            let act = match act {
                button::Do::Nothing | button::Do::Sink => continue,
                button::Do::Tap | button::Do::Fire | button::Do::Complete => Say("決まる", "decides"),
                button::Do::Finish => Say("終わり", "ends"),
            };
            to.text(act, at(left(i) + 25.0, y + 5.0), BODY, 1.0, Left);
        }
    }
    (to, Say("ボタンの押され方の全部。空いたマスはない", "Every way of pressing a button. No cell is empty"))
}

// ---- The help that comes up while the mouse rests (docs/design.md 11.1) ----

/// All of it comes from the table that the real code looks up (next() in src/view/note.rs)
fn help(english: bool) -> (Paper, Say) {
    let (side, step, row, top) = (214.0, 130.0, 36.0, 98.0);
    let mut to = Paper::new(english, top + row * 4.0 - 4.0);
    // Nothing, a clock that is running, two lines of text, a line through them
    let mark = |to: &mut Paper, state: note::State, x: f32, y: f32, shade: f32| match state {
        note::State::Away => to.line(&format!("M{x} {y}h20"), THIN, shade * 0.6),
        note::State::Waits => {
            to.line(&format!("M{} {y}a7 7 0 1 0 14 0a7 7 0 1 0 -14 0", x + 3.0), THIN, shade);
            to.line(&format!("M{} {}v7h4.5", x + 10.0, y - 4.0), THIN, shade);
        }
        note::State::Shown => to.line(&format!("M{x} {}h20M{x} {}h13", y - 3.5, y + 3.5), 3.0, shade),
        note::State::Done => to.line(&format!("M{x} {}h20M{x} {}h13M{} {}l-14 14", y - 3.5, y + 3.5, x + 17.0, y - 7.0), THIN, shade),
    };
    let left = |i: usize| EDGE + side + step * i as f32;
    for (i, state) in NOTES.iter().enumerate() {
        mark(&mut to, *state, left(i), 26.0, 1.0);
        let name = match state {
            note::State::Away => Say("何もない", "Nothing"),
            note::State::Waits => Say("待っている", "Waiting"),
            note::State::Shown => Say("出ている", "Shown"),
            note::State::Done => Say("使ったあと", "After use"),
        };
        to.text(name, at(left(i), 58.0), BODY, 1.0, Left);
    }
    to.line(&format!("M{EDGE} {}H{}", top - 24.0, WIDE - EDGE), THIN, 0.5);
    for (j, turn) in POINTING.iter().enumerate() {
        let y = top + row * j as f32;
        let name = match turn {
            note::Turn::On => Say("部品の上で動く", "Moves on the part"),
            note::Turn::Rested => Say("0.7 秒休む", "Rests for 0.7 seconds"),
            note::Turn::Used => Say("押す、回す、キーで動かす", "Press, wheel or key"),
            note::Turn::Off => Say("離れる、別の部品へ移る", "Leaves, or another part"),
        };
        to.text(name, at(EDGE, y + 5.0), BODY, 1.0, Left);
        for (i, state) in NOTES.iter().enumerate() {
            let next = note::next(*state, *turn);
            mark(&mut to, next, left(i), y, if next == *state { 0.3 } else { 1.0 });
        }
    }
    assert_eq!(note::WAIT, 0.7);
    (to, Say("説明が出て、消えるまでの全部。空いたマスはない", "Every way in which the help comes and goes. No cell is empty"))
}

// ---- The budget for weight (docs/design.md 7.8) ----

fn weight(english: bool) -> (Paper, Say) {
    let (row, gap, from, till) = (26.0, 18.0, 250.0, WIDE - EDGE - 56.0);
    let mut to = Paper::new(english, 40.0 + 9.0 * row + 2.0 * gap);
    let most = BUDGET.iter().flat_map(|(_, cases)| cases.iter().map(|case| case.1)).max().unwrap() as f32;
    let mut y = 40.0;
    for (format, cases) in BUDGET {
        to.head(Say(format, format), at(EDGE, y), Left);
        for (case, budget) in cases {
            let what = match case {
                Case::Still => Say("つまみは止まっている", "Knobs at rest"),
                Case::Moving => Say("つまみが動いている", "A knob moving"),
                Case::Silent => Say("無音", "Silence"),
            };
            let end = from + (till - from) * budget as f32 / most;
            to.note(what, at(from - 16.0, y), Right);
            to.line(&format!("M{from} {}H{end:.1}", y - 4.5), if case == Case::Silent { THIN } else { 6.0 }, 1.0);
            let number: &'static str = if budget < 1000 { budget.to_string() } else { format!("{},{:03}", budget / 1000, budget % 1000) }.leak();
            to.text(Say(number, number), at((end + 12.0).round(), y), BODY, 1.0, Left);
            y += row;
        }
        y += gap;
    }
    (to, Say("64 サンプルを 1 回処理する、命令の数の上限", "The most instructions one call of 64 samples may take"))
}

// ---- Where a name goes when you add one (docs/window.md 3.2) ----

fn list(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 268.0);
    let (mid, from, fork, end) = (134.0, 200.0, 236.0, 372.0);
    to.line(&format!("M{EDGE} {mid}H{fork}"), BOLD, 1.0);
    to.head(Say("list.rs", "list.rs"), at(EDGE, mid - 16.0), Left);
    to.note(Say("ファイルの名前を 1 つ足す", "Add the name of your file"), at(EDGE, mid + 28.0), Left);
    let ends = [
        (Say("製品の look", "look in a product"), Say("volund.toml で選べる", "Pick it in volund.toml")),
        (Say("部品の一覧", "The list of parts"), Say("でたらめに触る試験にも入る", "And the tests that touch it at random")),
        (Say("名前の表", "The table of names"), Say("docs/looks.md を日本語と英語で", "docs/looks.md, in Japanese and English")),
        (Say("volund コマンド", "The volund command"), Say("製品に書き出すファイルに入る", "Writes the file into every product")),
    ];
    for (i, (name, what)) in ends.into_iter().enumerate() {
        let y = 32.0 + 68.0 * i as f32;
        let way = format!("M{fork} {mid}C{} {mid} {} {y} {} {y}H{end}", fork + 44.0, fork + 32.0, fork + 76.0);
        to.line(&way, THIN, 0.5);
        to.dot(at(end, y), 5.0);
        to.head(name, at(end + 18.0, y + 5.0), Left);
        to.note(what, at(end + 18.0, y + 25.0), Left);
        to.flow(&format!("M{from} {mid}H{fork}{}", &way[way.find('C').unwrap()..]), 5.0, 4.0, i as f32);
    }
    (to, Say("list.rs に名前を 1 つ足すと、4 つの所の全部に入る", "One name in list.rs reaches all four places"))
}

// ---- What a window part promises (docs/window.md, chapter 2) ----

fn piece(english: bool) -> (Paper, Say) {
    let (mut to, mid) = (Paper::new(english, 320.0), 150.0);
    let (join, out, wall) = (250.0, 408.0, WIDE - EDGE - 176.0);
    let mut ways = Vec::new();
    for (name, call, y) in [(Say("音", "Sound"), "hear()", mid - 84.0), (Say("指", "Finger"), "touch()", mid), (Say("時間", "Time"), "step()", mid + 84.0)] {
        let way = format!("M{EDGE} {y}H112C{} {y} {} {mid} {join} {mid}", 112.0 * 0.5 + join * 0.5, 112.0 * 0.5 + join * 0.5);
        to.line(&way, THIN, 0.5);
        to.head(name, at(EDGE, y - 11.0), Left);
        to.note(Say(call, call), at(EDGE, y + 22.0), Left);
        ways.push(way);
    }
    to.line(&format!("M{join} {mid}H{out}"), BOLD, 1.0);
    to.line(&format!("M{out} {mid}H{wall}"), THIN, 0.5);
    to.head(Say("覚えているもの", "What it remembers"), at(join, mid - 18.0), Left);
    to.note(Say("値、傾き、\n押しているか", "The value, the lean,\nwhether it is held"), at(join, mid + 26.0), Left);
    to.head(Say("draw()", "draw()"), at(out + 28.0, mid - 18.0), Left);
    // On the right, the balance meter before and after it leans. Only the tiles in which something differs are framed
    let tile = crate::view::canvas::TILE as f32;
    let (cx, half, thick, old, new) = (wall + 88.0, 72.0, BOLD * 0.5, 9.0, 40.0);
    let ink = |lean: f32, x: f32, y: f32| x.abs() <= half && (y - lean * x / half).abs() <= thick;
    for i in 0..=11 {
        let d = tile * i as f32;
        to.line(&format!("M{} {}v176M{wall} {}h176", wall + d, mid - 88.0, mid - 88.0 + d), THIN, 0.16);
    }
    let mut stale = 0;
    for (row, column) in (0..11).flat_map(|row| (0..11).map(move |column| (row, column))) {
        let (x, y) = (tile * column as f32, tile * row as f32);
        if (0..256).any(|i| {
            let (dx, dy) = (x + (i % 16) as f32 + 0.5 - 88.0, y + (i / 16) as f32 + 0.5 - 88.0);
            ink(old, dx, dy) != ink(new, dx, dy)
        }) {
            stale += 1;
            to.line(&format!("M{} {}h{tile}v{tile}h-{tile}Z", wall + x, mid - 88.0 + y), THIN, 0.6);
        }
    }
    to.line(&format!("M{} {}L{} {}", cx - half, mid - old, cx + half, mid + old), BOLD, 0.16);
    to.line(&format!("M{} {}L{} {}", cx - half, mid - new, cx + half, mid + new), BOLD, 1.0);
    let count = if english { format!("{stale} of 121 tiles\nare painted again") } else { format!("121 升のうち、違う {stale} 升だけ\n塗り直す") };
    let count: &'static str = count.leak();
    to.note(Say(count, count), at(wall, mid + 112.0), Left);
    for (i, way) in ways.iter().enumerate() {
        to.flow(&format!("{way}H{wall}"), 6.0, 6.0, i as f32 * 2.0);
    }
    (to, Say("音・指・時間が部品の覚えているものを変え、違う升だけが塗り直されるまで", "Sound, finger and time change what a part remembers, and only the tiles that differ are painted again"))
}

// ---- How a plugin is made (docs/design.md, chapter 6) ----

fn make(english: bool) -> (Paper, Say) {
    let (mut to, mid) = (Paper::new(english, 330.0), 160.0);
    let (forge, fan, temper, done, end) = (202.0, 284.0, 466.0, 512.0, WIDE - EDGE);
    let bend = |x0: f32, y0: f32, x1: f32, y1: f32| format!("M{x0} {y0}C{} {y0} {} {y1} {x1} {y1}", x0 * 0.5 + x1 * 0.5, x0 * 0.5 + x1 * 0.5);
    let from = 128.0;
    for y in [mid - 64.0, mid + 64.0] {
        to.line(&bend(from, y, forge, mid), THIN, 0.5);
    }
    to.head(Say("volund.toml", "volund.toml"), at(EDGE, mid - 72.0), Left);
    to.note(Say("製品とつまみ", "Knobs, names"), at(EDGE, mid - 53.0), Left);
    to.head(Say("src/", "src/"), at(EDGE, mid - 14.0), Left);
    to.note(Say("音の計算", "The sound"), at(EDGE, mid + 24.0), Left);
    to.head(Say("ui/", "ui/"), at(EDGE, mid + 58.0), Left);
    to.note(Say("自由な画面（予定）", "Your own window\n(planned)"), at(EDGE, mid + 77.0), Left);
    to.line(&format!("M{EDGE} {mid}H{fan}"), BOLD, 1.0);
    to.head(Say("volund forge", "volund forge"), at(forge - 4.0, mid - 16.0), Left);
    to.note(Say("作る", "Builds"), at(forge - 4.0, mid + 24.0), Left);
    let formats = [("CLAP", -78.0), ("VST3", -26.0), ("AU", 26.0), ("AAX", 78.0)];
    let mut ways = Vec::new();
    for (name, dy) in formats {
        let (y, a, b) = (mid + dy, fan + 46.0, temper - 46.0);
        let way = format!("{}H{b}{}", bend(fan, mid, a, y), &bend(b, y, temper, mid)[format!("M{b} {y}").len()..]);
        to.line(&way, THIN, if name == "AAX" { 0.25 } else { 0.5 });
        let label = if name == "AAX" { Say("AAX（予定）", "AAX (planned)") } else { Say(name, name) };
        to.head(label, at(0.5 * (a + b), y - 11.0), Middle);
        ways.push(way);
    }
    to.line(&format!("M{temper} {mid}H{done}"), BOLD, 1.0);
    to.line(&format!("M{done} {mid}H{end}"), THIN, 0.5);
    to.head(Say("volund temper", "volund temper"), at(temper + 4.0, mid - 16.0), Left);
    to.note(Say("音・安全・窓・形式を\n確かめる", "Checks sound, safety,\nwindow and formats"), at(temper + 4.0, mid + 24.0), Left);
    to.head(Say("seal、ship", "seal, ship"), at(end, mid - 16.0), Right);
    to.note(Say("署名して配る\n（予定）", "Signs and\ndelivers (planned)"), at(end, mid + 24.0), Right);
    to.note(Say("太い線は、どの形式も通る道。形式ごとに書くコードはない", "The thick line is shared by every format. You write no code for any one of them"), at(EDGE, 312.0), Left);
    for (i, way) in ways.iter().take(3).enumerate() {
        to.flow(&format!("M{EDGE} {mid}H{fan}{}H{end}", &way[way.find('C').unwrap()..]), 6.0, 7.0, i as f32 * 2.33);
    }
    (to, Say("1 つのコードから、全部の形式を作って確かめるまで", "From one code base to every format, checked"))
}

// ---- What is inside while it runs (docs/design.md, chapter 6) ----

fn inside(english: bool) -> (Paper, Say) {
    let (mut to, top, low) = (Paper::new(english, 352.0), 112.0, 252.0);
    let (end, r) = (592.0, 0.5 * (low - top));
    let way = format!("M{EDGE} {top}H{end}A{r} {r} 0 0 1 {end} {low}H{EDGE}");
    let zones = [
        (EDGE, Say("DAW", "DAW"), Say("音を渡し、\n受け取る", "Hands over sound,\ntakes it back")),
        (152.0, Say("形式の口", "Format"), Say("CLAP・VST3・AU", "CLAP, VST3, AU")),
        (300.0, Say("VOLUND", "VOLUND"), Say("32 サンプルに分け、つまみを\nならし、保存と Bypass を持つ", "Steps of 32 samples, smooth\nknobs, saving, bypass")),
        (536.0, Say("製品の音の計算", "Your code"), Say("ここだけを書く", "The only part you write")),
    ];
    for (x, name, what) in zones {
        if x > EDGE {
            to.line(&format!("M{} 36V{}", x - 14.0, low + 28.0), THIN, 0.16);
        }
        to.head(name, at(x, 50.0), Left);
        to.note(what, at(x, 69.0), Left);
    }
    to.line(&way, BOLD, 1.0);
    let short = format!("M{EDGE} {top}H430A{r} {r} 0 0 1 430 {low}H{EDGE}");
    to.line(&format!("M430 {top}A{r} {r} 0 0 1 430 {low}"), THIN, 0.5);
    to.head(Say("記憶", "Memory"), at(484.0, 178.0), Right);
    to.note(Say("2 回目の再生は、\nここで折り返す", "The second playback\nturns back here"), at(484.0, 197.0), Right);
    to.line(&format!("M330 {low}V318H360"), THIN, 0.5);
    to.head(Say("窓", "Window"), at(370.0, 323.0), Left);
    to.note(Say("値とメーター。音は待たせない", "Knobs and meters. The sound never waits for it"), at(if english { 437.0 } else { 394.0 }, 323.0), Left);
    for i in 0..4 {
        to.flow(&way, 7.5, 8.0, i as f32 * 2.0);
    }
    to.flow(&short, 5.0, 6.6, 1.0);
    (to, Say("DAW から来た音が、製品の計算で折り返して戻るまで", "Sound comes in from the DAW, turns around in your code, and goes back"))
}

// ---- Swapping and isolation (docs/design.md, chapter 10) ----

fn sheath(english: bool) -> (Paper, Say) {
    let (mut to, top, low) = (Paper::new(english, 336.0), 100.0, 252.0);
    let (wall, end) = (400.0, 500.0);
    let arc = |inset: f32| {
        let r = 0.5 * (low - top) - inset;
        format!("H{end}A{r} {r} 0 0 1 {end} {}", low - inset)
    };
    let new = format!("M{EDGE} {top}{}H{EDGE}", arc(0.0));
    let old = format!("M{EDGE} {top}H{}C{} {top} {} {} {} {}{}H{}C{} {} {} {low} {} {low}H{EDGE}", wall - 60.0, wall - 35.0, wall - 35.0, top + 34.0, wall - 10.0, top + 34.0, arc(34.0), wall - 10.0, wall - 35.0, low - 34.0, wall - 35.0, wall - 60.0);
    to.line(&old, THIN, 0.5);
    to.line(&new, BOLD, 1.0);
    to.line(&format!("M{wall} 28V{}", low + 28.0), THIN, 0.5);
    to.head(Say("DAW", "DAW"), at(EDGE, 44.0), Left);
    to.note(Say("見えるのは、鞘だけ", "Sees only the sheath"), at(EDGE, 63.0), Left);
    to.head(Say("鞘", "Sheath"), at(210.0, 44.0), Left);
    to.note(Say("DAW の中に残る薄い殻。\n窓もこちら側", "A thin shell that stays in\nthe DAW, with the window"), at(210.0, 63.0), Left);
    to.head(Say("別のプロセス", "A separate process"), at(wall + 16.0, 44.0), Left);
    to.note(Say("ここが落ちても、DAW は落ちない", "It can crash. The DAW does not"), at(wall + 16.0, 63.0), Left);
    to.head(Say("新しい中身", "New code"), at(end + 92.0, 180.0), Left);
    to.note(Say("20 ms かけて移る", "Fades in over 20 ms"), at(end + 92.0, 199.0), Left);
    to.note(Say("古い中身", "Old code"), at(end + 28.0, 181.0), Right);
    to.note(Say("共有メモリで受け渡す", "Handed across in shared memory"), at(wall - 12.0, low + 26.0), Right);
    to.note(Say("設計。まだ動かない", "Design. Not running yet"), at(EDGE, 318.0), Left);
    for i in 0..4 {
        to.flow(&new, 7.5, 8.0, i as f32 * 2.0);
    }
    (to, Say("DAW を開いたまま、中身だけを替える", "Swapping the code while the DAW stays open"))
}

// ---- The order of arrival (made from the steps in order.rs) ----

struct Talk<'a> {
    chip: Chip,
    memory: &'a [u8],
    places: &'a [Say],
    threads: [(Say, &'a [Step], &'a [Say]); 2],
    verdict: Say,
    is_bad: bool,
}

/// Across is the order of arrival. What arrives late becomes a slanted line
fn talk(to: &mut Paper, top: f32, talk: &Talk, way: &Way) {
    let steps = talk.threads.each_ref().map(|t| order::moves(t.1));
    // Only what changes a place that is named in the figure is drawn. For a Swap, that is the write of its read and write
    let shown = |m: &order::Move| m.writes.is_some_and(|(place, _)| place < talk.places.len());
    let seen: Vec<_> = way.iter().filter(|(t, i, _)| shown(&steps[*t][*i])).collect();
    let (left, right) = (150.0, WIDE - EDGE);
    // What arrives late takes a column at the time it was asked for, too. It goes before the earliest to arrive of those written after it
    let overtaken = |k: usize| (0..k).find(|&j| seen[j].0 == seen[k].0 && seen[j].1 > seen[k].1);
    let columns: Vec<(usize, bool)> = (0..seen.len()).flat_map(|j| (j + 1..seen.len()).filter(|&k| overtaken(k) == Some(j)).map(|k| (k, true)).chain([(j, false)]).collect::<Vec<_>>()).collect();
    let gap = (right - left) / (columns.len() as f32 + 0.4);
    let when = |k: usize, asked: bool| columns.iter().position(|&c| c == (k, asked)).map(|i| left + gap * (i as f32 + 0.6));
    let x = |k: usize| when(k, false).unwrap_or(right);
    let lanes = [top, top + 74.0 + 54.0 * talk.places.len() as f32];
    let place = |p: usize| top + 64.0 + 54.0 * p as f32;
    for (t, (name, ..)) in talk.threads.iter().enumerate() {
        to.line(&format!("M{left} {}H{right}", lanes[t]), THIN, 0.5);
        to.head(*name, at(EDGE, lanes[t] + 5.0), Left);
    }
    for (p, name) in talk.places.iter().enumerate() {
        to.text(*name, at(EDGE, place(p) + 5.0), BODY, 0.6, Left);
        to.open();
        let mut from = (left, talk.memory[p]);
        for (to_x, value) in seen.iter().enumerate().map(|(k, step)| (x(k), step.2[p])).chain([(right, u8::MAX)]) {
            if value != from.1 {
                let path = format!("M{} {}H{to_x}", from.0, place(p));
                match from.1 {
                    0 => to.line(&path, THIN, 0.5),
                    _ if talk.is_bad && to_x == right => to.alarm(&path),
                    _ => to.line(&path, BOLD, 1.0),
                }
                from = (to_x, value);
            }
        }
        to.close();
    }
    for (k, (t, i, _)) in seen.iter().enumerate() {
        let Some((p, _)) = steps[*t][*i].writes else { continue };
        let (a, b) = (at(when(k, true).unwrap_or(x(k)), lanes[*t]), at(x(k), place(p)));
        to.open();
        to.line(&format!("M{:.1} {}L{:.1} {}", a.x, a.y, b.x, b.y), THIN, 1.0);
        to.dot(a, 5.0);
        to.dot(b, 5.0);
        to.close();
        let nth = seen.iter().filter(|(u, j, _)| u == t && j < i).count();
        to.text(talk.threads[*t].2[nth], at(a.x, a.y + [-14.0, 24.0][*t]), BODY, 1.0, Middle);
    }
    to.head(talk.verdict, at(left, lanes[1] + 58.0), Left);
}

fn knob(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 640.0);
    let places = [Say("つまみの印", "Mark on the knob"), Say("印の知らせ", "Notice of a mark")];
    let host = [Say("印を付ける", "marks the knob"), Say("知らせる", "gives notice")];
    let audio = [Say("知らせを消す", "clears the notice"), Say("印を取る", "takes the marks")];
    let names = [Say("DAW", "DAW"), Say("音のスレッド", "Audio thread")];
    let one = |old: bool| {
        let threads: [&[Step]; 2] = if old { [order::OLD_TURN, order::OLD_TAKE] } else { [order::TURN, order::TAKE] };
        let way = order::way(Chip::Arm, &order::TURNED, &threads, |memory, _| memory[0] == 1 && memory[1] == u8::from(!old));
        let verdict = if old {
            Say("消したことが、遅れて届く。印だけが残り、回したつまみは音に届かない", "The clearing lands late. The mark is left behind, and the sound never hears it")
        } else {
            Say("読むのと消すのが 1 つの動きになり、割り込まれない。次のブロックで音に届く", "Reading and clearing are one move. Nothing slips in, and the next block hears it")
        };
        (Talk { chip: Chip::Arm, memory: &order::TURNED, places: &places, threads: [(names[0], threads[0], &host), (names[1], threads[1], &audio)], verdict, is_bad: old }, way)
    };
    for (top, old) in [(74.0, true), (394.0, false)] {
        let title = if old { Say("書くだけで消す（前の書き方）", "Clearing with a plain write (before)") } else { Say("交換して消す（今の書き方）", "Clearing with an exchange (now)") };
        to.text(title, at(EDGE, top - 46.0), MARKS_HEAD, 0.6, Left);
        let (say, way) = one(old);
        assert_eq!(say.chip, Chip::Arm);
        talk(&mut to, top, &say, &way);
    }
    (to, Say("回したつまみが音に届くまでの順番", "The order in which a turned knob reaches the sound"))
}
const MARKS_HEAD: Type = Type { size: 13.0, weight: 560.0, gap: 0.0 };

/// The host knows the note ports before it plays a test signal.
fn replay(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 188.0);
    to.head(Say("S16 / S18", "S16 / S18"), at(EDGE, 65.0), Left);
    to.head(Say("音符の入力か出力", "Note input or output?"), at(150.0, 65.0), Left);
    to.line("M108 60H136M130 56L136 60L130 64M330 60H366V28H482M476 24L482 28L476 32M366 60V92H482M476 88L482 92L476 96", THIN, 1.0);
    to.note(Say("あり", "Yes"), at(424.0, 20.0), Middle);
    to.note(Say("なし", "No"), at(424.0, 84.0), Middle);
    to.head(Say("音を流す前に未実施とする", "Skip before playing"), at(498.0, 33.0), Left);
    to.head(Say("再生の記憶の検査を続ける", "Continue the replay check"), at(498.0, 97.0), Left);
    to.line("M20 122H740", THIN, 0.35);
    to.head(Say("S17", "S17"), at(EDGE, 161.0), Left);
    to.line("M108 156H482M476 152L482 156L476 160", THIN, 1.0);
    to.note(Say("音符の出入りにかかわらず", "With or without note ports"), at(295.0, 148.0), Middle);
    to.head(Say("途中からの再生を比べる", "Compare playback after a seek"), at(498.0, 161.0), Left);
    (to, Say("音符の出入りと再生の検査", "Note ports and playback checks"))
}

type Figure = fn(bool) -> (Paper, Say);
const FIGURES: [(&str, Figure); 56] = [("needed", needed), ("files", files), ("played", played), ("curves", curves), ("surface", surface), ("aloud", aloud), ("help", help), ("named", named), ("outputs", outputs), ("gather", gather), ("history", history), ("repeat", repeat), ("engine", engine), ("pedals", pedals), ("place", place), ("laid", laid), ("assets", assets), ("program", program), ("pieces", pieces), ("over", over), ("blueprint", blueprint), ("freeze", freeze), ("make", make), ("alone", alone), ("foot", foot), ("focus", focus), ("guard", guard), ("suite", suite), ("core", other), ("library", library), ("windowless", windowless), ("install", install), ("listen", listen), ("probe", probe), ("inside", inside), ("paths", paths), ("notes", notes), ("keys", keys), ("fingers", fingers), ("sending", sending), ("weight", weight), ("rests", rests), ("replay", replay), ("job", job), ("saved", saved), ("touch", touch), ("press", press), ("sounds", sounds), ("letters", letters_from), ("meters", meters), ("change", change), ("button", button), ("piece", piece), ("list", list), ("sheath", sheath), ("knob", knob)];

// ---- What lies between the window and a screen reader (docs/spec.md 11.7) ----

fn aloud(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 330.0);
    let (list, reader) = (300.0, 566.0); // where the two begin that are to the right of the window
    let (now, wish, news) = (108.0, 210.0, 284.0); // the heights of what goes between them
    to.head(Say("窓", "The window"), at(EDGE, 24.0), Left);
    to.head(Say("書いたもの", "What is written down"), at(list, 24.0), Left);
    to.head(Say("読み上げソフト", "The screen reader"), at(reader, 24.0), Left);
    // The knob as it is drawn, at a quarter of its way
    let (mid, r) = (at(EDGE + 48.0, now), 34.0);
    let on = |turn: f32| at(mid.x + r * (turn * std::f32::consts::TAU).sin(), mid.y - r * (turn * std::f32::consts::TAU).cos());
    let arc = |from: f32, to: f32| format!("M{:.1} {:.1}A{r} {r} 0 {} 1 {:.1} {:.1}", on(from).x, on(from).y, u8::from(to - from > 0.5), on(to).x, on(to).y);
    to.line(&arc(-0.375, 0.375), THIN, 0.4);
    to.line(&arc(-0.375, -0.1875), BOLD, 1.0);
    to.text(Say("6.0 dB", "6.0 dB"), at(mid.x, mid.y + 5.0), BODY, 1.0, Middle);
    to.note(Say("Drive", "Drive"), at(mid.x, mid.y + 56.0), Middle);
    for (i, says) in [Say("Drive：6.0 dB", "Drive: 6.0 dB"), Say("Room：Large Hall", "Room: Large Hall"), Say("Bypass：切", "Bypass: off"), Say("Learn：ボタン", "Learn: a button")].into_iter().enumerate() {
        let y = 66.0 + 26.0 * i as f32;
        to.text(says, at(list, y), BODY, 1.0, Left);
        to.line(&format!("M{list} {}H{}", y + 8.0, list + 150.0), THIN, 0.3);
    }
    to.text(Say("「Drive、スライダー、\n6.0 dB」", "“Drive, slider,\n6.0 dB”"), at(reader, now - 6.0), BODY, 1.0, Left);
    let mut way = |from: f32, till: f32, y: f32, seconds: f32| {
        let path = format!("M{from} {y}H{till}");
        to.line(&path, THIN, 1.0);
        to.dot(at(from, y), 4.0);
        to.flow(&path, 6.0, seconds, 0.0);
    };
    way(EDGE + 112.0, list - 24.0, now, 1.6);
    way(list + 174.0, reader - 24.0, now, 1.6);
    way(reader + 150.0, EDGE + 4.0, wish, 4.0);
    way(EDGE + 4.0, reader + 150.0, news, 4.0);
    to.note(Say("コマごと", "Every frame"), at(EDGE + 114.0, now - 16.0), Left);
    to.note(Say("いつでも", "Any time"), at(list + 174.0, now - 16.0), Left);
    to.note(Say("頼みごと：動かす、押す、キーを移す。次のコマで、キーで操作したときと同じに行う", "What it asks for: move, press, bring the keys here. Done at the next frame, the same as with the keys"), at(EDGE, wish - 14.0), Left);
    to.note(Say("知らせ：キーの行き先と、そこで変わった値。オートメーションの動きは知らせない", "What it is told: where the keys went, and what changed there. Automation does not make it speak"), at(EDGE, news - 14.0), Left);
    (to, Say("窓は、いま何があるかをコマごとに書き、読み上げソフトはそれを読む。頼みごとは次のコマで、キーと同じに行う。キーの行き先と、そこで変わった値だけを知らせる", "Every frame the window writes down what is there, and the screen reader reads that. What it asks for is done at the next frame, the same as with the keys. It is told only where the keys went and what changed there"))
}

// ---- A window put together by hand (docs/spec.md 11.2) ----

fn place(english: bool) -> (Paper, Say) {
    const SMALL: f32 = 0.62; // how large the window is drawn here
    const PAD: f32 = 160.0; // the part in tests/temper/parts.rs
    let (mut to, corner) = (Paper::new(english, 330.0), at(250.0, 46.0));
    let (drive, pad) = (at(28.0, 70.0), at(260.0, 70.0));
    let big = 1.5;
    let on = |p: Point| at(corner.x + p.x * SMALL, corner.y + p.y * SMALL);
    to.head(Say("volund.toml", "volund.toml"), at(EDGE, 24.0), Left);
    to.head(Say("窓", "The window"), at(corner.x, 24.0), Left);
    to.head(Say("DAW", "DAW"), at(612.0, 24.0), Left);
    let code = |to: &mut Paper, lines: &[&'static str], top: f32| {
        for (i, &line) in lines.iter().enumerate() {
            to.text(Say(line, line), at(EDGE, top + 20.0 * i as f32), BODY, if i == 0 { 0.6 } else { 1.0 }, Left);
        }
    };
    code(&mut to, &["[[place]]", "id = \"drive\"", "at = [28, 70]", "scale = 1.5"], 62.0);
    code(&mut to, &["[[place]]", "own = \"parts::pad\"", "params = [\"tone\", \"volund.mix\"]", "at = [260, 70]"], 178.0);
    // From each `at` to the corner it names. The second one goes between the knob and the pad
    let (first, second) = (on(drive), on(pad));
    let gap = (on(at(drive.x + parts::KNOB * big, 0.0)).x + second.x) * 0.5;
    to.line(&format!("M112 98H222C236 98 236 {} 250 {}H{}", first.y, first.y, first.x), THIN, 0.6);
    to.line(&format!("M120 234H{}Q{gap} 234 {gap} 226V{}Q{gap} {} {} {}", gap - 8.0, second.y + 6.0, second.y, second.x, second.y), THIN, 0.6);
    let (right, bottom) = (corner.x + 460.0 * SMALL, corner.y + 380.0 * SMALL);
    to.line(&format!("M{} {}H{right}V{bottom}H{}Z", corner.x, corner.y, corner.x), THIN, 0.3);
    to.dot(first, 3.0);
    to.dot(second, 3.0);
    // The knob, as large as `scale` says
    let (mid, r) = (on(at(drive.x + parts::KNOB * big * 0.5, drive.y + parts::KNOB * big * 0.5)), 40.0 * big * SMALL);
    let rim = |turn: f32| at(mid.x + r * (turn * std::f32::consts::TAU).sin(), mid.y - r * (turn * std::f32::consts::TAU).cos());
    let (low, now, high) = (rim(-0.375), rim(0.16), rim(0.375));
    to.line(&format!("M{} {}A{r} {r} 0 0 1 {} {}", now.x, now.y, high.x, high.y), THIN, 0.6);
    to.line(&format!("M{} {}A{r} {r} 0 1 1 {} {}", low.x, low.y, now.x, now.y), BOLD, 1.0);
    // The pad, and the point on it that stands for two parameters
    let (side, x, y) = (PAD * SMALL, 0.58, 0.36);
    let point = at(second.x + side * x, second.y + side * (1.0 - y));
    to.line(&format!("M{} {}h{side}v{side}h-{side}Z", second.x, second.y), THIN, 0.3);
    to.line(&format!("M{} {}v{side}M{} {}h{side}", point.x, second.y, second.x, point.y), THIN, 0.6);
    to.dot(point, 5.0);
    // What goes back and forth
    let (edge, bus) = (second.x + side, 600.0);
    let rows = [(Say("Tone", "Tone"), x, 116.0), (Say("Mix", "Mix"), y, 176.0)];
    let (out, back) = (128.0, 164.0);
    let there = format!("M{edge} {out}H{bus}");
    let here = format!("M{bus} {back}H{edge}");
    to.line(&there, BOLD, 1.0);
    to.line(&here, THIN, 0.6);
    to.line(&format!("M{bus} {}V{}", rows[0].2, rows[1].2), THIN, 0.6);
    for (name, value, y) in rows {
        to.text(name, at(612.0, y - 12.0), BODY, 1.0, Left);
        to.line(&format!("M{bus} {y}H{}", WIDE - EDGE), THIN, 0.6);
        to.dot(at(612.0 + (WIDE - EDGE - 612.0) * value, y), 5.0);
    }
    to.text(Say("values()", "values()"), at(right + 8.0, out - 12.0), BODY, 1.0, Left);
    to.text(Say("set()", "set()"), at(right + 8.0, back + 20.0), BODY, 1.0, Left);
    to.note(Say("書いたものだけが、書いた場所に出る", "Only what is written here is in the window, right where it says"), at(EDGE, 312.0), Left);
    to.flow(&there, 6.0, 3.0, 0.0);
    to.flow(&here, 4.0, 3.0, 1.5);
    (to, Say("volund.toml の [[place]] が、つまみと自分の部品の置き場所を決める。自分の部品は、values() でつまみを動かし、set() で今の位置を受け取る", "Each [[place]] in volund.toml puts a knob or a part of your own in the window. The part moves its parameters with values() and hears where they are with set()"))
}

// ---- A curve that moves two knobs (docs/spec.md 11.2) ----

fn curves(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 318.0);
    let (left, top, wide, high) = (EDGE, 46.0, 300.0, 150.0);
    let point = at(left + 196.0, top + 42.0);
    to.head(Say("窓", "The window"), at(left, 24.0), Left);
    to.head(Say("つまみと DAW", "Parameters and the DAW"), at(412.0, 24.0), Left);
    to.line(&format!("M{left} {}H{}", top + high * 0.6, left + wide), THIN, 0.3);
    to.line(&format!("M{left} {top}V{}H{}", top + high, left + wide), THIN, 0.3);
    // The hill: flat, up to the point, and down again
    let flat = top + high * 0.6;
    to.line(&format!("M{left} {flat}C{} {flat} {} {} {} {}S{} {flat} {} {flat}", left + 110.0, point.x - 46.0, point.y, point.x, point.y, point.x + 50.0, left + wide), BOLD, 1.0);
    to.line(&format!("M{} {}V{}M{left} {}H{}", point.x, point.y, top + high, point.y, point.x), THIN, 0.6);
    to.dot(point, 7.0);
    // The two values, and the way to each
    let rows = [(Say("量", "Amount"), 0.72, point.y), (Say("周波数", "Frequency"), 0.6, top + 118.0)];
    let bus = 380.0;
    let out = format!("M{} {}H{bus}", point.x + 12.0, point.y);
    to.line(&out, BOLD, 1.0);
    to.line(&format!("M{bus} {}V{}", rows[0].2, rows[1].2), BOLD, 1.0);
    for (name, value, y) in rows {
        to.text(name, at(412.0, y - 12.0), BODY, 1.0, Left);
        to.line(&format!("M{bus} {y}H{}", WIDE - EDGE), THIN, 0.6);
        to.dot(at(412.0 + (WIDE - EDGE - 412.0) * value, y), 5.0);
    }
    // Back from the values: once to the sound, once to the line
    let y = 252.0;
    let back = format!("M{} {}V{y}H{}", WIDE - EDGE - 60.0, rows[1].2 + 10.0, left + 236.0);
    to.line(&back, THIN, 0.6);
    to.text(Say("同じフィルターが、線を描き、音も変える", "The same filters draw the line and change the sound"), at(left + 246.0, y - 12.0), BODY, 1.0, Left);
    let up = format!("M{} {y}H{}V{}", left + 236.0, left + 60.0, top + high + 10.0);
    to.line(&up, THIN, 0.6);
    to.dot(at(left + 236.0, y), 5.0);
    to.note(Say("1 つの点が 2 つのつまみを動かす。DAW には、つまみを回したときと同じに記録される", "One point moves two parameters. The DAW records them as if two knobs were turned"), at(EDGE, 300.0), Left);
    to.flow(&out, 6.0, 3.0, 0.0);
    to.flow(&back, 4.0, 3.0, 1.0);
    to.flow(&up, 4.0, 3.0, 2.0);
    (to, Say("指が曲線の点を引く。部品はその場所を、周波数と量の 2 つのつまみの値にして、つまみを 2 つ回したときと同じように DAW へ渡す。音のフィルターがその値を受け取る。窓も、同じフィルターをもう 1 組持っていて、同じ値から線を描く", "A finger pulls a point of the curve. The part turns its place into two parameters, the frequency and the amount, and both go to the DAW as if two knobs had been turned. The filters in the sound take the two values, and so does a second set of the same filters in the window, which draws the line"))
}

// ---- A key played in the window (docs/spec.md 11.2) ----

fn played(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 296.0);
    let (left, top, key, long) = (EDGE, 46.0, 26.0, 88.0);
    to.head(Say("窓", "The window"), at(left, 24.0), Left);
    to.head(Say("音の処理", "The sound"), at(440.0, 24.0), Left);
    // One octave. F is down
    for i in 0..=7 {
        let x = left + key * i as f32;
        to.line(&format!("M{x} {top}V{}", top + long), THIN, 0.5);
    }
    to.line(&format!("M{left} {}H{}", top + long, left + 7.0 * key), BOLD, 1.0);
    to.line(&format!("M{left} {top}H{}", left + 7.0 * key), THIN, 1.0);
    for i in [1.0, 2.0, 4.0, 5.0, 6.0] {
        to.line(&format!("M{} {top}V{}", left + key * i, top + 52.0), 14.0, 1.0);
    }
    let pressed = at(left + 3.5 * key, top + 70.0);
    to.dot(pressed, 7.0);
    // The count, down to the sound
    let (count, note, play) = (276.0, 440.0, 600.0);
    let y = pressed.y;
    let go = format!("M{} {y}H{}", pressed.x + 12.0, WIDE - EDGE);
    to.line(&go, BOLD, 1.0);
    to.dot(at(count, y), 5.0);
    to.text(Say("回数 2 → 3", "Count 2 → 3"), at(count, y - 14.0), BODY, 1.0, Middle);
    to.dot(at(note, y), 5.0);
    to.text(Say("奇数：押された", "Odd: it is down"), at(note, y - 14.0), BODY, 1.0, Left);
    // The notes of the DAW join
    let host = format!("M{note} {}H{play}V{y}", y + 62.0);
    to.line(&host, THIN, 0.6);
    to.text(Say("DAW からの音符", "Notes from the DAW"), at(note, y + 48.0), BODY, 1.0, Left);
    to.dot(at(play, y), 5.0);
    to.text(Say("楽器", "Instrument"), at(WIDE - EDGE, y - 14.0), BODY, 1.0, Right);
    // What is held goes back
    let low = 234.0;
    let back = format!("M{} {y}V{low}H{}V{}", play + 40.0, pressed.x, top + long + 10.0);
    to.line(&back, THIN, 0.6);
    to.text(Say("押されている鍵", "The keys that are held"), at(count, low - 12.0), BODY, 1.0, Left);
    to.note(Say("待つ処理はない。押した鍵は次のブロックで読まれ、押されている鍵は次の描画で窓に映る", "Nothing waits. The sound reads the counts in its next block, and the window shows the keys in its next frame"), at(EDGE, 278.0), Left);
    to.flow(&go, 6.0, 3.0, 0.0);
    to.flow(&host, 4.0, 3.0, 1.0);
    to.flow(&back, 4.0, 3.0, 2.0);
    (to, Say("窓の鍵盤に指がある。鍵が下りるか上がるたびに、窓はその鍵の回数を 1 つ増やす。次のブロックの初めに、音の処理が回数を読む。奇数なら、その鍵は押されている。その音符は DAW からの音符と合わさり、楽器が両方を鳴らす。押されている鍵は窓に戻り、窓がその鍵を光らせる", "A finger on the keyboard in the window. Each time a key goes down or up, the window adds one to the count of that key. At the start of the next block the sound reads the counts: an odd count is a key that is down. The note joins those from the DAW, and the instrument plays both. The keys that are held go back to the window, which lights them"))
}

/// A file the user chose, from the project to the sound (docs/design.md 11.2)
fn files(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 330.0);
    let (reader, split, end) = (270.0, 330.0, 430.0);
    to.head(Say("プロジェクト", "The project"), at(EDGE, 28.0), Left);
    to.head(Say("音の裏で読む", "Read behind the sound"), at(reader, 28.0), Middle);
    to.head(Say("中身と、音", "The contents, and the sound"), at(end, 28.0), Left);
    let y = 150.0;
    to.text(Say("場所\n長さ\nSHA-256", "Place\nLength\nSHA-256"), at(EDGE, y - 20.0), BODY, 1.0, Left);
    let go = format!("M{} {y}H{split}", EDGE + 84.0);
    to.line(&go, BOLD, 1.0);
    to.dot(at(reader, y), 6.0);
    to.text(Say("比べる", "Compare"), at(reader, y - 18.0), BODY, 1.0, Middle);
    let rows = [
        (74.0, Say("同じ", "The same"), Say("波形が出て、鳴る", "The waveform is shown, and it plays")),
        (y, Say("中身が違う", "Another one"), Say("使うと決めるまで、無音", "Silent until you say that it is meant")),
        (226.0, Say("ない", "Not there"), Say("場所を教えるまで、無音", "Silent until you show where it is")),
    ];
    for (i, (row, name, what)) in rows.into_iter().enumerate() {
        let path = format!("M{split} {y}C{} {y} {} {row} {} {row}", split + 40.0, split + 40.0, end - 16.0);
        to.line(&path, if i == 0 { BOLD } else { THIN }, 1.0);
        to.dot(at(end - 12.0, row), if i == 0 { 6.0 } else { 3.0 });
        to.text(name, at(end + 4.0, row - 4.0), BODY, 1.0, Left);
        to.note(what, at(end + 4.0, row + 16.0), Left);
        if i == 0 {
            to.flow(&path, 6.0, 3.0, 1.0);
        }
    }
    to.flow(&go, 6.0, 3.0, 0.0);
    to.note(Say("もう鳴っている音は、始めの録音のまま鳴り終わる。音の処理は、何も待たない", "A note that already sounds keeps the recording it began with. The sound waits for nothing"), at(EDGE, 300.0), Left);
    (to, Say("プロジェクトがファイルについて持つのは、場所と長さと SHA-256。音の裏のスレッドがファイルを読み、比べる。中身が同じなら、波形が出て鳴る。中身が違えば、使うと決めるまで無音。なければ、場所を教えるまで無音。もう鳴っている音は、始めの録音のまま鳴り終わる", "What a project holds of a file is its place, its length and its SHA-256. A thread behind the sound reads the file and compares. The same contents: the waveform is shown and it plays. Other contents: silent until the user says that it is meant. Not there: silent until the user shows where it is. A note that already sounds keeps the recording it began with"))
}

/// Which files a saved sound needs, and whether they are here
fn needed(english: bool) -> (Paper, Say) {
    let mut to = Paper::new(english, 330.0);
    let (ask, split, end) = (270.0, 330.0, 430.0);
    to.head(Say("保存した音", "The saved sound"), at(EDGE, 28.0), Left);
    to.head(Say("探して比べる", "Look and compare"), at(ask, 28.0), Middle);
    to.head(Say("state", "state"), at(end, 28.0), Left);
    let y = 158.0;
    to.text(Say("場所\n長さ\nSHA-256", "Place\nLength\nSHA-256"), at(EDGE, y - 20.0), BODY, 1.0, Left);
    let go = format!("M{} {y}H{split}", EDGE + 84.0);
    to.line(&go, BOLD, 1.0);
    to.dot(at(ask, y), 6.0);
    to.note(Say("製品は要らない", "No product needed"), at(ask, y + 26.0), Middle);
    let rows = [
        (74.0, Say("same", "same"), Say("元の場所に、同じ中身がある", "The same contents, where it was")),
        (130.0, Say("moved", "moved"), Say("同じ中身が --in にある。選び直す", "The same contents, in --in. Choose it again")),
        (186.0, Say("changed", "changed"), Say("元の場所に、別の中身がある。製品は無音", "Something else has its place. The product is silent")),
        (242.0, Say("missing", "missing"), Say("どこにもない。製品は無音", "It is nowhere. The product is silent")),
    ];
    for (i, (row, name, what)) in rows.into_iter().enumerate() {
        let path = format!("M{split} {y}C{} {y} {} {row} {} {row}", split + 40.0, split + 40.0, end - 16.0);
        to.line(&path, if i == 0 { BOLD } else { THIN }, 1.0);
        to.dot(at(end - 12.0, row), if i == 0 { 6.0 } else { 3.0 });
        to.text(name, at(end + 4.0, row - 4.0), BODY, 1.0, Left);
        to.note(what, at(end + 4.0, row + 16.0), Left);
        if i == 0 {
            to.flow(&path, 6.0, 3.0, 1.0);
        }
    }
    to.flow(&go, 6.0, 3.0, 0.0);
    to.note(Say("一覧に載るのは、名前と長さと SHA-256。フォルダの場所は載らない", "The list tells the name, the length and the SHA-256, and never the folders"), at(EDGE, 300.0), Left);
    (to, Say("保存した音が挙げるファイルを、製品なしで 1 つずつ探す。元の場所に同じ中身があれば、そのまま。同じ中身が --in のフォルダにあれば、移動した。選び直しが要る。元の場所に別のものがあれば、中身が違う。どこにもなければ、見つからない。一覧に載るのは、名前と長さと SHA-256 で、フォルダの場所は載らない", "Each file that a saved sound names is looked for, without its product. It is where it was, with the same contents: the same. The same contents are in the folder of --in: moved, and it has to be chosen again. Something else has its place: changed. It is nowhere: missing. The list tells the name, the length and the SHA-256, and never the folders"))
}

/// All the figures: (file name, contents)
fn figures() -> Vec<(String, String)> {
    let mut all = Vec::new();
    for (name, draw) in FIGURES {
        for (lang, english) in [("ja", false), ("en", true)] {
            for (theme, dark) in [("light", false), ("dark", true)] {
                let (paper, title) = draw(english);
                all.push((format!("{name}-{lang}-{theme}.svg"), paper.end(dark, title)));
            }
        }
    }
    all
}

/// Are the figures in the design document the same as those the code draws now? If not, write them again with `VOLUND_FIGURES=write cargo test --lib figures_`
#[test]
fn figures_match_the_code() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/images/figures");
    let figures = figures();
    if std::env::var_os("VOLUND_FIGURES").is_some() {
        for (name, svg) in &figures {
            std::fs::write(folder.join(name), svg).unwrap();
        }
    }
    let read = |path: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap();
    let texts = ["docs/ja", "docs"].map(|folder| ["design.md", "window.md", "spec.md", "blueprint.md"].map(|name| read(&format!("{folder}/{name}"))).concat());
    let old: Vec<&str> = figures.iter().filter(|(name, svg)| std::fs::read_to_string(folder.join(name)).ok().as_ref() != Some(svg)).map(|(name, _)| name.as_str()).collect();
    assert!(old.is_empty(), "the figures are out of date: {old:?}. Write them again with VOLUND_FIGURES=write cargo test --lib figures_, and check the text of the design document too");
    for (name, _) in &figures {
        assert!(texts[usize::from(name.contains("-en-"))].contains(&format!("images/figures/{name}")), "{name} is in none of the documents");
    }
    let known: BTreeSet<_> = figures.iter().map(|(name, _)| name.clone()).collect();
    let there: BTreeSet<_> = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
    assert_eq!(there, known);
}
