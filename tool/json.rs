//! Reading JSON. Used for the answers of cargo and of the checkers

use crate::value::{Item, Table, Value};

const DEEP: usize = 200;

/// Reads one JSON value. None if it is not correct
pub fn read(text: &str) -> Option<Value> {
    let mut reader = Reader(text);
    let value = reader.value(0)?;
    reader.0.trim_ascii_start().is_empty().then_some(value)
}

struct Reader<'a>(&'a str);

impl Reader<'_> {
    fn eat(&mut self, text: &str) -> bool {
        let Some(rest) = self.0.trim_ascii_start().strip_prefix(text) else { return false };
        self.0 = rest;
        true
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > DEEP {
            return None;
        }
        self.0 = self.0.trim_ascii_start();
        if self.eat("{") {
            let mut table = Table::default();
            while !self.eat("}") {
                if !table.items.is_empty() && !self.eat(",") {
                    return None;
                }
                let key = self.text()?;
                if !self.eat(":") {
                    return None;
                }
                table.items.push(Item { key, line: 0, value: self.value(depth + 1)? });
            }
            return Some(Value::Table(table));
        }
        if self.eat("[") {
            let mut list = Vec::new();
            while !self.eat("]") {
                if !list.is_empty() && !self.eat(",") {
                    return None;
                }
                list.push(self.value(depth + 1)?);
            }
            return Some(Value::List(list));
        }
        if self.0.starts_with('"') {
            return self.text().map(Value::Text);
        }
        let end = self.0.find(|c: char| !c.is_ascii_alphanumeric() && !"+-.".contains(c)).unwrap_or(self.0.len());
        let (word, rest) = self.0.split_at(end);
        self.0 = rest;
        match word {
            "null" => Some(Value::Null),
            "true" => Some(Value::Flag(true)),
            "false" => Some(Value::Flag(false)),
            _ if word.starts_with(|c: char| c == '-' || c.is_ascii_digit()) => {
                word.parse().map(Value::Whole).or_else(|_| word.parse().map(Value::Number)).ok()
            }
            _ => None,
        }
    }

    fn text(&mut self) -> Option<String> {
        if !self.eat("\"") {
            return None;
        }
        let mut out = String::new();
        loop {
            let plain = self.0.find(['"', '\\'])?;
            out += &self.0[..plain];
            let mark = self.0.as_bytes()[plain];
            self.0 = &self.0[plain + 1..];
            if mark == b'"' {
                return Some(out);
            }
            let c = self.0.chars().next()?;
            self.0 = &self.0[c.len_utf8()..];
            out.push(match c {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'u' => self.numbered()?,
                '"' | '\\' | '/' => c,
                _ => return None,
            });
        }
    }

    /// After \u. Some characters take 2 of them
    fn numbered(&mut self) -> Option<char> {
        let first = self.four()?;
        if !(0xd800..0xdc00).contains(&first) {
            return Some(char::from_u32(first).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        self.0 = self.0.strip_prefix("\\u")?;
        let second = self.four()?.checked_sub(0xdc00)?;
        char::from_u32(0x10000 + ((first - 0xd800) << 10) + second)
    }
    fn four(&mut self) -> Option<u32> {
        let (digits, rest) = self.0.split_at_checked(4)?;
        self.0 = rest;
        u32::from_str_radix(digits, 16).ok()
    }
}
