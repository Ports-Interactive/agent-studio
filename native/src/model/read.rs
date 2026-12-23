//! Saved data as the window reads it: a part that is not what this version knows is left out and
//! the rest stays, as the page's schemas leave parts out (`safeParse`).
use serde::{
    Deserialize, Deserializer,
    de::{DeserializeOwned, IgnoredAny, SeqAccess, Visitor},
};
use serde_json::{Value, value::RawValue};
use std::marker::PhantomData;

/// `text` as a `T`, or none.
pub fn json<T: DeserializeOwned>(text: &str) -> Option<T> {
    known(serde_json::from_str(text))
}

/// `value` as a `T`, or none.
pub fn value<T: DeserializeOwned>(value: Value) -> Option<T> {
    known(serde_json::from_value(value))
}

fn known<T>(read: serde_json::Result<T>) -> Option<T> {
    #[cfg(test)]
    if let Err(error) = &read {
        lost::note::<T>(error);
    }
    read.ok()
}

/// What was left out on this thread, for the check that nothing the user has saved is.
#[cfg(test)]
pub mod lost {
    use std::{any::type_name, cell::RefCell, collections::BTreeMap};

    pub type Lost = BTreeMap<String, usize>;

    thread_local!(static LOST: RefCell<Lost> = RefCell::default());

    pub fn note<T>(error: &serde_json::Error) {
        let said = error.to_string();
        let why = said.split(" at line ").next().unwrap_or_default();
        let kind = type_name::<T>().rsplit("::").next().unwrap_or_default();
        LOST.with_borrow_mut(|lost| *lost.entry(format!("{kind}: {why}")).or_default() += 1);
    }

    pub fn taken() -> Lost {
        LOST.take()
    }
}

/// A part that may be missing or unknown.
pub fn maybe<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    from: D,
) -> Result<Option<T>, D::Error> {
    let raw = Option::<Box<RawValue>>::deserialize(from)?;
    Ok(raw.and_then(|raw| json(raw.get())))
}

/// The parts of a list this version knows, or none where it is no list.
pub fn each<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Vec<T>, D::Error> {
    struct Items<T>(PhantomData<T>);
    impl<'de, T: DeserializeOwned> Visitor<'de> for Items<T> {
        type Value = Vec<T>;

        fn expecting(&self, text: &mut std::fmt::Formatter) -> std::fmt::Result {
            text.write_str("a list")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Vec<T>, A::Error> {
            let mut items = Vec::with_capacity(list.size_hint().unwrap_or(0));
            while let Some(raw) = list.next_element::<Box<RawValue>>()? {
                items.extend(json(raw.get()));
            }
            Ok(items)
        }

        fn visit_unit<E>(self) -> Result<Vec<T>, E> {
            Ok(Vec::new())
        }

        fn visit_none<E>(self) -> Result<Vec<T>, E> {
            Ok(Vec::new())
        }

        fn visit_some<D: Deserializer<'de>>(self, from: D) -> Result<Vec<T>, D::Error> {
            from.deserialize_any(self)
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Vec<T>, A::Error> {
            while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            Ok(Vec::new())
        }

        fn visit_str<E>(self, _: &str) -> Result<Vec<T>, E> {
            Ok(Vec::new())
        }

        fn visit_bool<E>(self, _: bool) -> Result<Vec<T>, E> {
            Ok(Vec::new())
        }

        fn visit_u64<E>(self, _: u64) -> Result<Vec<T>, E> {
            Ok(Vec::new())
        }

        fn visit_i64<E>(self, _: i64) -> Result<Vec<T>, E> {
            Ok(Vec::new())
        }

        fn visit_f64<E>(self, _: f64) -> Result<Vec<T>, E> {
            Ok(Vec::new())
        }
    }
    from.deserialize_any(Items(PhantomData))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, PartialEq, Deserialize)]
    struct Holder {
        #[serde(default, deserialize_with = "maybe")]
        one: Option<u32>,
        #[serde(default, deserialize_with = "each")]
        many: Vec<u32>,
    }

    #[test]
    fn what_is_unknown_is_left_out_alone() {
        let read = |text: &str| json::<Holder>(text).unwrap();
        assert_eq!(read(r#"{"one":3,"many":[1,2]}"#).many, [1, 2]);
        assert_eq!(read(r#"{"one":"x","many":[1,"y",2]}"#), {
            Holder {
                one: None,
                many: vec![1, 2],
            }
        });
        for none in ["{}", r#"{"one":null,"many":null}"#, r#"{"many":{"a":1}}"#] {
            assert_eq!(read(none), Holder::default());
        }
    }
}
