//! Opaque workflow values can be deeper than Serde's recursive JSON visitor.
//! Keep parser partials, formatting events and cleanup on the heap. Ordinary
//! inputs still take the direct deserializer fast path.
pub(crate) mod typed;
use serde::de::Error as _;
use serde_json::{Error, Value, value::RawValue};
pub use typed::WorkflowValue;

#[derive(Default)]
struct Container {
    held: Value,
    key: Option<String>,
}

impl Drop for Container {
    fn drop(&mut self) {
        discard(self.held.take());
    }
}

/// Avoid recursive Value drop for superseded members and discarded payloads.
pub(crate) fn discard(root: Value) {
    if !root.is_array() && !root.is_object() {
        return;
    }
    let mut work = vec![root];
    while let Some(item) = work.pop() {
        match item {
            Value::Object(map) => work.extend(map.into_values()),
            Value::Array(list) => work.extend(list),
            _ => {}
        }
    }
}

pub(crate) fn read(input: &str) -> Result<Value, Error> {
    if let Ok(value) = serde_json::from_str(input) {
        return Ok(value);
    }
    // RawValue's nonrecursive scanner verifies the complete grammar, including
    // delimiters, comma placement, trailing data and string escape syntax.
    let mut rest = serde_json::from_str::<&RawValue>(input)?.get();
    let mut open: Vec<Container> = Vec::new();
    let bad = || Error::custom("Invalid JSON value");
    while let Some(&byte) = rest.as_bytes().first() {
        let item = match byte {
            b'{' | b'[' => {
                open.push(Container {
                    held: if byte == b'[' {
                        Value::Array(Vec::new())
                    } else {
                        Value::Object(Default::default())
                    },
                    key: None,
                });
                rest = &rest[1..];
                continue;
            }
            b'}' | b']' => {
                rest = &rest[1..];
                open.pop().ok_or_else(bad)?.held.take()
            }
            b' ' | b'\n' | b'\r' | b'\t' | b':' | b',' => {
                rest = &rest[1..];
                continue;
            }
            _ => {
                // Leave number policy, UTF-8 and surrogate pairs to Serde.
                let mut token = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
                let value = token.next().ok_or_else(bad)??;
                rest = &rest[token.byte_offset()..];
                value
            }
        };
        let Some(top) = open.last_mut() else {
            return Ok(item);
        };
        match &mut top.held {
            Value::Array(list) => list.push(item),
            Value::Object(map) => {
                if let Some(key) = top.key.take() {
                    if let Some(old) = map.insert(key, item) {
                        discard(old);
                    }
                } else if let Value::String(key) = item {
                    top.key = Some(key);
                } else {
                    return Err(bad());
                }
            }
            _ => return Err(bad()),
        }
    }
    Err(bad())
}

#[derive(Clone, Copy)]
pub(crate) enum Style {
    Pretty,
    Compact,
    Watch,
}

enum Part<'a> {
    Value(&'a Value),
    Before { key: Option<&'a str>, comma: bool },
    End(char),
}

pub(crate) fn format(value: &Value, style: Style) -> String {
    let mut out = String::new();
    let mut work = vec![Part::Value(value)];
    let mut depth = 0usize;
    let line = |out: &mut String, depth| {
        if matches!(style, Style::Pretty) {
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', depth * 2));
        }
    };
    while let Some(part) = work.pop() {
        match part {
            Part::Value(Value::Object(map)) if !map.is_empty() => {
                out.push('{');
                depth += 1;
                work.push(Part::End('}'));
                let mut entries = map.iter().collect::<Vec<_>>();
                if matches!(style, Style::Watch) {
                    entries.sort_unstable_by(|a, b| crate::watch::order(a.0, b.0));
                }
                for (index, (key, item)) in entries.into_iter().enumerate().rev() {
                    work.push(Part::Value(item));
                    work.push(Part::Before {
                        key: Some(key),
                        comma: index != 0,
                    });
                }
            }
            Part::Value(Value::Array(items)) if !items.is_empty() => {
                out.push('[');
                depth += 1;
                work.push(Part::End(']'));
                for (index, item) in items.iter().enumerate().rev() {
                    work.push(Part::Value(item));
                    work.push(Part::Before {
                        key: None,
                        comma: index != 0,
                    });
                }
            }
            Part::Value(Value::Number(n)) if matches!(style, Style::Watch | Style::Pretty) => {
                out.push_str(&crate::watch::number(n))
            }
            Part::Value(item) => out.push_str(&item.to_string()),
            Part::Before { key, comma } => {
                if comma {
                    out.push(',');
                }
                line(&mut out, depth);
                if let Some(k) = key {
                    out.push_str(&serde_json::to_string(k).expect("JSON key"));
                    out.push(':');
                    if matches!(style, Style::Pretty) {
                        out.push(' ');
                    }
                }
            }
            Part::End(c) => {
                depth -= 1;
                line(&mut out, depth);
                out.push(c);
            }
        }
    }
    out
}

/// Read directly from a JSON text deserializer. This is kept on the wire
/// types so ordinary serde_json::from_value callers keep their usual semantics.
pub(crate) fn raw<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Value, D::Error> {
    use serde::Deserialize;
    let text = <&RawValue>::deserialize(de)?;
    read(text.get()).map_err(D::Error::custom)
}

pub(crate) struct Body<'a>(pub &'a Value);
impl serde::Serialize for Body<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::Error;
        let text =
            RawValue::from_string(format(self.0, Style::Compact)).map_err(S::Error::custom)?;
        text.serialize(serializer)
    }
}

/// Copy an opaque value in postorder. No JSON roundtrip or recursion.
pub(crate) fn copy(root: &Value) -> Value {
    let mut values = Vec::new();
    let mut visits = vec![(root, false)];
    while let Some((v, close)) = visits.pop() {
        match v {
            Value::Array(a) if close => {
                let children = values.split_off(values.len() - a.len());
                values.push(Value::Array(children));
            }
            Value::Object(m) if close => {
                let entries = m
                    .keys()
                    .cloned()
                    .zip(values.drain(values.len() - m.len()..))
                    .collect();
                values.push(Value::Object(entries));
            }
            Value::Array(a) => {
                visits.push((v, true));
                visits.extend(a.iter().rev().map(|item| (item, false)));
            }
            Value::Object(m) => {
                visits.push((v, true));
                visits.extend(m.values().rev().map(|item| (item, false)));
            }
            _ => values.push(v.clone()),
        }
    }
    values.pop().expect("a single JSON value")
}

#[cfg(test)]
mod tests {
    use super::{Style, discard, format as encode, read};
    use crate::{reply_json, stable_text, watch_items};

    #[test]
    fn key_order_and_escaped_strings_match_services() {
        let raw =
            r#"{"2":"\\n","12":7,"a":true,"ok":[null,{},[],false,1e-7],"🧪":{"x":"⚡\n\t\""}}"#;
        let value = read(raw).unwrap();
        assert_eq!(
            encode(&value, Style::Compact),
            serde_json::to_string(&value).unwrap()
        );
        assert_eq!(
            encode(&value, Style::Pretty),
            serde_json::to_string_pretty(&value).unwrap()
        );
        assert_eq!(stable_text(&value), raw);
    }

    #[test]
    fn parser_encoder_and_cleanup_use_heap_for_open_containers() {
        let prefix = r#"{"x":["#.repeat(12_000);
        let suffix = "]}".repeat(12_000);
        let text = format!(r#"{prefix}{{"n":"\uD83D\uDE80","n":"🚀"}}{suffix}"#);
        let root = read(&text).unwrap();
        let expected = format!(r#"{prefix}{{"n":"🚀"}}{suffix}"#);
        assert_eq!(encode(&root, Style::Compact), expected);
        discard(root);
        let direct = format!(r#"{{"id":"w","event":{expected}}}"#);
        let batch = watch_items(&format!("{direct}\n{direct}"), "id", "event");
        assert_eq!(batch.items.len(), 1);
        assert_eq!(batch.items[0].version, expected);
        assert!(
            watch_items(&format!("{direct}\nbad"), "id", "")
                .problem
                .is_some()
        );
        let value = reply_json(&format!("Header\n{expected}\nDone")).unwrap();
        assert_eq!(stable_text(&value), expected);
        discard(value);
        assert!(read(&format!("[{expected},1e999]")).is_err());
        assert!(read(&format!("{{\"x\":{expected},}}")).is_err());
        assert!(read(&format!("{expected}\ntrue")).is_err());
        assert!(read(&format!("{prefix}true")).is_err());
    }
}
