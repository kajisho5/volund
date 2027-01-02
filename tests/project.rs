//! How mistakes in volund.toml are reported (docs/spec.md, chapter 3)

use crate::scene::{Scene, changed, example, replaced};
use crate::{errors, has_japanese, only, summary, text, texts, value::Value};
use std::sync::LazyLock;

const DRIVE_HELP: &str = "\"Amount of distortion. More of it adds harmonics and brings the sound forward\"";
const PARAMS: &str = "params = [\"drive\", \"tone\", \"shape\", \"volund.mix\", \"volund.output\"]";

/// From start to just before end: some consecutive lines of the sample
fn part(start: &str, end: &str) -> String {
    let rest = &example()[example().find(start).expect(start)..];
    rest[..rest.find(end).expect(end)].to_string()
}
fn param(number: usize) -> String {
    format!("\n[[param]]\nid = \"p{number}\"\nname = \"P{number}\"\nhelp = \"試し\"\nmin = 0\nmax = 1\ndefault = 0\n")
}
fn line_of(problem: &Value) -> usize {
    problem.at("where").at("line").whole().unwrap_or_default() as usize
}

/// Name, before, after, code, text on the line it should point to, text that should appear in the message
type Mistake = (&'static str, String, String, &'static str, &'static str, &'static str);

static MISTAKES: LazyLock<Vec<Mistake>> = LazyLock::new(|| {
    let long = |unit: &str, count| unit.repeat(count);
    let params = part("[[param]]", "[[page]]");
    let single = replaced(&part("[[param]]\nid      = \"drive\"", "[[param]]\nid      = \"tone\""), "[[param]]", "[param]");
    let features = part("features = ", "sidechain = ");
    let mono = features.replace("distortion", "mono").replace("[\"mono\", \"stereo\"]", "[\"stereo\"]");
    let rows: Vec<(&str, &str, String, &str, &str, &str)> = vec![
        ("text without quotes", "\"First Blade\"", "First Blade".into(), "C01", "First Blade", "name     = First Blade"),
        ("NaN in capitals", "min     = 0.0", "min = NaN".into(), "C01", "min = NaN", "numbers as 0.5"),
        ("True with a capital", "sidechain = false", "sidechain = True".into(), "C01", "sidechain = True", "true or false"),
        ("a number without its 0", "min     = 0.0", "min = .5".into(), "C01", "min = .5", "numbers as 0.5"),
        ("a unit on a number", "default = 6.0", "default = 6dB".into(), "C01", "default = 6dB", "unit"),
        ("a comma as the decimal point", "default = 6.0", "default = 6,0".into(), "C01", "default = 6,0", "comma"),
        ("no closing quote", "\"First Blade\"", "\"First Blade".into(), "C01", "\"First Blade", "closes the text"),
        ("the same item twice", "version  = \"0.1.0\"", "version = \"0.1.0\"\nversion = \"0.1.1\"".into(), "C01", "\"0.1.1\"", "twice"),
        ("the same table twice", "[ui]", "[maker]\nname = \"x\"\n[ui]".into(), "C01", "[maker]", "twice"),
        ("an array that is not closed", "[\"distortion\"]", "[\"distortion\"".into(), "C01", "[\"distortion\"", "not closed"),
        ("a look on a knob with numbers", "default = 6.0", "default = 6.0\nlook = \"chase\"".into(), "C01", "look = \"chase\"", "add steps"),
        ("a look for steps on a continuous knob", "default = 6.0", "default = 6.0\nlook = \"notch\"".into(), "C01", "look = \"notch\"", "remove look"),
        ("a movement that does not exist", "\"waveform\"", "\"wavefrom\"".into(), "C01", "look    = \"wavefrom\"", "waveform"),
        ("the wrong type", "min     = 0.0", "min = \"0\"".into(), "C01", "min = \"0\"", "a finite number"),
        ("true instead of a number", "min     = 0.0", "min = true".into(), "C01", "min = true", "a finite number"),
        ("a number instead of true or false", "sidechain = false", "sidechain = 0".into(), "C01", "sidechain = 0", "true or false"),
        ("nan", "min     = 0.0", "min = nan".into(), "C01", "min = nan", "a finite number"),
        ("infinity", "max     = 24.0", "max = inf".into(), "C01", "max = inf", "a finite number"),
        ("an integer that is too large", "max     = 24.0", format!("max = 1{}", long("0", 60)), "C01", "max = 1000", "3.4e38"),
        ("a very large default", "default = 6.0", format!("default = 1{}", long("0", 400)), "C01", "default = 1000", "a finite number"),
        ("hexadecimal with too many digits", "default = 6.0", format!("default = 0x1{}", long("0", 5000)), "C01", "default = 0x1", "a finite number"),
        ("so small that it becomes 0", "min     = 500.0", "min = 1e-300".into(), "C01", "min = 1e-300", "1.2e-38"),
        ("outside the range", "default = 6.0", "default = 99.0".into(), "C01", "default = 99.0", "0.0 to 24.0"),
        ("min and max are the same", "max     = 24.0", "max = 0.0".into(), "C01", "min     = 0.0", "min < max"),
        ("min and max are swapped", "max     = 24.0", "max = -1".into(), "C01", "min     = 0.0", "min < max"),
        ("smooth_ms outside the range", "default = 6.0", "default = 6.0\nsmooth_ms = 1001".into(), "C01", "smooth_ms", "0 to 1000"),
        ("no default", "default = 6.0\n", "".into(), "C01", "[[param]]", "param.default is missing (drive)"),
        ("an extremely long name", "\"First Blade\"", format!("\"{}\"", long("長", 5000)), "C01", "長長", "64 characters"),
        ("triple quotes that are not closed", "\"First Blade\"", "\"\"\"First Blade".into(), "C01", "\"\"\"First Blade", "closes the text"),
        ("indented with a full-width space", "mix    = true", "mix　= true".into(), "C01", "mix　=", "mix<U+3000>= true"),
        ("the initial value of Mix is outside the range", "mix    = true", "mix = 101".into(), "C01", "mix = 101", "0 to 100"),
        ("Mix is text", "mix    = true", "mix = \"on\"".into(), "C01", "mix = \"on\"", "0 to 100"),
        ("the name is empty", "\"First Blade\"", "\"\"".into(), "C01", "name     = \"\"", "plugin.name"),
        ("a space before the name", "\"First Blade\"", "\" First Blade\"".into(), "C01", "\" First Blade\"", "space"),
        ("a name that cannot be a file", "\"First Blade\"", "\"First/Blade\"".into(), "C01", "First/Blade", "file name"),
        ("a reserved name of Windows", "\"First Blade\"", "\"nul\"".into(), "C01", "\"nul\"", "device name"),
        ("a reserved name of Windows (small digit)", "\"First Blade\"", "\"com¹\"".into(), "C01", "\"com¹\"", "device name"),
        ("a reserved name of Windows with an extension", "\"First Blade\"", "\"Com1.x\"".into(), "C01", "\"Com1.x\"", "device name"),
        ("the folder above", "\"First Blade\"", "\"..\"".into(), "C01", "\"..\"", "dot"),
        ("a hidden file", "\"First Blade\"", "\".Blade\"".into(), "C01", "\".Blade\"", "dot"),
        ("a dot at the end", "\"First Blade\"", "\"Blade.\"".into(), "C01", "\"Blade.\"", "dot"),
        ("a line break in the name", "\"First Blade\"", "\"First\\nBlade\"".into(), "C01", "First\\nBlade", "U+000A"),
        ("a tab in the help text", "\"Amount of", "\"Amount\\tof".into(), "C01", "Amount\\tof", "U+0009"),
        ("a control character", "\"First Blade\"", "\"First\\u0007Blade\"".into(), "C01", "u0007", "U+0007"),
        ("a mark that changes the direction of text", "\"First Blade\"", "\"First\\u202eBlade\"".into(), "C01", "u202e", "U+202E"),
        ("an emoji in the id", "\"com.example.first-blade\"", "\"com.example.🗡\"".into(), "C02", "🗡", "joined by dots"),
        ("a full-width id", "id      = \"drive\"", "id = \"ｄｒｉｖｅ\"".into(), "C02", "ｄｒｉｖｅ", "id = \"drive\""),
        ("an id with a space", "id      = \"drive\"", "id = \"Drive Amount\"".into(), "C02", "Drive Amount", "id = \"drive_amount\""),
        ("an id that is not a domain", "\"com.example.first-blade\"", "\"first-blade\"".into(), "C02", "\"first-blade\"", "joined by dots"),
        ("a full-width maker code", "\"Exmp\"", "\"Ｅｘｍｐ\"".into(), "C02", "Ｅｘｍｐ", "code = \"Exmp\""),
        ("a maker code with only lower case", "\"Exmp\"", "\"exmp\"".into(), "C02", "\"exmp\"", "code = \"Exmp\""),
        ("the form of the version", "\"0.1.0\"", "\"v1.2\"".into(), "C01", "\"v1.2\"", "version = \"1.2.0\""),
        ("a URL with http", "https://example.com", "http://example.com".into(), "C01", "http://", "https://example.com"),
        ("an unknown item", "unit    = \"dB\"", "unti = \"dB\"".into(), "C01", "unti", "did you mean unit?"),
        ("an unknown table", "[ui]", "[uii]".into(), "C01", "[uii]", "did you mean ui?"),
        ("a completely unknown item", "[ui]", "[ui]\ncolor = 1".into(), "C01", "color", "unknown item: ui.color"),
        ("Bypass of the frame cannot be chosen", "[frame]", "[frame]\nbypass = false".into(), "C01", "bypass", "unknown item"),
        ("an item of another table", "[frame]", "[frame]\nsidechain = true".into(), "C01", "sidechain = true", "move it to [audio]"),
        ("a bracket is missing", &params, single, "C01", "[param]", "[param] [[param]]"),
        ("too many brackets", "[maker]", "[[maker]]".into(), "C01", "[[maker]]", "write [maker]"),
        ("inside a table with too many brackets", "[maker]", "[[maker]]\ncolor = 1".into(), "C01", "color", "remove"),
        ("not a table", "[plugin]", "ai = true\n[plugin]".into(), "C01", "ai = true", "the line [ai]"),
        ("not an array of tables", "[ui]\nsize", "[temper]\nallow".into(), "C01", "allow", "[[temper.allow]]"),
        ("a repeated id", "id      = \"tone\"", "id = \"drive\"".into(), "C02", "id = \"drive\"", "the same as line"),
        ("ids that are the same in Rust", "id      = \"drive\"", "id = \"a.b\"\nname = \"A\"\nhelp = \"a\"\nmin = 0\nmax = 1\ndefault = 0\n[[param]]\nid = \"a_b\"".into(), "C02", "\"a_b\"", "becomes a_b"),
        ("an id that is a Rust keyword", "id      = \"drive\"", "id = \"loop\"".into(), "C02", "\"loop\"", "reserves"),
        ("an id that gets the same name as a standard type", "id      = \"shape\"", "id = \"option\"".into(), "C02", "\"option\"", "becomes Option"),
        ("an id whose step type is already taken", "id      = \"tone\"", "id = \"Shape\"".into(), "C02", "\"Shape\"", "id = \"shape\""),
        ("an id of the common frame", "id      = \"drive\"", "id = \"volund.mix\"".into(), "C02", "\"volund.mix\"", "[frame]"),
        ("no help text", &DRIVE_LINE, "".into(), "C07", "[[param]]", "to [[param]]"),
        ("an empty help text", DRIVE_HELP, "\"\"".into(), "C07", "help    = \"\"", "param.help"),
        ("log with 0", "min     = 500.0", "min = 0".into(), "C01", "min = 0", "min > 0"),
        ("symlog that is not symmetric", "default = 6.0", "default = 6.0\ncurve = \"symlog\"".into(), "C01", "min     = 0.0", "min = -24.0"),
        ("skew without k", "default = 6.0", "default = 6.0\ncurve = \"skew\"".into(), "C01", "[[param]]", "param.k"),
        ("k is negative", "default = 6.0", "default = 6.0\ncurve = \"skew\"\nk = -1".into(), "C01", "k = -1", "above 0"),
        ("k with lin", "default = 6.0", "default = 6.0\nk = 2.0".into(), "C01", "k = 2.0", "cannot be used"),
        ("the range of fader", "default = 6.0", "default = 6.0\ncurve = \"fader\"".into(), "C01", "curve = \"fader\"", "min = -100"),
        ("an unknown curve", "curve   = \"log\"", "curve = \"exp\"".into(), "C01", "\"exp\"", "symlog"),
        ("steps with the same name", "[\"Soft\", \"Hard\"]", "[\"Soft\", \"ＳＯＦＴ\"]".into(), "C01", "ＳＯＦＴ", "repeated"),
        ("steps that are numbers", "[\"Soft\", \"Hard\"]", "[1, 2]".into(), "C01", "[1, 2]", "2 to 128"),
        ("only 1 step", "[\"Soft\", \"Hard\"]", "[\"Soft\"]".into(), "C01", "[\"Soft\"]", "2 to 128"),
        ("steps that are the same in Rust", "[\"Soft\", \"Hard\"]", "[\"Soft\", \"a b\", \"aB\"]".into(), "C01", "aB", "become AB"),
        ("a step that is a Rust keyword", "[\"Soft\", \"Hard\"]", "[\"Soft\", \"self\"]".into(), "C01", "self", "uses Self for something else"),
        ("min with steps", "steps   = [\"Soft\", \"Hard\"]", "steps = [\"Soft\", \"Hard\"]\nmin = 0".into(), "C01", "min = 0", "cannot be used"),
        ("a default that resembles none of the steps", "default = \"Soft\"", "default = \"XYZ\"".into(), "C01", "\"XYZ\"", "default = \"Soft\""),
        ("a default that is not one of the steps", "default = \"Soft\"", "default = \"Sotf\"".into(), "C01", "\"Sotf\"", "default = \"Soft\""),
        ("a text default on a continuous knob", "default = 6.0", "default = \"Soft\"".into(), "C01", "default = \"Soft\"", "must be a number"),
        ("a feature that is not for an effect", "[\"distortion\"]", "[\"instrument\"]".into(), "C01", "instrument", "known feature"),
        ("a misspelled feature", "[\"distortion\"]", "[\"compresor\"]".into(), "C01", "compresor", "did you mean compressor?"),
        ("a repeated feature", "[\"distortion\"]", "[\"distortion\", \"distortion\"]".into(), "C01", "distortion", "repeated"),
        ("a feature that does not match the layouts", &features, mono, "C01", "features", "does not match audio.layouts"),
        ("a parameter on a page that does not exist", "params = [\"drive\"", "params = [\"drve\"".into(), "C01", "drve", "did you mean drive?"),
        ("an id that is not in the frame", "params = [\"drive\"", "params = [\"volund.mux\"".into(), "C01", "volund.mux", "did you mean volund.mix?"),
        ("Delta, not chosen in the frame", "params = [\"drive\"", "params = [\"volund.delta\"".into(), "C01", "volund.delta", "delta = true"),
        ("9 on a page", "params = [\"drive\", \"tone\"", "params = [\"drive\", \"a\", \"b\", \"c\", \"d\", \"e\", \"tone\"".into(), "C01", "params", "1 to 8"),
        ("the size of the window", "[560, 320]", "[560]".into(), "C01", "[560]", "200 to 4000"),
        ("relaxing a check that does not exist", "[ui]", "[[temper.allow]]\ncheck = \"S99\"\nvalue = -100\nreason = \"r\"\n[ui]".into(), "C01", "S99", "a check code"),
        ("a limit of infinity", "[ui]", "[[temper.allow]]\ncheck = \"S01\"\nvalue = inf\nreason = \"r\"\n[ui]".into(), "C01", "value = inf", "finite"),
        ("no reason for relaxing", "[ui]", "[[temper.allow]]\ncheck = \"S01\"\nvalue = -100\n[ui]".into(), "C01", "[[temper.allow]]", "temper.allow.reason"),
        ("repeated readout ids", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"A\"\n[[readout]]\nid = \"gr\" # 2\nname = \"B\"\n[ui]".into(), "C02", "# 2", "repeated"),
        ("a readout id that is the same as a knob", "[ui]", "[[readout]]\nid = \"drive\" # 2\nname = \"A\"\n[ui]".into(), "C02", "# 2", "the same as"),
        ("a look that does not fit the kind", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"A\"\nkind = \"gain-reduction\"\nlook = \"needle\"\n[ui]".into(), "C01", "needle", "\"reduction\""),
        ("an unknown look", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"A\"\nkind = \"input\"\nlook = \"neddle\"\n[ui]".into(), "C01", "neddle", "swell or needle or ladder"),
        ("a scale on a change", "[ui]", "[[readout]]\nid = \"c\"\nname = \"A\"\nkind = \"change\"\nmax = 3\n[ui]".into(), "C01", "max = 3", "remove max"),
        ("a look for sound on a change", "[ui]", "[[readout]]\nid = \"c\"\nname = \"A\"\nkind = \"change\"\nlook = \"peak\"\n[ui]".into(), "C01", "peak", "\"overlay\", \"difference\", \"transfer\", \"ghost\", \"residue\""),
        ("a scale on sound", "[ui]", "[[readout]]\nid = \"in\"\nname = \"A\"\nkind = \"input\"\nmax = 3\n[ui]".into(), "C01", "max = 3", "remove max"),
        ("a unit on gain reduction", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"A\"\nkind = \"gain-reduction\"\nunit = \"dB\" # 2\n[ui]".into(), "C01", "# 2", "remove unit"),
        ("a scale the wrong way round", "[ui]", "[[readout]]\nid = \"v\"\nname = \"A\"\nmin = 2\nmax = 1 # 2\n[ui]".into(), "C01", "# 2", "min < max"),
        ("repeated action ids", "[ui]", "[[action]]\nid = \"a\"\nname = \"A\"\nhelp = \"h\"\n[[action]]\nid = \"a\" # 2\nname = \"B\"\nhelp = \"h\"\n[ui]".into(), "C02", "# 2", "repeated"),
        ("an action id that is the same as a knob", "[ui]", "[[action]]\nid = \"drive\" # 2\nname = \"A\"\nhelp = \"h\"\n[ui]".into(), "C02", "# 2", "the same as"),
        ("an action without help", "[ui]", "[[action]]\nid = \"a\"\nname = \"A\"\n[ui]".into(), "C07", "[[action]]", "help"),
        ("a button with an unknown look", "[ui]", "[[action]]\nid = \"a\"\nname = \"A\"\nhelp = \"h\"\nlook = \"tap\"\n[ui]".into(), "C01", "tap", "eclipse"),
        ("hold is neither true nor false", "[ui]", "[[action]]\nid = \"a\"\nname = \"A\"\nhelp = \"h\"\nhold = 0.9\n[ui]".into(), "C01", "0.9", "true or false"),
        ("9 buttons", "[ui]", (0..9).map(|i| format!("[[action]]\nid = \"a{i}\"\nname = \"A\"\nhelp = \"h\"\n")).collect::<String>() + "[ui]", "C01", "[[action]]", "up to 8"),
        ("repeated saved ids", "[ui]", "[[saved]]\nid = \"a\"\n[[saved]]\nid = \"a\" # 2\n[ui]".into(), "C02", "# 2", "repeated"),
        ("a saved id that is the same as a knob", "[ui]", "[[saved]]\nid = \"drive\" # 2\n[ui]".into(), "C02", "# 2", "the same as"),
        ("no saved numbers at all", "[ui]", "[[saved]]\nid = \"a\"\ncount = 0\n[ui]".into(), "C01", "count = 0", "1 to 4096"),
        ("half a saved number", "[ui]", "[[saved]]\nid = \"a\"\ncount = 1.5\n[ui]".into(), "C01", "count = 1.5", "whole number"),
        ("too many saved numbers", "[ui]", "[[saved]]\nid = \"a\"\ncount = 4097\n[ui]".into(), "C01", "count = 4097", "1 to 4096"),
        ("9 rows of saved numbers", "[ui]", (0..9).map(|i| format!("[[saved]]\nid = \"a{i}\"\n")).collect::<String>() + "[ui]", "C01", "[[saved]]", "up to 8"),
        ("a place for nothing", "[ui]", "[[place]]\nid = \"drve\"\nat = [0, 0]\n[ui]".into(), "C01", "\"drve\"", "did you mean drive"),
        ("a place with neither id nor own", "[ui]", "[[place]]\nat = [0, 0]\n[ui]".into(), "C01", "[[place]]", "one of id, own and look"),
        ("a place with both", "[ui]", "[[place]]\nid = \"drive\"\nown = \"a::b\"\nat = [0, 0]\n[ui]".into(), "C01", "a::b", "one of id, own and look"),
        ("a place without at", "[ui]", "[[place]]\nid = \"drive\"\n[ui]".into(), "C01", "[[place]]", "place.at is missing"),
        ("a place left of the window", "[ui]", "[[place]]\nid = \"drive\"\nat = [-1, 0]\n[ui]".into(), "C01", "[-1, 0]", "0 to 4000"),
        ("a part 5 times as large", "[ui]", "[[place]]\nid = \"drive\"\nat = [0, 0]\nscale = 5\n[ui]".into(), "C01", "scale = 5", "0.5 to 4"),
        ("a width for a knob", "[ui]", "[[place]]\nid = \"drive\"\nat = [0, 0]\nwidth = 99\n[ui]".into(), "C01", "width = 99", "use scale"),
        ("sounds in too narrow a row", "[ui]", "[[place]]\nid = \"volund.sounds\"\nat = [0, 0]\nwidth = 99\n[ui]".into(), "C01", "width = 99", "124 or more"),
        ("a meter too narrow for what it draws", "[ui]", "[[readout]]\nid = \"out\"\nname = \"O\"\nkind = \"output\"\nlook = \"spectrum\"\n[[place]]\nid = \"out\"\nat = [0, 0]\nwidth = 99\n[ui]".into(), "C01", "width = 99", "or more"),
        ("params without own", "[ui]", "[[place]]\nid = \"drive\"\nat = [0, 0]\nparams = [\"tone\"]\n[ui]".into(), "C01", "params = [\"tone\"]", "goes with own"),
        ("a part that moves what does not exist", "[ui]", "[[place]]\nown = \"a::b\"\nat = [0, 0]\nparams = [\"tne\"]\n[ui]".into(), "C01", "[\"tne\"]", "did you mean tone"),
        ("a part that hears what does not exist", "[ui]", "[[place]]\nown = \"a::b\"\nat = [0, 0]\nreadout = \"out\"\n[ui]".into(), "C01", "\"out\"", "does not exist"),
        ("an unknown curve to drag", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eqq\"\n[ui]".into(), "C01", "\"eqq\"", "envelope or keyboard or compare"),
        ("an equalizer without bands", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\n[ui]".into(), "C01", "[[place]]", "needs place.bands"),
        ("an equalizer with no band in it", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nbands = []\n[ui]".into(), "C01", "bands = []", "1 to 8"),
        ("a band of an unknown shape", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nbands = [{ shape = \"peak\", hz = \"tone\" }]\n[ui]".into(), "C01", "\"peak\"", "low-shelf"),
        ("a band without a frequency", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nbands = [{ shape = \"bell\", gain = \"drive\" }]\n[ui]".into(), "C01", "\"bell\"", "hz of band 1 is missing"),
        ("a bell without an amount", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nbands = [{ shape = \"bell\", hz = \"tone\" }]\n[ui]".into(), "C01", "\"bell\"", "gain of band 1 is missing"),
        ("a cut with an amount", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nbands = [{ shape = \"low-cut\", hz = \"tone\", gain = \"drive\" }]\n[ui]".into(), "C01", "\"low-cut\"", "has no gain"),
        ("a band with another item", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nbands = [{ shape = \"low-cut\", hz = \"tone\", qq = 1 }]\n[ui]".into(), "C01", "qq = 1", "did you mean q"),
        ("a Q of 0", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nbands = [{ shape = \"low-cut\", hz = \"tone\", q = 0 }]\n[ui]".into(), "C01", "q = 0", "0.1 to 100"),
        ("a frequency in dB", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nbands = [{ shape = \"low-cut\", hz = \"drive\" }]\n[ui]".into(), "C01", "\"drive\" }]", "has another unit"),
        ("a band that moves what does not exist", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nbands = [{ shape = \"low-cut\", hz = \"tne\" }]\n[ui]".into(), "C01", "\"tne\"", "did you mean tone"),
        ("a curve that moves a choice", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"envelope\"\nknobs = { attack = \"shape\" }\n[ui]".into(), "C01", "\"shape\" }", "continuous"),
        ("a curve that moves one knob twice", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"envelope\"\nknobs = { attack = \"tone\", release = \"tone\" }\n[ui]".into(), "C01", "release = \"tone\"", "twice"),
        ("a compressor without a ratio", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"compressor\"\nknobs = { threshold = \"drive\" }\n[ui]".into(), "C01", "threshold =", "ratio in knobs is missing"),
        ("a sustain without a decay", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"envelope\"\nknobs = { attack = \"drive\", sustain = \"tone\" }\n[ui]".into(), "C01", "sustain =", "which sustain needs"),
        ("a shape of a note with nothing in it", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"envelope\"\nknobs = {}\n[ui]".into(), "C01", "knobs = {}", "one of attack"),
        ("bands for a compressor", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"compressor\"\nbands = [{ shape = \"bell\" }]\nknobs = { threshold = \"drive\", ratio = \"tone\" }\n[ui]".into(), "C01", "bands =", "does not use place.bands"),
        ("bands without look", "[ui]", "[[place]]\nat = [0, 0]\nid = \"drive\"\nbands = [{ shape = \"bell\" }]\n[ui]".into(), "C01", "bands =", "goes with look"),
        ("an envelope that hears", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"envelope\"\nknobs = { attack = \"drive\" }\nreadout = \"out\"\n[[readout]]\nid = \"out\"\nname = \"O\"\nkind = \"output\"\n[ui]".into(), "C01", "readout = \"out\"", "cannot hear"),
        ("a compressor with a width", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"compressor\"\nwidth = 300\nknobs = { threshold = \"drive\", ratio = \"tone\" }\n[ui]".into(), "C01", "width = 300", "use scale"),
        ("an equalizer that is too narrow", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"eq\"\nwidth = 300\nbands = [{ shape = \"low-cut\", hz = \"tone\" }]\n[ui]".into(), "C01", "width = 300", "360 or more"),
        ("a keyboard in a product without notes", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"keyboard\"\n[ui]".into(), "C01", "look = \"keyboard\"", "receives notes"),
        ("a keyboard without room for an octave", "sidechain = false", "sidechain = false\nmidi_in = true\n[[place]]\nat = [0, 0]\nlook = \"keyboard\"\nwidth = 99\n".into(), "C01", "width = 99", "182 or more"),
        ("a keyboard with knobs", "sidechain = false", "sidechain = false\nmidi_in = true\n[[place]]\nat = [0, 0]\nlook = \"keyboard\"\nknobs = { attack = \"drive\" }\n".into(), "C01", "knobs =", "does not use place.knobs"),
        ("a file with no place in the window", "[ui]", "[[file]]\nid = \"sample\"\nname = \"Sample\"\n[ui]".into(), "C01", "id = \"sample\"", "no place in the window"),
        ("a place for a file that does not exist", "[ui]", "[[file]]\nid = \"sample\"\nname = \"Sample\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"smple\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\"\n# x\n[ui]".into(), "C01", "\"smple\"", "did you mean sample"),
        ("a place for a file without its name", "[ui]", "[[file]]\nid = \"sample\"\nname = \"Sample\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\"\n[[place]]\nat = [0, 90]\nlook = \"file\"\n[ui]".into(), "C01", "[[place]]", "needs place.file"),
        ("a file in the window twice", "[ui]", "[[file]]\nid = \"sample\"\nname = \"Sample\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\" # 2\n[ui]".into(), "C01", "# 2", "placed twice"),
        ("a file that is too large", "[ui]", "[[file]]\nid = \"sample\"\nname = \"Sample\"\nmax_mb = 513\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\"\n[ui]".into(), "C01", "max_mb = 513", "1 to 512"),
        ("two files with the same id", "[ui]", "[[file]]\nid = \"sample\"\nname = \"Sample\"\n[[file]]\nid = \"sample\" # 2\nname = \"Sample\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\"\n[ui]".into(), "C02", "# 2", "sample"),
        ("a name of a file on a keyboard", "[ui]", "[[file]]\nid = \"sample\"\nname = \"Sample\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\"\n[[place]]\nat = [0, 90]\nlook = \"compare\"\nfile = \"sample\" # 2\n[ui]".into(), "C01", "# 2", "goes with look = \"file\""),
        ("a file with knobs", "[ui]", "[[file]]\nid = \"sample\"\nname = \"Sample\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\"\nparams = [\"drive\"]\n[ui]".into(), "C01", "params =", "does not use place.params"),
        ("a file that shows the volume", "[ui]", "[[readout]]\nid = \"out\"\nname = \"O\"\nkind = \"output\"\n[[file]]\nid = \"sample\"\nname = \"Sample\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\"\nreadout = \"out\"\n[ui]".into(), "C01", "readout = \"out\"", "kind = value"),
        ("a file that is too narrow", "[ui]", "[[file]]\nid = \"sample\"\nname = \"Sample\"\n[[place]]\nat = [0, 0]\nlook = \"file\"\nfile = \"sample\"\nwidth = 300\n[ui]".into(), "C01", "width = 300", "420 or more"),
        ("A and B twice", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"compare\"\n[[place]]\nat = [0, 90]\nlook = \"compare\" # 2\n[ui]".into(), "C01", "# 2", "placed twice"),
        ("A and B with a width", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"compare\"\nwidth = 300\n[ui]".into(), "C01", "width = 300", "use scale"),
        ("A and B of chosen knobs", "[ui]", "[[place]]\nat = [0, 0]\nlook = \"compare\"\nparams = [\"drive\"]\n[ui]".into(), "C01", "params =", "does not use place.params"),
        ("own is not a function", "[ui]", "[[place]]\nown = \"parts.pad\"\nat = [0, 0]\n[ui]".into(), "C01", "parts.pad", "a function in the code"),
        ("own is a word of Rust", "[ui]", "[[place]]\nown = \"crate::pad\"\nat = [0, 0]\n[ui]".into(), "C01", "crate::pad", "without crate::"),
        ("the title twice", "[ui]", "[[place]]\nid = \"volund.title\"\nat = [0, 0]\n[[place]]\nid = \"volund.title\" # 2\nat = [0, 0]\n[ui]".into(), "C01", "# 2", "placed twice"),
        ("a page that does not exist", "[ui]", "[[place]]\nid = \"drive\"\nat = [0, 0]\npage = \"Tne\"\n[ui]".into(), "C01", "\"Tne\"", "does not exist"),
        ("no way to turn the pages", "[ui]", "[[place]]\nid = \"drive\"\nat = [0, 0]\npage = \"Main\"\n[ui]".into(), "C01", "page = \"Main\"", "volund.pages"),
        ("a knob and a meter with the same id", "[ui]", "[[readout]]\nid = \"drive\"\nname = \"D\"\nkind = \"output\"\n[[place]]\nid = \"drive\" # 2\nat = [0, 0]\n[ui]".into(), "C02", "# 2", "share the id"),
        ("a button and a meter with the same id", "[ui]", "[[readout]]\nid = \"out\"\nname = \"O\"\nkind = \"output\"\n[[action]]\nid = \"out\"\nname = \"Out\"\nhelp = \"h\"\n[[place]]\nid = \"out\" # 2\nat = [0, 0]\n[ui]".into(), "C02", "# 2", "share the id"),
        ("hiding what does not exist", "[ui]", "[ui]\nhidden = [\"tne\"]".into(), "C01", "[\"tne\"]", "did you mean tone"),
    ];
    rows.into_iter().map(|(name, old, new, code, line, said)| (name, old.to_string(), new, code, line, said)).collect()
});
static DRIVE_LINE: LazyLock<String> = LazyLock::new(|| format!("help    = {DRIVE_HELP}\n"));

/// The code and the line of the mistake are right, and the message has a clue to the cause or the fix
#[test]
fn mistakes() {
    let scene = Scene::new();
    for (name, old, new, code, line, said) in &*MISTAKES {
        let text = changed(old, new);
        scene.put("volund.toml", &text);
        let data = scene.json(&["check"], 2);
        let is_it = |problem: &&&Value| {
            let all = ["title", "found", "expected", "why", "fix"].map(|key| crate::text(problem, key)).join(" ");
            text.lines().nth(line_of(problem) - 1).unwrap_or_default().contains(line) && all.contains(said)
        };
        let found: Vec<_> = errors(&data).iter().filter(is_it).map(|problem| crate::text(problem, "code")).collect();
        assert_eq!(found, [*code], "{name}\n{}", data.pretty());
    }
}

/// No Japanese gets into the English apart from what the user wrote. With --lang ja, it comes out in Japanese
#[test]
fn mistakes_in_both_languages() {
    let scene = Scene::new();
    for (name, old, new, ..) in &*MISTAKES {
        scene.put("volund.toml", changed(old, new));
        assert!(scene.json(&["check", "--lang", "ja"], 2).at("problems").list().iter().all(|problem| has_japanese(text(problem, "title"))), "{name}");
        for problem in scene.json(&["check"], 2).at("problems").list() {
            if !has_japanese(text(problem, "found")) && !has_japanese(new) {
                let said = ["title", "expected", "why", "fix"].map(|key| text(problem, key)).join(" ");
                assert!(!has_japanese(&said), "{name}: {said}");
            }
        }
    }
}

/// Letters that become □ for some people are found before anything is built. The answer does not depend on this computer
#[test]
fn letters_that_not_everyone_can_see() {
    let names = |drive: &str, soft: &str| changed("name    = \"Drive\"", &format!("name    = \"{drive}\"")).replace("\"Soft\"", &format!("\"{soft}\""));
    let said = Scene::with(&names("歪み", "Größe が 한 Ένταση")).json(&["check"], 0);
    assert_eq!(said.at("problems").list().len(), 0, "{}", said.pretty());
    let said = Scene::with(&names("เสียง", "🎛 Soft")).json(&["check"], 0);
    let problems = said.at("problems").list();
    let found: Vec<_> = problems.iter().map(|problem| (text(problem, "code"), text(problem, "severity"), text(problem, "found"))).collect();
    assert_eq!(found, [("U04", "warning", "drive"), ("U04", "warning", "shape")], "{}", said.pretty());
    assert!(text(&problems[1], "title").contains("🎛 Soft") && line_of(&problems[0]) > 0);

    // The help is shown in the window as well. Its line breaks are not letters
    let said = Scene::with(&changed(DRIVE_HELP, "\"\"\"\nAdds harmonics.\nUse it on drums.\n\"\"\"")).json(&["check"], 0);
    assert_eq!(said.at("problems").list().len(), 0, "{}", said.pretty());
    let said = Scene::with(&changed(DRIVE_HELP, "\"🎛 Louder\"")).json(&["check"], 0);
    let found = said.at("problems").list();
    assert!(found.len() == 1 && text(&found[0], "code") == "U04" && text(&found[0], "title").contains("🎛"), "{}", said.pretty());
}

/// If a knob with steps is given a look it cannot use, nothing happens. It still works, so instead of stopping, it says so and lists the ones that can be used
#[test]
fn a_look_without_effect() {
    let scene = Scene::new();
    let steps = "[\"Soft\", \"Hard\"]\ndefault = \"Soft\"";
    let (long, four) = ("[\"Soft\", \"A Rather Long Name Of A Step\"]\ndefault = \"Soft\"", "[\"Soft\", \"Warm\", \"Hard\", \"Fold\"]\ndefault = \"Soft\"");
    let two = "[\"Off\", \"On\"]\ndefault = \"On\"";
    for (new, look, why, usable) in [
        (two, "waveform", "become a switch", "\"lever\""),
        (two, "notch", "become a switch", "\"check\""),
        (two, "check", "", ""),
        (long, "waveform", "become a list", "\"notch\""),
        (long, "notch", "", ""),
        (four, "swell", "a choice between steps", "\"dock\""),
        (four, "power", "a choice between steps", "\"chase\""),
        (four, "waveform", "", ""),
        (four, "dock", "", ""),
    ] {
        scene.put("volund.toml", changed(steps, new).replace("\"waveform\"", &format!("\"{look}\"")));
        let said = scene.json(&["check"], 0);
        let found: Vec<_> = said.at("problems").list().iter().filter(|problem| text(problem, "title").contains("look")).collect();
        if why.is_empty() {
            assert!(found.is_empty(), "{said}");
        } else {
            assert!(found.len() == 1 && text(found[0], "severity") == "warning" && text(found[0], "why").contains(why), "{said}");
            assert!(text(found[0], "expected").contains(usable), "{said}");
        }
    }
}

/// For every item, the ends of the allowed range pass and the values next to them do not
#[test]
fn limits() {
    let quoted = |head: &str, length: usize| format!("\"{head}{}\"", "a".repeat(length - head.chars().count()));
    let names = |mark: &str, count: usize| format!("[{}]", (0..count).map(|i| format!("\"{mark}{i}\"")).collect::<Vec<_>>().join(", "));
    let all = |values: &[&str]| values.iter().map(|value| value.to_string()).collect::<Vec<_>>();
    let sizes = |head: &'static str, sizes: &[usize]| sizes.iter().map(|&size| quoted(head, size)).collect::<Vec<_>>();
    let summary = format!("\"{}\"", example().split_once("summary  = \"").unwrap().1.split_once('"').unwrap().0);
    let url = "https://example.com/";
    let page = |count| format!("{}[[page]]\nname = \"A\"\nparams = {}\n[ui]", (0..count).map(param).collect::<String>(), names("p", count));
    let steps = |count| format!("{}\ndefault = \"N0\"", names("N", count));
    let long_short = format!("[{}]", quoted("D", 33));
    let version = |length: usize| format!("\"0.1.{}\"", "1".repeat(length - 4));

    // item, before, after (the value goes into @), values that pass, values that do not
    type Case<'a> = (&'a str, &'a str, &'a str, Vec<String>, Vec<String>);
    let cases: Vec<Case> = vec![
        ("plugin.id", "\"com.example.first-blade\"", "@", sizes("com.example.", &[128]), sizes("com.example.", &[129])),
        ("plugin.name", "\"First Blade\"", "@", sizes("F", &[1, 64]), sizes("F", &[65])),
        ("plugin.version", "\"0.1.0\"", "@", vec![version(32)], vec![version(33)]),
        ("plugin.summary", &summary, "@", sizes("s", &[1, 200]), sizes("s", &[201])),
        ("plugin.features", "[\"distortion\"]", "@", all(&["[\"filter\", \"reverb\"]"]), all(&["[]", "[1]"])),
        ("maker.name", "\"Example Audio\"", "@", sizes("m", &[1, 64]), sizes("m", &[65])),
        ("maker.code", "\"Exmp\"", "@", sizes("E", &[4]), sizes("E", &[3, 5])),
        ("maker.url", "\"https://example.com\"", "@", sizes(url, &[255]), sizes(url, &[256])),
        ("formats.build", "[\"clap\", \"vst3\", \"au\", \"aax\"]", "@", all(&["[\"clap\"]"]), all(&["[]", "[\"clap\", \"clap\"]", "[\"exe\"]"])),
        ("audio.layouts", "[\"mono\", \"stereo\"]", "@", all(&["[\"mono\"]"]), all(&["[]", "[\"mono\", \"mono\"]", "[\"quad\"]"])),
        ("param.name", "name    = \"Drive\"", "name = @", sizes("d", &[1, 32]), sizes("d", &[33])),
        ("param.help", DRIVE_HELP, "@", sizes("h", &[1, 200]), sizes("h", &[201])),
        ("line breaks in param.help", DRIVE_HELP, "@", all(&["\"a\\nb\"", "\"\"\"\na\nb\n\"\"\""]), all(&["\"a\\tb\"", "\"\\n\""])),
        ("param.min (log)", "min     = 500.0", "min = @", all(&["1e-3", "1.2e-38"]), all(&["0", "-1"])),
        ("param.min", "min     = 0.0", "min = @", all(&["-3.4028234e38", "-0.0", "-1.2e-38"]), all(&["-3.4028236e38", "-1.1e-38"])),
        ("param.max", "max     = 24.0", "max = @", all(&["3.4028234e38"]), all(&["3.4028236e38", "0.0"])),
        ("param.default", "default = 6.0", "default = @", all(&["0.0", "24.0"]), all(&["-0.1", "24.1"])),
        ("param.smooth_ms", "default = 6.0", "default = 6.0\nsmooth_ms = @", all(&["0", "1000"]), all(&["-1", "1000.1"])),
        ("param.k", "default = 6.0", "default = 6.0\ncurve = \"skew\"\nk = @", all(&["1.2e-38", "3.4e38"]), all(&["0", "1.1e-38", "3.5e38"])),
        ("param.unit", "\"dB\"", "@", sizes("d", &[1, 16]), sizes("d", &[17])),
        ("param.min_label", "default = 6.0", "default = 6.0\nmin_label = @", sizes("m", &[1, 32]), sizes("m", &[33])),
        ("param.max_label", "default = 6.0", "default = 6.0\nmax_label = @", sizes("m", &[1, 32]), sizes("m", &[33])),
        ("param.short", "default = 6.0", "default = 6.0\nshort = @", all(&["[\"Drv\", \"Dr\"]", "[\"D\"]"]), all(&["[]", "[\"Dr\", \"Drv\"]", &long_short])),
        ("number of param.steps", "[\"Soft\", \"Hard\"]\ndefault = \"Soft\"", "@", vec![steps(2), steps(128)], vec![steps(1), steps(129)]),
        ("names of param.steps", "\"Hard\"", "@", sizes("H", &[1, 32]), sizes("H", &[33])),
        ("param.look", "\"waveform\"", "@", all(&["\"chase\"", "\"gather\"", "\"dent\""]), all(&["\"Waveform\"", "\"\"", "1"])),
        ("page.name", "\"Main\"", "@", sizes("M", &[1, 32]), sizes("M", &[33])),
        ("page.params", PARAMS, "params = @", all(&["[\"drive\"]"]), all(&["[]", "[\"drive\", \"drive\"]"])),
        ("number of page.params", "[ui]", "@", vec![page(1), page(8)], vec![page(9)]),
        ("readout.name", "[ui]", "[[readout]]\nid = \"gr\"\nname = @\n[ui]", sizes("G", &[1, 32]), sizes("G", &[33])),
        ("readout.unit", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"G\"\nunit = @\n[ui]", sizes("d", &[1, 16]), sizes("d", &[17])),
        ("action.name", "[ui]", "[[action]]\nid = \"a\"\nhelp = \"h\"\nname = @\n[ui]", sizes("L", &[1, 32]), sizes("L", &[33])),
        ("temper.allow.reason", "[ui]", "[[temper.allow]]\ncheck = \"S01\"\nvalue = -100\nreason = @\n[ui]", sizes("r", &[1, 200]), sizes("r", &[201])),
        ("ui.size", "[560, 320]", "@", all(&["[200, 4000]"]), all(&["[199, 320]", "[560, 4001]", "[560, 320, 1]", "[\"560\", 320]"])),
        ("ui.zoom", "[560, 320]", "[560, 320]\nzoom = @", all(&["[50, 1000]", "[100, 100]"]), all(&["[49, 100]", "[100, 1001]", "[100]", "[200, 75]", "[110, 200]", "[50, 90]"])),
    ];
    let scene = Scene::new();
    let check = |name: &str, text: String, good: bool| {
        scene.put("volund.toml", text);
        let _ = std::fs::remove_file(scene.path("volund.lock"));
        let said = scene.run(&["check", "--quiet"]);
        assert_eq!(said.code != Some(2), good, "{name}\n{}\n{}", scene.text("volund.toml"), said.err);
    };
    for (name, old, new, good, bad) in cases {
        for (values, is_good) in [(good, true), (bad, false)] {
            for value in values {
                check(name, changed(old, &new.replace('@', &value)), is_good);
            }
        }
    }
    for (length, good) in [(1, true), (64, true), (65, false)] {
        check("param.id", example().replace("\"drive\"", &quoted("d", length)), good); // the page points to it too
    }
}

#[test]
fn every_problem_at_once() {
    let text = changed("\"0.1.0\"", "\"1\"");
    let text = replaced(&replaced(&text, "min     = 0.0", "min = 30"), "\"Exmp\"", "\"no\"");
    let data = Scene::with(&replaced(&text, "\"drive\", \"tone\"", "\"a\", \"b\"")).json(&["check"], 2);
    assert_eq!((errors(&data).len(), summary(&data)), (5, "5 error(s) in volund.toml"));
    assert!(data.at("problems").list().iter().map(line_of).is_sorted());
}

#[test]
fn what_must_be_written() {
    let top = "plugin.id plugin.name plugin.version plugin.summary plugin.features maker.name maker.code";
    let more = "param.id param.name param.help param.min param.max param.default page.name page.params readout.id readout.name \
                action.id action.name action.help saved.id temper.allow.check temper.allow.value temper.allow.reason";
    for (text, items) in [("", top.to_string()), ("[[param]]\n[[page]]\n[[readout]]\n[[action]]\n[[saved]]\n[[temper.allow]]\n", format!("{top} {more}"))] {
        let data = Scene::with(text).json(&["check"], 2);
        let mut said: Vec<_> = errors(&data).into_iter().map(|problem| crate::text(problem, "title").to_string()).collect();
        let mut wanted: Vec<_> = items.split_whitespace().map(|item| format!("{item} is missing")).collect();
        said.sort();
        wanted.sort();
        assert_eq!(said, wanted);
    }
}

/// An item that is not written points to its table
#[test]
fn a_missing_item() {
    let text = changed("default = 12000.0\n", "");
    let data = Scene::with(&text).json(&["check"], 2);
    assert_eq!(text.lines().nth(line_of(errors(&data)[0])), Some("id      = \"tone\"")); // the line after [[param]]
}

#[test]
fn a_long_value_is_shortened() {
    let data = Scene::with(&changed("\"First Blade\"", &format!("\"{}\"", "長".repeat(5000)))).json(&["check"], 2);
    assert_eq!(text(errors(&data)[0], "found"), format!("\"{}...", "長".repeat(76)));
}

#[test]
fn too_many_params() {
    let text = example().split("[[param]]").next().unwrap().to_string() + &(0..1025).map(param).collect::<String>();
    let data = Scene::with(&text).json(&["check"], 2);
    let problem = only(&data);
    assert_eq!((crate::text(problem, "code"), crate::text(problem, "found")), ("C01", "1025"));
    assert_eq!(text.lines().nth(line_of(problem)), Some("id = \"p1024\""));
}

/// A wrong character encoding, nesting that is too deep, BOM and CRLF
#[test]
fn odd_files() {
    let deep = [b"x = ".to_vec(), vec![b'['; 100_000]].concat();
    let cases = [
        (b"a = 1\nb = 2\nc = '\xff'\n".to_vec(), 3),
        (deep, 1),
        ([b"x = ".to_vec(), vec![b'1'; 5000]].concat(), 1),
        (b"\xef\xbb\xbf[plugin]\r\nid = 1\r\n".to_vec(), 2),
    ];
    let scene = Scene::new();
    for (content, line) in cases {
        scene.put("volund.toml", &content);
        let data = scene.json(&["check"], 2);
        assert!(data.at("problems").list().iter().any(|problem| line_of(problem) == line), "{line}\n{}", data.pretty());
    }
}

/// Every mistake in how TOML is written comes with a cause in Japanese
#[test]
fn broken_toml() {
    let broken = "a = NaN|a|= 1|[a.]|a b|a = 6dB|a = 1\na = 2|a = {b = 1, b = 2}|[a]\n[a]|[a]\nb.c = 1\n[a.b]|[a.b]\n[a]\nb.c = 1\
        |a = {b = 1}\na.c = 1|a = []\n[[a]]|[a|[[a]|a = [1|a = {b = 1|a = \"x|a = \"x\nb = 1|a = 'x|a = 'x\nb = 'y'|a = '''x|a = \"\"\"x\
        |a = \"\u{1}\"|a = '\u{1}'|# \u{1}|a = \"\\m\"|a = \"\\Users\"|a = \"\\ud800\"";
    let scene = Scene::new();
    for text in broken.split('|') {
        scene.put("volund.toml", text);
        let data = scene.json(&["check", "--lang", "ja"], 2);
        assert!(has_japanese(crate::text(only(&data), "why")) && line_of(only(&data)) > 0, "{text}\n{}", data.pretty());
        assert!(!has_japanese(crate::text(only(&scene.json(&["check"], 2)), "why")), "{text}");
    }
}

/// Writing items that do not work yet still passes. It says that they do not work
#[test]
fn items_to_come() {
    let text = changed("sidechain = false", "sidechain = true\nmidi_in = true\nlive = \"bypass\"\nreplay = true");
    let text = replaced(&text, "unit    = \"dB\"", "unit = \"dB\"\nshort = [\"Drive\", \"Drv\"]")
        + "engine = \"light\"\n[[readout]]\nid = \"gr\"\nname = \"GR\"\nkind = \"gain-reduction\"\n[[action]]\nid = \"learn\"\nname = \"Learn\"\nhelp = \"聴く\"\n\
           [[saved]]\nid = \"profile\"\ncount = 64\n[ai]\nconnect = true\n[sign]\na = 1\n[ship]\n[license]\n";
    let data = Scene::with(&text).json(&["check"], 0);
    let mut said: Vec<_> = texts(data.at("problems").list(), "title").into_iter().map(|title| title.split(' ').next().unwrap()).collect();
    said.sort_unstable();
    assert_eq!(said, ["ai.connect", "audio.live", "license", "param.short", "ship", "sign", "ui.engine"]);

    let off = replaced(example().split("[ui]").next().unwrap(), "sidechain = false", "midi_in = false\nreplay = false") + "[ai]\nconnect = false\n";
    assert_eq!(Scene::with(&off).json(&["check"], 0).at("problems").list(), []);
}

/// The sample used above is correct as it is
#[test]
fn the_sample_is_right() {
    let data = Scene::with(example()).json(&["check"], 0);
    assert_eq!(data.at("problems").list(), []);
    assert!(example().contains(PARAMS) && example().contains(&*DRIVE_LINE));
}
