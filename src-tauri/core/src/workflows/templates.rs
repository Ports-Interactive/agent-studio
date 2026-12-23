//! The text of a workflow step's fields: `{{research.output}}`, `{{input.topic}}`, `{{item.name}}`,
//! as src/lib/workflow-templates.ts reads it. Values are put in once, never evaluated, and a missing
//! one becomes empty text.
use super::js;
use regex::Regex;
use serde_json::Value;
use std::{ops::Range, sync::OnceLock};

/// What JavaScript's `\s` matches, for patterns of the `regex` crate.
const SPACE: &str = r"[\s\x{feff}&&[^\x{85}]]";

/// A value as text: objects and lists as indented JSON (`valueText`).
pub fn value_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => js::json_number(number),
        Some(Value::Bool(value)) => value.to_string(),
        Some(value) => js::pretty(value),
    }
}

fn placeholder() -> &'static Regex {
    static PLACEHOLDER: OnceLock<Regex> = OnceLock::new();
    PLACEHOLDER.get_or_init(|| Regex::new(r"\{\{([^{}]*)\}\}").expect("the pattern is valid"))
}

/// Where each `{{…}}` of a text stands, and the path in it.
pub fn placeholders(text: &str) -> impl Iterator<Item = (Range<usize>, &str)> {
    placeholder().captures_iter(text).map(|found| {
        let path = found.get(1).map_or("", |path| path.as_str());
        (found.get_match().range(), js::trim(path))
    })
}

/// The text with each `{{…}}` replaced by what `resolve` gives for it (`renderTemplate`).
pub fn render(text: &str, mut resolve: impl FnMut(&str) -> Option<Value>) -> String {
    placeholder()
        .replace_all(text, |found: &regex::Captures| {
            value_text(resolve(js::trim(&found[1])).as_ref())
        })
        .into_owned()
}

/// A part of a JSON value by its path, `items.0.name` (`valueAt`).
pub fn value_at<'a>(value: Option<&'a Value>, path: &[&str]) -> Option<&'a Value> {
    let mut current = value?;
    for part in path {
        current = match current {
            Value::Array(items) => {
                let index = js::parse_number(part).filter(|index| index.fract() == 0.0)?;
                let index = if index < 0.0 {
                    items.len() as f64 + index
                } else {
                    index
                };
                if index < 0.0 || index >= items.len() as f64 {
                    return None;
                }
                &items[index as usize]
            }
            Value::Object(fields) => fields.get(*part)?,
            _ => return None,
        };
    }
    Some(current)
}

/// The JSON a reply holds: all of it, or its first fenced JSON block, or the outermost object or
/// list in it (`replyJson`).
pub fn reply_json(text: &str) -> Option<Value> {
    static FENCE: OnceLock<Regex> = OnceLock::new();
    let read = |source: &str| serde_json::from_str::<Value>(source).ok();
    if let Some(whole) = read(js::trim(text)) {
        return Some(whole);
    }
    let fence = FENCE.get_or_init(|| {
        Regex::new(&format!(r"```(?:json)?{SPACE}*\n([\s\S]*?)\n```"))
            .expect("the pattern is valid")
    });
    if let Some(fenced) = fence.captures(text).and_then(|found| read(&found[1])) {
        return Some(fenced);
    }
    for (open, close) in [('{', '}'), ('[', ']')] {
        if let (Some(start), Some(end)) = (text.find(open), text.rfind(close)) {
            if end > start {
                if let Some(inner) = read(&text[start..=end]) {
                    return Some(inner);
                }
            }
        }
    }
    None
}

/// The one list an object holds, if it holds just one.
fn only_list(value: &Value) -> Option<&Vec<Value>> {
    let mut lists = value.as_object()?.values().filter_map(Value::as_array);
    let first = lists.next()?;
    lists.next().is_none().then_some(first)
}

/// A loop's items: a JSON list, a list inside JSON text, or the text's non-empty lines
/// (`loopItems`).
pub fn loop_items(value: Option<&Value>) -> Vec<Value> {
    static MARK: OnceLock<Regex> = OnceLock::new();
    match value {
        Some(Value::Array(items)) => return items.clone(),
        Some(value @ Value::Object(_)) => {
            return only_list(value).cloned().unwrap_or(vec![value.clone()])
        }
        _ => {}
    }
    let text = value_text(value);
    if js::trim(&text).is_empty() {
        return Vec::new();
    }
    match reply_json(&text) {
        Some(Value::Array(items)) => return items,
        Some(json) => {
            if let Some(items) = only_list(&json) {
                return items.clone();
            }
        }
        None => {}
    }
    let mark = MARK.get_or_init(|| {
        Regex::new(&format!(r"^{SPACE}*(?:[-*•]|[0-9]+[.)]){SPACE}+"))
            .expect("the pattern is valid")
    });
    js::lines(&text)
        .map(|line| js::trim(&mark.replace(line, "")).to_owned())
        .filter(|line| !line.is_empty())
        .map(Value::from)
        .collect()
}

fn number(text: &str) -> Option<f64> {
    if js::trim(text).is_empty() {
        return None;
    }
    js::parse_number(&js::trim(text).replace(',', "")).filter(|value| value.is_finite())
}

fn truthy(text: &str) -> bool {
    let text = js::trim(text).to_lowercase();
    !["", "false", "no", "0", "null", "undefined", "off"].contains(&text.as_str())
}

/// Whether a Condition step's comparison holds (`conditionHolds`).
pub fn condition_holds(op: &str, left: &str, right: &str, ignore_case: bool) -> bool {
    let fold = |text: &str| {
        if ignore_case {
            text.to_lowercase()
        } else {
            text.to_owned()
        }
    };
    match op {
        "contains" => fold(left).contains(&fold(right)),
        "notContains" => !fold(left).contains(&fold(right)),
        "equals" => js::trim(&fold(left)) == js::trim(&fold(right)),
        "notEquals" => js::trim(&fold(left)) != js::trim(&fold(right)),
        "matches" => regress::Regex::with_flags(right, if ignore_case { "iu" } else { "u" })
            .is_ok_and(|pattern| pattern.find(left).is_some()),
        "greater" | "less" => match (number(left), number(right)) {
            (Some(left), Some(right)) if op == "greater" => left > right,
            (Some(left), Some(right)) => left < right,
            _ => false,
        },
        "empty" => js::trim(left).is_empty(),
        "notEmpty" => !js::trim(left).is_empty(),
        "true" => truthy(left),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_go_into_a_text_once() {
        let value = json!({"name": "Ada", "list": [1, {"b": 2}], "none": null, "on": true});
        let resolve = |path: &str| {
            let path: Vec<&str> = path.split('.').collect();
            value_at(Some(&value), &path).cloned()
        };
        assert_eq!(
            render(
                "Hi {{ name }}, {{list.0}}/{{list.-1.b}} {{on}}{{none}}{{gone}}.",
                resolve
            ),
            "Hi Ada, 1/2 true."
        );
        assert_eq!(render("{{{name}}} {{a{b}}", resolve), "{Ada} {{a{b}}");
        assert_eq!(
            render("{{list}}", resolve),
            "[\n  1,\n  {\n    \"b\": 2\n  }\n]"
        );
        // What a value holds is never read as a template.
        assert_eq!(render("{{x}}", |_| Some(json!("{{name}}"))), "{{name}}");
    }

    #[test]
    fn a_reply_gives_its_json_and_a_loop_its_items() {
        assert_eq!(reply_json(" [1, 2] "), Some(json!([1, 2])));
        assert_eq!(
            reply_json("Here:\n```json\n{\"a\": 1}\n```\nDone."),
            Some(json!({"a": 1}))
        );
        assert_eq!(
            reply_json("It is {\"a\": [2]} as asked"),
            Some(json!({"a": [2]}))
        );
        assert_eq!(reply_json("nothing here"), None);
        let items = |value: Value| loop_items(Some(&value));
        assert_eq!(
            items(json!({"files": ["a", "b"], "count": 2})),
            [json!("a"), json!("b")]
        );
        assert_eq!(
            items(json!({"a": [], "b": []})),
            [json!({"a": [], "b": []})]
        );
        assert_eq!(
            items(json!("- one\r\n2) two\n\n* three")),
            [json!("one"), json!("two"), json!("three")]
        );
        assert!(items(json!(" \n ")).is_empty());
        assert!(loop_items(None).is_empty());
        assert_eq!(items(json!(5)), [json!("5")]);
    }

    #[test]
    fn conditions_compare_as_their_step_says() {
        assert!(condition_holds(
            "contains",
            "Approved by Ada",
            "approved",
            true
        ));
        assert!(!condition_holds("contains", "Approved", "approved", false));
        assert!(condition_holds("equals", " Yes ", "yes", true));
        assert!(condition_holds("greater", "1,200", "900", true));
        assert!(!condition_holds("greater", "many", "900", true));
        assert!(condition_holds("matches", "PR #42 is ready", r"#\d+", true));
        assert!(!condition_holds("matches", "x", "(", true));
        assert!(
            condition_holds("true", "yes", "", true) && !condition_holds("true", " Off ", "", true)
        );
        assert!(
            condition_holds("empty", " ", "", true) && condition_holds("notEmpty", "a", "", true)
        );
    }
}
