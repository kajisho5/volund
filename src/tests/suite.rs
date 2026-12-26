//! Several products in one file (docs/spec.md, chapter 13): every format lists all of them, and makes the one that is asked for

use super::*;
use crate::formats::au;
use crate::formats::vst3;
use crate::runtime::core::make;

/// Multiplies the input. Whichever was made last can be read from `LAST`
struct Times<const N: i8>;
thread_local!(static LAST: Cell<i8> = const { Cell::new(0) });

impl<const N: i8> Default for Times<N> {
    fn default() -> Self {
        LAST.set(N);
        Times
    }
}
impl<const N: i8> Effect for Times<N> {
    type Params = Params;
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.iter_mut().zip(x).for_each(|(y, x)| *y = x * f32::from(N));
        }
    }
}

static TWICE: PluginInfo = PluginInfo { id: c"com.example.twice", name: c"Twice", vst3_id: [2; 16], au_subtype: c"Twic", ..INFO };
static THRICE: PluginInfo = PluginInfo { id: c"com.example.thrice", name: c"Thrice", vst3_id: [3; 16], au_subtype: c"Thri", au_type: c"aumf", ..INFO };
static FLIPPED: PluginInfo = PluginInfo { id: c"com.example.flipped", name: c"Flipped", vst3_id: [4; 16], au_subtype: c"Flip", vendor: c"Another Maker", ..INFO };

fn suite() -> &'static [Member] {
    let all = [
        Product { info: &TWICE, create: || make::<Times<2>>() },
        Product { info: &THRICE, create: || make::<Times<3>>() },
        Product { info: &FLIPPED, create: || make::<Times<-1>>() },
    ];
    Box::leak(all.map(Member::from).into())
}

#[test]
fn suite_in_clap_lists_every_product_and_makes_the_one_asked_for() {
    let all = suite();
    let factory = factory_of(all);
    // SAFETY: factory is there forever, and so is the text of a description
    unsafe {
        assert_eq!(((*factory).count)(factory), 3);
        let ids: Vec<&CStr> = (0..3).map(|i| CStr::from_ptr((*((*factory).descriptor)(factory, i)).id)).collect();
        assert_eq!(ids, [TWICE.id, THRICE.id, FLIPPED.id]);
        assert!(((*factory).descriptor)(factory, 3).is_null());
    }
    let input = Audio::noise(4800);
    for (info, times) in [(&TWICE, 2.0), (&THRICE, 3.0), (&FLIPPED, -1.0), (&TWICE, 2.0)] {
        let mut rig = Rig::of(all, info.id, &[], 48000.0, 2);
        let out = rig.run(&input);
        assert!((0..2).all(|c| out.0[c].iter().zip(&input.0[c]).all(|(y, x)| *y == x * times)), "{:?}", info.name);
        // SAFETY: the plugin lives until rig is gone
        assert_eq!(unsafe { CStr::from_ptr((*(*rig.plugin).desc).name) }, info.name);
    }
    let rig = Rig::of(all, TWICE.id, &[], 48000.0, 2);
    // SAFETY: the same. An unknown product is not made
    unsafe { assert!(((*factory).create)(factory, &raw const (*rig.desk).host, c"com.example.unknown".as_ptr()).is_null()) };
}

#[test]
fn suite_in_vst3_lists_every_product_and_makes_the_one_asked_for() {
    let classes = super::vst3::classes(vst3::factory_of(suite()));
    let names: Vec<(&str, &str)> = classes.iter().map(|one| (&*one.0, &*one.1)).collect();
    assert_eq!(names, [("Twice", "Example Audio"), ("Thrice", "Example Audio"), ("Flipped", "Another Maker")]);
    let made: Vec<i8> = classes.iter().map(|one| {
        assert!(super::vst3::makes(vst3::factory_of(suite()), &one.2));
        LAST.get()
    }).collect();
    assert_eq!(made, [2, 3, -1]);
    assert!(!super::vst3::makes(vst3::factory_of(suite()), &[9; 16]));
}

#[test]
fn suite_in_au_finds_the_product_macos_asks_for() {
    let find = |all, kind: &[u8], subtype: &[u8], maker: &[u8]| {
        let [kind, subtype, maker] = [kind, subtype, maker].map(au::abi::four);
        let wanted = au::abi::Component { kind, subtype, maker, flags: 0, mask: 0 };
        // SAFETY: it is a correct one
        unsafe { au::wanted(all, &raw const wanted) }.map(|one| one.info.name)
    };
    let all = suite();
    assert_eq!(find(all, b"aufx", b"Twic", b"Exmp"), Some(TWICE.name));
    assert_eq!(find(all, b"aumf", b"Thri", b"Exmp"), Some(THRICE.name));
    assert_eq!(find(all, b"aufx", b"Flip", b"Exmp"), Some(FLIPPED.name));
    assert_eq!(find(all, b"aufx", b"Thri", b"Exmp"), None); // the kind differs
    assert_eq!(find(all, b"aufx", b"Twic", b"Othr"), None);
    // SAFETY: null is allowed
    assert!(unsafe { au::wanted(all, null()) }.is_none());
    // alone in its file, there is nothing to choose
    assert_eq!(find(&all[..1], b"aufx", b"Othr", b"Exmp"), Some(TWICE.name));
}
