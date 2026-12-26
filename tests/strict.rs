//! Is a text JSON, exactly as RFC 8259 has it? Written apart from tool/json.rs on purpose: a reader that is as lenient as the writer is wrong finds nothing

/// Err is the rest from which on it is not JSON
pub fn check(text: &str) -> Result<(), &str> {
    let rest = blanks(value(blanks(text))?);
    if rest.is_empty() { Ok(()) } else { Err(rest) }
}
fn blanks(text: &str) -> &str {
    text.trim_start_matches([' ', '\t', '\n', '\r'])
}
fn value(text: &str) -> Result<&str, &str> {
    match text.as_bytes().first() {
        Some(b'{') => series(text, '}', |text| {
            let rest = blanks(string(text)?);
            value(blanks(rest.strip_prefix(':').ok_or(rest)?))
        }),
        Some(b'[') => series(text, ']', value),
        Some(b'"') => string(text),
        Some(b'-' | b'0'..=b'9') => number(text),
        _ => ["null", "true", "false"].iter().find_map(|word| text.strip_prefix(word)).ok_or(text),
    }
}
fn series(text: &str, close: char, one: impl Fn(&str) -> Result<&str, &str>) -> Result<&str, &str> {
    let mut rest = blanks(&text[1..]);
    if let Some(rest) = rest.strip_prefix(close) {
        return Ok(rest);
    }
    loop {
        rest = blanks(one(rest)?);
        if let Some(rest) = rest.strip_prefix(close) {
            return Ok(rest);
        }
        rest = blanks(rest.strip_prefix(',').ok_or(rest)?);
    }
}
fn string(text: &str) -> Result<&str, &str> {
    let mut rest = text.strip_prefix('"').ok_or(text)?;
    loop {
        let next = rest.chars().next().ok_or(rest)?;
        rest = match next {
            '"' => return Ok(&rest[1..]),
            '\\' => match rest.as_bytes().get(1) {
                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => &rest[2..],
                Some(b'u') if rest.as_bytes().get(2..6).is_some_and(|four| four.iter().all(u8::is_ascii_hexdigit)) => &rest[6..],
                _ => return Err(rest),
            },
            ..' ' => return Err(rest),
            _ => &rest[next.len_utf8()..],
        };
    }
}
fn number(text: &str) -> Result<&str, &str> {
    let digits = |text: &'_ str| text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let mut rest = text.strip_prefix('-').unwrap_or(text);
    let whole = digits(rest);
    if whole == 0 || (whole > 1 && rest.starts_with('0')) {
        return Err(text);
    }
    rest = &rest[whole..];
    if let Some(after) = rest.strip_prefix('.') {
        let long = digits(after);
        rest = if long > 0 { &after[long..] } else { return Err(text) };
    }
    if let Some(after) = rest.strip_prefix(['e', 'E']) {
        let after = after.strip_prefix(['+', '-']).unwrap_or(after);
        let long = digits(after);
        rest = if long > 0 { &after[long..] } else { return Err(text) };
    }
    Ok(rest)
}

#[test]
fn strict_json() {
    for good in ["{}", "[ ]", " null\n", r#"{"a": [1, -0, 0.5, -1.25e-7, 1e300, true, "é\u00e9\n\"" ], "b": {}}"#] {
        assert_eq!(check(good), Ok(()), "{good}");
    }
    for bad in ["", "nan", "NaN", "[inf]", "[-inf]", "Infinity", r#"{"a": -nan}"#, "[1,]", "[1 2]", "{1: 2}", r#"{"a" 1}"#, "01", "1.", ".5", "+1", "1e", "\"\u{1}\"", r#""\x""#, "\"a", "[1", "{} {}"] {
        assert!(check(bad).is_err(), "{bad}");
    }
}
