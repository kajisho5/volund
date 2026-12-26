//! What a screen reader finds on macOS: AppKit asks the window for its children, each an object of its own, and those answer from what the window has
//! written down ([`Aloud`]). The objects are made when the first reader asks

use super::{Area, Cocoa, Id, Inside, Method, Name, Spot, send, with};
use crate::runtime::borrowed::borrowed;
use crate::runtime::instance::shielded;
use crate::view::screen::aloud::{Aloud, Is, Item, Who, Wish};
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::null_mut;
use std::sync::{Arc, OnceLock};

borrowed! {
    Words:
    fn NSAccessibilityPostNotification(Id, Id);

    static NSAccessibilityButtonRole;
    static NSAccessibilityCheckBoxRole;
    static NSAccessibilityGroupRole;
    static NSAccessibilityRadioButtonRole;
    static NSAccessibilitySliderRole;
    static NSAccessibilityStaticTextRole;
    static NSAccessibilityTextFieldRole;
    static NSAccessibilityFocusedUIElementChangedNotification;
    static NSAccessibilityLayoutChangedNotification;
    static NSAccessibilityTitleChangedNotification;
    static NSAccessibilityUIElementDestroyedNotification;
    static NSAccessibilityValueChangedNotification;
}
// SAFETY: it holds only the places of functions and values that never go away
unsafe impl Send for Words {}
// SAFETY: the same
unsafe impl Sync for Words {}
impl Words {
    fn here() -> Option<&'static Self> {
        static HERE: OnceLock<Option<Words>> = OnceLock::new();
        // SAFETY: the functions and values have the forms in the headers of AppKit
        HERE.get_or_init(|| unsafe { Words::new(Cocoa::find) }).as_ref()
    }
}
/// The text that a constant of AppKit holds
fn held(at: *const c_void) -> Id {
    // SAFETY: each one is a place that holds an NSString, which never goes away
    unsafe { *at.cast::<Id>() }
}

/// Goes with one window. Only the main thread uses it
pub(super) struct Reader {
    mac: &'static Cocoa,
    aloud: Arc<Aloud>,
    view: Id,
    things: RefCell<Vec<(Who, Id)>>, // one count of each is ours
}
/// What one of the objects uses
struct Thing {
    mac: &'static Cocoa,
    aloud: Arc<Aloud>,
    view: Id, // alive for as long as the object has a Thing
    who: Who,
}

impl Reader {
    pub(super) fn new(mac: &'static Cocoa, aloud: Arc<Aloud>, view: Id) -> Self {
        Reader { mac, aloud, view, things: RefCell::default() }
    }
    /// The object for that thing. The same one for as long as the thing is there
    fn object(&self, who: Who) -> Option<Id> {
        let mut things = self.things.borrow_mut();
        if let Some((_, object)) = things.iter().find(|(other, _)| *other == who) {
            return Some(*object);
        }
        let mac = self.mac;
        // SAFETY: an object of our own class. The Thing goes away in forget()
        let object = unsafe {
            let object = send!(mac, send!(mac, class(mac)?, c"alloc"; Id), c"init"; Id);
            if object.is_null() {
                return None;
            }
            mac.put_inside(object, Box::into_raw(Box::new(Thing { mac, aloud: self.aloud.clone(), view: self.view, who })).cast());
            object
        };
        things.push((who, object));
        Some(object)
    }
    /// Lets go of what is not there any more. A reader may still hold the object, which has nothing in it from now on
    fn forget(&self, gone: impl Fn(Who) -> bool) {
        let (old, kept) = self.things.take().into_iter().partition::<Vec<_>, _>(|(who, _)| gone(*who));
        self.things.replace(kept);
        for (_, object) in old {
            // SAFETY: made by object(), and taken out of the list just now
            unsafe {
                let thing = self.mac.inside(object).cast::<Thing>();
                self.mac.put_inside(object, null_mut());
                drop(Box::from_raw(thing));
                if let Some(words) = Words::here() {
                    (words.NSAccessibilityPostNotification)(object, held(words.NSAccessibilityUIElementDestroyedNotification));
                }
                send!(self.mac, object, c"release"; ());
            }
        }
    }
    fn children(&self) -> Id {
        let all: Vec<Who> = self.aloud.told().items.iter().map(|item| item.who).collect();
        let mac = self.mac;
        // SAFETY: the names and forms follow the rules of macOS
        unsafe {
            let list = send!(mac, mac.class(c"NSMutableArray"), c"array"; Id);
            for object in all.into_iter().filter_map(|who| self.object(who)) {
                send!(mac, list, c"addObject:", object => Id; ());
            }
            list
        }
    }
    fn focused(&self) -> Option<Id> {
        let who = self.aloud.told().focus?;
        self.object(who)
    }

    /// Tells what has happened since the last time
    pub(super) fn tell(&self) {
        let news = self.aloud.news();
        let Some(words) = Words::here().filter(|_| !news.is_empty()) else { return };
        // SAFETY: the objects are alive
        let say = |object: Id, what: *const c_void| unsafe { (words.NSAccessibilityPostNotification)(object, held(what)) };
        if news.changed {
            let there: Vec<Who> = self.aloud.told().items.iter().map(|item| item.who).collect();
            self.forget(|who| !there.contains(&who));
            say(self.view, words.NSAccessibilityLayoutChangedNotification);
        }
        for who in news.values {
            let (Some(item), Some(object)) = (self.aloud.find(who), self.object(who)) else { continue };
            say(object, if item.is == Is::Button { words.NSAccessibilityTitleChangedNotification } else { words.NSAccessibilityValueChangedNotification });
        }
        if let Some(object) = news.focus.and_then(|who| self.object(who)) {
            say(object, words.NSAccessibilityFocusedUIElementChangedNotification);
        }
    }
    /// The window goes away. Everything a reader still holds has nothing in it from now on
    pub(super) fn close(&self) {
        self.aloud.close();
        self.forget(|_| true);
    }
}

fn text(mac: &Cocoa, text: &str) -> Id {
    let text = CString::new(text.replace('\0', "")).unwrap_or_default();
    // SAFETY: text that ends in 0 is passed, and copied
    unsafe { send!(mac, mac.class(c"NSString"), c"stringWithUTF8String:", text.as_ptr() => *const c_char; Id) }
}
fn number(mac: &Cocoa, x: f64) -> Id {
    // SAFETY: the form follows the rules of macOS
    unsafe { send!(mac, mac.class(c"NSNumber"), c"numberWithDouble:", x => f64; Id) }
}

// ---- The functions of the window. AppKit calls them on the main thread ---------

pub(super) const OF_WINDOW: [Method; 6] = [
    (c"isAccessibilityElement", yes as *const c_void, c"c@:"),
    (c"accessibilityRole", group as *const c_void, c"@@:"),
    (c"accessibilityLabel", title as *const c_void, c"@@:"),
    (c"accessibilityChildren", children as *const c_void, c"@@:"),
    (c"accessibilityHitTest:", hit as *const c_void, c"@@:{CGPoint=dd}"),
    (c"accessibilityFocusedUIElement", focused as *const c_void, c"@@:"),
];

unsafe extern "C" fn yes(_: Id, _: Name) -> i8 {
    1
}
unsafe extern "C" fn group(_: Id, _: Name) -> Id {
    Words::here().map_or(null_mut(), |words| held(words.NSAccessibilityGroupRole))
}
fn reader<R: Default>(view: Id, f: impl FnOnce(&Inside, &Reader) -> R) -> R {
    with(view, |inside| inside.reader.get().map_or_else(R::default, |reader| f(inside, reader)))
}
unsafe extern "C" fn title(view: Id, _: Name) -> Id {
    reader(view, |_, reader| text(reader.mac, reader.aloud.told().title))
}
unsafe extern "C" fn children(view: Id, _: Name) -> Id {
    reader(view, |_, reader| reader.children())
}
unsafe extern "C" fn focused(view: Id, _: Name) -> Id {
    reader(view, |_, reader| reader.focused().unwrap_or(view))
}
/// What is at that place of the screen
unsafe extern "C" fn hit(view: Id, _: Name, at: Spot) -> Id {
    reader(view, |inside, reader| {
        let mac = reader.mac;
        // SAFETY: the names and forms follow the rules of AppKit
        let at = unsafe {
            let window = send!(mac, view, c"window"; Id);
            let at = if window.is_null() { at } else { send!(mac, window, c"convertPointFromScreen:", at => Spot; Spot) };
            send!(mac, view, c"convertPoint:fromView:", at => Spot, null_mut() => Id; Spot)
        };
        let dots = f64::from(inside.dots.get());
        let (x, y) = ((at.x * dots) as f32, ((f64::from(inside.height.get()) - at.y) * dots) as f32);
        let who = reader.aloud.told().at(x, y).map(|item| item.who);
        who.and_then(|who| reader.object(who)).unwrap_or(view)
    })
}

// ---- The functions of the things in it -----------------------------------------

/// The class of the things. Made only once and then kept
fn class(mac: &'static Cocoa) -> Option<Id> {
    static MADE: OnceLock<usize> = OnceLock::new();
    let class = *MADE.get_or_init(|| {
        const OBJECT: &CStr = c"@@:";
        const YES: &CStr = c"c@:";
        let methods: [Method; 18] = [
            (c"isAccessibilityElement", yes as *const c_void, YES),
            (c"isAccessibilityEnabled", yes as *const c_void, YES),
            (c"accessibilityRole", role as *const c_void, OBJECT),
            (c"accessibilityLabel", label as *const c_void, OBJECT),
            (c"accessibilityHelp", help as *const c_void, OBJECT),
            (c"accessibilityValue", value as *const c_void, OBJECT),
            (c"accessibilityValueDescription", in_words as *const c_void, OBJECT),
            (c"accessibilityMinValue", least as *const c_void, OBJECT),
            (c"accessibilityMaxValue", most as *const c_void, OBJECT),
            (c"accessibilityParent", parent as *const c_void, OBJECT),
            (c"accessibilityFrame", frame as *const c_void, c"{CGRect={CGPoint=dd}{CGSize=dd}}@:"),
            (c"isAccessibilityFocused", has_keys as *const c_void, YES),
            (c"setAccessibilityFocused:", focus as *const c_void, c"v@:c"),
            (c"setAccessibilityValue:", put as *const c_void, c"v@:@"),
            (c"accessibilityPerformPress", press as *const c_void, YES),
            (c"accessibilityPerformIncrement", more as *const c_void, YES),
            (c"accessibilityPerformDecrement", less as *const c_void, YES),
            (c"isAccessibilitySelectorAllowed:", allows as *const c_void, c"c@::"),
        ];
        // SAFETY: the names and forms follow the rules of AppKit
        unsafe {
            let class = mac.make_class(c"NSAccessibilityElement", "VolundItem", role as *const c_void, &methods);
            if !class.is_null() {
                (mac.objc_registerClassPair)(class);
            }
            class.expose_provenance()
        }
    });
    (class != 0).then(|| std::ptr::with_exposed_provenance_mut(class))
}

/// Calls the contents of a function of a thing. Does nothing once the thing is gone. Even if it panics halfway, nothing leaks to AppKit
fn of<R: Default>(object: Id, f: impl FnOnce(&Thing, Item) -> R) -> R {
    let Ok(mac) = Cocoa::here() else { return R::default() };
    // SAFETY: an object of the class from class(). The value is a Thing that is alive, or 0
    let thing = unsafe { mac.inside(object).cast::<Thing>().as_ref() };
    let there = thing.and_then(|thing| Some((thing, thing.aloud.find(thing.who)?)));
    there.map_or_else(R::default, |(thing, item)| shielded(|| f(thing, item)).unwrap_or_default())
}

// SAFETY (from here down): the arguments came from AppKit. The selectors and forms follow the rules of AppKit

unsafe extern "C" fn role(this: Id, _: Name) -> Id {
    of(this, |_, item| {
        Words::here().map_or(null_mut(), |words| held(match item.is {
            Is::Value => words.NSAccessibilitySliderRole,
            Is::Switch => words.NSAccessibilityCheckBoxRole,
            Is::Button => words.NSAccessibilityButtonRole,
            // One of several, of which one is chosen
            Is::Page | Is::Row => words.NSAccessibilityRadioButtonRole,
            Is::Field => words.NSAccessibilityTextFieldRole,
            Is::Meter => words.NSAccessibilityStaticTextRole,
        }))
    })
}
unsafe extern "C" fn label(this: Id, _: Name) -> Id {
    // Of a text, what it says is its value
    of(this, |thing, item| if item.is == Is::Meter { null_mut() } else { text(thing.mac, &item.title()) })
}
unsafe extern "C" fn help(this: Id, _: Name) -> Id {
    of(this, |thing, item| if item.help.is_empty() { null_mut() } else { text(thing.mac, &item.help) })
}
unsafe extern "C" fn value(this: Id, _: Name) -> Id {
    of(this, |thing, item| match item.is {
        Is::Value => number(thing.mac, item.way.map_or(0.0, |way| way.now)),
        Is::Switch | Is::Page | Is::Row => number(thing.mac, f64::from(u8::from(item.on))),
        Is::Field => text(thing.mac, &item.value),
        Is::Meter => text(thing.mac, &item.title()),
        Is::Button => null_mut(),
    })
}
unsafe extern "C" fn in_words(this: Id, _: Name) -> Id {
    of(this, |thing, item| if item.is == Is::Value { text(thing.mac, &item.value) } else { null_mut() })
}
unsafe extern "C" fn least(this: Id, _: Name) -> Id {
    of(this, |thing, item| if item.is == Is::Value { number(thing.mac, 0.0) } else { null_mut() })
}
unsafe extern "C" fn most(this: Id, _: Name) -> Id {
    of(this, |thing, item| item.way.filter(|_| item.is == Is::Value).map_or(null_mut(), |way| number(thing.mac, way.end)))
}
unsafe extern "C" fn parent(this: Id, _: Name) -> Id {
    of(this, |thing, _| thing.view)
}
/// Where it is on the screen
unsafe extern "C" fn frame(this: Id, _: Name) -> Area {
    of(this, |thing, item| {
        with(thing.view, |inside| {
            let (mac, dots, height) = (thing.mac, inside.dots.get(), f64::from(inside.height.get()));
            let [left, top, right, bottom] = item.area.map(|x| f64::from(x / dots));
            // SAFETY: as written above
            let at = unsafe {
                let at = send!(mac, thing.view, c"convertPoint:toView:", Spot { x: left, y: height - bottom } => Spot, null_mut() => Id; Spot);
                let window = send!(mac, thing.view, c"window"; Id);
                if window.is_null() { at } else { send!(mac, window, c"convertPointToScreen:", at => Spot; Spot) }
            };
            Area { at, width: right - left, height: bottom - top }
        })
    })
}
unsafe extern "C" fn has_keys(this: Id, _: Name) -> i8 {
    of(this, |thing, item| thing.aloud.told().focus == Some(item.who)).into()
}
unsafe extern "C" fn focus(this: Id, _: Name, on: i8) {
    of(this, |thing, _| if on != 0 { thing.aloud.wish(thing.who, Wish::Focus) });
}
unsafe extern "C" fn put(this: Id, _: Name, to: Id) {
    of(this, |thing, _| {
        let mac = thing.mac;
        // SAFETY: as written above. The text lives until this function ends
        let wish = unsafe {
            let is = |class: &CStr| !to.is_null() && send!(mac, to, c"isKindOfClass:", mac.class(class) => Id; i8) != 0;
            if is(c"NSNumber") {
                Wish::Put(send!(mac, to, c"doubleValue"; f64))
            } else if is(c"NSString") {
                let words = send!(mac, to, c"UTF8String"; *const c_char);
                Wish::Write(if words.is_null() { String::new() } else { CStr::from_ptr(words).to_string_lossy().into_owned() })
            } else {
                return;
            }
        };
        thing.aloud.wish(thing.who, wish);
    });
}
fn wish(this: Id, wish: Wish) -> i8 {
    of(this, |thing, _| {
        thing.aloud.wish(thing.who, wish);
        1
    })
}
unsafe extern "C" fn press(this: Id, _: Name) -> i8 {
    wish(this, Wish::Press)
}
unsafe extern "C" fn more(this: Id, _: Name) -> i8 {
    wish(this, Wish::Step(1))
}
unsafe extern "C" fn less(this: Id, _: Name) -> i8 {
    wish(this, Wish::Step(-1))
}
/// What that kind of thing can do and say. The reader offers only this
unsafe extern "C" fn allows(this: Id, _: Name, what: Name) -> i8 {
    of(this, |thing, item| {
        let is = |names: &[&CStr]| names.iter().any(|name| thing.mac.name(name) == what);
        let is_value = item.is == Is::Value;
        i8::from(if is(&[c"accessibilityPerformIncrement", c"accessibilityPerformDecrement", c"accessibilityMinValue", c"accessibilityMaxValue", c"accessibilityValueDescription"]) {
            is_value
        } else if is(&[c"setAccessibilityValue:"]) {
            is_value || item.is == Is::Field
        } else if is(&[c"accessibilityPerformPress"]) {
            item.is != Is::Meter
        } else if is(&[c"setAccessibilityFocused:"]) {
            item.keys
        } else {
            is(&[
                c"isAccessibilityElement", c"isAccessibilityEnabled", c"accessibilityRole", c"accessibilityRoleDescription", c"accessibilityLabel", c"accessibilityHelp",
                c"accessibilityValue", c"accessibilityParent", c"accessibilityFrame", c"isAccessibilityFocused", c"accessibilityWindow", c"accessibilityTopLevelUIElement",
            ])
        })
    })
}
