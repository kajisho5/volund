//! TOML と JSON から読んだ値。JSON の形で書き出せる

/// TOML と JSON の値
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null, // JSON だけ
    Flag(bool),
    Whole(i64),
    Number(f64),
    Text(String),
    Date(String), // TOML だけ
    List(Vec<Value>),
    Table(Table),
}

/// TOML の表、JSON のオブジェクト。書いてある順に並ぶ
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub line: usize, // 始まりの行の番号。JSON では 0
    pub made: Made,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub line: usize,
    pub value: Value,
}

/// 表の作られ方。TOML では、これで、あとから足せるかが決まる
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Made {
    #[default]
    Closed, // { } で書いたもの。JSON も
    Header,  // [a] か [[a]]
    Implied, // [a.b] の a
    Dotted,  // a.b = 1 の a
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
    /// key が書いてある行。表なら、その見出しの行
    pub fn line_of(&self, key: &str) -> Option<usize> {
        let item = self.items.iter().find(|item| item.key == key)?;
        Some(if let Value::Table(table) = &item.value { table.line } else { item.line })
    }
}

impl Value {
    /// 表の中の値。なければ Null
    pub fn at(&self, key: &str) -> &Value {
        let Value::Table(table) = self else { return &Value::Null };
        table.get(key).unwrap_or(&Value::Null)
    }
    pub fn text(&self) -> Option<&str> {
        if let Value::Text(text) = self { Some(text) } else { None }
    }
    /// 整数も小数も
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
    /// 並びでなければ空
    pub fn list(&self) -> &[Value] {
        if let Value::List(list) = self { list } else { &[] }
    }

    /// 表の終わりに足す
    pub fn set(&mut self, key: &str, value: Value) {
        if let Value::Table(table) = self {
            table.items.push(Item { key: key.to_string(), line: 0, value });
        }
    }

    /// 1 つごとに行を変えて、2 文字ずつ字下げした JSON
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, Some(0));
        out
    }

    /// depth は、字下げの深さ。None なら 1 行にする
    fn write(&self, out: &mut String, depth: Option<usize>) {
        match self {
            Value::Null => *out += "null",
            Value::Flag(on) => *out += &on.to_string(),
            Value::Whole(n) => *out += &n.to_string(),
            Value::Number(x) if x.is_nan() => *out += "nan",
            Value::Number(x) => *out += &format!("{x:?}"),
            Value::Text(text) => *out += &quoted(text),
            Value::Date(text) => *out += text,
            Value::List(list) => series(out, depth, ['[', ']'], list, |value, out, depth| value.write(out, depth)),
            Value::Table(table) => series(out, depth, ['{', '}'], &table.items, |item, out, depth| {
                *out += &quoted(&item.key);
                *out += ": ";
                item.value.write(out, depth);
            }),
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut out = String::new();
        self.write(&mut out, None);
        f.write_str(&out)
    }
}

/// 括弧の中に、「,」で区切って並べる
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

/// JSON の文字列。TOML の文字列としても読める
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

/// 表を作る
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
