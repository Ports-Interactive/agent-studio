//! Saved values are provided as an ordinary object, or as its JSON text
//! when the object exceeds the recursive transfer codec. The screen must
//! always see its own values and keys with the original JSON types.
use serde::{Serialize, Serializer};
use serde_json::{Value, value::RawValue};
use std::collections::BTreeMap;

const INVALID: &str = "This screen's data is unreadable.";

fn object(text: &str) -> Result<&RawValue, String> {
    serde_json::from_str::<&RawValue>(text)
        .ok()
        .filter(|raw| raw.get().starts_with('{'))
        .ok_or_else(|| INVALID.into())
}

pub fn valid(values: &Value) -> bool {
    values.is_object() || values.as_str().is_some_and(|text| object(text).is_ok())
}

pub fn write<S: Serializer>(values: &Value, serializer: S) -> Result<S::Ok, S::Error> {
    if let Some(text) = values.as_str() {
        object(text)
            .map_err(serde::ser::Error::custom)?
            .serialize(serializer)
    } else {
        values.serialize(serializer)
    }
}

pub fn load<'a>(text: &'a str, key: &str) -> Result<&'a RawValue, String> {
    let map: BTreeMap<String, &RawValue> = serde_json::from_str(text).map_err(|_| INVALID)?;
    Ok(map.get(key).copied().unwrap_or(RawValue::NULL))
}

pub fn update(values: &mut Value, key: String, value: Value, encoded: bool) -> Result<(), String> {
    if !encoded && let Some(map) = values.as_object_mut() {
        if value.is_null() {
            map.remove(&key);
        } else {
            map.insert(key, value);
        }
        return Ok(());
    }
    let mut map: BTreeMap<String, Box<RawValue>> = match values {
        Value::Object(current) => current
            .iter()
            .map(|(k, v)| serde_json::value::to_raw_value(v).map(|raw| (k.clone(), raw)))
            .collect::<Result<_, _>>()
            .map_err(|_| INVALID)?,
        Value::String(text) => serde_json::from_str(text).map_err(|_| INVALID)?,
        _ => return Err(INVALID.into()),
    };
    let raw = if encoded {
        let Value::String(text) = value else {
            return Err(INVALID.into());
        };
        RawValue::from_string(text)
    } else {
        serde_json::value::to_raw_value(&value)
    }
    .map_err(|_| INVALID)?;
    if raw.get() == "null" {
        map.remove(&key);
    } else {
        map.insert(key, raw);
    }
    *values = Value::String(serde_json::to_string(&map).map_err(|_| INVALID)?);
    Ok(())
}
