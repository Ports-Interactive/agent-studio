//! Interactive chat options. Restricted metadata requests never read them.
use crate::{DEFAULT_CLAUDE_INSTRUCTIONS, Meta, Properties, Provider, Settings};
use serde_json::{Value, value::RawValue};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Claude,
    Codex,
}

impl Scope {
    pub const ALL: [Self; 2] = [Self::Claude, Self::Codex];
    pub fn key(self) -> &'static str {
        match self {
            Self::Claude => "claudeInstructions",
            Self::Codex => "codexInstructions",
        }
    }
    pub fn provider(self) -> Provider {
        match self {
            Self::Claude => Provider::Claude,
            Self::Codex => Provider::Codex,
        }
    }
    pub fn default_text(self) -> &'static str {
        match self {
            Self::Claude => DEFAULT_CLAUDE_INSTRUCTIONS,
            Self::Codex => "",
        }
    }
    pub fn stored(self, draft: &str) -> Result<Option<String>, &'static str> {
        if draft.contains('\0') {
            return Err("Instructions cannot contain null characters.");
        }
        // Empty Claude text explicitly switches off the built-in guidance.
        let reset = match self {
            Self::Claude => draft == self.default_text(),
            Self::Codex => draft.trim().is_empty(),
        };
        Ok((!reset).then(|| draft.to_owned()))
    }
    pub fn read(self, meta: &Meta) -> Option<&str> {
        meta.get(self.key()).as_str()
    }
    pub fn replace(self, meta: &mut Meta, expected: Option<&str>, value: Option<String>) -> bool {
        if self.read(meta) != expected {
            return false;
        }
        if let Some(text) = value {
            meta.extra.insert(self.key().into(), Value::String(text));
        } else {
            meta.extra.remove(self.key());
        }
        true
    }
}

const INVALID_JSON: &str = "Enter valid JSON for the output schema.";
const INVALID_ROOT: &str = "JSON Schema must describe an object (\"type\": \"object\").";
const INVALID_FALLBACK: &str = "Enter distinct model aliases or IDs, separated by commas.";
const INVALID_BUDGET: &str = "Use a whole number.";

/// Validate only JSON syntax and the object root. A provider owns its schema
/// dialect. Borrow nested values to avoid a recursive parse of large schemas.
pub fn check_schema(text: &str) -> Result<(), &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    if !text.starts_with('{') {
        serde_json::from_str::<&RawValue>(text).map_err(|_| INVALID_JSON)?;
        return Err(INVALID_ROOT);
    }
    let root: HashMap<String, &RawValue> = serde_json::from_str(text).map_err(|_| INVALID_JSON)?;
    let kind = root.get("type").ok_or(INVALID_ROOT)?.get();
    if kind.starts_with('"')
        && serde_json::from_str::<String>(kind).ok().as_deref() == Some("object")
    {
        Ok(())
    } else {
        Err(INVALID_ROOT)
    }
}

pub fn fallback_models(text: &str) -> Result<Option<String>, &'static str> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let mut seen = HashSet::new();
    let mut result = String::with_capacity(text.len());
    for model in text.split(',').map(str::trim) {
        let id = model.strip_suffix("[1m]").unwrap_or(model);
        if !id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:/@-".contains(&b))
            || !seen.insert(model)
        {
            return Err(INVALID_FALLBACK);
        }
        if !result.is_empty() {
            result.push(',');
        }
        result.push_str(model);
    }
    Ok(Some(result))
}

pub fn thinking_budget(text: &str) -> Result<Option<u64>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if let Ok(tokens) = text.parse::<u64>() {
        return Ok(Some(tokens));
    }
    // The number input in 1.x also accepts 2.0 and 2e3.
    let tokens = text.parse::<f64>().map_err(|_| INVALID_BUDGET)?;
    if tokens >= 0. && tokens < u64::MAX as f64 && tokens.fract() == 0. {
        Ok(Some(tokens as u64))
    } else {
        Err(INVALID_BUDGET)
    }
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct ChatInstructions {
    pub instructions: String,
    pub schema: String,
    pub fallback: String,
    pub budget: String,
}

impl ChatInstructions {
    pub fn read(settings: &Settings) -> Self {
        Self {
            instructions: settings.instructions.clone(),
            schema: settings.string("outputSchema").into(),
            fallback: settings.string("fallbackModel").into(),
            budget: settings
                .get("maxThinkingTokens")
                .as_u64()
                .map(|v| v.to_string())
                .unwrap_or_default(),
        }
    }
    /// Preserve preferences, account selection and all unknown provider options.
    /// Work on a copy so an invalid field cannot leave a partial edit.
    pub fn apply(&self, current: &Settings) -> Result<Settings, &'static str> {
        let mut next = current.clone();
        next.instructions.clone_from(&self.instructions);
        for key in ["outputSchema", "fallbackModel", "maxThinkingTokens"] {
            next.extra.remove(key);
        }
        if current.provider != Provider::Gemini && !self.schema.trim().is_empty() {
            check_schema(&self.schema)?;
            next.extra
                .insert("outputSchema".into(), self.schema.trim().into());
        }
        if current.provider == Provider::Claude {
            if let Some(models) = fallback_models(&self.fallback)? {
                next.extra.insert("fallbackModel".into(), models.into());
            }
            if let Some(tokens) = thinking_budget(&self.budget)? {
                next.extra.insert("maxThinkingTokens".into(), tokens.into());
            }
        }
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_off_and_explicit_reset_are_different_for_claude() {
        let mut meta = Meta::default();
        let c = Scope::Claude;
        assert_eq!(
            meta.provider_instructions(Provider::Claude).as_deref(),
            Some(c.default_text())
        );
        assert!(c.replace(&mut meta, None, c.stored("").unwrap()));
        assert_eq!(c.read(&meta), Some(""));
        assert_eq!(meta.provider_instructions(Provider::Claude), None);
        assert!(c.replace(
            &mut meta,
            Some(""),
            c.stored(DEFAULT_CLAUDE_INSTRUCTIONS).unwrap()
        ));
        assert_eq!(c.read(&meta), None);
        assert_eq!(Scope::Codex.stored("  \n").unwrap(), None);
        assert_eq!(c.stored("  \n").unwrap().as_deref(), Some("  \n"));
        assert!(Scope::Codex.stored("\0").is_err());
    }

    #[test]
    fn compare_and_set_guards_both_saves_and_rollbacks() {
        let mut meta = Meta::default();
        let c = Scope::Codex;
        assert!(c.replace(&mut meta, None, c.stored("  existing\n").unwrap()));
        assert!(!c.replace(&mut meta, None, c.stored("local").unwrap()));
        assert!(c.replace(&mut meta, Some("  existing\n"), c.stored("remote").unwrap()));
        assert!(!c.replace(&mut meta, Some("  existing\n"), None));
        assert_eq!(
            meta.provider_instructions(Provider::Codex).as_deref(),
            Some("remote")
        );
        assert_eq!(meta.provider_instructions(Provider::Gemini), None);
    }

    #[test]
    fn schema_root_and_raw_format_do_not_restrict_the_providers_dialect() {
        for s in ["{", "0[]", "\"broken", "{\"type\":\"object\",\"items\":]}"] {
            assert_eq!(check_schema(s), Err(INVALID_JSON));
        }
        for s in [
            "null",
            "{}",
            "[]",
            "0",
            r#"{"type":["object"]}"#,
            r#"{"type":"string"}"#,
        ] {
            assert_eq!(check_schema(s), Err(INVALID_ROOT));
        }
        let schema = format!(
            r#"{{ "type":"obj\u0065ct", "custom":{}1{} }}"#,
            "[".repeat(5000),
            "]".repeat(5000)
        );
        let fields = ChatInstructions {
            schema: format!(" {schema}\n"),
            ..Default::default()
        };
        let initial = Settings {
            provider: Provider::Codex,
            ..Default::default()
        };
        let next = fields.apply(&initial).unwrap();
        assert_eq!(next.string("outputSchema"), schema);
        assert_eq!(ChatInstructions::default().apply(&next).unwrap(), initial);
    }

    #[test]
    fn claude_normalizes_aliases_and_keeps_zero_distinct_from_automatic() {
        for bad in [
            "a,A,a",
            "a,,b",
            ",",
            " a, ",
            "-flag",
            "@bad",
            "[1m]",
            "x[1M]",
            "x y",
            "x;run",
            "x[1m][1m]",
        ] {
            assert!(fallback_models(bad).is_err());
        }
        let mut current = Settings {
            provider: Provider::Claude,
            ..Default::default()
        };
        current.extra.insert("future".into(), json!(42));
        let draft = ChatInstructions {
            instructions: "\nKeep formatting.\n".into(),
            fallback: "  sonnet[1m], us.east:model/v_4@1-a  ".into(),
            budget: "0".into(),
            schema: r#"{"type":"object"}"#.into(),
        };
        let next = draft.apply(&current).unwrap();
        assert_eq!(
            next.string("fallbackModel"),
            "sonnet[1m],us.east:model/v_4@1-a"
        );
        assert_eq!(next.get("maxThinkingTokens"), &json!(0));
        assert_eq!(next.instructions, draft.instructions);
        assert_eq!(next.get("future"), &json!(42));
        for (text, want) in [
            ("", None),
            ("0", Some(0)),
            ("2e3", Some(2000)),
            ("2000000", Some(2_000_000)),
        ] {
            assert_eq!(thinking_budget(text), Ok(want));
        }
        for text in ["NaN", "infinity", "-1", "1.5"] {
            assert_eq!(thinking_budget(text), Err(INVALID_BUDGET));
        }
        let codex = draft
            .apply(&Settings {
                provider: Provider::Codex,
                ..current.clone()
            })
            .unwrap();
        assert!(codex.get("maxThinkingTokens").is_null() && codex.get("fallbackModel").is_null());
        let gemini = draft
            .apply(&Settings {
                provider: Provider::Gemini,
                ..current
            })
            .unwrap();
        assert!(gemini.get("outputSchema").is_null());
    }
}
