//! Reading and comparing the JSON of chats as the window's TypeScript reads it (src/lib/sync.ts),
//! so the merge rules ported from there decide as they do.
use serde_json::{Map, Value};

/// Whether two values hold the same data. Numbers compare by value, as JavaScript's do, and
/// objects by their fields whatever their order: the window compares JSON texts
/// (src/lib/json-equal.ts), whose fields every copy writes in its schema's order, while these
/// values come from files and answers written in other orders.
pub fn same(a: &Value, b: &Value) -> bool {
    // A copy compared with itself, as the baseline is with the relay that still holds it.
    if std::ptr::eq(a, b) {
        return true;
    }
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, value)| y.get(key).is_some_and(|other| same(value, other)))
        }
        _ => a == b,
    }
}

/// `same` for values either side may lack: two absent values are the same, as two `undefined`
/// are in the window.
pub fn same_opt(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// A field as `?.` and `??` read it: one that holds `null` reads as absent.
pub fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|found| !found.is_null())
}

/// `get` of a value that may be absent itself.
pub fn get_in<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    value.and_then(|value| get(value, key))
}

/// Whether JavaScript takes a value for true: absent, `null`, `false`, `0`, `NaN` and the empty
/// string do not, and every list and object does.
pub fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// A field's text, when it is text.
pub fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// A field's number, when it is one.
pub fn number(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}

/// `value?.key ?? fallback` for a number.
pub fn number_or(value: Option<&Value>, key: &str, fallback: f64) -> f64 {
    number(get_in(value, key)).unwrap_or(fallback)
}

/// A list field, or none when it is absent or no list.
pub fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// A list field that may be absent, as `value.key ?? []` reads it.
pub fn list_of(value: Option<&Value>) -> &[Value] {
    value
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// The id of an item, as the lists of a chat name their items.
pub fn id(value: &Value) -> Option<&str> {
    text(value, "id")
}

/// The messages of a conversation.
pub fn messages(conversation: &Value) -> &[Value] {
    list(conversation, "messages")
}

/// A copy of an object to change, as `{ ...value }` makes one.
pub fn object(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// Sets a field to what a merge gave it, or removes it when that is nothing, as an `undefined`
/// written over a field leaves it out of the window's JSON.
pub fn put(map: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    match value {
        Some(value) => {
            map.insert(key.to_owned(), value);
        }
        None => {
            map.remove(key);
        }
    }
}

/// The larger of two numbers as one of them is written, so an integer stays one.
pub fn larger(a: &Value, b: &Value) -> Value {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) if y > x => b.clone(),
        _ => a.clone(),
    }
}

/// A message's answer: the text of its Markdown blocks, as `messageText` in src/lib/domain.ts.
pub fn message_text(message: &Value) -> String {
    let mut texts = Vec::new();
    for block in list(message, "blocks") {
        if text(block, "type") == Some("markdown") {
            texts.push(text(block, "text").unwrap_or(""));
        }
    }
    texts.join("\n\n")
}

/// JavaScript's `<` on two texts, which compares their UTF-16 code units: it orders other than
/// Rust's byte order where a character outside the Basic Multilingual Plane meets one above
/// U+E000.
pub fn precedes(a: &str, b: &str) -> bool {
    a.encode_utf16().lt(b.encode_utf16())
}

/// JavaScript's comparison of two texts for sorting: negative, zero or positive.
pub fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `Date.parse` of an ISO time, in milliseconds, or `NaN` when it is none.
pub fn time(value: Option<&str>) -> f64 {
    value
        .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
        .map(|time| time.timestamp_millis() as f64)
        .unwrap_or(f64::NAN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_compare_as_the_window_compares_their_text() {
        assert!(same(
            &json!({"a": 1, "b": [1, 2]}),
            &json!({"b": [1, 2], "a": 1})
        ));
        assert!(same(&json!(1), &json!(1.0)));
        assert!(!same(&json!({"a": null}), &json!({})));
        assert!(!same(&json!([1, 2]), &json!([2, 1])));
        assert!(same_opt(None, None));
        assert!(!same_opt(Some(&json!(null)), None));
    }

    #[test]
    fn truth_and_absence_read_as_in_javascript() {
        let value = json!({"a": null, "b": "", "c": [], "d": 0, "e": "x"});
        assert!(get(&value, "a").is_none());
        assert!(!truthy(value.get("b")));
        assert!(truthy(value.get("c")));
        assert!(!truthy(value.get("d")));
        assert!(truthy(value.get("e")));
        assert!(!truthy(value.get("missing")));
    }

    #[test]
    fn texts_order_by_their_utf16_units() {
        // U+1F600 is written with a surrogate below U+FF61 in UTF-16, and above it in UTF-8.
        assert!(precedes("\u{1F600}", "\u{FF61}"));
        assert!("\u{FF61}" < "\u{1F600}");
        assert!(precedes("a", "b"));
        assert!(!precedes("b", "a"));
        let at = |text| time(Some(text));
        assert_eq!(
            at("2026-12-20T00:00:01.500Z") - at("2026-12-20T00:00:00Z"),
            1500.0
        );
        assert!(time(Some("soon")).is_nan());
        assert_eq!(
            message_text(&json!({"blocks": [
                {"type": "markdown", "text": "a"}, {"type": "activity", "text": "x"}, {"type": "markdown", "text": ""}
            ]})),
            "a\n\n"
        );
    }
}
