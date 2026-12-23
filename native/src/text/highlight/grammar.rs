//! highlight.js's grammars, as `src/lib/native-text.test.ts` records them once compiled: each a list
//! of modes, which share the expressions they begin and end by.
use regress::Regex;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{
    collections::HashMap,
    sync::{LazyLock, OnceLock},
};

/// A language's grammar.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grammar {
    pub ignores_case: bool,
    unicode: bool,
    /// Scopes this language calls by another name.
    scopes: HashMap<String, String>,
    expressions: Vec<Expression>,
    pub modes: Vec<Mode>,
}

/// Something that begins within another and ends by itself.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mode {
    pub scope: Option<String>,
    pub begin_scope: Option<Scopes>,
    pub end_scope: Option<Scopes>,
    pub begin: Option<usize>,
    pub end: Option<usize>,
    /// What may end it or, where it ends with them, those that hold it.
    pub terminator: Option<usize>,
    pub illegal: Option<usize>,
    /// What a word is here, and which of them are known, by their scopes.
    pub words: Option<usize>,
    #[serde(deserialize_with = "keywords")]
    pub keywords: HashMap<String, String>,
    pub contains: Vec<usize>,
    /// The mode that begins where this one ended.
    pub starts: Option<usize>,
    /// The language all of it is in.
    pub language: Option<String>,
    pub on_begin: Option<Check>,
    pub on_end: Option<Check>,
    #[serde(rename = "flags", deserialize_with = "flags")]
    pub does: Flags,
}

/// What a mode's first or last text is, whole or group by group.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Scopes {
    Whole(String),
    Groups(Vec<(usize, Option<String>)>),
}

/// What a grammar has a function for.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub enum Check {
    #[serde(rename = "at the start")]
    AtStart,
    #[serde(rename = "keep")]
    Keep,
    #[serde(rename = "keep either")]
    KeepEither,
    #[serde(rename = "as kept")]
    AsKept,
    #[serde(rename = "after no dot")]
    AfterNoDot,
    #[serde(rename = "a tag")]
    Tag,
}

#[derive(Default)]
pub struct Flags {
    pub skip: bool,
    pub exclude_begin: bool,
    pub exclude_end: bool,
    pub return_begin: bool,
    pub return_end: bool,
    pub ends_with_parent: bool,
    pub ends_parent: bool,
}

fn flags<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Flags, D::Error> {
    let names = Vec::<String>::deserialize(from)?;
    let has = |name: &str| names.iter().any(|own| own == name);
    Ok(Flags {
        skip: has("skip"),
        exclude_begin: has("excludeBegin"),
        exclude_end: has("excludeEnd"),
        return_begin: has("returnBegin"),
        return_end: has("returnEnd"),
        ends_with_parent: has("endsWithParent"),
        ends_parent: has("endsParent"),
    })
}

/// The scope of each word, from the words of each scope.
fn keywords<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<HashMap<String, String>, D::Error> {
    let scopes = HashMap::<String, String>::deserialize(from)?;
    let words = scopes.iter().flat_map(|(scope, words)| {
        words
            .split(' ')
            .map(move |word| (word.to_owned(), scope.clone()))
    });
    Ok(words.collect())
}

/// An expression, made ready the first time something looks for it.
#[derive(Deserialize)]
#[serde(from = "String")]
struct Expression {
    source: String,
    anywhere: OnceLock<Option<Regex>>,
    at_start: OnceLock<Option<Regex>>,
}

impl From<String> for Expression {
    fn from(source: String) -> Self {
        Self {
            source,
            anywhere: OnceLock::new(),
            at_start: OnceLock::new(),
        }
    }
}

impl Grammar {
    /// How many expressions it has.
    pub fn count(&self) -> usize {
        self.expressions.len()
    }

    /// The scope as this language's styles call it.
    pub fn alias<'a>(&'a self, scope: &'a str) -> &'a str {
        self.scopes.get(scope).map_or(scope, String::as_str)
    }

    fn compiled(&self, source: &str, lines: bool) -> Option<Regex> {
        let flags = [(lines, "m"), (self.ignores_case, "i"), (self.unicode, "u")];
        let flags: String = flags
            .iter()
            .filter_map(|(on, flag)| on.then_some(*flag))
            .collect();
        let made = Regex::with_flags(source, flags.as_str());
        debug_assert!(made.is_ok(), "{source}: {made:?}");
        made.ok()
    }

    /// Finds expression `number` in a text.
    pub fn expression(&self, number: usize) -> Option<&Regex> {
        let own = &self.expressions[number];
        own.anywhere
            .get_or_init(|| self.compiled(&own.source, true))
            .as_ref()
    }

    /// Finds expression `number` where a text begins alone.
    pub fn expression_at_start(&self, number: usize) -> Option<&Regex> {
        let own = &self.expressions[number];
        own.at_start
            .get_or_init(|| self.compiled(&format!("^(?m:{})", own.source), false))
            .as_ref()
    }

    /// Makes every expression ready.
    pub fn prepare(&self) {
        for mode in &self.modes {
            let ends = [mode.begin, mode.terminator, mode.illegal, mode.words];
            for number in ends.into_iter().flatten() {
                self.expression(number);
            }
            if let Some(end) = mode.end {
                self.expression_at_start(end);
            }
        }
    }
}

/// A grammar as it is recorded, read once some code is in its language.
struct Recorded {
    text: &'static RawValue,
    read: OnceLock<Option<Grammar>>,
}

static GRAMMARS: LazyLock<HashMap<String, Recorded>> = LazyLock::new(|| {
    let grammars: HashMap<String, &'static RawValue> =
        serde_json::from_str(include_str!("grammars.json")).unwrap_or_default();
    let recorded = |text| Recorded {
        text,
        read: OnceLock::new(),
    };
    grammars
        .into_iter()
        .map(|(name, text)| (name, recorded(text)))
        .collect()
});

static ALIASES: LazyLock<HashMap<String, &'static str>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct Aliases {
        aliases: Vec<String>,
    }
    let mut names = HashMap::new();
    for (name, recorded) in GRAMMARS.iter() {
        let own = serde_json::from_str::<Aliases>(recorded.text.get());
        for alias in own.into_iter().flat_map(|own| own.aliases) {
            names.insert(alias, name.as_str());
        }
    }
    names
});

/// The language `label` names, in small letters (`hljs.getLanguage`).
pub fn language(label: &str) -> Option<&'static str> {
    match GRAMMARS.get_key_value(label) {
        Some((name, _)) => Some(name),
        None => ALIASES.get(label).copied(),
    }
}

/// The grammar of a language by its own name.
pub fn grammar(language: &str) -> Option<&'static Grammar> {
    let recorded = GRAMMARS.get(language)?;
    let read = || {
        let read = serde_json::from_str(recorded.text.get());
        debug_assert!(read.is_ok(), "{language}: {:?}", read.as_ref().err());
        read.ok()
    };
    recorded.read.get_or_init(read).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_grammar_is_read_and_its_expressions_are_known() {
        assert!(GRAMMARS.len() >= 37);
        for name in GRAMMARS.keys() {
            let grammar = grammar(name).unwrap();
            grammar.prepare();
            for own in &grammar.expressions {
                let made = [&own.anywhere, &own.at_start];
                let failed = |made: &&OnceLock<Option<Regex>>| matches!(made.get(), Some(None));
                assert!(!made.iter().any(failed), "{name}: {}", own.source);
            }
        }
        assert_eq!(language("ts"), Some("typescript"));
        assert_eq!(language("pwsh"), Some("powershell"));
        assert_eq!(language("mermaid"), None);
    }
}
