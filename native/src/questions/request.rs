//! What an MCP server asks for, as the computer of its reply answers it (src/lib/elicitations.ts), and
//! the answer the entered values make. Only a receipt of it is ever saved: the message, the form,
//! the address and what the user enters stay in the window's memory.
use crate::model::Elicitation;
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The largest whole number either side counts exactly.
const LARGEST: f64 = 9_007_199_254_740_991.;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    #[serde(flatten)]
    pub receipt: Elicitation,
    pub message: SharedString,
    pub fields: Vec<Field>,
    pub url: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    String,
    Number,
    Integer,
    Boolean,
    /// Any of its options.
    Array,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Choice {
    pub value: SharedString,
    pub label: SharedString,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub key: SharedString,
    pub title: SharedString,
    pub description: SharedString,
    pub kind: Kind,
    pub required: bool,
    pub options: Vec<Choice>,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub min_items: Option<usize>,
    pub max_items: Option<usize>,
    /// `email`, `uri`, `date` or `date-time`.
    pub format: Option<SharedString>,
    pub pattern: Option<SharedString>,
    pub default: Option<Value>,
}

/// What the user entered in a field. A number stays as it is typed until it is sent.
#[derive(Clone, Debug, PartialEq)]
pub enum Entered {
    Text(SharedString),
    Answer(bool),
    Several(Vec<SharedString>),
}

pub type Values = BTreeMap<SharedString, Entered>;

impl Entered {
    /// A field's default, as the form begins with it.
    fn of(value: &Value) -> Option<Self> {
        Some(match value {
            Value::String(text) => Self::Text(text.clone().into()),
            Value::Number(number) => Self::Text(number.to_string().into()),
            Value::Bool(answer) => Self::Answer(*answer),
            Value::Array(items) => {
                let items = items.iter().filter_map(Value::as_str);
                Self::Several(items.map(|item| item.to_owned().into()).collect())
            }
            _ => return None,
        })
    }

    pub fn text(&self) -> SharedString {
        match self {
            Self::Text(text) => text.clone(),
            _ => SharedString::default(),
        }
    }
}

/// Whether a page may be opened for a server: over HTTPS, or on this computer, and never with a
/// login in its address (`safeElicitationUrl`).
fn is_safe(address: &str) -> bool {
    let Ok(url) = address.parse::<url::Url>() else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    url.username().is_empty()
        && url.password().is_none()
        && !host.is_empty()
        && (url.scheme() == "https"
            || (url.scheme() == "http" && matches!(host, "localhost" | "127.0.0.1" | "[::1]")))
}

impl Request {
    /// Whether it is what `receipt` tells of, in a shape the form can show.
    pub fn is_of(&self, receipt: &Elicitation) -> bool {
        let own = &self.receipt;
        let shape = match (&*own.mode, &self.url) {
            ("url", Some(address)) => self.fields.is_empty() && is_safe(address),
            ("form", None) => true,
            _ => false,
        };
        shape
            && own.status == "pending"
            && !self.message.is_empty()
            && own.id == receipt.id
            && own.run_id == receipt.run_id
            && own.mode == receipt.mode
            && own.server_name == receipt.server_name
    }

    /// What its form begins with.
    pub fn defaults(&self) -> Values {
        let fields = self.fields.iter();
        fields
            .filter_map(|field| {
                let begins = Entered::of(field.default.as_ref()?)?;
                Some((field.key.clone(), begins))
            })
            .collect()
    }
}

impl Field {
    /// The value it is sent with, or none where it takes no such thing.
    fn value(&self, entered: &Entered) -> Option<Value> {
        let within = |count: usize, least: Option<usize>, most: Option<usize>| {
            least.is_none_or(|least| count >= least) && most.is_none_or(|most| count <= most)
        };
        let offered = |value: &SharedString| {
            let mut options = self.options.iter();
            options.any(|option| option.value == *value)
        };
        match (self.kind, entered) {
            (Kind::Boolean, Entered::Answer(answer)) => Some((*answer).into()),
            (Kind::Array, Entered::Several(items)) => {
                (within(items.len(), self.min_items, self.max_items) && items.iter().all(offered))
                    .then(|| {
                        let items = items.iter().map(|item| Value::from(item.to_string()));
                        items.collect()
                    })
            }
            (Kind::String, Entered::Text(text)) => {
                let email = self.format.as_deref() != Some("email") || is_email(text);
                (within(text.chars().count(), self.min_length, self.max_length)
                    && (self.options.is_empty() || offered(text))
                    && email)
                    .then(|| text.to_string().into())
            }
            (Kind::Number | Kind::Integer, Entered::Text(text)) => {
                let number: f64 = text.trim().parse().ok()?;
                let whole = number.fract() == 0. && number.abs() <= LARGEST;
                let fits = number.abs() <= LARGEST
                    && (self.kind == Kind::Number || whole)
                    && self.minimum.is_none_or(|least| number >= least)
                    && self.maximum.is_none_or(|most| number <= most);
                if !fits {
                    return None;
                }
                // Whole numbers go without a fraction, as JavaScript writes them.
                Some(match whole {
                    true => (number as i64).into(),
                    false => number.into(),
                })
            }
            _ => None,
        }
    }

    /// The number a step up or down from `text` comes to, within its ends.
    pub fn stepped(&self, text: &str, up: bool) -> SharedString {
        let by = if up { 1. } else { -1. };
        let from: f64 = text.trim().parse().unwrap_or(0.);
        let next = from + by;
        let next = self.minimum.map_or(next, |least| next.max(least));
        let next = self.maximum.map_or(next, |most| next.min(most));
        next.to_string().into()
    }
}

/// An address as the browser's own field takes one: something either side of its one @.
fn is_email(text: &str) -> bool {
    let sides = text.split_once('@');
    sides.is_some_and(|(name, place)| !name.is_empty() && !place.is_empty() && !place.contains('@'))
        && !text.contains(char::is_whitespace)
}

/// The content the form is sent with, or what to put right first (`formContent`).
pub fn content(fields: &[Field], values: &Values) -> Result<Value, String> {
    let mut content = Map::new();
    for field in fields {
        let entered = values.get(&field.key).filter(|entered| {
            // Nothing typed is a text of its own, and no number, choice or answer.
            field.kind == Kind::String || **entered != Entered::Text(SharedString::default())
        });
        let Some(entered) = entered else {
            if field.required {
                return Err(format!("Enter {}.", field.title));
            }
            continue;
        };
        let value = field.value(entered);
        let value = value.ok_or_else(|| format!("Check {} and its input limits.", field.title))?;
        content.insert(field.key.to_string(), value);
    }
    Ok(Value::Object(content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn field(key: &str, kind: &str, more: Value) -> Field {
        let mut field = json!({
            "key": key, "title": key, "description": "", "kind": kind, "required": true,
            "options": [], "minLength": null, "maxLength": null, "minimum": null,
            "maximum": null, "minItems": null, "maxItems": null, "format": null, "pattern": null,
            "default": null,
        });
        let more = more.as_object().unwrap().clone();
        field.as_object_mut().unwrap().extend(more);
        serde_json::from_value(field).unwrap()
    }

    fn text(text: &str) -> Entered {
        Entered::Text(text.to_owned().into())
    }

    fn values(values: &[(&str, Entered)]) -> Values {
        let values = values.iter().cloned();
        values
            .map(|(key, value)| (key.to_owned().into(), value))
            .collect()
    }

    #[test]
    fn each_value_goes_as_the_kind_it_is() {
        let fields = [
            field("name", "string", json!({})),
            field("count", "integer", json!({})),
            field("share", "number", json!({})),
            field("enabled", "boolean", json!({})),
            field("__proto__", "string", json!({})),
            field("optional", "number", json!({ "required": false })),
        ];
        let entered = values(&[
            ("name", text("Ada")),
            ("count", text("0")),
            ("share", text("0.5")),
            ("enabled", Entered::Answer(false)),
            ("__proto__", text("literal")),
        ]);
        assert_eq!(
            content(&fields, &entered),
            Ok(
                json!({ "name": "Ada", "count": 0, "share": 0.5, "enabled": false,
                "__proto__": "literal" })
            )
        );
        assert_eq!(content(&fields, &Values::new()), Err("Enter name.".into()));
        let wrong = values(&[("count", text("1.5"))]);
        assert_eq!(
            content(&fields[1..2], &wrong),
            Err("Check count and its input limits.".into())
        );
    }

    #[test]
    fn what_a_field_allows_is_held_to() {
        let takes = |field: &Field, entered: Entered| {
            content(
                std::slice::from_ref(field),
                &values(&[(&field.key, entered)]),
            )
            .is_ok()
        };
        let name = field("name", "string", json!({ "minLength": 2, "maxLength": 3 }));
        assert!(takes(&name, text("Ad")) && takes(&name, text("ééé")));
        assert!(!takes(&name, text("A")) && !takes(&name, text("Adam")));
        // Nothing at all is a text, which this one is too short for.
        assert!(!takes(&name, text("")));
        let guests = field("guests", "integer", json!({ "minimum": 1, "maximum": 6 }));
        assert!(takes(&guests, text("6")) && !takes(&guests, text("7")));
        assert!(!takes(&guests, text("many")));
        assert_eq!(guests.stepped("6", true), "6");
        assert_eq!(guests.stepped("", true), "1");
        assert_eq!(guests.stepped("3", false), "2");
        let options = json!({ "options": [{ "value": "veg", "label": "Vegetarian" }] });
        let meal = field("meal", "string", options.clone());
        assert!(takes(&meal, text("veg")) && !takes(&meal, text("Vegetarian")));
        let extras = field("extras", "array", options);
        assert!(takes(&extras, Entered::Several(vec!["veg".into()])));
        assert!(!takes(&extras, Entered::Several(vec!["tea".into()])));
        let mail = field("mail", "string", json!({ "format": "email" }));
        assert!(takes(&mail, text("ada@example.com")) && !takes(&mail, text("ada")));
    }

    #[test]
    fn only_what_was_asked_for_shows() {
        let receipt: Elicitation = serde_json::from_value(json!({
            "id": "a", "runId": "run", "revision": 1, "status": "pending", "mode": "url",
            "serverName": "Booking",
        }))
        .unwrap();
        let request = |url: Value, more: Value| {
            let mut request = json!({
                "id": "a", "runId": "run", "revision": 1, "status": "pending", "mode": "url",
                "serverName": "Booking", "message": "Confirm", "fields": [], "url": url,
            });
            let more = more.as_object().unwrap().clone();
            request.as_object_mut().unwrap().extend(more);
            serde_json::from_value::<Request>(request).unwrap()
        };
        let safe = "https://example.com/verify?nonce=123";
        assert!(request(json!(safe), json!({})).is_of(&receipt));
        assert!(request(json!("http://127.0.0.1:4321/verify"), json!({})).is_of(&receipt));
        for address in [
            "javascript:alert(1)",
            "file:///private",
            "https://user:pass@example.com",
            "http://example.com",
        ] {
            assert!(
                !request(json!(address), json!({})).is_of(&receipt),
                "{address}"
            );
        }
        for other in [
            json!({ "id": "b" }),
            json!({ "serverName": "Another" }),
            json!({ "mode": "form" }),
            json!({ "runId": "earlier" }),
        ] {
            assert!(!request(json!(safe), other).is_of(&receipt));
        }
    }

    #[test]
    fn a_form_begins_with_its_defaults() {
        let request: Request = serde_json::from_value(json!({
            "id": "a", "runId": "run", "revision": 1, "status": "pending", "mode": "form",
            "serverName": "Booking", "message": "Confirm", "url": null,
            "fields": [
                { "key": "guests", "title": "Guests", "description": "", "kind": "integer",
                    "required": true, "options": [], "default": 2 },
                { "key": "seat", "title": "Seat", "description": "", "kind": "boolean",
                    "required": true, "options": [], "default": false },
                { "key": "name", "title": "Name", "description": "", "kind": "string",
                    "required": true, "options": [] },
            ],
        }))
        .unwrap();
        let defaults = request.defaults();
        assert_eq!(defaults["guests"], text("2"));
        assert_eq!(defaults["seat"], Entered::Answer(false));
        assert!(!defaults.contains_key("name"));
    }
}
