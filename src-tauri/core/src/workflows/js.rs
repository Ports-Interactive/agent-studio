//! What the window's rules take for granted of JavaScript, where Rust does otherwise: how it trims a
//! text, writes a number and JSON, orders texts and reads a date. Workflows hash and compare such
//! texts with those the window wrote (a run's id from its event, what a Watch trigger saw), so they
//! are written alike, to the byte.
use jiff::{civil, tz::TimeZone, Timestamp};
use serde_json::{Map, Number, Value};
use std::{cmp::Ordering, fmt::Write, sync::OnceLock};

/// Whether JavaScript's `trim` and `\s` take a character for space.
pub fn space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(space)
}

/// The lines of a text, as `split(/\r?\n/)` gives them.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
}

/// The first line of a text that says something, without the spaces around it (`firstLine`).
pub fn first_line(text: &str) -> &str {
    text.split('\n')
        .map(trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

/// JavaScript's order of two texts, by their UTF-16 units.
pub fn compare(a: &str, b: &str) -> Ordering {
    crate::relay_sync::json::compare(a, b)
}

/// At most `count` UTF-16 units of a text, as `slice(0, count)`, never half a character.
pub fn head(text: &str, count: usize) -> &str {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units > count {
            return &text[..at];
        }
    }
    text
}

/// How long JavaScript says a text is.
pub fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `String(value)` of a number.
pub fn number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value == 0.0 {
        return "0".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    // Rust's shortest digits that read back as the number, and where their point goes.
    let written = format!("{:e}", value.abs());
    let (mantissa, exponent) = written.split_once('e').unwrap_or((&written, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let (count, point) = (digits.len() as i32, exponent + 1);
    let mut out = String::new();
    if value < 0.0 {
        out.push('-');
    }
    if count <= point && point <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (point - count) as usize));
    } else if 0 < point && point <= 21 {
        out.push_str(&digits[..point as usize]);
        out.push('.');
        out.push_str(&digits[point as usize..]);
    } else if -6 < point && point <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', -point as usize));
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if count > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let exponent = point - 1;
        let _ = write!(
            out,
            "e{}{}",
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        );
    }
    out
}

/// A JSON number as JavaScript holds and writes it.
pub fn json_number(value: &Number) -> String {
    const SAFE: i64 = 1 << 53;
    match value.as_i64() {
        Some(whole) if (-SAFE..=SAFE).contains(&whole) => whole.to_string(),
        _ => number(value.as_f64().unwrap_or(f64::NAN)),
    }
}

fn quoted(text: &str, out: &mut String) {
    out.push_str(&Value::from(text).to_string());
}

/// The keys of an object in the order `Object.fromEntries` of its sorted keys enumerates them:
/// those that name a place in a list first, by their number, then the others by their UTF-16 units.
fn sorted_keys(object: &Map<String, Value>) -> Vec<&String> {
    let place = |key: &str| -> Option<u32> {
        let number: u32 = key.parse().ok()?;
        (number != u32::MAX && number.to_string() == key).then_some(number)
    };
    let mut keys: Vec<&String> = object.keys().collect();
    keys.sort_by(|a, b| match (place(a), place(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => compare(a, b),
    });
    keys
}

fn write_json(value: &Value, indent: Option<usize>, out: &mut String) {
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    };
    match value {
        Value::Number(value) => {
            let written = json_number(value);
            // A number JSON cannot write is written as nothing.
            out.push_str(if written.ends_with(['N', 'y']) {
                "null"
            } else {
                &written
            });
        }
        Value::String(text) => quoted(text, out),
        Value::Array(items) => {
            if items.is_empty() {
                return out.push_str("[]");
            }
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                if let Some(depth) = indent {
                    line(out, depth + 1);
                }
                write_json(item, indent.map(|depth| depth + 1), out);
            }
            if let Some(depth) = indent {
                line(out, depth);
            }
            out.push(']');
        }
        Value::Object(fields) => {
            if fields.is_empty() {
                return out.push_str("{}");
            }
            out.push('{');
            for (index, key) in sorted_keys(fields).into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                if let Some(depth) = indent {
                    line(out, depth + 1);
                }
                quoted(key, out);
                out.push_str(if indent.is_some() { ": " } else { ":" });
                write_json(&fields[key], indent.map(|depth| depth + 1), out);
            }
            if let Some(depth) = indent {
                line(out, depth);
            }
            out.push('}');
        }
        Value::Null => out.push_str("null"),
        Value::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
    }
}

/// `JSON.stringify(value)`, an object's keys sorted: what reads it here keeps no order of them.
pub fn json(value: &Value) -> String {
    let mut out = String::new();
    write_json(value, None, &mut out);
    out
}

/// What a tool answers, its fields in the order they are given, for the agent that reads it.
#[derive(Clone, Debug)]
pub enum Answer {
    Value(Value),
    List(Vec<Answer>),
    Fields(Vec<(&'static str, Answer)>),
}

impl<T: Into<Value>> From<T> for Answer {
    fn from(value: T) -> Self {
        Self::Value(value.into())
    }
}

impl Answer {
    /// Of these fields, those that hold something: `None` leaves one out, as `undefined` does.
    pub fn fields(fields: impl IntoIterator<Item = (&'static str, Option<Answer>)>) -> Self {
        Self::Fields(
            fields
                .into_iter()
                .filter_map(|(name, value)| Some((name, value?)))
                .collect(),
        )
    }
    pub fn list(items: impl IntoIterator<Item = Answer>) -> Self {
        Self::List(items.into_iter().collect())
    }
    fn write(&self, depth: usize, out: &mut String) {
        let line = |out: &mut String, depth: usize| {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", depth));
        };
        match self {
            Self::Value(value) => write_json(value, Some(depth), out),
            Self::List(items) if items.is_empty() => out.push_str("[]"),
            Self::List(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    line(out, depth + 1);
                    item.write(depth + 1, out);
                }
                line(out, depth);
                out.push(']');
            }
            Self::Fields(fields) if fields.is_empty() => out.push_str("{}"),
            Self::Fields(fields) => {
                out.push('{');
                for (index, (name, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    line(out, depth + 1);
                    quoted(name, out);
                    out.push_str(": ");
                    value.write(depth + 1, out);
                }
                line(out, depth);
                out.push('}');
            }
        }
    }
    /// The answer as `JSON.stringify(value, null, 2)` writes it.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write(0, &mut out);
        out
    }
}

/// `JSON.stringify(value, null, 2)`, an object's keys sorted.
pub fn pretty(value: &Value) -> String {
    let mut out = String::new();
    write_json(value, Some(0), &mut out);
    out
}

/// `Number(text)`, or none where that is not a number.
pub fn parse_number(text: &str) -> Option<f64> {
    let text = trim(text);
    if text.is_empty() {
        return Some(0.0);
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        let digits = text
            .get(..2)
            .filter(|start| start.eq_ignore_ascii_case(prefix))
            .map(|_| &text[2..]);
        if let Some(digits) = digits {
            let valid = !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix));
            return valid.then(|| {
                digits.chars().fold(0.0, |sum, c| {
                    sum * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
                })
            });
        }
    }
    let (sign, rest) = match text.strip_prefix(['+', '-']) {
        Some(rest) if text.starts_with('-') => (-1.0, rest),
        Some(rest) => (1.0, rest),
        None => (1.0, text),
    };
    if rest == "Infinity" {
        return Some(sign * f64::INFINITY);
    }
    let decimal = rest
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
        && rest.bytes().any(|c| c.is_ascii_digit())
        && !rest.starts_with(['+', '-', 'e', 'E']);
    if !decimal {
        return None;
    }
    rest.parse::<f64>().ok().map(|value| sign * value)
}

/// The zone of this computer's clock.
pub fn local_zone() -> TimeZone {
    TimeZone::try_system().unwrap_or(TimeZone::UTC)
}

/// A time of day as the window writes it: 14:05, on this computer's clock.
pub fn clock(at: i64) -> String {
    let Ok(at) = Timestamp::from_millisecond(at) else {
        return "Invalid Date".into();
    };
    let shown = at.to_zoned(local_zone());
    format!("{:02}:{:02}", shown.hour(), shown.minute())
}

/// `new Date(at).toISOString()`.
pub fn iso(at: i64) -> String {
    crate::diagnostics::rfc3339(at.max(0) as u64)
}

/// The instant the clocks of `zone` show this date and time, the earlier one when they show it
/// twice.
pub fn instant(date: civil::DateTime, zone: &TimeZone) -> Option<i64> {
    Some(
        zone.to_ambiguous_timestamp(date)
            .compatible()
            .ok()?
            .as_millisecond(),
    )
}

/// `Date.parse(text)`, in milliseconds: an ISO date and time, with its offset or on this computer's
/// clock, a date alone, which is UTC's midnight, and the other ways V8 reads that people write.
pub fn parse_date(text: &str) -> Option<i64> {
    let text = trim(text);
    if let Ok(at) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(at.timestamp_millis());
    }
    if let Ok(at) = chrono::DateTime::parse_from_rfc2822(text) {
        return Some(at.timestamp_millis());
    }
    iso_date(text).or_else(|| written_date(text))
}

fn pattern(cell: &'static OnceLock<regex::Regex>, source: &str) -> &'static regex::Regex {
    cell.get_or_init(|| regex::Regex::new(source).expect("the pattern is valid"))
}

/// The milliseconds an offset written after a time stands for, or none without one.
fn offset(written: &str) -> Option<i64> {
    if written.eq_ignore_ascii_case("z")
        || written.eq_ignore_ascii_case("gmt")
        || written.eq_ignore_ascii_case("utc")
    {
        return Some(0);
    }
    let digits: String = written.chars().filter(char::is_ascii_digit).collect();
    let (hours, minutes) = (digits.get(..2)?, digits.get(2..4).unwrap_or("00"));
    let whole = hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?;
    Some(
        if written.starts_with('-') {
            -whole
        } else {
            whole
        } * 60_000,
    )
}

fn at(date: civil::Date, time: civil::Time, zone: Option<i64>) -> Option<i64> {
    let written = civil::DateTime::from_parts(date, time);
    match zone {
        Some(offset) => Some(instant(written, &TimeZone::UTC)? - offset),
        None => instant(written, &local_zone()),
    }
}

/// `2026-12-20`, `2026-12-20T14:30`, `2026-12-20 14:30:05.250+02:00`.
fn iso_date(text: &str) -> Option<i64> {
    static ISO: OnceLock<regex::Regex> = OnceLock::new();
    let found = pattern(
        &ISO,
        r"^([0-9]{4})-([0-9]{1,2})(?:-([0-9]{1,2}))?(?:([Tt ])\s*([0-9]{1,2}):([0-9]{2})(?::([0-9]{2})(?:[.,]([0-9]+))?)?\s*([Zz]|[+-][0-9]{2}:?[0-9]{2}|(?i:GMT|UTC))?)?$",
    )
    .captures(text)?;
    let part = |index: usize| found.get(index).map(|part| part.as_str());
    let number = |index: usize| part(index).and_then(|part| part.parse::<i64>().ok());
    let date = civil::Date::new(
        number(1)? as i16,
        number(2)? as i8,
        number(3).unwrap_or(1) as i8,
    )
    .ok()?;
    if part(4).is_none() {
        // The form ISO gives a date is UTC's; `2026-1-5` is a date as people write it.
        let padded = part(2).is_some_and(|month| month.len() == 2)
            && part(3).is_none_or(|day| day.len() == 2);
        return at(date, civil::Time::midnight(), padded.then_some(0));
    }
    let millis: i32 = part(8)
        .map(|digits| format!("{digits:0<3}")[..3].parse().unwrap_or(0))
        .unwrap_or(0);
    let time = civil::Time::new(
        number(5)? as i8,
        number(6)? as i8,
        number(7).unwrap_or(0) as i8,
        millis * 1_000_000,
    )
    .ok()?;
    at(date, time, part(9).map(offset).unwrap_or(None))
}

/// `Dec 20, 2026 2:30 PM`, `20 December 2026 14:30`, `12/20/2026 14:30`.
fn written_date(text: &str) -> Option<i64> {
    static NAMED: OnceLock<regex::Regex> = OnceLock::new();
    static SLASHED: OnceLock<regex::Regex> = OnceLock::new();
    const TIME: &str = r"(?:[,\s]+(?:at\s+)?([0-9]{1,2}):([0-9]{2})(?::([0-9]{2}))?\s*([AaPp][Mm])?\s*([Zz]|[+-][0-9]{2}:?[0-9]{2}|(?i:GMT|UTC))?)?";
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let (year, month, day, found) = if let Some(found) = pattern(
        &SLASHED,
        &format!(r"^([0-9]{{1,2}})/([0-9]{{1,2}})/([0-9]{{4}}){TIME}$"),
    )
    .captures(text)
    {
        let number = |index: usize| found.get(index)?.as_str().parse::<i64>().ok();
        (number(3)?, number(1)?, number(2)?, found)
    } else {
        let found = pattern(
            &NAMED,
            &format!(
                r"^(?:[A-Za-z]{{3,9}},?\s+)?(?:([0-9]{{1,2}})\s+)?([A-Za-z]{{3,9}})\.?\s+(?:([0-9]{{1,2}})(?:st|nd|rd|th)?,?\s+)?([0-9]{{4}}){TIME}$"
            ),
        )
        .captures(text)?;
        let name = found.get(2)?.as_str().to_lowercase();
        let month = MONTHS.iter().position(|month| name.starts_with(month))? as i64 + 1;
        let day = found
            .get(1)
            .or_else(|| found.get(3))
            .map_or(Some(1), |day| day.as_str().parse().ok())?;
        (found.get(4)?.as_str().parse().ok()?, month, day, found)
    };
    let last = found.len() - 5;
    let part = |index: usize| found.get(last + index).map(|part| part.as_str());
    let number = |index: usize| part(index).and_then(|part| part.parse::<i64>().ok());
    let date = civil::Date::new(year as i16, month as i8, day as i8).ok()?;
    let mut hour = number(0).unwrap_or(0);
    if let Some(half) = part(3) {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12
            + if half.eq_ignore_ascii_case("pm") {
                12
            } else {
                0
            };
    }
    let time = civil::Time::new(
        hour as i8,
        number(1).unwrap_or(0) as i8,
        number(2).unwrap_or(0) as i8,
        0,
    )
    .ok()?;
    at(date, time, part(4).and_then(offset))
}

/// The id every computer derives from the same text: a version 8 UUID, whose bits are the hash's own
/// (`derivedId`).
pub fn derived_id(seed: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(seed.as_bytes());
    let mut bytes: [u8; 16] = hash[..16].try_into().expect("a hash holds 32 bytes");
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_are_written_as_javascript_writes_them() {
        for (value, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-2.5, "-2.5"),
            (0.1, "0.1"),
            (100_000.0, "100000"),
            (1e21, "1e+21"),
            (123_456_789_012_345_680_000.0, "123456789012345680000"),
            (1.5e300, "1.5e+300"),
            (0.000_001, "0.000001"),
            (0.000_000_1, "1e-7"),
            (1.25e-9, "1.25e-9"),
            (f64::NAN, "NaN"),
            (f64::NEG_INFINITY, "-Infinity"),
        ] {
            assert_eq!(number(value), text);
        }
        let read = |text: &str| json_number(&serde_json::from_str(text).unwrap());
        assert_eq!(read("1.0"), "1");
        assert_eq!(read("1e3"), "1000");
        assert_eq!(read("9007199254740993"), "9007199254740992");
        assert_eq!(read("12345678901234567890"), "12345678901234567000");
    }

    #[test]
    fn json_is_written_as_the_window_writes_what_a_watch_saw() {
        let value =
            json!({"b": 1, "10": true, "9": null, "a": [1.0, "\u{1}\"é"], "Z": {}, "e": []});
        assert_eq!(
            json(&value),
            "{\"9\":null,\"10\":true,\"Z\":{},\"a\":[1,\"\\u0001\\\"é\"],\"b\":1,\"e\":[]}"
        );
        assert_eq!(
            pretty(&json!({"a": [1, {"b": "x"}], "c": []})),
            "{\n  \"a\": [\n    1,\n    {\n      \"b\": \"x\"\n    }\n  ],\n  \"c\": []\n}"
        );
        assert_eq!(pretty(&json!([])), "[]");
        let answer = Answer::fields([
            ("id", Some("x".into())),
            ("gone", None),
            (
                "all",
                Some(Answer::list([Answer::fields([
                    ("b", Some(1.into())),
                    ("a", Some(json!({"d": 1, "c": 2}).into())),
                ])])),
            ),
        ]);
        assert_eq!(
            answer.pretty(),
            "{\n  \"id\": \"x\",\n  \"all\": [\n    {\n      \"b\": 1,\n      \"a\": {\n        \"c\": 2,\n        \"d\": 1\n      }\n    }\n  ]\n}"
        );
    }

    #[test]
    fn texts_read_as_numbers_where_javascript_reads_them() {
        for (text, value) in [
            ("12", Some(12.0)),
            (" 1.5e2 ", Some(150.0)),
            ("0x1F", Some(31.0)),
            ("", Some(0.0)),
            (".5", Some(0.5)),
            ("5.", Some(5.0)),
            ("-3", Some(-3.0)),
            ("1,5", None),
            ("inf", None),
            ("nan", None),
            ("1_000", None),
            ("12px", None),
            ("--1", None),
        ] {
            assert_eq!(parse_number(text), value, "{text}");
        }
        assert_eq!(parse_number("-Infinity"), Some(f64::NEG_INFINITY));
    }

    #[test]
    fn dates_are_read_as_v8_reads_them() {
        let utc = |text: &str| parse_date(text).map(iso).unwrap_or_default();
        assert_eq!(utc("2026-12-20T14:30:05Z"), "2026-12-20T14:30:05.000Z");
        assert_eq!(
            utc("2026-12-20T14:30:05.25+02:00"),
            "2026-12-20T12:30:05.250Z"
        );
        assert_eq!(utc("2026-12-20"), "2026-12-20T00:00:00.000Z");
        assert_eq!(
            utc("Sun, 20 Dec 2026 14:30:00 GMT"),
            "2026-12-20T14:30:00.000Z"
        );
        assert_eq!(utc("Dec 20, 2026 2:30 PM UTC"), "2026-12-20T14:30:00.000Z");
        assert_eq!(utc("12/20/2026 14:30 GMT"), "2026-12-20T14:30:00.000Z");
        // Without an offset it is this computer's clock's.
        let local = |hour, minute| {
            instant(
                civil::date(2026, 12, 20).at(hour, minute, 0, 0),
                &local_zone(),
            )
        };
        assert_eq!(parse_date("2026-12-20T14:30"), local(14, 30));
        assert_eq!(parse_date("2026-12-20 14:30:00"), local(14, 30));
        assert_eq!(parse_date("20 December 2026"), local(0, 0));
        assert_eq!(
            parse_date("2026-12-20T14:30").map(clock).as_deref(),
            Some("14:30")
        );
        for text in ["", "soon", "2026-13-40", "25:61", "14"] {
            assert_eq!(parse_date(text), None, "{text}");
        }
    }

    #[test]
    fn texts_are_trimmed_split_and_cut_as_in_javascript() {
        assert_eq!(trim("\u{feff} a b\u{a0}\n"), "a b");
        assert_eq!(trim("\u{85}a"), "\u{85}a");
        assert_eq!(lines("a\r\nb\n").collect::<Vec<_>>(), ["a", "b", ""]);
        assert_eq!(first_line("\n  \n Fix it \nthen"), "Fix it");
        assert_eq!(
            (length("a😀"), head("a😀b", 2), head("a😀b", 3)),
            (3, "a", "a😀")
        );
        // As the window derives it, so both start one run for one event.
        let id = derived_id("agent-studio-workflow-event:a:b:c");
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "8");
    }
}
