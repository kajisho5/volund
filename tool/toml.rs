//! Reads TOML 1.0. A mistake is returned as a line number and a reason

use crate::value::{Item, Made, Table, Value};

/// The place that could not be read, and the reason (Japanese, English)
#[derive(Debug, PartialEq)]
pub struct Wrong {
    pub line: usize,
    pub why: Why,
}
type Why = (&'static str, &'static str);
type Read<T> = Result<T, Wrong>;

const DEEP: usize = 100; // how deep brackets can be nested

const VALUE: Why = (
    "値の書き方が違う。文字は \"Soft\"、数は 0.5、はいといいえは true と false のように、半角で書く",
    "not a value; write text as \"Soft\", numbers as 0.5, and yes or no as true or false",
);
const MORE: Why = (
    "値のあとに、よけいな文字がある（単位、「,」、1 行に 2 つ目の項目など）",
    "extra characters after the value, such as a unit, a comma or a second item on the line",
);
const PAIR: Why = ("「項目 = 値」の形になっていない", "not in the form item = value");
const NAME: Why = (
    "項目か表の名前の書き方が違う。使えるのは英数字・_・-",
    "not a name for an item or a table; use letters, digits, _ and -",
);
const HEAD: Why = ("表の名前が ] で閉じていない", "the name of the table is not closed with ]");
const TWICE: Why = ("同じ項目か表が 2 回ある", "the same item or table appears twice");
const LIST: Why = ("[ が閉じていないか、「,」が足りない", "a [ is not closed, or a comma is missing");
const BRACE: Why = (
    "{ が閉じていないか、「,」が足りない。{ } は 1 行に書く",
    "a { is not closed, or a comma is missing; write { } on one line",
);
const DOUBLE: Why = ("文字を閉じる \" がない", "a \" that closes the text is missing");
const SINGLE: Why = ("文字を閉じる ' がない", "a ' that closes the text is missing");
const ESCAPE: Why = ("\"\" の中の \\ は、\\\\ と 2 つ書く", "write a \\ inside \"\" as \\\\");
const NOTHING: Why = ("\\u で書いた文字がない", "there is no character with this \\u number");
const CONTROL: Why = ("目に見えない制御文字がある", "there is an invisible control character");
const TOO_DEEP: Why = ("括弧の入れ子が深すぎる", "brackets are nested too deeply");

/// Turn every line break into \n before passing it in
pub fn read(text: &str) -> Read<Table> {
    let mut reader = Reader { rest: text, line: 1 };
    let mut top = Table::new(1, Made::Header);
    let mut here = &mut top;
    loop {
        reader.blanks()?;
        match reader.rest.chars().next() {
            None => return Ok(top),
            Some('[') => here = reader.header(&mut top)?,
            Some(_) => reader.pair(here, 0)?,
        }
        reader.comment()?;
        if !reader.rest.is_empty() && !reader.eat("\n") {
            return reader.wrong(MORE);
        }
    }
}

struct Reader<'a> {
    rest: &'a str,
    line: usize,
}

impl<'a> Reader<'a> {
    fn wrong<T>(&self, why: Why) -> Read<T> {
        Err(Wrong { line: self.line, why })
    }

    // ---- Moving on ----

    fn skip(&mut self, bytes: usize) -> &'a str {
        let (passed, rest) = self.rest.split_at(bytes);
        self.line += passed.matches('\n').count();
        self.rest = rest;
        passed
    }
    /// If it begins with text, moves past it
    fn eat(&mut self, text: &str) -> bool {
        let found = self.rest.starts_with(text);
        if found {
            self.skip(text.len());
        }
        found
    }
    fn take(&mut self, keep: impl Fn(char) -> bool) -> &'a str {
        self.skip(self.rest.find(|c| !keep(c)).unwrap_or(self.rest.len()))
    }
    fn spaces(&mut self) {
        self.take(|c| matches!(c, ' ' | '\t'));
    }
    /// Spaces and a comment, up to the line break
    fn comment(&mut self) -> Read<()> {
        self.spaces();
        if self.rest.starts_with('#') && self.take(|c| c != '\n').contains(unseen) {
            return self.wrong(CONTROL);
        }
        Ok(())
    }
    /// Spaces, comments and line breaks
    fn blanks(&mut self) -> Read<()> {
        self.comment()?;
        while self.eat("\n") {
            self.comment()?;
        }
        Ok(())
    }

    // ---- Items and tables ----

    /// Names joined with ".". Only the last one is returned separately
    fn path(&mut self) -> Read<(Vec<String>, String)> {
        let mut path = Vec::new();
        loop {
            self.spaces();
            let name = match self.rest.chars().next() {
                Some('"' | '\'') => self.text(false)?,
                _ => match self.take(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) {
                    "" => return self.wrong(NAME),
                    name => name.to_string(),
                },
            };
            self.spaces();
            if !self.eat(".") {
                return Ok((path, name));
            }
            path.push(name);
        }
    }

    /// Reads one "name = value" and puts it into table
    fn pair(&mut self, mut table: &mut Table, depth: usize) -> Read<()> {
        let line = self.line;
        let (path, last) = self.path()?;
        if !self.eat("=") {
            return self.wrong(PAIR);
        }
        self.spaces();
        let value = self.value(depth)?;
        for key in path {
            table = match slot(table, key, line, Value::Table(Table::new(line, Made::Dotted))) {
                Value::Table(inner) if matches!(inner.made, Made::Dotted | Made::Implied) => {
                    inner.made = Made::Dotted;
                    inner
                }
                _ => return Err(Wrong { line, why: TWICE }),
            };
        }
        if table.has(&last) {
            return Err(Wrong { line, why: TWICE });
        }
        table.items.push(Item { key: last, line, value });
        Ok(())
    }

    /// [a.b] or [[a.b]]. Returns the table that takes the items after it
    fn header<'t>(&mut self, top: &'t mut Table) -> Read<&'t mut Table> {
        let line = self.line;
        self.skip(1);
        let many = self.eat("[");
        let (path, last) = self.path()?;
        if !self.eat(if many { "]]" } else { "]" }) {
            return self.wrong(HEAD);
        }
        let twice = Err(Wrong { line, why: TWICE });
        let mut table = top;
        for key in path {
            table = match slot(table, key, line, Value::Table(Table::new(line, Made::Implied))) {
                Value::Table(inner) if inner.made != Made::Closed => inner,
                Value::List(list) => match list.last_mut() {
                    Some(Value::Table(inner)) if inner.made == Made::Header => inner,
                    _ => return twice,
                },
                _ => return twice,
            };
        }
        if many {
            let fresh = !table.has(&last);
            let Value::List(list) = slot(table, last, line, Value::List(Vec::new())) else { return twice };
            if !fresh && !matches!(list.last(), Some(Value::Table(inner)) if inner.made == Made::Header) {
                return twice; // nothing can be added to a list written with = [ ]
            }
            list.push(Value::Table(Table::new(line, Made::Header)));
            let Some(Value::Table(inner)) = list.last_mut() else { return twice };
            return Ok(inner);
        }
        match slot(table, last, line, Value::Table(Table::new(line, Made::Implied))) {
            Value::Table(inner) if inner.made == Made::Implied => {
                (inner.made, inner.line) = (Made::Header, line);
                Ok(inner)
            }
            _ => twice,
        }
    }

    // ---- Values ----

    fn value(&mut self, depth: usize) -> Read<Value> {
        let line = self.line;
        if depth == DEEP {
            return self.wrong(TOO_DEEP);
        }
        match self.rest.chars().next() {
            Some('"' | '\'') => Ok(Value::Text(self.text(true)?)),
            Some('[') => {
                self.skip(1);
                let mut list = Vec::new();
                loop {
                    self.blanks()?;
                    if self.eat("]") {
                        return Ok(Value::List(list));
                    }
                    if self.rest.is_empty() {
                        return Err(Wrong { line, why: LIST });
                    }
                    list.push(self.value(depth + 1)?);
                    self.blanks()?;
                    if !self.eat(",") && !self.rest.starts_with(']') {
                        return Err(Wrong { line, why: LIST });
                    }
                }
            }
            Some('{') => {
                self.skip(1);
                let mut table = Table::new(line, Made::Closed);
                self.spaces();
                while !self.eat("}") {
                    let more = table.items.is_empty() || self.eat(",");
                    self.spaces();
                    if !more || self.rest.is_empty() || self.rest.starts_with('\n') {
                        return self.wrong(BRACE);
                    }
                    self.pair(&mut table, depth + 1)?;
                    self.spaces();
                }
                Ok(Value::Table(table))
            }
            _ => self.plain(),
        }
    }

    /// A value without quotes: true, a number, a date
    fn plain(&mut self) -> Read<Value> {
        let word = |c| !matches!(c, ' ' | '\t' | '\n' | ',' | ']' | '}' | '#' | '=');
        let start = self.rest;
        let mut token = self.take(word);
        match token {
            "true" => return Ok(Value::Flag(true)),
            "false" => return Ok(Value::Flag(false)),
            _ => {}
        }
        if is_date(token) {
            // a space between the date and the time is fine too
            if token.contains('-') && matches!(self.rest.as_bytes(), [b' ', b'0'..=b'9', _, b':', ..]) {
                self.skip(1);
                self.take(word);
                token = &start[..start.len() - self.rest.len()];
            }
            return if is_date(token) { Ok(Value::Date(token.to_string())) } else { self.wrong(MORE) };
        }
        let digit = token.trim_start_matches(['+', '-']).starts_with(|c: char| c.is_ascii_digit());
        number(token).map_or_else(|| self.wrong(if digit { MORE } else { VALUE }), Ok)
    }

    /// Text in quotes. If long, also reads the form with 3 quotes, in which lines can break
    fn text(&mut self, long: bool) -> Read<String> {
        let line = self.line;
        let one = self.skip(1);
        let (two, three) = (one.repeat(2), one.repeat(3));
        let long = long && self.eat(&two);
        if long {
            self.eat("\n");
        }
        let (close, open) = (if long { &three } else { one }, if one == "\"" { DOUBLE } else { SINGLE });
        let mut out = String::new();
        while !self.eat(close) {
            match self.rest.chars().next() {
                None => return Err(Wrong { line, why: open }),
                Some('\n') if !long => return self.wrong(open),
                Some('\\') if one == "\"" => self.escape(&mut out, long)?,
                Some(c) if c != '\n' && unseen(c) => return self.wrong(CONTROL),
                Some(c) => out += self.skip(c.len_utf8()),
            }
        }
        for _ in 0..2 {
            if long && self.eat(one) {
                out += one; // before the closing quotes, up to 2 quotes can stand as part of the text
            }
        }
        Ok(out)
    }

    fn escape(&mut self, out: &mut String, long: bool) -> Read<()> {
        self.skip(1);
        if long && self.rest.trim_start_matches([' ', '\t']).starts_with('\n') {
            self.take(|c| matches!(c, ' ' | '\t' | '\n')); // a \ at the end of a line removes the spaces and line breaks up to the next character
            return Ok(());
        }
        let Some(c) = self.rest.chars().next() else { return self.wrong(ESCAPE) };
        out.push(match c {
            '"' | '\\' => c,
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'u' | 'U' => {
                let count = if c == 'u' { 4 } else { 8 };
                let digits = self.rest.get(1..=count).filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()));
                let Some(digits) = digits else { return self.wrong(ESCAPE) };
                let Some(c) = u32::from_str_radix(digits, 16).ok().and_then(char::from_u32) else { return self.wrong(NOTHING) };
                self.skip(count);
                c
            }
            _ => return self.wrong(ESCAPE),
        });
        self.skip(1);
        Ok(())
    }
}

/// The value of key in table. If there is none, puts in empty
fn slot(table: &mut Table, key: String, line: usize, empty: Value) -> &mut Value {
    let at = table.items.iter().position(|item| item.key == key).unwrap_or_else(|| {
        table.items.push(Item { key, line, value: empty });
        table.items.len() - 1
    });
    &mut table.items[at].value
}

/// A control character that must not be written?
fn unseen(c: char) -> bool {
    c != '\t' && c.is_ascii_control()
}

/// Is it in the form of a date or time? No item uses one, so whether the date really exists is not looked at
fn is_date(token: &str) -> bool {
    let shape: String = token.chars().map(|c| if c.is_ascii_digit() { '0' } else { c.to_ascii_uppercase() }).collect();
    let is_time = |text: &str| {
        let (time, part) = text.split_once('.').unwrap_or((text, "0"));
        time == "00:00:00" && !part.is_empty() && part.bytes().all(|b| b == b'0')
    };
    let Some(rest) = shape.strip_prefix("0000-00-00") else { return is_time(&shape) };
    let Some(time) = rest.strip_prefix(['T', ' ']) else { return rest.is_empty() };
    is_time(["Z", "+00:00", "-00:00"].iter().find_map(|zone| time.strip_suffix(zone)).unwrap_or(time))
}

fn number(token: &str) -> Option<Value> {
    let unsigned = token.strip_prefix(['+', '-']).unwrap_or(token);
    let sign = if token.starts_with('-') { -1.0 } else { 1.0 };
    match unsigned {
        "inf" => return Some(Value::Number(sign * f64::INFINITY)),
        "nan" => return Some(Value::Number(f64::NAN)),
        _ => {}
    }
    // a _ that separates digits can only stand between digits
    let digit = |c: char| c.is_ascii_digit() || (unsigned.starts_with("0x") && c.is_ascii_hexdigit());
    if token.contains('_') && !unsigned.split('_').all(|part| part.starts_with(digit) && part.ends_with(digit)) {
        return None;
    }
    let token = token.replace('_', "");
    for (mark, base) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = token.strip_prefix(mark) {
            let digits: Vec<u32> = digits.chars().map(|c| c.to_digit(base)).collect::<Option<_>>()?;
            let value = digits.iter().fold(0.0, |sum, &d| sum * f64::from(base) + f64::from(d));
            let whole = digits.iter().try_fold(0_i64, |sum, &d| sum.checked_mul(base.into())?.checked_add(d.into()));
            return (!digits.is_empty()).then_some(whole.map_or(Value::Number(value), Value::Whole));
        }
    }
    let unsigned = token.strip_prefix(['+', '-']).unwrap_or(&token);
    let (mantissa, power) = unsigned.split_once(['e', 'E']).map_or((unsigned, None), |(m, e)| (m, Some(e.strip_prefix(['+', '-']).unwrap_or(e))));
    let (whole, part) = mantissa.split_once('.').map_or((mantissa, None), |(w, p)| (w, Some(p)));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || (whole.len() > 1 && whole.starts_with('0')) || !part.is_none_or(digits) || !power.is_none_or(digits) {
        return None;
    }
    if part.is_none() && power.is_none() && let Ok(n) = token.parse() {
        return Some(Value::Whole(n));
    }
    token.parse().ok().map(Value::Number) // an integer that is too large is read as a decimal too. Whether it can be used is up to the rule of the item
}
