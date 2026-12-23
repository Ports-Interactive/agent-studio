use std::borrow::Cow;
use std::sync::Arc;

use schemars::{JsonSchema, json_schema};

/// The OpenType features that can be configured for a given font.
#[derive(Clone, Eq, PartialEq, Hash)]
pub struct FontFeatures(pub Arc<Vec<(String, u32)>>);

impl Default for FontFeatures {
    /// Shares one empty list, since a default `TextStyle` is built many times per frame.
    fn default() -> Self {
        static EMPTY: std::sync::LazyLock<Arc<Vec<(String, u32)>>> =
            std::sync::LazyLock::new(|| Arc::new(Vec::new()));
        Self(EMPTY.clone())
    }
}

/// Names letter spacing among a font's features: no OpenType feature, whose names have four letters.
const LETTER_SPACING: &str = "letter-spacing";
/// Names an optical size among them, first, as the spacing is last.
const OPTICAL_SIZE: &str = "optical-size";
/// What one em of letter spacing, or a thousandth of an optical size, is kept as.
const EM: f32 = 100_000.0;

impl FontFeatures {
    /// These features with every letter `em` further apart, or closer together below zero, as CSS
    /// `letter-spacing` sets them. Text is shaped and measured with it, like any other feature.
    pub fn with_letter_spacing(&self, em: f32) -> Self {
        let value = (em * EM).round() as i32;
        let spacing = (value != 0).then(|| (LETTER_SPACING.into(), value as u32));
        // Last, where `tag_value_list` leaves it out.
        let kept = match self.0.as_slice() {
            [kept @ .., (name, _)] if name == LETTER_SPACING => kept,
            kept => kept,
        };
        Self(Arc::new(kept.iter().cloned().chain(spacing).collect()))
    }

    /// These features with a variable font drawn for text of `size` pixels, whatever size it has, as
    /// CSS `font-variation-settings` sets `opsz`: such a font may otherwise be drawn for another.
    pub fn with_optical_size(&self, size: f32) -> Self {
        let own = (OPTICAL_SIZE.into(), (size * EM / 1000.0).round() as u32);
        let others = self.0.iter().filter(|(name, _)| name != OPTICAL_SIZE);
        // First, where `tag_value_list` leaves it out.
        Self(Arc::new([own].into_iter().chain(others.cloned()).collect()))
    }

    /// The size a variable font is drawn for, if `with_optical_size` said one.
    pub fn optical_size(&self) -> Option<f32> {
        match self.0.first() {
            Some((name, value)) if name == OPTICAL_SIZE => Some(*value as f32 * 1000.0 / EM),
            _ => None,
        }
    }

    /// How much further apart letters are set, in em: 0 unless `with_letter_spacing` said so.
    pub fn letter_spacing(&self) -> f32 {
        match self.0.last() {
            Some((name, value)) if name == LETTER_SPACING => *value as i32 as f32 / EM,
            _ => 0.0,
        }
    }

    /// Disables `calt`.
    pub fn disable_ligatures() -> Self {
        Self(Arc::new(vec![("calt".into(), 0)]))
    }

    /// Get the tag name list of the font OpenType features
    /// only enabled or disabled features are returned
    pub fn tag_value_list(&self) -> &[(String, u32)] {
        let features = match self.0.as_slice() {
            [features @ .., (name, _)] if name == LETTER_SPACING => features,
            features => features,
        };
        match features {
            [(name, _), features @ ..] if name == OPTICAL_SIZE => features,
            features => features,
        }
    }

    /// Returns whether the `calt` feature is enabled.
    ///
    /// Returns `None` if the feature is not present.
    pub fn is_calt_enabled(&self) -> Option<bool> {
        self.0
            .iter()
            .find(|(feature, _)| feature == "calt")
            .map(|(_, value)| *value == 1)
    }
}

impl std::fmt::Debug for FontFeatures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("FontFeatures");
        for (tag, value) in self.tag_value_list() {
            debug.field(tag, value);
        }
        if self.letter_spacing() != 0.0 {
            debug.field(LETTER_SPACING, &self.letter_spacing());
        }
        if let Some(size) = self.optical_size() {
            debug.field(OPTICAL_SIZE, &size);
        }

        debug.finish()
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum FeatureValue {
    Bool(bool),
    Number(serde_json::Number),
}

impl<'de> serde::Deserialize<'de> for FontFeatures {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::{MapAccess, Visitor};
        use std::fmt;

        struct FontFeaturesVisitor;

        impl<'de> Visitor<'de> for FontFeaturesVisitor {
            type Value = FontFeatures;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a map of font features")
            }

            fn visit_map<M>(self, mut access: M) -> Result<Self::Value, M::Error>
            where
                M: MapAccess<'de>,
            {
                let mut feature_list = Vec::new();

                while let Some((key, value)) =
                    access.next_entry::<String, Option<FeatureValue>>()?
                {
                    if !is_valid_feature_tag(&key) {
                        log::error!("Incorrect font feature tag: {}", key);
                        continue;
                    }
                    if let Some(value) = value {
                        match value {
                            FeatureValue::Bool(enable) => {
                                if enable {
                                    feature_list.push((key, 1));
                                } else {
                                    feature_list.push((key, 0));
                                }
                            }
                            FeatureValue::Number(value) => {
                                if value.is_u64() {
                                    feature_list.push((key, value.as_u64().unwrap() as u32));
                                } else {
                                    log::error!(
                                        "Incorrect font feature value {} for feature tag {}",
                                        value,
                                        key
                                    );
                                    continue;
                                }
                            }
                        }
                    }
                }

                Ok(FontFeatures(Arc::new(feature_list)))
            }
        }

        let features = deserializer.deserialize_map(FontFeaturesVisitor)?;
        Ok(features)
    }
}

impl serde::Serialize for FontFeatures {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;

        let mut map = serializer.serialize_map(None)?;

        for (tag, value) in self.tag_value_list() {
            map.serialize_entry(tag, value)?;
        }

        map.end()
    }
}

impl JsonSchema for FontFeatures {
    fn schema_name() -> Cow<'static, str> {
        "FontFeatures".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        json_schema!({
            "type": "object",
            "patternProperties": {
                "[0-9a-zA-Z]{4}$": {
                    "type": ["boolean", "integer"],
                    "minimum": 0,
                    "multipleOf": 1
                }
            },
            "additionalProperties": false
        })
    }
}

fn is_valid_feature_tag(tag: &str) -> bool {
    tag.len() == 4 && tag.chars().all(|c| c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod letter_spacing_tests {
    use super::*;

    #[test]
    fn letter_spacing_is_kept_beside_the_features_a_font_is_asked_for() {
        let kerned = FontFeatures(Arc::new(vec![("kern".into(), 1)]));
        assert_eq!(kerned.letter_spacing(), 0.0);
        let tighter = kerned.with_letter_spacing(-0.022);
        assert_eq!(tighter.letter_spacing(), -0.022);
        // No font sees it as a feature of its own.
        assert_eq!(tighter.tag_value_list(), kerned.tag_value_list());
        assert_ne!(tighter, kerned);
        // Another takes its place, and none leaves the features as they were.
        assert_eq!(tighter.with_letter_spacing(0.06).letter_spacing(), 0.06);
        assert_eq!(tighter.with_letter_spacing(0.0), kerned);
        // So is an optical size, whichever is set first.
        let sized = tighter.with_optical_size(14.0);
        assert_eq!(sized.optical_size(), Some(14.0));
        assert_eq!(sized.letter_spacing(), -0.022);
        assert_eq!(sized.tag_value_list(), kerned.tag_value_list());
        assert_eq!(
            kerned.with_optical_size(14.0).with_letter_spacing(-0.022),
            sized
        );
        assert_eq!(kerned.optical_size(), None);
    }
}
