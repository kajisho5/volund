//! Values read from TOML and JSON. They can be written out as JSON

/// A value of TOML or JSON
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null, // only JSON
    Flag(bool),
    Whole(i64),
    Number(f64),
    Text(String),
    Date(String), // only TOML
    List(Vec<Value>),
    Table(Table),
}

/// A table of TOML, an object of JSON. In the order in which it is written
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub line: usize, // the number of the line where it starts. 0 in JSON
    pub made: Made,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub line: usize,
    pub value: Value,
}

/// How a table was made. In TOML this decides whether more can be added later
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Made {
    #[default]
    Closed, // written with { }. JSON too
    Header,  // [a] or [[a]]
    Implied, // the a of [a.b]
    Dotted,  // the a of a.b = 1
}

impl Table {
    pub const fn new(line: usize, made: Made) -> Table {
        Table { line, made, items: Vec::new() }
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.items.iter().find(|item| item.key == key).map(|item| &item.value)
    }
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    /// The line on which key is written. For a table, the line of its heading
    pub fn line_of(&self, key: &str) -> Option<usize> {
        let item = self.items.iter().find(|item| item.key == key)?;
        Some(if let Value::Table(table) = &item.value { table.line } else { item.line })
    }
}

impl Value {
    /// The value inside a table. Null if there is none
    pub fn at(&self, key: &str) -> &Value {
        let Value::Table(table) = self else { return &Value::Null };
        table.get(key).unwrap_or(&Value::Null)
    }
    pub fn text(&self) -> Option<&str> {
        if let Value::Text(text) = self { Some(text) } else { None }
    }
    /// Integers as well as decimals
    pub fn number(&self) -> Option<f64> {
        match self {
            Value::Whole(n) => Some(*n as f64),
            Value::Number(x) => Some(*x),
            _ => None,
        }
    }
    pub fn whole(&self) -> Option<i64> {
        if let Value::Whole(n) = self { Some(*n) } else { None }
    }
    pub fn flag(&self) -> Option<bool> {
        if let Value::Flag(on) = self { Some(*on) } else { None }
    }
    /// Empty if it is not a list
    pub fn list(&self) -> &[Value] {
        if let Value::List(list) = self { list } else { &[] }
    }

    /// Adds it to the end of the table
    pub fn set(&mut self, key: &str, value: Value) {
        if let Value::Table(table) = self {
            table.items.push(Item { key: key.to_string(), line: 0, value });
        }
    }

    /// JSON with a line for each item, indented by 2 characters
    pub fn pretty(&self) -> String {
        self.json(Some(0))
    }
    /// JSON on one line
    pub fn line(&self) -> String {
        self.json(None)
    }
    fn json(&self, depth: Option<usize>) -> String {
        let mut out = String::new();
        self.write(&mut out, depth, true);
        out
    }

    /// depth is the depth of the indent. With None, all on one line. JSON has no way to write ∞ or a value that is not a number, so there it is null. TOML has
    fn write(&self, out: &mut String, depth: Option<usize>, is_json: bool) {
        match self {
            Value::Number(x) if is_json && !x.is_finite() => *out += "null",
            Value::Null => *out += "null",
            Value::Flag(on) => *out += &on.to_string(),
            Value::Whole(n) => *out += &n.to_string(),
            Value::Number(x) if x.is_nan() => *out += "nan",
            Value::Number(x) => *out += &format!("{x:?}"),
            Value::Text(text) => *out += &quoted(text),
            Value::Date(text) => *out += text,
            Value::List(list) => series(out, depth, ['[', ']'], list, |value, out, depth| value.write(out, depth, is_json)),
            Value::Table(table) => series(out, depth, ['{', '}'], &table.items, |item, out, depth| {
                *out += &quoted(&item.key);
                *out += ": ";
                item.value.write(out, depth, is_json);
            }),
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut out = String::new();
        self.write(&mut out, None, false);
        f.write_str(&out)
    }
}

/// Lists the items inside the brackets, separated by ","
fn series<T>(out: &mut String, depth: Option<usize>, [open, close]: [char; 2], all: &[T], each: impl Fn(&T, &mut String, Option<usize>)) {
    let inside = depth.map(|depth| depth + 1);
    let turn = |out: &mut String, depth: Option<usize>| {
        if let Some(depth) = depth {
            out.push('\n');
            *out += &"  ".repeat(depth);
        }
    };
    out.push(open);
    for (i, one) in all.iter().enumerate() {
        if i > 0 {
            *out += if depth.is_some() { "," } else { ", " };
        }
        turn(out, inside);
        each(one, out, inside);
    }
    if !all.is_empty() {
        turn(out, depth);
    }
    out.push(close);
}

/// A string of JSON. It can also be read as a string of TOML
pub fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out += "\\n",
            '\t' => out += "\\t",
            ..' ' => out += &format!("\\u{:04x}", u32::from(c)),
            _ => out.push(c),
        }
    }
    out + "\""
}

/// Makes a table
pub fn table<const N: usize>(items: [(&str, Value); N]) -> Value {
    let items = items.into_iter().map(|(key, value)| Item { key: key.to_string(), line: 0, value });
    Value::Table(Table { items: items.collect(), ..Table::default() })
}

impl From<bool> for Value {
    fn from(on: bool) -> Value {
        Value::Flag(on)
    }
}
impl From<usize> for Value {
    fn from(n: usize) -> Value {
        Value::Whole(n as i64)
    }
}
impl From<f64> for Value {
    fn from(x: f64) -> Value {
        Value::Number(x)
    }
}
impl From<&str> for Value {
    fn from(text: &str) -> Value {
        Value::Text(text.to_string())
    }
}
impl From<String> for Value {
    fn from(text: String) -> Value {
        Value::Text(text)
    }
}
impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(list: Vec<T>) -> Value {
        Value::List(list.into_iter().map(Into::into).collect())
    }
}
