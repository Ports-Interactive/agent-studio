//! JSON that every build of the core writes the same, for the fingerprints it saves.
//!
//! `serde_json` writes an object's keys sorted, unless any crate of the program asks it to keep
//! them as they came (`preserve_order`), as the ones Agent Studio 2.0's window is built on do. What
//! is saved as a fingerprint must not hang on that: 2.0.0 took every chat of 1.x for one of another
//! account, computer or folder (reported 2026-12-24).
use serde::{Serialize, Serializer};
use serde_json::Value;
use std::collections::BTreeMap;

/// A value written with the keys of its objects sorted.
pub struct Sorted<'a>(pub &'a Value);

impl Serialize for Sorted<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Object(fields) => {
                serializer.collect_map(by_name(fields).into_iter().map(|(k, v)| (k, Sorted(v))))
            }
            Value::Array(items) => serializer.collect_seq(items.iter().map(Sorted)),
            plain => plain.serialize(serializer),
        }
    }
}

/// The fields of an object in the order of their names, as whatever goes through them in turn
/// needs: a CLI can list the same ones in another order each time.
pub fn by_name<'a>(
    fields: impl IntoIterator<Item = (&'a String, &'a Value)>,
) -> BTreeMap<&'a String, &'a Value> {
    fields.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn objects_are_written_by_the_names_of_their_fields_at_every_depth() {
        let written = |value: &Value| serde_json::to_string(&Sorted(value)).unwrap();
        assert_eq!(
            written(&json!({"b": {"d": 1.0, "c": [{"z": null, "y": "é\n"}]}, "a": true})),
            r#"{"a":true,"b":{"c":[{"y":"é\n","z":null}],"d":1.0}}"#
        );
        // As a build whose maps are sorted writes the value itself.
        let sorted = json!({"a": [], "b": {}, "c": -7});
        assert_eq!(written(&sorted), sorted.to_string());
    }
}
