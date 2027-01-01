//! The record of numbers (docs/spec.md, chapter 4)

use super::scene::{SPEC, Scene, between, changed, example, replaced};
use super::{errors, read};
use crate::lock::{FILE, Lock, code, update};
use crate::text::pick;
use crate::report::{FAILED, Problem, Report, Stop};
use std::fs;

const PAN: &str = "[[param]]\nid = \"pan\"\nname = \"Pan\"\nhelp = \"左右\"\nmin = -1\nmax = 1\ndefault = 0\n";
const FIRST: &str = "volund.bypass 1, volund.mix 2, volund.output 3, drive 4, tone 5, shape 6";

fn width() -> String {
    PAN.replace("\"pan\"", "\"width\"")
}
/// The sample with new put in before start
fn before(start: &str, new: &str) -> String {
    changed(start, &format!("{new}{start}"))
}
fn wide(text: &str) -> String {
    replaced(text, "max     = 24.0", "max = 36.0")
}
fn numbers(lock: &Lock) -> String {
    let mut all: Vec<_> = lock.numbers.iter().map(|(id, n)| (*n, id)).collect();
    all.sort();
    all.iter().map(|(n, id)| format!("{id} {n}")).collect::<Vec<_>>().join(", ")
}
/// What was reported as C03. Warnings are included
fn told(report: &Report) -> Vec<&Problem> {
    report.problems.iter().filter(|problem| problem.code == "C03").collect()
}
fn found(problem: &Problem) -> &str {
    problem.found.as_deref().unwrap_or_default()
}
fn expected(problem: &Problem) -> &str {
    problem.expected.as_deref().unwrap_or_default()
}
fn fix(problem: &Problem) -> &str {
    problem.fix.as_deref().unwrap_or_default()
}

struct Case {
    scene: Scene,
    git: bool,
}

impl Case {
    fn new(git: bool) -> Case {
        let scene = Scene::with(example());
        if git {
            scene.git(&["init", "-q"]);
        }
        Case { scene, git }
    }
    /// Gives numbers with the present volund.toml
    fn again(&self, force: bool) -> (Option<Lock>, Report) {
        let (project, mut report) = read(&self.scene);
        let project = project.unwrap_or_else(|| panic!("{}", report.lines().join("\n")));
        match update(&project, &mut report, force) {
            Ok(lock) => (Some(lock), report),
            Err(Stop(code)) => {
                assert_eq!(code, FAILED);
                (None, report)
            }
        }
    }
    fn update(&self, text: &str, force: bool) -> (Option<Lock>, Report) {
        self.scene.put("volund.toml", text);
        self.again(force)
    }
    /// The numbers of text, which should pass without even a warning. Inside git, it also commits
    fn numbers(&self, text: &str) -> String {
        let (lock, report) = self.update(text, false);
        assert!(told(&report).is_empty(), "{}", report.lines().join("\n"));
        self.commit();
        numbers(&lock.unwrap())
    }
    fn commit(&self) {
        if self.git {
            self.scene.commit();
        }
    }
    /// The only reason given for text, which should be refused with volund.lock unchanged
    fn refused(&self, text: &str) -> Problem {
        let before = self.record();
        let (_, mut report) = self.update(text, false);
        assert_eq!(self.record(), before);
        report.problems.retain(|problem| !problem.warning);
        let problem = report.problems.pop().unwrap();
        assert!(report.problems.is_empty() && problem.code == "C03");
        problem
    }
    fn record(&self) -> String {
        self.scene.text(FILE)
    }
    fn write(&self, text: &str) {
        self.scene.put(FILE, text);
    }
}

/// Tries the same thing outside git and inside it
fn both(test: impl Fn(&Case)) {
    [false, true].into_iter().for_each(|git| test(&Case::new(git)));
}

/// If the formula changes, the numbers of released products change. The values here must not be changed
#[test]
fn the_formula() {
    let case = Case::new(false);
    let (lock, _) = case.update(&changed("First Blade", "Another").replace("Exmp", "Othr"), false);
    let lock = lock.unwrap();
    assert_eq!(["vst3", "au_type", "au_subtype", "aax_product"].map(|name| lock.id(name)), ["cd507416f60c5c9aa331e47f59419a98", "aufx", "McAJ", "McAJ"]);
    assert!(case.record().contains("mono   = \"Wzs3\"\nstereo = \"P4qo\"\n"), "{}", case.record());

    // an id for which mono and stereo come out the same when computed (there were 2 in 18 million)
    let case = Case::new(false);
    case.numbers(&changed("com.example.first-blade", "com.example.p2941925"));
    assert!(case.record().contains("mono   = \"WHQk\"\nstereo = \"Iis4\"\n"), "{}", case.record());

    let mut codes: Vec<_> = (0..2000).map(|i| code(&format!("com.example.p{i}"))).collect();
    for code in &codes {
        assert!(code.len() == 4 && code.starts_with(|c: char| c.is_ascii_uppercase()) && code.bytes().all(|b| b.is_ascii_alphanumeric()), "{code}");
    }
    codes.sort();
    codes.dedup();
    assert!(codes.len() > 1995);
}

#[test]
fn numbers_never_move() {
    both(|case| {
        assert_eq!(case.numbers(example()), FIRST);
        let first = case.record();
        let added = replaced(&before("[[param]]\nid      = \"drive\"", PAN), "mix    = true", "mix = true\ndelta = true");
        assert_eq!(case.numbers(&added), format!("{FIRST}, volund.delta 7, pan 8"));

        let tone = example()[example().find("[[param]]\nid      = \"tone\"").unwrap()..].split_inclusive("\n\n").next().unwrap();
        let without = changed(tone, "");
        assert_eq!(case.numbers(&replaced(&without, "[[page]]", &format!("{tone}[[page]]"))), FIRST); // a new order

        let gone = replaced(&without, "params = [\"drive\", \"tone\"", "params = [\"drive\"");
        assert_eq!(case.numbers(&gone), "volund.bypass 1, volund.mix 2, volund.output 3, drive 4, shape 6");
        let record = case.record();
        let retired: Vec<_> = record.split("[[param]]").filter(|entry| entry.contains("retired = true")).collect();
        assert_eq!(retired.len(), 3, "{record}"); // tone, pan and volund.delta

        assert_eq!(case.numbers(example()), FIRST);
        assert_eq!(case.numbers(&before("[[page]]", &width())), format!("{FIRST}, width 9")); // the number of a removed knob is not used
        assert_ne!(case.record(), first);
    });
}

#[test]
fn a_second_run_writes_nothing() {
    both(|case| {
        case.numbers(example());
        let made = case.record();
        for text in [made.clone(), made.replace('\n', "\r\n")] {
            case.write(&text); // git on Windows changes the line ends when it checks files out
            let date = || fs::metadata(case.scene.path(FILE)).unwrap().modified().unwrap();
            let before = date();
            case.numbers(example());
            assert_eq!(date(), before);
        }
        let names: Vec<_> = case.scene.files("").into_iter().filter(|name| !name.starts_with(".git/")).collect();
        assert_eq!(names, ["volund.lock", "volund.toml"]); // no temporary file is left
    });
}

#[test]
fn changes_of_meaning() {
    both(|case| {
        case.numbers(example());
        for (old, new, seen) in [
            ("max     = 24.0", "max = 36.0", "max = 36.0"),
            ("min     = 0.0", "min = -6", "min = -6.0"),
            ("curve   = \"log\"", "", "curve = \"lin\""),
            ("default = 6.0", "default = 6.0\ncurve = \"skew\"\nk = 2", "curve = \"skew\", k = 2.0"),
            ("[\"Soft\", \"Hard\"]", "[\"Hard\", \"Soft\"]", "Soft is number 2"),
            ("[\"Soft\", \"Hard\"]", "[\"Soft\", \"Middle\", \"Hard\"]", "Hard is number 3"),
            ("steps   = [\"Soft\", \"Hard\"]\ndefault = \"Soft\"\nlook    = \"waveform\"", "min = 0\nmax = 1\ndefault = 0", "kind = \"range\""),
        ] {
            let text = changed(old, new);
            let problem = case.refused(&text);
            assert!(found(&problem).contains(seen), "{}", found(&problem));
            assert!(text.lines().nth(problem.line.unwrap() - 1).unwrap().starts_with("id "));
            assert!(fix(&problem).contains("a person must run volund check --break"));
            assert_eq!(fix(&problem).contains("delete volund.lock"), !case.git); // suggested only outside git
        }
        assert_eq!(expected(&case.refused(&changed("[\"Soft\", \"Hard\"]", "[\"Hard\", \"Soft\"]"))), "Soft is number 1");
    });
}

/// The numbers of [[saved]] are found by their id, and only if there are as many as before
#[test]
fn rows_that_are_saved() {
    let row = |id: &str, count: usize| format!("\n[[saved]]\nid = \"{id}\"\ncount = {count}\n");
    let with = |rows: &[String]| format!("{}{}", example(), rows.concat());
    for git in [true, false] {
        let case = Case::new(git);
        case.numbers(&with(&[row("profile", 64), row("times", 1)]));
        let text = case.scene.text(FILE);
        assert!(text.ends_with("\n[[saved]]\nid    = \"profile\"\ncount = 64\n\n[[saved]]\nid    = \"times\"\ncount = 1\n"), "{text}");

        let problem = case.refused(&with(&[row("profile", 128), row("times", 1)]));
        assert_eq!((found(&problem), expected(&problem)), ("count = 128", "count = 64"));
        assert!(problem.line.is_some() && fix(&problem).contains(pick("新しい id", "new id")), "{}", fix(&problem));

        // one that is gone stays on record, so that its name does not come back with another meaning
        case.numbers(&with(&[row("times", 1), row("more", 2)]));
        assert!(case.scene.text(FILE).contains("id    = \"profile\"\ncount = 64\nretired = true\n"));
        case.refused(&with(&[row("profile", 65)]));
        case.numbers(&with(&[row("profile", 64), row("times", 1), row("more", 2)]));
        assert!(!case.scene.text(FILE).contains("retired"));

        // a person can accept it
        let (lock, report) = case.update(&with(&[row("profile", 128), row("times", 1), row("more", 2)]), true);
        assert!(lock.is_some() && errors(&report).is_empty() && case.scene.text(FILE).contains("count = 128"));
    }
}

/// Both sides of a merge have a row with the same id, or one side has a row that the other never had
#[test]
fn rows_in_a_merge() {
    let row = |count: usize| format!("{}\n[[saved]]\nid = \"profile\"\ncount = {count}\n", example());
    let case = Case::new(true);
    let git = |words: &[&str]| case.scene.git(words);
    case.numbers(example());
    git(&["branch", "-M", "main"]);
    git(&["checkout", "-q", "-b", "other"]);
    case.numbers(&row(128));
    git(&["checkout", "-q", "-b", "third", "main"]);
    case.numbers(&before("[[page]]", PAN));
    git(&["checkout", "-q", "main"]);
    case.numbers(&row(64)); // this is the one that was released
    git(&["checkout", "-q", "-f", "other"]);
    assert!(case.scene.try_git(&["merge", "-q", "main"]).is_err());
    git(&["checkout", "--theirs", FILE]);
    for _ in 0..2 {
        let (_, report) = case.update(&row(64), false);
        assert!(errors(&report).is_empty(), "{}", report.lines().join("\n"));
    }
    assert!(case.record().contains("count = 64\n"));
    git(&["reset", "-q", "--hard"]);

    // the knobs decide before the rows, also when a person has changed the count since. Here both branches gave the same number to another knob
    git(&["checkout", "-q", "-b", "fifth", "third~1"]);
    case.numbers(&before("[[page]]", &width()));
    git(&["checkout", "-q", "-b", "fourth", "third"]);
    case.numbers(&format!("{}\n[[saved]]\nid = \"profile\"\ncount = 64\n", before("[[page]]", PAN)));
    git(&["checkout", "-q", "-f", "fifth"]);
    assert!(case.scene.try_git(&["merge", "-q", "fourth"]).is_err());
    git(&["checkout", "--theirs", FILE]);
    let both = before("[[page]]", &format!("{PAN}\n{}", width()));
    let number = |case: &Case| case.record().split("[[param]]").find(|one| one.contains("\"pan\"")).unwrap().lines().find(|line| line.starts_with("n ")).unwrap().to_string();
    let before_it = number(&case);
    for force in [true, true, false] {
        case.update(&format!("{both}\n[[saved]]\nid = \"profile\"\ncount = 128\n"), force);
        assert_eq!(number(&case), before_it);
    }
    git(&["reset", "-q", "--hard"]);

    // released, and then removed
    git(&["checkout", "-q", "-f", "main"]);
    case.numbers(example());
    assert!(case.record().contains("retired = true"));
    git(&["checkout", "-q", "-f", "third"]);
    let _ = case.scene.try_git(&["merge", "-q", "--no-commit", "--no-ff", "main"]);
    let (_, report) = case.update(&before("[[page]]", PAN), false);
    if !errors(&report).is_empty() {
        git(&["checkout", "--ours", FILE]);
        case.again(false);
    }
    assert!(case.record().contains("id    = \"profile\"\ncount = 64\nretired = true\n"), "{}", case.record());
}

/// Before the commit everything is free, and nothing is left behind
#[test]
fn rows_are_free_until_committed() {
    let case = Case::new(true);
    case.numbers(example());
    for (id, count) in [("profile", 64), ("profile", 32), ("other", 8)] {
        let (lock, report) = case.update(&format!("{}\n[[saved]]\nid = \"{id}\"\ncount = {count}\n", example()), false);
        assert!(lock.is_some() && report.problems.is_empty());
        assert_eq!(case.scene.text(FILE).matches("[[saved]]").count(), 1);
        assert!(case.scene.text(FILE).ends_with(&format!("id    = \"{id}\"\ncount = {count}\n")));
    }
}

#[test]
fn steps_may_grow_and_be_renamed() {
    both(|case| {
        case.numbers(example());
        case.numbers(&replaced(&changed("[\"Soft\", \"Hard\"]", "[\"Smooth\", \"Hard\", \"Fold\"]"), "default = \"Soft\"", "default = \"Smooth\""));
        assert!(found(&case.refused(example())).contains("count")); // having fewer is not allowed
    });
}

#[test]
fn a_returning_param_keeps_its_meaning() {
    both(|case| {
        case.numbers(&before("[[page]]", PAN));
        case.numbers(example());
        case.refused(&before("[[page]]", &PAN.replace("max = 1", "max = 2")));
    });
}

#[test]
fn another_product() {
    both(|case| {
        case.numbers(example());
        let problem = case.refused(&changed("com.example.first-blade", "com.example.second-blade"));
        assert_eq!((found(&problem), expected(&problem)), ("com.example.second-blade", "com.example.first-blade"));
        assert!(fix(&problem).contains("a person must run volund check --break"));
    });
}

/// AU and AAX tell products apart by the pair of the maker's code and the product's code
#[test]
fn another_maker() {
    both(|case| {
        case.numbers(example());
        let text = changed("\"Exmp\"", "\"Othr\"");
        let problem = case.refused(&text);
        assert_eq!((problem.file.as_deref(), found(&problem), expected(&problem)), (Some("volund.toml"), "Othr", "Exmp"));
        let (_, report) = case.update(&text, true);
        assert!(told(&report).len() == 1 && told(&report)[0].warning);
        case.commit();
        case.numbers(&text);
    });
}

/// The example in chapter 4 (the older form, without the names of the steps and without plugin) can be read too. The numbers and IDs written in it are used
#[test]
fn the_older_form() {
    both(|case| {
        case.write(&format!("format = 1{}", between(SPEC, "```toml\nformat = 1", "```")));
        let (lock, report) = case.update(example(), false);
        assert!(errors(&report).is_empty());
        let lock = lock.unwrap();
        assert_eq!((lock.id("vst3"), lock.id("au_subtype")), ("8f1c2ad09b7e4c55a3d0e6b1f4720c9e", "FiBl"));
        assert!(case.record().contains("stereo = \"FiB2\""));
        assert_eq!(numbers(&lock), "volund.bypass 1, drive 4, volund.mix 5, volund.output 6, tone 7, shape 8");
    });
}

#[test]
fn a_broken_file() {
    both(|case| {
        case.numbers(example());
        let good = case.record();
        let swap = |old: &str, new: &str| replaced(&good, old, new);
        let vst3 = good.lines().find(|line| line.starts_with("vst3")).unwrap();
        // the name, the contents, and the text that is in the line it should point to
        let cases = [
            ("wrong syntax", swap("n     = 4", "n = "), "n = "),
            ("a conflict", swap("n     = 6", "<<<<<<< HEAD\nn     = 6\n=======\nn = 7\n>>>>>>> other"), "<<<<<<<"),
            ("the same number", swap("n     = 6", "n     = 5"), "n     = 5"),
            ("the same id", swap("id    = \"shape\"", "id    = \"tone\""), "n     = 6"),
            ("number 0", swap("n     = 4", "n     = 0"), "n     = 0"),
            ("a number that is too large", swap("n     = 6", "n     = 2147483648"), "2147483648"),
            ("no number", swap("n     = 4\n", ""), "[[param]]"),
            ("no id", swap("id    = \"drive\"\n", ""), "[[param]]"),
            ("no kind", swap("kind  = \"range\"\n", ""), "[[param]]"),
            ("a range that is not a number", swap("max   = 24.0", "max   = \"24\""), "max   = \"24\""),
            ("a newer format", swap("format = 1", "format = 2"), "format = 2"),
            ("no range", swap("max   = 24.0\ncurve", "curve"), "[[param]]"),
            ("a short ID", swap(vst3, "vst3 = \"12\""), "vst3"),
            ("empty", String::new(), ""),
        ];
        for (name, text, line) in cases {
            case.write(&text);
            let (lock, report) = case.again(false);
            let [problem] = errors(&report)[..] else { panic!("{name}\n{}", report.lines().join("\n")) };
            assert!(lock.is_none() && problem.code == "C03" && problem.fix.is_some(), "{name}");
            let told = text.lines().nth(problem.line.unwrap() - 1).unwrap_or_default();
            assert!(told.contains(line), "{name}: {told}");
            assert!(!text.is_empty() || problem.found.is_none());
            assert_eq!(case.record(), text); // a person repairs it
        }
        case.write("format = 2\n");
        assert!(fix(&case.refused(example())).contains("update volund"));
    });
}

#[test]
fn missing_ids_are_filled() {
    both(|case| {
        case.numbers(example());
        let good = case.record();
        let ids = &good[good.find("[ids]").unwrap()..good.find("[[param]]").unwrap()];
        for line in ids.split_inclusive('\n').filter(|line| line.contains(" = ")).chain([ids]) {
            case.write(&good.replacen(line, "", 1));
            let (_, report) = case.update(example(), false);
            assert!(errors(&report).is_empty(), "{line}");
            assert_eq!(case.record(), good);
        }
    });
}

/// If it is a link, the link stays and the file it points to is written
#[cfg(unix)]
#[test]
fn a_linked_file() {
    both(|case| {
        fs::create_dir(case.scene.path("記録")).unwrap();
        std::os::unix::fs::symlink("記録/a.lock", case.scene.path(FILE)).unwrap();
        case.numbers(example());
        assert!(case.scene.path(FILE).is_symlink());
        assert_eq!(case.scene.files("記録"), ["a.lock"]);
    });
}

#[test]
fn a_folder_instead_of_the_file() {
    let case = Case::new(false);
    fs::create_dir(case.scene.path(FILE)).unwrap();
    let (lock, report) = case.update(example(), false);
    assert!(lock.is_none());
    assert_eq!(errors(&report)[0].title, "cannot read volund.lock");
}

#[test]
fn accepted_by_a_person() {
    both(|case| {
        case.numbers(example());
        let text = wide(&changed("com.example.first-blade", "com.example.second-blade"));
        let (lock, report) = case.update(&text, true);
        assert_eq!(told(&report).iter().map(|problem| problem.warning).collect::<Vec<_>>(), [true, true]);
        assert_ne!(lock.unwrap().id("vst3"), "cd507416f60c5c9aa331e47f59419a98");
        case.commit();
        assert_eq!(case.numbers(&text), FIRST);
    });
}

// ---- Inside git, the committed record is protected ----

#[test]
fn free_before_the_first_commit() {
    let case = Case::new(true);
    case.update(example(), false);
    let text = wide(&changed("com.example.first-blade", "com.example.second-blade")).replace("Exmp", "Othr");
    let (lock, report) = case.update(&text, false);
    assert!(errors(&report).is_empty());
    let lock = lock.unwrap();
    assert_eq!(numbers(&lock), FIRST);
    assert_ne!(lock.id("vst3"), "cd507416f60c5c9aa331e47f59419a98");
}

#[test]
fn a_new_param_is_free_until_committed() {
    let case = Case::new(true);
    case.numbers(example());
    case.update(&before("[[page]]", PAN), false);
    let (_, report) = case.update(&before("[[page]]", &PAN.replace("max = 1", "max = 2")), false);
    assert!(errors(&report).is_empty());
}

#[test]
fn a_deleted_record_comes_back() {
    let case = Case::new(true);
    case.numbers(example());
    let before = case.record();
    fs::remove_file(case.scene.path(FILE)).unwrap();
    case.again(false);
    assert_eq!(case.record(), before);
}

/// Even if the record is edited by hand, the numbers go back to the committed ones
#[test]
fn an_edited_record() {
    let case = Case::new(true);
    case.numbers(example());
    let good = case.record();
    for text in [
        replaced(&good, "n     = 6", "n     = 9"),
        good[..good.rfind("[[param]]").unwrap()].to_string(),
        replaced(&good, "\"cd507416f60c5c9aa331e47f59419a98\"", &format!("\"{}\"", "0".repeat(32))),
        replaced(&good, "mono   = \"Wzs3\"", "mono   = \"Mono\""),
        replaced(&good, "\"Exmp\"", "\"Othr\""),
    ] {
        case.write(&text);
        let (lock, report) = case.again(false);
        assert_eq!(numbers(&lock.unwrap()), FIRST);
        let [problem] = told(&report)[..] else { panic!("{}", report.lines().join("\n")) };
        assert!(problem.title.contains("the committed numbers were restored"));
        assert_eq!(case.record(), good);
    }
}

/// Editing the record to match volund.toml does not get it through either
#[test]
fn a_record_edited_to_match() {
    let case = Case::new(true);
    case.numbers(example());
    let good = case.record();
    case.write(&replaced(&good, "min   = 0.0\nmax   = 24.0", "min   = 0.0\nmax   = 36.0"));
    let problem = case.refused(&wide(example()));
    assert_eq!((found(&problem), expected(&problem)), ("max = 36.0", "max = 24.0"));
    assert!(fix(&problem).contains("If a person accepted it with volund check --break, commit it"));
    for (old, new) in [("com.example.first-blade", "com.example.second-blade"), ("Exmp", "Othr")] {
        case.write(&good.replace(old, new));
        let problem = case.refused(&example().replace(old, new));
        assert_eq!(expected(&problem), old);
        assert!(fix(&problem).contains("If a person accepted it with volund check --break, commit it"));
    }
}

/// If a commit that was brought in clashes with numbers here that are not committed yet, the ones here are given new numbers
#[test]
fn a_number_taken_by_the_commit() {
    let case = Case::new(true);
    case.numbers(example());
    case.update(&before("[[page]]", PAN), false);
    let mine = case.record();
    case.scene.git(&["checkout", "-q", "."]);
    case.numbers(&before("[ui]", &width()));
    case.write(&mine);
    let (lock, report) = case.update(&replaced(&before("[[page]]", PAN), "[ui]", &format!("{}[ui]", width())), false);
    assert!(errors(&report).is_empty());
    assert_eq!(numbers(&lock.unwrap()), format!("{FIRST}, width 7, pan 8"));
}

/// If a broken record was committed, the record here is the one that is protected
#[test]
fn a_broken_commit() {
    let case = Case::new(true);
    case.numbers(example());
    let good = case.record();
    case.write("<<<<<<< HEAD\n");
    case.commit();
    case.write(&good);
    case.refused(&wide(example()));
}

/// Even if 2 branches add different parameters, following the advice keeps the numbers of the published main as they are
#[test]
fn a_merge() {
    let case = Case::new(true);
    let git = |words: &[&str]| case.scene.git(words);
    let text = replaced(&before("[[page]]", PAN), "[ui]", &format!("{}[ui]", width()));
    case.numbers(example());
    git(&["branch", "-M", "main"]);
    git(&["checkout", "-q", "-b", "other"]);
    case.numbers(&before("[[page]]", PAN));
    git(&["checkout", "-q", "main"]);
    case.numbers(&before("[ui]", &width()));
    for (here, incoming, side) in [("main", "other", "--ours"), ("other", "main", "--theirs")] {
        git(&["checkout", "-q", "-f", here]);
        assert!(case.scene.try_git(&["merge", "-q", incoming]).is_err());
        let (_, report) = case.update(&text, false);
        assert!(fix(errors(&report)[0]).contains(side));
        git(&["checkout", side, FILE]);
        for _ in 0..2 {
            let (lock, report) = case.again(false); // the same however many times it runs before the commit
            assert!(told(&report).is_empty());
            assert_eq!(numbers(&lock.unwrap()), format!("{FIRST}, width 7, pan 8"));
        }
        git(&["reset", "-q", "--hard"]); // merge --abort sometimes refuses if a file was written again after the merge, even with the same contents
    }
}

/// Songs save the place of an output, so what is recorded stays at the front
#[test]
fn the_order_of_outputs() {
    let synth = |ids: &[&str]| {
        super::synth::synth("drum") + &ids.iter().map(|id| format!("\n[[output]]\nid = \"{id}\"\nname = \"{id}\"\n")).collect::<String>()
    };
    both(|case| {
        case.numbers(&synth(&["snare", "hat"]));
        let text = case.scene.text(FILE);
        assert!(text.ends_with("\n[[output]]\nid = \"snare\"\n\n[[output]]\nid = \"hat\"\n"), "{text}");
        for (ids, now) in [(&["hat", "snare"][..], "hat, snare"), (&["tom", "snare", "hat"], "tom, snare, hat"), (&["snare"], "snare"), (&[], pick("なし", "none"))] {
            let (_, report) = case.update(&synth(ids), false);
            let [problem] = told(&report)[..] else { panic!("{}", report.lines().join("\n")) };
            assert_eq!((found(problem), expected(problem), report.errors()), (now, "snare, hat", 1));
            assert_eq!(case.scene.text(FILE), text, "a refused change was written");
        }
        case.numbers(&synth(&["snare", "hat", "tom"]));
        // a person accepts it
        let (lock, report) = case.update(&synth(&["tom", "snare"]), true);
        assert!(lock.is_some() && told(&report).len() == 1 && report.errors() == 0);
        case.commit();
        case.numbers(&synth(&["tom", "snare"]));
    });
}

/// Both branches keep what they have, as long as one of them only adds to the other
#[test]
fn outputs_in_a_merge() {
    let synth = |ids: &[&str]| {
        super::synth::synth("drum") + &ids.iter().map(|id| format!("\n[[output]]\nid = \"{id}\"\nname = \"{id}\"\n")).collect::<String>()
    };
    let case = Case::new(true);
    case.numbers(&synth(&["snare"]));
    case.scene.git(&["checkout", "-q", "-b", "other"]);
    case.numbers(&synth(&["snare", "hat"]));
    case.scene.git(&["checkout", "-q", "-"]);
    case.scene.put("more.txt", "x");
    case.scene.commit();
    case.scene.git(&["merge", "-q", "--no-ff", "--no-commit", "other"]);
    let (_, report) = case.update(&synth(&["snare", "tom", "hat"]), false);
    assert!(report.errors() == 1 && expected(told(&report)[0]) == "snare, hat", "{}", report.lines().join("\n"));
    assert!(told(&case.update(&synth(&["snare", "hat", "tom"]), false).1).is_empty());

    // Each branch added another one. The record that a person kept says which order was released
    let case = Case::new(true);
    case.numbers(&synth(&["snare"]));
    case.scene.git(&["checkout", "-q", "-b", "released"]);
    case.numbers(&synth(&["snare", "hat"]));
    case.scene.git(&["checkout", "-q", "-"]);
    case.numbers(&synth(&["snare", "tom"]));
    for (side, order, other) in [("--theirs", ["snare", "hat", "tom"], ["snare", "tom", "hat"]), ("--ours", ["snare", "tom", "hat"], ["snare", "hat", "tom"])] {
        let _ = case.scene.try_git(&["merge", "-q", "--no-ff", "--no-commit", "released"]);
        case.scene.git(&["checkout", side, "--", "volund.lock"]);
        assert!(told(&case.update(&synth(&order), false).1).is_empty(), "{side}");
        case.scene.git(&["checkout", side, "--", "volund.lock"]);
        assert_eq!(case.update(&synth(&other), false).1.errors(), 1, "{side}");
        case.scene.git(&["merge", "--abort"]);
    }
}
