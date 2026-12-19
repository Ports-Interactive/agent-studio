//! Dynamic workflow values travel through steps, checkpoints and trigger
//! queues. Ownership is shared while unchanged, including when a branch
//! fans out. Keep JSON handling independent of the caller's call stack.
use super::{Body, Style, copy, discard, format, read};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, value::RawValue};
use std::{fmt, ops::Deref, sync::Arc};

// This only chooses a codec. Both branches preserve the complete payload.
// Stay well below the decoder's stack limit even with an enclosing run.
fn needs_stack(root: &Value) -> bool {
    if !(root.is_array() || root.is_object()) {
        return false;
    }
    let mut open = vec![(root, 0)];
    while let Some((value, depth)) = open.pop() {
        if depth >= 40 {
            return true;
        }
        match value {
            Value::Array(a) => open.extend(a.iter().map(|child| (child, depth + 1))),
            Value::Object(m) => open.extend(m.values().map(|child| (child, depth + 1))),
            _ => {}
        }
    }
    false
}

struct Root {
    value: Value,
    nested: bool,
}
impl Drop for Root {
    fn drop(&mut self) {
        discard(self.value.take());
    }
}

/// The same JSON value on disk and over the network as in 1.x. Read with
/// deref, share across activations by cloning the handle.
#[derive(Clone)]
pub struct WorkflowValue(Arc<Root>);

impl WorkflowValue {
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn into_json(self) -> Value {
        match Arc::try_unwrap(self.0) {
            Ok(mut owned) => owned.value.take(),
            Err(other) => copy(&other.value),
        }
    }
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn to_json(&self) -> Value {
        copy(self)
    }
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn nested(&self) -> bool {
        self.0.nested
    }
    pub fn compact(&self) -> String {
        format(self, Style::Compact)
    }
    pub fn pretty(&self) -> String {
        format(self, Style::Pretty)
    }
}
impl From<Value> for WorkflowValue {
    fn from(value: Value) -> Self {
        let nested = needs_stack(&value);
        Self(Arc::new(Root { value, nested }))
    }
}
impl Deref for WorkflowValue {
    type Target = Value;
    fn deref(&self) -> &Value {
        &self.0.value
    }
}
impl fmt::Debug for WorkflowValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkflowValue").finish_non_exhaustive()
    }
}
impl PartialEq<Value> for WorkflowValue {
    fn eq(&self, other: &Value) -> bool {
        crate::store::exact_equal(self, other)
    }
}
impl PartialEq for WorkflowValue {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || crate::store::exact_equal(self, other)
    }
}
impl Serialize for WorkflowValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.nested {
            Body(self).serialize(serializer)
        } else {
            self.0.value.serialize(serializer)
        }
    }
}
impl<'de> Deserialize<'de> for WorkflowValue {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(de)?;
        read(raw.get())
            .map(Into::into)
            .map_err(serde::de::Error::custom)
    }
}

pub(crate) fn decode<T: serde::de::DeserializeOwned>(body: &Value) -> Result<T, String> {
    if needs_stack(body) {
        // Decoding a RawValue *from* an owned serde_json::Value would
        // stringify that value recursively. Use its text decoder here.
        serde_json::from_str(&format(body, Style::Compact))
            .map_err(|_| "Could not read the workflow.".into())
    } else {
        studio_domain::decode(copy(body))
    }
}

pub(crate) fn encode<T: Serialize>(body: &T) -> Result<WorkflowValue, String> {
    // The in-memory Value serializer decodes RawValue recursively. Its
    // success path avoids a text roundtrip for ordinary run journals.
    serde_json::to_value(body)
        .or_else(|_| read(&serde_json::to_string(body)?))
        .map(Into::into)
        .map_err(|_| "Could not encode the workflow.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LoopProgress, RunTrigger, StepOutput};

    #[test]
    fn typed_values_retain_null_absence_and_a_deep_branch_during_clone_and_restart() {
        use serde_json::json;
        let null: StepOutput = serde_json::from_value(json!({"json":null})).unwrap();
        assert!(null.json.as_deref().is_some_and(Value::is_null));
        assert_eq!(serde_json::to_value(&null).unwrap(), json!({"json":null}));
        let missing: StepOutput = serde_json::from_value(json!({})).unwrap();
        assert!(missing.json.is_none());
        let leaf = format!("{}42{}", "[".repeat(8192), "]".repeat(8192));
        let output = format!(r#"{{"json":{leaf}}}"#);
        let first: StepOutput = serde_json::from_str(&output).unwrap();
        let selected = first.json.clone().unwrap();
        let second = StepOutput {
            json: Some(selected.clone()),
            ..Default::default()
        };
        assert_eq!(first, second);
        let group = (
            first,
            second,
            RunTrigger {
                payload: Some(selected.clone()),
                ..Default::default()
            },
            LoopProgress {
                items: vec![selected],
                ..Default::default()
            },
        );
        let checkpoint = encode(&group).unwrap();
        let restored: (StepOutput, StepOutput, RunTrigger, LoopProgress) =
            decode(&checkpoint).unwrap();
        assert_eq!(restored, group);
        assert_eq!(restored.3.items[0].compact(), leaf);
        assert_eq!(serde_json::to_string(&restored.0).unwrap(), output);
        assert!(
            serde_json::from_str::<StepOutput>(&format!(r#"{{"json":{leaf},"text":[]}}"#)).is_err()
        );
        assert!(serde_json::from_str::<StepOutput>(&format!(r#"{{"json":{leaf}]"#)).is_err());
    }
}
