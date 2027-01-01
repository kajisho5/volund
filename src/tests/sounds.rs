//! The sounds with names: the file, the folder, the row at the top of the window and the project (docs/spec.md, chapter 10)

use super::rest::every_order;
use super::view::SAMPLE;
use super::{DELTA, GAIN, Gain, INFO, LEVEL, MIX, MODE, rig, vst3};
use crate::glue::{ParamInfo, PluginInfo, SoundInfo};
use crate::runtime::inspect::{INSPECTOR, Inspector, Look};
use crate::runtime::instance::{Instance, Product};
use crate::runtime::sounds::{LONGEST, Line, Now, Origin, PLACE, Refusal, Sound, folder, is_name, lines, value_of};
use crate::view::bar::{Do, Stand, Turn, Want, next};
use crate::view::line::{Point, at};
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::Screen;
use crate::view::sheet::LIGHT;
use std::ffi::CString;
use std::fs;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A folder of its own for the user's files, which is gone afterwards
pub(super) struct Home(PathBuf);
impl Home {
    pub(super) fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("volund-sounds-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let home = Home(std::env::temp_dir().join(name));
        fs::create_dir(&home.0).unwrap();
        PLACE.set(Some(home.0.clone()));
        home
    }
    pub(super) fn text(&self, info: &PluginInfo, name: &str) -> String {
        fs::read_to_string(folder(info).unwrap().join(format!("{name}.vpreset"))).unwrap()
    }
    pub(super) fn put(&self, info: &PluginInfo, name: &str, text: impl AsRef<[u8]>) -> Sound {
        let folder = folder(info).unwrap();
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{name}.vpreset")), text).unwrap();
        of(Origin::User, name)
    }
    /// Everything that is there, below the folder
    fn files(&self, info: &PluginInfo) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder(info).unwrap()).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        PLACE.set(None);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn of(from: Origin, name: &str) -> Sound {
    Sound { from, name: name.into() }
}
fn defaults(info: &PluginInfo) -> Vec<f64> {
    info.params.iter().map(ParamInfo::default_host).collect()
}
const START: &str = "VOLUND-PRESET 1\nplugin=com.example.unit\n";

// ---- The file ----

#[test]
fn sounds_the_file_is_as_in_the_spec() {
    let home = Home::new();
    let mut values = defaults(&INFO);
    for (n, plain) in [(MIX, 35.0), (GAIN, -12.5), (LEVEL, 0.1), (MODE, 1.0), (DELTA, 1.0)] {
        values[n as usize - 1] = INFO.params[n as usize - 1].to_host(plain);
    }
    let mut now = Now::new(&INFO);
    now.save(&INFO, "Warm Bus", &values, &[]).unwrap();
    assert_eq!(now.sound, of(Origin::User, "Warm Bus"));
    let folder = folder(&INFO).unwrap();
    let own = if cfg!(target_os = "macos") { home.0.join("Example Audio/Unit") } else { home.0.join("Example Audio/Unit/Presets") };
    assert_eq!(folder, own);
    // neither Bypass nor Delta, and the numbers are as short as they can be
    let text = "volund.mix=35\nvolund.output=0\nvolund.autogain=Off\ngain=-12.5\nlevel=0.1\nmode=B\nsize=Small\n";
    assert_eq!(fs::read_to_string(folder.join("Warm Bus.vpreset")).unwrap(), format!("{START}{text}"));
    assert_eq!(home.files(&INFO), ["Warm Bus.vpreset"], "nothing else is left behind");
}

/// Whatever the values are, they come back as the same ones. So the sound is the same in every format and DAW
#[test]
fn sounds_the_values_come_back_exactly() {
    let _home = Home::new();
    let mut seed = 1_u64;
    for (info, times) in [(&INFO, 300), (&SAMPLE, 100)] {
        for _ in 0..times {
            let values: Vec<f64> = info.params.iter().map(|p| {
                seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
                p.clean_host((seed >> 11) as f64 / (1_u64 << 53) as f64 * (p.host_max() + if p.steps.is_empty() { 0.0 } else { 0.999 }))
            }).collect();
            Now::new(info).save(info, "Any", &values, &[]).unwrap();
            let (back, _, skipped) = Now::read(info, &of(Origin::User, "Any")).unwrap();
            assert_eq!(skipped, 0);
            for ((p, before), after) in info.params.iter().zip(&values).zip(back) {
                match after {
                    Some(after) => assert_eq!(p.tidy_host(after).to_bits(), p.tidy_host(*before).to_bits(), "{} {before}", p.id),
                    None => assert!(["volund.bypass", "volund.delta"].contains(&p.id), "{}", p.id),
                }
            }
        }
    }
}

#[test]
fn sounds_a_file_from_someone_else() {
    let home = Home::new();
    let of_gain = |values: &[Option<f64>]| INFO.params[GAIN as usize - 1].to_plain(values[GAIN as usize - 1].unwrap());
    let read = |text: &[u8]| Now::read(&INFO, &home.put(&INFO, "It", text));
    // by hand, in another editor
    let (values, _, skipped) = read(format!("\u{feff}{}\r\n gain = -6 \r\n\r\nmode=C\r\n", START.replace('\n', "\r\n").trim_end()).as_bytes()).unwrap();
    assert_eq!((of_gain(&values).round(), values[MODE as usize - 1], skipped), (-6.0, Some(2.0), 0));
    assert_eq!(values[MIX as usize - 1], Some(1.0), "what is not in it gets its default");
    // the nearest end, and lines that cannot be used
    let (values, _, skipped) = read(format!("{START}gain=900\nlevel=nan\nmode=D\nlevel=\nspeed=3\nwords\nvolund.bypass=On\n").as_bytes()).unwrap();
    assert_eq!((of_gain(&values), skipped), (12.0, 5));
    assert_eq!((values[0], values[DELTA as usize - 1]), (None, None), "Bypass is not moved, even if someone wrote it");

    let long = format!("{START}{}", "x".repeat(1025));
    let many = format!("{START}{}", "\n".repeat(8191));
    let big = vec![b' '; (256 << 10) + 1];
    let refused = [
        (long.as_bytes(), Refusal::TooBig), (many.as_bytes(), Refusal::TooBig), (&big, Refusal::TooBig), (b"", Refusal::Unknown), (b"\xff\xfe", Refusal::Unknown),
        (b"gain=3\n", Refusal::Unknown), (b"VOLUND-PRESET 1\ngain=3\n", Refusal::Unknown), (b"VOLUND-PRESET x\n", Refusal::Unknown),
        (b"VOLUND-PRESET 2\nplugin=com.example.unit\n", Refusal::Newer), (b"VOLUND-PRESET 1\nplugin=com.example.other\n", Refusal::Other("com.example.other".into())),
    ];
    for (text, why) in refused {
        assert_eq!(read(text), Err(why), "{:?}", String::from_utf8_lossy(&text[..text.len().min(60)]));
    }
    assert!(matches!(Now::read(&INFO, &of(Origin::User, "Gone")), Err(Refusal::Unread(_))));
    // just inside the limits
    let most = format!("{START}{}\n{}", "x".repeat(1024), "\n".repeat(8189));
    assert_eq!(read(most.as_bytes()).unwrap().2, 1);
    assert_eq!(lines(format!("{START}\na=b=c").as_bytes(), "com.example.unit"), Ok(vec![Line { number: 4, id: "a", value: "b=c" }]));
    assert_eq!([value_of("1e3", &[] as &[&str]), value_of("inf", &[] as &[&str]), value_of("b", &["a", "b"]), value_of("B", &["a", "b"])], [Some(1000.0), None, Some(1.0), None]);
}

#[test]
fn sounds_names_that_every_os_can_have() {
    let longest = "x".repeat(LONGEST);
    for name in ["Warm Bus", "808", "Kick (dry) #2", "音色", "v1.2", "CONTOUR", "COM", "COM10", "-", &longest] {
        assert!(is_name(name), "{name}");
    }
    let longer = format!("{longest}x");
    for name in ["", " ", " a", "a ", ".a", "a.", "a/b", "a\\b", "a:b", "a*", "a?", "\"a\"", "<a>", "a|b", "a\nb", "CON", "con", "Aux", "nul.x", "COM1", "lpt9", "PRN .a", &longer] {
        assert!(!is_name(name), "{name:?}");
        let _home = Home::new();
        assert!(Now::new(&INFO).save(&INFO, name, &defaults(&INFO), &[]).is_err());
    }
    // the maker and the product may be called anything
    let _home = Home::new();
    let odd: &'static PluginInfo = Box::leak(Box::new(PluginInfo { vendor: c"A/C: \"D\".", name: c"NUL", ..super::info(false) }));
    let folder = folder(odd).unwrap();
    assert!(folder.iter().any(|part| part == "A_C_ _D_") && folder.iter().any(|part| part == "_NUL"), "{folder:?}");
    Now::new(odd).save(odd, "It", &defaults(odd), &[]).unwrap();
}

// ---- The list ----

static WITH: PluginInfo = PluginInfo {
    sounds: &[SoundInfo { name: "Air", values: &[(GAIN, -6.0), (MODE, 2.0)], saved: &[] }, SoundInfo { name: "Zero", values: &[], saved: &[] }],
    ..super::info(false)
};

#[test]
fn sounds_the_list_and_the_order() {
    let home = Home::new();
    assert_eq!(Now::all(&INFO), [Sound::start()]);
    for name in ["beta", "Alpha", "Air", "gamma"] {
        home.put(&WITH, name, START);
    }
    let folder = folder(&WITH).unwrap();
    fs::write(folder.join("notes.txt"), "").unwrap();
    fs::write(folder.join(".beta.1.new"), "").unwrap();
    fs::write(folder.join(".hidden.vpreset"), "").unwrap();
    let all = Now::all(&WITH);
    let names: Vec<&str> = all.iter().map(|sound| &*sound.name).collect();
    assert_eq!(names, ["Default", "Air", "Zero", "Air", "Alpha", "beta", "gamma"]);
    let mut now = Now::new(&WITH);
    let mut went = Vec::new();
    for by in [1, 1, 1, 1, -1, -1, -1, -1, -1] {
        now.sound = now.next(&all, by).unwrap();
        went.push(all.iter().position(|sound| *sound == now.sound).unwrap());
    }
    assert_eq!(went, [1, 2, 3, 4, 3, 2, 1, 0, 6]);
    now.sound = of(Origin::User, "from another computer");
    assert_eq!((now.next(&all, 1).unwrap().name, now.next(&all, -1).unwrap().name), ("Default".into(), "gamma".into()));

    let (values, ..) = Now::read(&WITH, &all[1]).unwrap();
    assert_eq!((INFO.params[GAIN as usize - 1].to_plain(values[GAIN as usize - 1].unwrap()).round(), values[MODE as usize - 1]), (-6.0, Some(2.0)));
    assert_eq!(values[0], None);
    // a product can bring its own Default
    static OWN: PluginInfo = PluginInfo { sounds: &[SoundInfo { name: "Default", values: &[], saved: &[] }], ..super::info(false) };
    assert_eq!(Now::all(&OWN).iter().filter(|sound| sound.name == "Default").count(), 1);
}

/// A and B each have their own way back
#[test]
fn sounds_the_way_back_of_a_and_b() {
    let info = &WITH;
    let turned = |level: f64| {
        let mut values = defaults(info);
        values[LEVEL as usize - 1] = level;
        (values, Vec::new())
    };
    let level = |back: Option<(Vec<Option<f64>>, Vec<f32>)>| back.unwrap().0[LEVEL as usize - 1].unwrap();
    let mut now = Now::new(info);
    now.became(info, of(Origin::Product, "Air"), turned(0.1), turned(0.2));
    assert!(now.switch(info, false, turned(0.2)).is_none(), "it is A already");
    assert!(now.switch(info, true, turned(0.2)).is_none(), "B begins as A");
    assert_eq!(now.way_back(info), Some(("Default", true)), "a copy in every way");
    now.became(info, of(Origin::Product, "Zero"), turned(0.3), turned(0.4));
    assert_eq!(now.way_back(info), Some(("Air", true)));
    assert_eq!(level(now.switch(info, false, turned(0.4))), 0.2);
    assert_eq!((now.sound.name.as_ref(), now.way_back(info)), ("Air", Some(("Default", true))));
    assert_eq!(level(now.back(info)), 0.1);
    assert_eq!(level(now.switch(info, true, turned(0.1))), 0.4);
    assert_eq!(level(now.back(info)), 0.3);
    now.copy(turned(0.3));
    assert_eq!((level(now.switch(info, false, turned(0.3))), now.sound.name.as_ref()), (0.3, "Air"));
}

/// When going through several sounds, what comes back is how it was before all of them
#[test]
fn sounds_the_way_back() {
    let info = &WITH;
    let turned = |x: f64| {
        let mut values = defaults(info);
        values[LEVEL as usize - 1] = x;
        values
    };
    let mut now = Now::new(info);
    assert!(!now.is_changed(info, |i| defaults(info)[i], &[]) && now.is_changed(info, |i| turned(0.25)[i], &[]) && now.way_back(info).is_none());
    // only listening does not change the sound
    assert!(!now.is_changed(info, |i| if [0, DELTA as usize - 1].contains(&i) { 1.0 } else { defaults(info)[i] }, &[]));
    now.became(info, of(Origin::Product, "Air"), (turned(0.25), Vec::new()), (turned(0.5), Vec::new()));
    now.became(info, of(Origin::Product, "Zero"), (turned(0.5), Vec::new()), (turned(0.75), Vec::new()));
    assert_eq!(now.way_back(info), Some(("Default", true)));
    let (back, _) = now.back(info).unwrap();
    assert_eq!((back[LEVEL as usize - 1], back[0], now.sound.clone(), now.way_back(info)), (Some(0.25), None, Sound::start(), None));
    assert!(now.is_changed(info, |i| turned(0.25)[i], &[]) && !now.is_changed(info, |i| defaults(info)[i], &[]));
    // one that was changed in the middle is the one to go back to
    now.became(info, of(Origin::Product, "Air"), (turned(0.0), Vec::new()), (turned(0.5), Vec::new()));
    now.became(info, of(Origin::Product, "Zero"), (turned(0.6), Vec::new()), (turned(0.75), Vec::new()));
    assert_eq!(now.way_back(info), Some(("Air", true)));
    // and so is one that was saved
    let _home = Home::new();
    now.save(info, "Mine", &turned(0.1), &[]).unwrap();
    assert_eq!(now.way_back(info), None);
    now.became(info, of(Origin::Product, "Air"), (turned(0.1), Vec::new()), (turned(0.5), Vec::new()));
    assert_eq!(now.way_back(info), Some(("Mine", false)));
}

#[test]
fn sounds_the_old_file_stays_until_the_new_one_is_complete() {
    let home = Home::new();
    let mut now = Now::new(&INFO);
    now.save(&INFO, "It", &defaults(&INFO), &[]).unwrap();
    let before = fs::read(folder(&INFO).unwrap().join("It.vpreset")).unwrap();
    // it cannot write the new one: something that is not a file is in the way
    let blocked = folder(&INFO).unwrap().join(format!(".It.vpreset.{}.new", std::process::id()));
    fs::create_dir(&blocked).unwrap();
    let mut values = defaults(&INFO);
    values[LEVEL as usize - 1] = 0.5;
    assert!(now.save(&INFO, "It", &values, &[]).is_err());
    assert_eq!(fs::read(folder(&INFO).unwrap().join("It.vpreset")).unwrap(), before);
    assert!(now.is_changed(&INFO, |i| values[i], &[]), "it was not saved, so it is still changed");
    fs::remove_dir(&blocked).unwrap();
    now.save(&INFO, "It", &values, &[]).unwrap();
    assert!(!now.is_changed(&INFO, |i| values[i], &[]));
    assert_eq!(home.files(&INFO), ["It.vpreset"]);
    PLACE.set(None);
    assert!(now.save(&INFO, "It", &values, &[]).is_err() && Now::all(&INFO).len() == 1, "an OS without a place for it");
}

// ---- The project ----

#[test]
fn sounds_the_name_is_saved_with_the_project() {
    let _home = Home::new();
    let info = &INFO;
    let make = |data: Option<&[u8]>| {
        let (it, _stage) = Instance::new(Product::of::<Gain>());
        assert!(data.is_none_or(|data| it.load(data)));
        it
    };
    let from = make(None);
    from.turn(GAIN as usize - 1, 0.25);
    let plain = from.save();
    assert!(!plain.windows(4).any(|four| four == b"NAME"), "the default needs no name");
    let values: Vec<f64> = (0..info.params.len()).map(|i| from.value(i)).collect();
    from.sounds().save(info, "Warm Bus", &values, &[]).unwrap();
    let saved = from.save();
    from.turn(GAIN as usize - 1, 0.5);
    let changed = from.save();
    for (data, name, is_changed) in [(&saved, "Warm Bus", false), (&changed, "Warm Bus", true), (&plain, "Default", true)] {
        let it = make(Some(data));
        let now = it.sounds();
        assert_eq!((&*now.sound.name, now.is_changed(info, |i| it.value(i), &[])), (name, is_changed));
    }
    // it goes through every format as it is
    let clap = rig::<Gain>(&[]);
    assert!(clap.load(&changed) && clap.save() == changed);
    let other = vst3::Host::new(Product::of::<Gain>(), &[]);
    assert!(other.load(&changed) && other.save() == changed);
    // broken names are left out, and the rest is read
    for (body, name) in [(&b"\x02\x00Ok"[..], "Ok"), (b"\x02\x00", "Default"), (b"\x02", "Default"), (b"\x09\x00Ok", "Default"), (b"\x02\x00\xff", "Default")] {
        let mut data = plain.clone();
        let chunk = super::state::chunk(b"NAME", body);
        let size = u32::from_le_bytes(data[8..12].try_into().unwrap()) + chunk.len() as u32;
        data[8..12].copy_from_slice(&size.to_le_bytes());
        data.extend(chunk);
        let it = make(Some(&data));
        assert_eq!((it.value(GAIN as usize - 1), &*it.sounds().sound.name), (0.25, name));
    }
}

/// A DAW that keeps values in 32 bits sends every value of the sound back a little off. That is not a change
#[test]
fn sounds_stay_the_same_in_a_host_with_32_bits() {
    let _home = Home::new();
    let fine = [(GAIN, 0.1), (LEVEL, 1.0 / 3.0), (MIX, 0.7)];
    let rounded = fine.map(|(n, x): (u32, f64)| (n, f64::from(x as f32)));
    assert!(fine.iter().zip(&rounded).all(|(a, b)| a.1 != b.1));
    let clap = rig::<Gain>(&fine);
    clap.flush(&rounded);
    // In VST3 the window only tells the host. The sound learns it from what the host sends back
    let mut other = vst3::Host::new(Product::of::<Gain>(), &[]);
    assert!(fine.iter().chain(&rounded).all(|&(n, x)| other.set(n, x)));
    other.play(&super::Audio::new(64), &rounded.map(|(n, x)| (0, n, x)), 64);
    for (n, x) in fine {
        assert_eq!((clap.value(n), other.value(n)), (x, x));
    }
    assert_eq!(clap.save(), other.save());
    clap.flush(&[(GAIN, f64::from(0.2_f32))]);
    assert_eq!(clap.value(GAIN), f64::from(0.2_f32), "any other value is a real change");
}

// ---- The row at the top of the window ----

pub(super) const STANDS: [Stand; 4] = [Stand::Shut, Stand::Open, Stand::Write, Stand::Ask];
pub(super) const TURNS: [Turn; 11] =
    [Turn::Name, Turn::Arrow, Turn::Sound, Turn::Back, Turn::Save, Turn::Type, Turn::New, Turn::Taken, Turn::Unfit, Turn::Escape, Turn::Away];

#[test]
fn sounds_promises_of_the_table() {
    for (stand, turn) in STANDS.iter().flat_map(|stand| TURNS.map(|turn| (*stand, turn))) {
        let (to, act) = next(stand, turn);
        let what = format!("{stand:?}, {turn:?} → {to:?}, {act:?}");
        let writes = |stand: Stand| matches!(stand, Stand::Write | Stand::Ask);
        assert_eq!(act == Do::Save, writes(stand) && to == Stand::Shut && matches!(turn, Turn::New | Turn::Taken), "it saves only when a name is finished: {what}");
        assert!(act != Do::Save || turn != Turn::Taken || stand == Stand::Ask, "it never replaces one without asking: {what}");
        assert_eq!(act == Do::Unfold, stand != Stand::Open && to == Stand::Open, "the list opens only by opening it: {what}");
        assert!(stand != Stand::Open || to == Stand::Open || matches!(act, Do::Fold | Do::Load | Do::Back | Do::Begin), "the list always closes with a reason: {what}");
        assert_eq!(act == Do::Nothing, to == stand && !matches!(act, Do::Step | Do::Edit | Do::Refuse), "a change is never silent: {what}");
        assert!(turn != Turn::Away || to == Stand::Shut, "when something else is pressed, nothing stays open: {what}");
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Event {
    Name,
    Arrow,
    /// The rows of the list: "Save as…", "Back to …", and a sound
    Row(usize),
    /// Opens the list and chooses "Save as…"
    Begin,
    Letter,
    /// Writes a name the user already has
    Known,
    Clear,
    Enter,
    Finish,
    Escape,
    Outside,
    Leave,
}

/// Every order of what can happen, on the real screen. What is open and what it writes always go together, and it never replaces a sound without having asked
#[test]
fn sounds_every_order_in_the_window() {
    use Event::{Arrow, Begin, Clear, Enter, Escape, Finish, Known, Leave, Letter, Name, Outside, Row};
    let values = defaults(&INFO);
    let mut screen = Screen::new(&INFO, LIGHT, 1.0, &values);
    let bar = screen.face.bar.unwrap();
    let y = 0.5 * (bar.y0 + bar.y1);
    let all = [Sound::start(), of(Origin::User, "Bus")];
    let (mut acts, mut asked, mut done) = (Vec::new(), false, [0; 5]);
    for event in every_order(&[Name, Arrow, Row(0), Row(1), Row(3), Begin, Letter, Known, Clear, Enter, Finish, Escape, Outside, Leave], 4) {
        let name = |screen: &mut Screen| {
            for want in screen.wants() {
                assert_eq!(want, Want::Names);
                screen.unfold_sounds(all.to_vec(), Some(0), Some("Before".into()));
            }
        };
        let press = |screen: &mut Screen, p: Point| {
            for phase in [Phase::Down, Phase::Up] {
                screen.touch(&Touch { phase, at: p, from: p, turn: at(0.0, 0.0), taps: 1, fine: false }, &mut Vec::new());
            }
        };
        let was = screen.stand();
        match event {
            Name => press(&mut screen, at(0.5 * (bar.x0 + bar.x1), y)),
            Arrow => press(&mut screen, at(bar.x0 + 6.0, y)),
            Finish => press(&mut screen, at(bar.x1 - 6.0, y)),
            Row(row) => press(&mut screen, at(60.0, 70.0 + 26.0 * row as f32)),
            Outside => press(&mut screen, at(4.0, 4.0)),
            Begin => {
                press(&mut screen, at(0.5 * (bar.x0 + bar.x1), y));
                name(&mut screen);
                press(&mut screen, at(60.0, 70.0));
            }
            Letter => _ = screen.key(Key::Char('a'), false, &mut acts),
            Known => {
                (0..LONGEST).for_each(|_| _ = screen.key(Key::Backspace, false, &mut acts));
                "bus".chars().for_each(|c| _ = screen.key(Key::Char(c), false, &mut acts));
            }
            Clear => (0..LONGEST).for_each(|_| _ = screen.key(Key::Backspace, false, &mut acts)),
            Enter => _ = screen.key(Key::Enter, false, &mut acts),
            Escape => _ = screen.key(Key::Escape, false, &mut acts),
            Leave => screen.leave(),
        }
        for want in screen.wants() {
            match want {
                Want::Names => screen.unfold_sounds(all.to_vec(), Some(0), Some("Before".into())),
                Want::Step(by) => (done[0], _) = (done[0] + 1, assert_eq!(by.abs(), 1)),
                Want::Load(sound) => (done[1], _) = (done[1] + 1, assert!(all.contains(&sound) && was == Stand::Open)),
                Want::Back => done[2] += 1,
                Want::Side(_) | Want::Copy | Want::File(..) => unreachable!("there is no A and B here, and no file"),
                Want::Save(name) => {
                    assert!(is_name(&name) && matches!(event, Enter | Finish), "{name:?} {event:?}");
                    assert_eq!(asked, name == "Bus", "it is written like the one it replaces: {name}");
                    done[3 + usize::from(asked)] += 1;
                }
            }
        }
        asked = screen.stand() == Stand::Ask;
        // the list may still be closing
        assert_eq!(screen.is_listing(), screen.stand() == Stand::Open, "{event:?} from {was:?}");
        assert_eq!(screen.writes(), matches!(screen.stand(), Stand::Write | Stand::Ask), "{event:?} from {was:?}");
        screen.step(&values, 0.02);
    }
    assert!(done.iter().all(|times| *times >= 4), "everything happened: {done:?}");
}

/// The rest of the keys work as before, and the row can be reached and used with the keys alone
#[test]
fn sounds_with_the_keys_alone() {
    let values = defaults(&INFO);
    let mut screen = Screen::new(&INFO, LIGHT, 1.0, &values);
    let mut acts = Vec::new();
    let mut key = |screen: &mut Screen, key: Key| screen.key(key, false, &mut acts);
    assert!(screen.key(Key::Tab, true, &mut Vec::new())); // backwards from the first one
    assert!(key(&mut screen, Key::Right) && key(&mut screen, Key::Left) && key(&mut screen, Key::Enter));
    assert_eq!(screen.wants(), [Want::Step(1), Want::Step(-1), Want::Names]);
    screen.unfold_sounds(vec![Sound::start(), of(Origin::Product, "Air")], Some(0), None);
    assert!(key(&mut screen, Key::Down) && key(&mut screen, Key::Enter));
    assert_eq!(screen.wants(), [Want::Load(of(Origin::Product, "Air"))]);
    assert!(key(&mut screen, Key::Enter));
    assert_eq!(screen.wants(), [Want::Names]);
    screen.unfold_sounds(vec![Sound::start()], Some(0), None);
    assert!(key(&mut screen, Key::Home) && key(&mut screen, Key::Enter) && screen.writes());
    // characters that a file cannot have, or that not everyone can see in the window, are not taken
    for c in " a/b:c\u{1}🙂สé ".chars() {
        key(&mut screen, Key::Char(c));
    }
    assert!(key(&mut screen, Key::Enter) && !screen.writes());
    assert_eq!(screen.wants(), [Want::Save("abcé".into())]);
    // the name of the user's own sound is there from the start: Enter keeps it, erasing works on it, and a character takes its place
    for (keys, name) in [(&[][..], "abc"), (&[Key::Backspace, Key::Char('d')], "abd"), (&[Key::Char('d'), Key::Char('e')], "de")] {
        screen.name("abc", true);
        assert!(key(&mut screen, Key::Enter));
        assert_eq!(screen.wants(), [Want::Names]);
        screen.unfold_sounds(vec![Sound::start(), of(Origin::User, "abc")], Some(1), None);
        assert!(key(&mut screen, Key::Home) && key(&mut screen, Key::Enter));
        keys.iter().for_each(|one| _ = key(&mut screen, *one));
        assert!(key(&mut screen, Key::Enter));
        assert_eq!(screen.stand(), if name == "abc" { Stand::Ask } else { Stand::Shut });
        if name == "abc" {
            assert!(key(&mut screen, Key::Enter));
        }
        assert_eq!((screen.wants(), screen.stand()), (vec![Want::Save(name.into())], Stand::Shut));
    }
    assert!(acts.is_empty());
}

/// `volund look` shows the row as the window does: the name, and the mark of a knob that has moved
#[test]
fn sounds_in_the_picture_of_the_window() {
    let rig = rig::<Gain>(&[]);
    let name = CString::new(INSPECTOR).unwrap();
    let inspector: &Inspector = rig.find(&name);
    let picture = || {
        let mut look = Look { zoom: 1.0, ..Look::default() };
        // SAFETY: the plugin lives until the end of the test, and the second call has a place as large as the first one said
        unsafe {
            (inspector.look)(inspector.this, &raw mut look, null_mut());
            let mut to = vec![0_u32; (look.width * look.height) as usize];
            (inspector.look)(inspector.this, &raw mut look, to.as_mut_ptr());
            to
        }
    };
    let window = |changed: bool| {
        let values: Vec<f64> = INFO.params.iter().map(|p| rig.value(p.n)).collect();
        let look = Look { zoom: 1.0, ..Look::default() };
        let mut screen = Screen::of(&INFO, &look, &values);
        screen.name("Default", changed);
        screen.settle(&look, &values, || Box::new(|_| None), |_| {});
        let mut to = vec![0_u32; screen.width * screen.height];
        screen.paint_into(&mut to);
        to
    };
    assert!(picture() == window(false));
    rig.flush(&[(GAIN, 0.25)]);
    assert!(picture() == window(true) && picture() != window(false));
}

/// For looking with your own eyes. With a folder in VOLUND_LOOK, it puts pictures of the row there
#[test]
fn sounds_look() {
    let Ok(to) = std::env::var("VOLUND_LOOK") else { return };
    let values = defaults(&SAMPLE);
    let all = ["Default", "Air", "Drum glue", "Late night", "Tape", "Warm Bus", "808 floor"].map(|name| of(Origin::User, name));
    type Way = fn(&mut Screen, &[Sound]);
    let ways: [(&str, Way); 7] = [
        ("shut", |_, _| {}),
        ("changed", |screen, _| screen.name("Warm Bus", true)),
        ("open", |screen, all| {
            screen.key(Key::Tab, true, &mut Vec::new());
            screen.key(Key::Enter, false, &mut Vec::new());
            screen.unfold_sounds(all.to_vec(), Some(5), Some("Tape •".into()));
        }),
        ("begin", |screen, all| begin(screen, all)),
        ("write", |screen, all| {
            begin(screen, all);
            "Kick and snare, dry, for the second chorus".chars().for_each(|c| _ = screen.key(Key::Char(c), false, &mut Vec::new()));
        }),
        ("ask", |screen, all| {
            begin(screen, all);
            "Warm Bus".chars().for_each(|c| _ = screen.key(Key::Char(c), false, &mut Vec::new()));
            screen.key(Key::Enter, false, &mut Vec::new());
        }),
        ("message", |screen, _| screen.say("Not loaded: for com.example.other".into())),
    ];
    fn begin(screen: &mut Screen, all: &[Sound]) {
        screen.key(Key::Tab, true, &mut Vec::new());
        screen.key(Key::Enter, false, &mut Vec::new());
        screen.unfold_sounds(all.to_vec(), Some(0), None);
        screen.key(Key::Home, false, &mut Vec::new());
        screen.key(Key::Enter, false, &mut Vec::new());
    }
    for (name, way) in ways {
        for (theme, dark) in [(LIGHT, "light"), (crate::view::sheet::DARK, "dark")] {
            let mut screen = Screen::new(&SAMPLE, theme, 2.0, &values);
            screen.name("Warm Bus", false);
            way(&mut screen, &all);
            (0..60).for_each(|_| _ = screen.step(&values, 1.0 / 60.0));
            let mut pixels = vec![0; screen.width * screen.height];
            screen.paint_into(&mut pixels);
            let data = pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect::<Vec<_>>();
            fs::write(format!("{to}/{name}-{dark}.ppm"), [format!("P6 {} {} 255\n", screen.width, screen.height).as_bytes(), &data].concat()).unwrap();
        }
    }
}
