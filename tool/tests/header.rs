//! build/core.h (docs/spec.md 6.9). Whether it has the same layout as Rust is checked by src/tests/foreign.rs, and whether a product with it sounds the same by tests/core.rs

use super::good;
use super::scene::{changed, example};
use crate::header::{finished, header, number};

/// The part of the header for one product
fn own(text: &str) -> String {
    let all = finished(&header(&good(text)));
    let (_, rest) = all.split_once("/* ---- This product ---- */\n\n").unwrap();
    rest.split_once("\n/* ---- What you write ---- */").unwrap().0.to_string()
}
fn head() -> &'static str {
    example().split("[[param]]").next().unwrap()
}
/// A knob with steps
fn steps(id: &str, name: &str, steps: &[&str]) -> String {
    format!("[[param]]\nid = \"{id}\"\nname = \"{name}\"\nhelp = \"x\"\nsteps = {steps:?}\ndefault = {:?}\n", steps[0])
}

#[test]
fn the_example() {
    let wanted = "\
/* The steps of Shape */
enum {
    SHAPE_SOFT = 0, /* Soft */
    SHAPE_HARD = 1, /* Hard */
};
/* The knobs, and what is saved */
typedef struct core_params {
    volund_knob drive; /* Drive (0 to 24 dB): Amount of distortion. More of it adds harmonics and brings the sound forward */
    volund_knob tone; /* Tone (500 to 20000 Hz): Rounds off the highs. Lower is darker and easier on the ears */
    volund_knob shape; /* Shape: Kind of distortion. Soft is gentle, Hard has sharp corners */
} core_params;
";
    assert_eq!(own(example()), wanted);
}

/// Names that C or C++ uses, names that would be the same, names without any letter of ASCII, and text that would end the comment
#[test]
fn hard_names() {
    let text = [
        head().to_string(),
        steps("class", "Class */ int x;", &["ab", "-6 dB", "+6 dB", "C#", "なめらか", "∞", "1/4"]),
        steps("size", "Size", &["Max", "Min"]),
        steps("filter", "Filter", &["Type Low", "High"]),
        steps("filter.type", "Type", &["Low", "High"]),
        "[[param]]\nid = \"class_\"\nname = \"Class\"\nhelp = \"x\"\nmin = 0.0\nmax = 1.0\ndefault = 0.0\n".to_string(),
    ]
    .concat();
    let own = own(&text);
    let names: Vec<&str> = own.lines().filter_map(|line| line.trim().split_once(" = ")).map(|(name, _)| name).collect();
    let wanted = [
        "CLASS_AB", "CLASS_MINUS_6_DB", "CLASS_PLUS_6_DB", "CLASS_C_SHARP", "CLASS_4", "CLASS_INFINITY", "CLASS_1_4", // each its own
        "SIZE_MAX_0", "SIZE_MIN", // SIZE_MAX is in stdint.h
        "FILTER_TYPE_LOW", "FILTER_HIGH", "FILTER_TYPE_LOW_0", "FILTER_TYPE_HIGH",
    ];
    assert_eq!(names, wanted);
    let members: Vec<&str> = own.lines().filter_map(|line| line.trim().strip_prefix("volund_knob ")?.split(';').next()).collect();
    assert_eq!(members, ["class_", "size", "filter", "filter_type", "class__"]);
    assert!(own.contains("/* The steps of Class * / int x; */"), "{own}");
}

/// Meters and buttons
#[test]
fn shown_and_pressed() {
    let more = "
[[readout]]
id = \"in\"
name = \"Input\"
kind = \"input\"

[[readout]]
id = \"gr\"
name = \"Reduction\"
kind = \"gain-reduction\"

[[readout]]
id = \"sway\"
name = \"Sway\"
kind = \"value\"
min = -1.0
max = 1.0

[[action]]
id = \"learn\"
name = \"Learn\"
help = \"Listens and sets the knob\"
";
    let own = own(&format!("{}{more}", example()));
    let wanted = "\
/* For volund_show() */
enum {
    SHOW_GR = 256, /* Reduction */
    SHOW_SWAY = 1, /* Sway */
};
/* For volund_pressed() and volund_progress() */
enum {
    BUTTON_LEARN = 0, /* Learn: Listens and sets the knob */
};
";
    assert!(own.ends_with(wanted), "{own}");
}

/// Numbers that are not knobs. A name that is taken gets another one
#[test]
fn saved_numbers() {
    let text = format!("{}[[saved]]\nid = \"profile\"\ncount = 24\n\n[[saved]]\nid = \"double\"\n", head());
    let wanted = "\
/* How many numbers are saved */
enum {
    PROFILE_COUNT = 24,
    DOUBLE_COUNT = 1,
};
/* The knobs, and what is saved */
typedef struct core_params {
    volund_saved profile; /* 24 numbers */
    volund_saved double_; /* 1 number */
} core_params;
";
    assert_eq!(own(&text), wanted);
}

/// Without knobs too, the struct is not empty (C does not allow that)
#[test]
fn no_knobs() {
    assert!(own(head()).contains("    char none; /* there are none"));
}

/// Any change to what a core reads makes another number
#[test]
fn the_number() {
    let same = good(&format!("{}\n[build]\ncore = \"c\"\n", example()));
    assert!(same.foreign && !good(example()).foreign);
    let first = number(&header(&same));
    assert!(finished(&header(&same)).contains(&format!("#define VOLUND_HEADER {first:#018x}ULL")));
    let others = [changed("\"Hard\"", "\"Hard\", \"Fold\""), example().replace("\"drive\"", "\"push\""), changed("max     = 24.0", "max     = 36.0")];
    for other in others {
        assert_ne!(number(&header(&good(&other))), first, "{other}");
    }
}

/// Several outputs and side-chains
#[test]
fn numbers_of_ports() {
    let drums = super::synth::synth("drum");
    let more = own(&format!("{drums}\n[[output]]\nid = \"snare\"\nname = \"Snare\"\n\n[[output]]\nid = \"hat.open\"\nname = \"Open */ Hat\"\n"));
    assert!(more.ends_with("/* For volund_add_to() and volund_output() */\nenum {\n    OUTPUT_SNARE = 0, /* Snare */\n    OUTPUT_HAT_OPEN = 1, /* Open * / Hat */\n};\n"), "{more}");
    let keys = example().replace("sidechain = false", "sidechain = true");
    let more = own(&format!("{keys}\n[[sidechain]]\nid = \"bass\"\nname = \"Bass\"\n"));
    assert!(more.ends_with("/* For volund_key() */\nenum {\n    SIDECHAIN_BASS = 0, /* Bass */\n};\n"), "{more}");
}
