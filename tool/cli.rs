//! 入口。共通の指定を読み、コマンドを動かし、結果と終了コードを出す（docs/spec.md 13・14 章）

use crate::report::{Done, FAILED, OK, Problem, Report, STOPPED, Stop, USAGE};
use crate::text::{nearest, pick, say, speak_english};
use crate::{VERSION, check, docs, explain, forge, look, new, process, temper};
use std::env;
use std::ffi::{OsStr, OsString};
use std::io::{ErrorKind, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct Command {
    names: &'static [&'static str], // 2 つ目からは別名
    about: (&'static str, &'static str),
    does: Option<Does>, // まだ作っていなければ None
}
/// そのコマンドだけの指定と、仕事
type Does = (fn() -> Vec<Opt>, fn(&Args, &mut Report) -> Done<()>);

const COMMANDS: [Command; 13] = {
    const fn command(names: &'static [&'static str], ja: &'static str, en: &'static str, does: Option<Does>) -> Command {
        Command { names, about: (ja, en), does }
    }
    [
        command(&["new"], "製品のひな形を作る", "create a new product", Some((new::options, new::run))),
        command(&["check"], "設定と番号を確かめる", "check settings and ids", Some((check::options, check::run))),
        command(&["forge", "build"], "ビルドする", "build every format", Some((forge::options, forge::run))),
        command(&["live", "dev"], "DAW を開いたまま差し替えながら開発する", "develop with the DAW open", None),
        command(&["temper", "test"], "検査する", "test the plug-in", Some((temper::options, temper::run))),
        command(&["listen"], "音を測る", "measure the sound", None),
        command(&["look"], "画面を画像にする", "render the window to an image", Some((look::options, look::run))),
        command(&["explain"], "検査の番号の、原因と直し方を出す", "explain a check code", Some((explain::options, explain::run))),
        command(&["docs"], "説明書を、章か言葉で引く", "look things up in the documents", Some((docs::options, docs::run))),
        command(&["mcp"], "AI アプリとつなぐ", "connect to an AI app", None),
        command(&["seal", "sign"], "署名する", "sign and notarize", None),
        command(&["ship", "release"], "配布物を作る", "make the files to hand out", None),
        command(&["doctor"], "足りない道具を調べる", "look for missing tools", None),
    ]
};

// ---- 指定 ----

/// 指定 1 つの決まり
pub struct Opt {
    name: &'static str,    // 「-」で始まらないものは、名前なしで書く。必ず要る
    value: &'static str,   // 値の呼び名。空なら、値のない指定
    choices: &'static [&'static str], // 選べる値。空なら何でも
    many: bool,            // 値を 1 つ以上、並べて書く。名前なしで書くものなら、いくつでも、なくてもよい
    rival: &'static str,   // 一緒に使えない指定
    about: &'static str,
}

impl Opt {
    pub fn flag(name: &'static str, about: &'static str) -> Opt {
        Opt { name, value: "", choices: &[], many: false, rival: "", about }
    }
    pub fn value(name: &'static str, value: &'static str, about: &'static str) -> Opt {
        Opt { value, ..Opt::flag(name, about) }
    }
    pub fn choice(name: &'static str, value: &'static str, choices: &'static [&'static str], about: &'static str) -> Opt {
        Opt { choices, ..Opt::value(name, value, about) }
    }
    pub fn many(self) -> Opt {
        Opt { many: true, ..self }
    }
    pub fn not_with(self, rival: &'static str) -> Opt {
        Opt { rival, ..self }
    }

    fn is_plain(&self) -> bool {
        !self.name.starts_with('-')
    }
    /// 使い方の一覧に出す形
    fn form(&self) -> String {
        let more = if self.many { " ..." } else { "" };
        let short = if self.name == "--help" { "-h, " } else { "" };
        if self.is_plain() && self.many { format!("[{}{more}]", self.name) } else if self.value.is_empty() { format!("{short}{}", self.name) } else { format!("{} {}{more}", self.name, self.value) }
    }
}

fn common() -> Vec<Opt> {
    vec![
        Opt::flag("--help", pick("使い方を出す", "show this help")),
        Opt::flag("--json", pick("結果を JSON で出す", "print the result as JSON")),
        Opt::flag("--quiet", pick("うまくいったときは何も出さない", "print nothing on success")),
        Opt::choice("--lang", "ja|en", &["ja", "en"], pick("表示の言語", "language of the messages")),
        Opt::value("-C", "DIR", pick("先にこのフォルダへ移る", "change to this folder first")),
    ]
}

/// 読み終えた指定
#[derive(Default)]
pub struct Args {
    pub root: PathBuf, // 製品のフォルダ
    found: Vec<(&'static str, OsString)>,
}

impl Args {
    pub fn has(&self, name: &str) -> bool {
        self.value(name).is_some()
    }
    /// 2 回書いてあれば、あとのほう
    pub fn value(&self, name: &str) -> Option<&OsStr> {
        self.found.iter().rfind(|found| found.0 == name).map(|found| found.1.as_os_str())
    }
    pub fn text(&self, name: &str) -> Option<String> {
        self.value(name).map(|value| value.to_string_lossy().into_owned())
    }
    pub fn texts(&self, name: &str) -> Vec<String> {
        self.found.iter().filter(|found| found.0 == name).map(|found| found.1.to_string_lossy().into_owned()).collect()
    }

    /// words を読む。残りを返す。残るのは、名前なしで書いたもの（コマンドの名前）が、決まりより多いとき
    fn read<'w>(&mut self, words: &'w [OsString], opts: &[Opt]) -> Result<&'w [OsString], String> {
        let mut rest = words;
        let mut plain = opts.iter().filter(|opt| opt.is_plain()).peekable();
        let is_name = |word: &OsStr| word.as_encoded_bytes().starts_with(b"-") && word.len() > 1;
        while let Some((word, after)) = rest.split_first() {
            if !is_name(word) {
                let Some(opt) = plain.next_if(|opt| !opt.many).or(plain.peek().copied()) else { break };
                self.found.push((opt.name, word.clone()));
                rest = after;
                continue;
            }
            rest = after;
            let text = word.to_string_lossy();
            let (name, mut joined) = match text.split_once('=') {
                Some((name, value)) => (name, Some(OsString::from(value))),
                None if text == "-h" => ("--help", None),
                None => (&*text, None),
            };
            let Some(opt) = opts.iter().find(|opt| opt.name == name) else {
                return Err(say!("知らない指定がある：{text}", "unknown option: {text}"));
            };
            if opt.value.is_empty() {
                if let Some(value) = joined {
                    return Err(say!("{name} に値は付けられない：{0}", "{name} does not take a value: {0}", value.display()));
                }
                self.found.push((opt.name, OsString::new()));
                continue;
            }
            for i in 0.. {
                let value = joined.take().or_else(|| {
                    let (next, after) = rest.split_first().filter(|(next, _)| !is_name(next))?;
                    rest = after;
                    Some(next.clone())
                });
                let Some(value) = value else {
                    if i == 0 {
                        return Err(say!("{name} に値がない", "{name} needs a value"));
                    }
                    break;
                };
                if !opt.choices.is_empty() && !opt.choices.iter().any(|choice| value == *choice) {
                    let (value, choices) = (value.display(), opt.choices.join(" "));
                    return Err(say!("{name} に {value} は使えない。使えるのは {choices}", "{name} cannot be {value}; use one of {choices}"));
                }
                self.found.push((opt.name, value));
                if !opt.many {
                    break;
                }
            }
        }
        if let Some(opt) = plain.next_if(|opt| !opt.many) {
            return Err(say!("足りない指定がある：{0}", "missing: {0}", opt.name));
        }
        if let Some(opt) = opts.iter().find(|opt| self.has(opt.name) && self.has(opt.rival)) {
            return Err(say!("{0} と {1} は一緒に使えない", "{0} cannot be used together with {1}", opt.name, opt.rival));
        }
        Ok(rest)
    }
}

// ---- 使い方 ----

/// 左の列と、その説明
type Rows = Vec<(String, &'static str)>;

fn rows(opts: &[Opt]) -> Rows {
    opts.iter().map(|opt| (opt.form(), opt.about)).collect()
}

/// 長い説明を、空白の所で折り返す。続きの行は `left` 文字下げる
fn folded(text: &str, left: usize) -> String {
    let (mut lines, mut long) = (String::new(), left);
    for word in text.split(' ') {
        let more = word.chars().count() + 1;
        if long > left && long + more > 100 {
            lines += &format!("\n{:left$}", "");
            long = left;
        } else if long > left {
            lines.push(' ');
        }
        lines += word;
        long += more;
    }
    lines
}

/// 見出しの付いた一覧をいくつか。説明の始まる所をそろえる
fn listed(parts: &[(&str, Rows)]) -> String {
    let width = parts.iter().flat_map(|part| &part.1).map(|row| row.0.len()).max().unwrap_or_default();
    let one = |(title, rows): &(&str, Rows)| {
        let rows = rows.iter().map(|(form, about)| format!("\n  {form:<width$}  {}", folded(about, width + 4)));
        format!("{title}{}", rows.collect::<String>())
    };
    parts.iter().map(one).collect::<Vec<_>>().join("\n\n")
}

fn top_help(opts: &[Opt]) -> String {
    let usage = pick("使い方: volund [共通の指定] <コマンド> [指定]", "usage: volund [common options] <command> [options]");
    let about = pick("オーディオプラグインを作り、検査する。", "Build and test audio plug-ins.");
    let more = pick("コマンドごとの使い方: volund <コマンド> --help\n\nAI は、まずこれを読む:\n  volund docs guide", "for each command: volund <command> --help\n\nAI agents, read this first:\n  volund docs guide --lang en");
    let commands = COMMANDS.iter().map(|command| (command.names[0].to_string(), pick(command.about.0, command.about.1))).collect();
    let lists = listed(&[(pick("コマンド:", "commands:"), commands), (pick("指定:", "options:"), rows(opts))]);
    format!("{usage}\n\n{about}\n\n{lists}\n\n{more}")
}

fn help(command: &Command, opts: &[Opt]) -> String {
    let forms: Vec<_> = opts.iter().map(|opt| if opt.is_plain() { opt.form() } else { format!("[{}]", opt.form()) }).collect();
    let usage = say!("使い方: volund {} {}", "usage: volund {} {}", command.names[0], forms.join(" "));
    let about = pick(command.about.0, command.about.1);
    let lists = listed(&[(pick("指定:", "options:"), rows(opts)), (pick("共通の指定:", "common options:"), rows(&common()))]);
    format!("{usage}\n\n{about}\n\n{lists}")
}

// ---- 動かす ----

fn attempt(words: &[OsString], args: &mut Args, report: &mut Report) -> Done<()> {
    let refuse = |report: &mut Report, title: String, prog: &str| {
        report.stop(USAGE, Problem::new("usage", title).fix(say!("使い方を見る：{prog} --help", "see {prog} --help")))
    };
    let tell = |report: &mut Report, help: String| {
        report.text.clone_from(&help);
        report.extra.push(("help", help.into()));
    };
    let mut opts = common();
    opts.push(Opt::flag("--version", pick("バージョンを出す", "show the version")));
    let rest = match args.read(words, &opts) {
        Ok(rest) => rest,
        Err(title) => return refuse(report, title, "volund"),
    };
    if args.has("--version") {
        report.text = format!("volund {VERSION}");
        return Ok(());
    }
    let Some((name, rest)) = rest.split_first() else {
        tell(report, top_help(&opts));
        return if args.has("--help") { Ok(()) } else { refuse(report, say!("コマンドがない", "no command"), "volund") };
    };
    let name = name.to_string_lossy();
    let Some(command) = COMMANDS.iter().find(|command| command.names.contains(&&*name)) else {
        report.command = name.to_string();
        let names = COMMANDS.iter().flat_map(|command| command.names.iter().copied());
        let fix = nearest(&name, names)
            .map_or_else(|| say!("一覧を見る：volund --help", "see volund --help"), |near| say!("volund {near} の書き間違いなら直す", "did you mean volund {near}?"));
        return report.stop(USAGE, Problem::new("usage", say!("知らないコマンド：{name}", "unknown command: {name}")).fix(fix));
    };
    let prog = format!("volund {}", command.names[0]);
    report.command = command.names[0].to_string();
    let Some((options, run)) = command.does else {
        return report.stop(USAGE, Problem::new("usage", say!("{prog} は、まだ作っていない", "{prog} is not implemented yet")));
    };
    let mut opts = options();
    if args.has("--help") || rest.iter().any(|word| word == "-h" || word == "--help") {
        tell(report, help(command, &opts)); // 足りない指定があっても、使い方は出す
        return Ok(());
    }
    opts.extend(common());
    match args.read(rest, &opts) {
        Ok([]) => {}
        Ok([more, ..]) => return refuse(report, say!("知らない指定がある：{0}", "unexpected argument: {0}", more.display()), &prog),
        Err(title) => return refuse(report, title, &prog),
    }
    let folder = args.value("-C").unwrap_or(OsStr::new("."));
    match env::set_current_dir(folder).and_then(|()| env::current_dir()) {
        Ok(root) => args.root = root,
        Err(e) => {
            let title = say!("フォルダを開けない：{0}", "cannot open the folder {0}", folder.display());
            return report.stop(USAGE, Problem::new("usage", title).why(e.to_string()));
        }
    }
    run(args, report)
}

/// 指定を読む前の誤りも、頼まれた言語で出すため、先に --lang だけを見る
fn is_english(words: &[OsString]) -> bool {
    let after = words.windows(2).filter(|two| two[0] == "--lang").map(|two| (&two[1], "en", "ja"));
    let joined = words.iter().map(|word| (word, "--lang=en", "--lang=ja"));
    after.chain(joined).rfind(|(word, en, ja)| *word == en || *word == ja).is_some_and(|(word, en, _)| word == en)
}

pub fn main(words: &[OsString]) -> ExitCode {
    process::catch_stops();
    speak_english(is_english(words));
    let (mut args, mut report) = (Args::default(), Report::new("volund"));
    report.code = match catch_unwind(AssertUnwindSafe(|| attempt(words, &mut args, &mut report))) {
        Ok(Ok(())) if report.errors() == 0 => OK,
        Ok(Ok(())) => FAILED,
        Ok(Err(Stop(code))) => code,
        Err(panic) => {
            let text = panic.downcast_ref::<String>().map(String::as_str).or(panic.downcast_ref::<&str>().copied()).unwrap_or("?");
            report.problem(Problem::new("internal", say!("volund の中で、思わぬ失敗が起きた：{text}", "volund failed unexpectedly: {text}")));
            report.summary = say!("volund の不具合の可能性がある", "this may be a bug in volund");
            FAILED
        }
    };
    if process::is_stopped() {
        report.code = STOPPED;
        report.summary = say!("途中で止めた", "stopped");
    }
    let json = args.has("--json") || words.iter().any(|word| word == "--json");
    let log = Path::new("build").join("log").join(format!("{}.txt", report.command));
    if let Err(e) = report.show(json, args.has("--quiet"), &log)
        && e.kind() != ErrorKind::BrokenPipe // 「| head」などで、読む側が先に閉じただけなら、何も言わない
    {
        let _ = writeln!(std::io::stderr(), "{}", say!("volund: 結果を書き出せない：{e}", "volund: cannot write the result: {e}"));
        report.code = report.code.max(FAILED);
    }
    ExitCode::from(report.code)
}
