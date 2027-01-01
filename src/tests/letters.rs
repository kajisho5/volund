//! The letters in the window: those that VOLUND has, and those it takes from the typefaces of the computer (docs/spec.md, chapter 11)

use crate::view::font::{self, Glyph, Segment};
use crate::view::outside;
use crate::view::sheet::NAME;
use std::io::Cursor;

/// One sentence or alphabet for each language
const EUROPE: &[&str] = &[
    "The quick brown fox jumps over the lazy dog 0123456789 !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~",
    "Größe Übergang Straße ä ö ü ß ẞ „Ton“",
    "Réglage dès où naïf çà âêîôû ëïüÿ œ æ «son»",
    "¿Señal? ¡Año! áéíóúü ª º",
    "Ganho ãõ àáâ ç Più velocità è é ì ò ù",
    "Lautstärke åäö ÆØÅ æøå þðý ĳ",
    "Wzmocnienie ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ",
    "Hlasitost áčďéěíňóřšťúůýž ĹĽŔ ĺľŕ",
    "Hangerő őű ŐŰ Zgłos đ Đ ș ț Ș Ț ăâî şţ",
    "Garsas ąčęėįšųūž āēģīķļņū õäöü",
    "Ses yüksekliği ğ ı İ ş Ş",
    "Âm lượng ơ ư đ ấ ầ ẩ ẫ ậ ắ ặ ế ệ ị ọ ỏ ố ộ ớ ợ ụ ủ ứ ự ỳ ỵ ỷ ỹ",
    "Громкость абвгдежзийклмнопрстуфхцчшщъыьэюя АБВГДЕЁЖЗИЙ",
    "Гучність ґ є і ї Ґ Є І Ї Јачина ђ ј љ њ ћ џ Ўў",
    "° ± µ × ÷ – — • … ∞ − ½ ² ³ ¹ § © ® ™ € £ ¥ ≤ ≥ ≠ ≈ ← → Ω π √ ∑ ‰ ″",
];

#[test]
fn letters_of_europe_are_always_there() {
    for text in EUROPE {
        assert!(font::letters(text, NAME).is_some(), "{text}: {:?}", text.chars().filter(|&c| font::letters(c.encode_utf8(&mut [0; 4]), NAME).is_none()).collect::<String>());
        assert_eq!(font::unexpected(text), None, "{text}");
    }
}

#[test]
fn letters_with_a_mark_written_after_them_are_one() {
    // The left is written in two or three parts, as the Finder of macOS writes the names of files
    for (parts, whole) in [("e\u{301}", "é"), ("A\u{30a}ngstro\u{308}m", "Ångström"), ("o\u{302}\u{301}", "ố"), ("и\u{306}е\u{308}", "йё"), ("s\u{326}", "ș")] {
        assert_ne!(parts, whole);
        assert_eq!(font::letters(parts, NAME), font::letters(whole, NAME), "{whole}");
        assert_eq!(font::width(parts, NAME), font::width(whole, NAME), "{whole}");
    }
    let join = |parts: &str| {
        let mut parts = parts.chars();
        let first = parts.next().unwrap();
        parts.try_fold(first, outside::join)
    };
    let kana = "かがきぎくぐけげこごさざしじすずせぜそぞただちぢつづてでとどはばひびふぶへべほぼうゔカガキギコゴソゾチヂツヅテデトドハバホボウヴ";
    let greek = "αάεέηήιίοόυύωώΑΆΕΈΗΉΙΊΟΌΥΎΩΏ";
    for (text, mark) in [(kana, '\u{3099}'), ("はぱひぴふぷへぺほぽハパヒピフプヘペホポ", '\u{309a}'), (greek, '\u{301}'), ("ιϊυϋ", '\u{308}')] {
        for (letter, whole) in text.chars().zip(text.chars().skip(1)).step_by(2) {
            assert_eq!(outside::join(letter, mark), Some(whole), "{letter}");
            assert_eq!(outside::join(whole, mark), None, "{whole}");
        }
    }
    for lone in "あっんなまゃやらアッンナマャヤラ漢a".chars() {
        assert_eq!((outside::join(lone, '\u{3099}'), outside::join(lone, '\u{309a}')), (None, None), "{lone}");
    }
    for (parts, whole) in [("\u{1112}\u{1161}\u{11ab}", '한'), ("\u{1100}\u{1173}\u{11af}", '글'), ("\u{1100}\u{1161}", '가'), ("\u{1112}\u{1175}\u{11c2}", '힣')] {
        assert_eq!(join(parts), Some(whole));
    }
    assert_eq!(outside::join('한', '\u{11ab}'), None);
}

#[test]
fn letters_that_nobody_can_be_expected_to_see() {
    assert_eq!(font::unexpected("歪み ゲイン 漢字 音量 소리 声音 Ένταση が 한"), None);
    // pictures, languages that join their letters or go from right to left, parts of letters, private ones
    for c in "🎛😀صوتקול\u{301}\u{200b}\u{202e}\u{e000}".chars() {
        assert_eq!(font::unexpected(&format!("Größe {c} 歪み")), Some(c), "{c:?}");
    }
    for text in ["เสียง", "صوت", "קול", "\u{200b}", "\u{202e}"] {
        assert_eq!(font::lost(text), text.chars().count(), "{text:?}");
    }
}

// ---- Small font files made here ----

fn two(x: i32) -> [u8; 2] {
    (x as i16).to_be_bytes()
}
fn four(x: usize) -> [u8; 4] {
    (x as u32).to_be_bytes()
}
/// Puts the tables into one file. With `several`, a file that can hold several typefaces
fn file(tables: &[(&[u8; 4], Vec<u8>)], several: bool) -> Vec<u8> {
    let before = if several { 16 } else { 0 };
    let mut out = Vec::new();
    if several {
        out.extend(b"ttcf\0\x01\0\0\0\0\0\x01");
        out.extend(four(before));
    }
    out.extend([0, 1, 0, 0]);
    out.extend(two(tables.len() as i32));
    out.extend([0; 6]);
    let mut at = before + 12 + tables.len() * 16;
    for (name, data) in tables {
        out.extend(*name);
        out.extend([0; 4]);
        out.extend(four(at));
        out.extend(four(data.len()));
        at += data.len();
    }
    tables.iter().for_each(|(_, data)| out.extend(data));
    out
}
/// 1000 to the size of the text. Every shape is 500 + its number wide
fn common(shapes: usize) -> Vec<(&'static [u8; 4], Vec<u8>)> {
    let mut head = vec![0; 54];
    head[18..20].copy_from_slice(&two(1000));
    let mut hhea = vec![0; 36];
    hhea[34..].copy_from_slice(&two(shapes as i32));
    vec![(b"head", head), (b"hhea", hhea), (b"hmtx", (0..shapes).flat_map(|i| [two(500 + i as i32), two(0)]).flatten().collect())]
}
/// From letters that follow each other to shapes that follow each other
fn cmap(first: u32, count: u32, all: bool) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 1, 0, 3, 0, if all { 10 } else { 1 }, 0, 0, 0, 12];
    if all {
        out.extend([0, 12, 0, 0, 0, 0, 0, 28, 0, 0, 0, 0, 0, 0, 0, 1]);
        [first, first + count - 1, 1].iter().for_each(|x| out.extend(x.to_be_bytes()));
    } else {
        let (first, last) = (first as i32, (first + count) as i32 - 1);
        // two rows, and the second is the end
        [4, 32, 0, 4, 0, 0, 0, last, -1, 0, first, -1, 1 - first, 1, 0, 0].iter().for_each(|&x| out.extend(two(x)));
    }
    out
}

/// The lines, rounded: the start and then each segment
fn lines(glyph: &Glyph) -> Vec<Vec<i32>> {
    let place = |x: f32, y: f32| [x.round() as i32, y.round() as i32];
    let mut out = Vec::new();
    for contour in glyph.contours() {
        out.push(place(contour.start.x, contour.start.y).to_vec());
        out.extend(contour.segments.iter().map(|segment| match *segment {
            Segment::Straight(end) => place(end.x, end.y).to_vec(),
            Segment::Curve(c, end) => [place(c.x, c.y), place(end.x, end.y)].concat(),
        }));
    }
    out
}
fn shape(file: &[u8], c: char) -> Option<Vec<Vec<i32>>> {
    outside::glyph(Cursor::new(file), c).map(|glyph| lines(&glyph))
}

/// A: a square with a round corner. B: a ring without any point on the line. C: A at half the size, and again at another place. D: nothing. E: itself
fn truetype(all: bool, several: bool) -> Vec<u8> {
    let simple = |ends: &[i32], points: &[(i32, i32, bool)]| {
        let mut out = [two(ends.len() as i32), two(0), two(0), two(0), two(0)].concat();
        ends.iter().for_each(|&end| out.extend(two(end)));
        out.extend(two(0));
        out.extend(points.iter().map(|point| u8::from(point.2)));
        for axis in [0, 1] {
            let mut last = 0;
            for &(x, y, _) in points {
                let to = if axis == 0 { x } else { y };
                out.extend(two(to - last));
                last = to;
            }
        }
        out.resize(out.len().next_multiple_of(4), 0);
        out
    };
    let part = |flags: i32, id: i32, rest: &[i32]| [flags, id].iter().chain(rest).flat_map(|&x| two(x)).collect::<Vec<_>>();
    let head = [two(-1), two(0), two(0), two(0), two(0)].concat();
    let shapes = [
        vec![],
        simple(&[4], &[(0, 0, true), (400, 0, true), (400, 200, true), (400, 400, false), (0, 400, true)]),
        simple(&[3], &[(100, 0, false), (100, 100, false), (0, 100, false), (0, 0, false)]),
        [head.clone(), part(0x1 | 0x2 | 0x8 | 0x20, 1, &[10, 20, 0x2000]), part(0x1 | 0x2, 1, &[1000, 0])].concat(),
        vec![],
        [head, part(0x1 | 0x2, 5, &[0, 0]), vec![0, 0]].concat(),
    ];
    let mut places = vec![0];
    shapes.iter().for_each(|shape| places.push(places.last().unwrap() + shape.len() / 2));
    let mut tables = common(shapes.len());
    tables.push((b"cmap", cmap('A' as u32, 5, all)));
    tables.push((b"loca", places.iter().flat_map(|&x| two(x as i32)).collect()));
    tables.push((b"glyf", shapes.concat()));
    file(&tables, several)
}

#[test]
fn letters_from_a_truetype_file() {
    for (all, several) in [(false, false), (true, false), (true, true)] {
        let file = truetype(all, several);
        let square = vec![vec![0, 0], vec![400, 0], vec![400, 200], vec![400, 400, 0, 400], vec![0, 0]];
        assert_eq!(shape(&file, 'A'), Some(square.clone()));
        assert_eq!(shape(&file, 'B'), Some(vec![vec![50, 0], vec![100, 0, 100, 50], vec![100, 100, 50, 100], vec![0, 100, 0, 50], vec![0, 0, 50, 0]]));
        assert_eq!(shape(&file, 'D'), Some(vec![]));
        assert_eq!((shape(&file, 'E'), shape(&file, 'F'), shape(&file, '@'), shape(&file, '漢')), (None, None, None, None));
        assert_eq!(outside::glyph(Cursor::new(&file), 'B').unwrap().advance, 502.0);
    }
    // C: the first part is half as large, and the second is at another place
    let half = [vec![10, 20], vec![210, 20], vec![210, 120], vec![210, 220, 10, 220], vec![10, 20]];
    let whole = [vec![1000, 0], vec![1400, 0], vec![1400, 200], vec![1400, 400, 1000, 400], vec![1000, 0]];
    assert_eq!(shape(&truetype(true, false), 'C'), Some([half, whole].concat()));
}

/// Letters from A, each with its program
fn cff(programs: &[Vec<u8>], own: &[Vec<u8>], shared: &[Vec<u8>], groups: bool) -> Vec<u8> {
    let list = |items: &[Vec<u8>]| {
        if items.is_empty() {
            return vec![0, 0];
        }
        let mut out = [&two(items.len() as i32)[..], &[2]].concat();
        let mut at = 1;
        out.extend(two(at));
        items.iter().for_each(|item| {
            at += item.len() as i32;
            out.extend(two(at));
        });
        items.iter().for_each(|item| out.extend(item));
        out
    };
    let number = |x: usize| [&[29][..], &four(x)].concat();
    let shapes = list(&[&[vec![14]], programs].concat());
    // The first table says where the others are, and its own length does not depend on that
    let top = |shapes: usize, group: usize, groups_at: usize, private: usize| {
        let mut out = [number(shapes), vec![17]].concat();
        if groups { [(groups_at, 36), (group, 37)].iter().for_each(|&(at, key)| out.extend([number(at), vec![12, key]].concat())) } else { out.extend([number(6), number(private), vec![18]].concat()) }
        out
    };
    let before = 4 + list(&[b"x".to_vec()]).len() + list(&[top(0, 0, 0, 0)]).len() + 2 + list(shared).len();
    let private = before + shapes.len();
    let inner = [number(6), vec![19]].concat(); // the own list follows right after these 6 bytes
    let own = list(own);
    let which = private + inner.len() + own.len();
    let select = [vec![3, 0, 1, 0, 0, 0], two(programs.len() as i32 + 1).to_vec()].concat();
    let group = list(&[[number(6), number(private), vec![18]].concat()]);
    let head = [vec![1, 0, 4, 2], list(&[b"x".to_vec()]), list(&[top(before, which, which + select.len(), private)]), vec![0, 0], list(shared)].concat();
    let mut tables = common(programs.len() + 1);
    tables.push((b"cmap", cmap('A' as u32, programs.len() as u32, true)));
    tables.push((b"CFF ", [head, shapes, inner, own, select, group].concat()));
    file(&tables, false)
}
/// Numbers, and then the order
fn say(numbers: &[i32], order: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = numbers.iter().flat_map(|&x| [&[28][..], &two(x)].concat()).collect();
    out.extend(order);
    out
}

/// The same shape can be written with many different orders
#[test]
fn letters_from_an_opentype_file() {
    let (go, end) = (say(&[10, 20], &[21]), vec![14]);
    let write = |parts: &[Vec<u8>]| [&go[..], &parts.concat(), &end].concat();
    let same: &[&[Vec<u8>]] = &[
        // a box of lines
        &[write(&[say(&[300, 0, 0, 200, -300, 0], &[5])]), write(&[say(&[300, 200, -300], &[6])]), write(&[say(&[300], &[6]), say(&[200, -300], &[7])])],
        // with the width in front, hints, a mask of hints, numbers of every size
        &[
            write(&[say(&[300, 200, -300], &[6])]),
            [say(&[77, 10, 20], &[21]), say(&[300, 200, -300], &[6]), end.clone()].concat(),
            [say(&[77, 1, 2, 3, 4], &[1]), say(&[5, 6], &[19, 0b1110_0000]), go.clone(), say(&[300, 200, -300], &[6]), end.clone()].concat(),
            [vec![149, 159, 21, 247, 192, 247, 92, 251, 192, 6, 14]].concat(),
            write(&[[255, 1, 44, 0, 0, 255, 0, 200, 0, 0, 255, 254, 212, 0, 0, 6].to_vec()]),
        ],
        // curves that start flat and end upright, and back
        &[
            write(&[say(&[50, 0, 30, 20, 0, 60, 0, 40, -30, 10, -50, 0], &[8])]),
            write(&[say(&[50, 30, 20, 60, 40, -30, 10, -50], &[31])]),
            write(&[say(&[50, 30, 20, 60], &[31]), say(&[40, -30, 10, -50], &[30])]),
            write(&[say(&[50, 0, 30, 20, 0, 60, 0, 40, -30, 10, -50, 0], &[8]), say(&[], &[])]),
        ],
        // curves that start and end flat, or upright, and the first one a little off
        &[
            write(&[say(&[50, 5, 30, 20, 40, 0, 10, 0, 20, -20, 30, 0], &[8])]),
            write(&[say(&[5, 50, 30, 20, 40, 10, 20, -20, 30], &[27])]),
            write(&[say(&[50, 5, 30, 20, 40, 0, 10, 0, 20, -20, 30, 0, 0], &[12, 35])]),
        ],
        &[write(&[say(&[5, 50, 30, 20, 0, 40, 0, 10, 20, -20, 0, 30], &[8])]), write(&[say(&[5, 50, 30, 20, 40, 10, 20, -20, 30], &[26])])],
        // lines and then a curve, curves and then a line
        &[write(&[say(&[70, 80], &[5]), say(&[1, 2, 30, 40, 50, 6], &[8])]), write(&[say(&[70, 80, 1, 2, 30, 40, 50, 6], &[25])])],
        &[write(&[say(&[1, 2, 30, 40, 50, 6], &[8]), say(&[70, 80], &[5])]), write(&[say(&[1, 2, 30, 40, 50, 6, 70, 80], &[24])])],
        // two curves that are almost one line
        &[write(&[say(&[50, 0, 30, 9, 40, 0, 40, 0, 30, -9, 50, 0], &[8])]), write(&[say(&[50, 30, 9, 40, 40, 30, 50], &[12, 34])])],
        &[write(&[say(&[50, 3, 30, 9, 40, 0, 40, 0, 30, -5, 50, -7], &[8])]), write(&[say(&[50, 3, 30, 9, 40, 40, 30, -5, 50], &[12, 36])])],
        &[write(&[say(&[50, 3, 30, 9, 40, 1, 40, 2, 30, -5, 50, -10], &[8])]), write(&[say(&[50, 3, 30, 9, 40, 1, 40, 2, 30, -5, 50], &[12, 37])])],
        // small programs that are used by several letters: the own list, and the shared one. The numbers start at −107
        &[write(&[say(&[300, 200, -300], &[6])]), [go.clone(), say(&[-107], &[10])].concat(), [go.clone(), say(&[-106], &[29]), end.clone()].concat()],
    ];
    let (own, shared) = ([say(&[300, 200, -300], &[6, 14])], [vec![11], say(&[300, 200, -300], &[6, 11])]);
    for groups in [false, true] {
        for programs in same {
            let file = cff(programs, &own, &shared, groups);
            let first = shape(&file, 'A').unwrap();
            assert!(first.len() >= 3 && first[0] == [10, 20], "{first:?}");
            for (i, c) in ('A'..).take(programs.len()).enumerate() {
                assert_eq!(shape(&file, c).as_ref(), Some(&first), "{i} {:?}", programs[i]);
            }
        }
    }
    // the end of a curve stays where it was written, and the pieces follow it to a thousandth of the size
    let file = cff(&[write(&[say(&[0, 276, 224, 224, 276, 0], &[8])])], &[], &[], false);
    let glyph = outside::glyph(Cursor::new(&file), 'A').unwrap();
    let mut from = glyph.contours()[0].start;
    for segment in &glyph.contours()[0].segments {
        let Segment::Curve(c, end) = *segment else { break };
        for t in [0.25, 0.5, 0.75] {
            let on = |a: f32, c: f32, b: f32| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * c + t * t * b;
            let far = (on(from.x, c.x, end.x) - 510.0).hypot(on(from.y, c.y, end.y) - 20.0);
            assert!((far - 500.0).abs() < 1.2, "{far}"); // a quarter of a circle. The cubic curve itself is up to 0.14 away
        }
        from = end;
    }
    assert_eq!((from.x, from.y), (510.0, 520.0));
}

/// Whatever is in the file, the answer is a letter or none. Never a crash, and never a wait
#[test]
fn letters_from_a_broken_file() {
    let loops = cff(&[say(&[0, 0], &[21, 32, 10])], &[vec![32, 10, 32, 10]], &[], false);
    assert_eq!(shape(&loops, 'A'), None);
    let curved = cff(&[[say(&[10, 20], &[21]), say(&[50, 30, 20, 60, 40, -30, 10, -50], &[31]), say(&[-107], &[10])].concat()], &[say(&[300, 200, -300], &[6, 14])], &[], true);
    assert!(shape(&curved, 'A').is_some());
    for good in [truetype(false, false), truetype(true, true), curved] {
        for c in ['A', 'B', 'C', 'E'] {
            for len in 0..good.len() {
                let _ = shape(&good[..len], c);
            }
            for at in 0..good.len() {
                for wrong in [0, 1, 0x7f, 0x80, 0xff, good[at].wrapping_add(1), good[at].wrapping_sub(1)] {
                    let mut bad = good.clone();
                    bad[at] = wrong;
                    let _ = shape(&bad, c);
                }
            }
        }
    }
}

/// The real files of this computer
/// A typeface with one letter, a block
fn block(c: char, high: i32) -> Vec<u8> {
    let mut glyf = [1, 100, 0, 800, high, 3, 0].map(two).concat(); // one line, its edges, the last point, no program
    glyf.extend([1; 4]);
    glyf.extend([100, 700, 0, -700, 0, 0, high, 0].map(two).concat());
    let mut tables = common(2);
    tables.push((b"cmap", cmap(c as u32, 1, false)));
    tables.push((b"loca", [0, 0, glyf.len() as i32 / 2].map(two).concat()));
    tables.push((b"glyf", glyf));
    file(&tables, false)
}

/// A program brings typefaces of its own. The newest is asked first, and one that is not whole is refused
#[test]
fn letters_from_a_typeface_that_is_given() {
    const ONE: char = '\u{3400}';
    let high = || outside::find(ONE).map(|glyph| lines(glyph).concat().into_iter().max().unwrap());
    let whole = block(ONE, 300);
    for length in 0..whole.len() {
        assert!(!outside::give(whole[..length].to_vec()), "cut short after {length} of {} bytes", whole.len());
    }
    for gone in [b"cmap", b"head", b"hhea", b"hmtx", b"loca", b"glyf"] {
        let mut file = whole.clone();
        let at = file.windows(4).position(|four| four == gone).unwrap();
        file[at] = b'?';
        assert!(!outside::give(file), "{}", String::from_utf8_lossy(gone));
    }
    let mut odd = whole.clone(); // the letters are listed in a form that is not read
    let at = odd.windows(4).position(|four| four == [0, 4, 0, 32]).unwrap();
    odd[at + 1] = 6;
    assert!(!outside::give(odd));

    assert!(outside::give(whole));
    assert_eq!(high(), Some(800)); // the right edge
    assert!(outside::give(block(ONE, 900)));
    assert_eq!(high(), Some(900));
}

#[test]
fn letters_from_this_computer() {
    let start = std::time::Instant::now();
    let files = outside::files(&outside::folders());
    println!("{} and {} files, found in {:?}", files[0].len(), files[1].len(), start.elapsed());
    for path in files.iter().flatten() {
        let have: String = "漢字歪みガ한Ωω".chars().filter(|&c| std::fs::File::open(path).ok().and_then(|file| outside::glyph(file, c)).is_some_and(|glyph| !glyph.contours().is_empty())).collect();
        println!("{have:<12} {}", path.display());
    }
    // Windows and macOS always come with these. On Linux it depends on what was installed
    let text = "歪みゲイン漢字Ω音量";
    if cfg!(any(windows, target_os = "macos")) {
        assert_eq!(font::lost(text), 0, "{text}");
    }
    // the letters fill squares, so they are all about as wide as the text is high
    for c in text.chars().filter(|&c| font::lost(c.encode_utf8(&mut [0; 4])) == 0) {
        let wide = font::width(c.encode_utf8(&mut [0; 4]), NAME) / NAME.size;
        assert!((0.6..1.1).contains(&wide), "{c} {wide}");
    }
}
#[test]
fn letters_hyphen_is_shorter_than_a_minus_sign() {
    let shape = |text: &str| font::letters(text, NAME);
    for (written, meant) in [("-6", "−6"), ("0 to -6", "0 to −6"), ("5-10", "5−10"), ("L-", "L−"), ("-", "−"), ("a -b", "a −b")] {
        assert_eq!(shape(written), shape(meant), "{written}");
    }
    for (written, minus) in [("Built-in", "Built−in"), ("3-band", "3−band"), ("Keys-61", "Keys−61"), ("Übergröße-Ä", "Übergröße−Ä"), ("До-ре", "До−ре")] {
        assert!(font::width(written, NAME) < font::width(minus, NAME) - 1.5, "{written}");
    }
}
