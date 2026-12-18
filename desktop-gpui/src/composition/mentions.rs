//! Composer identities are local to one chat, account and folder. A raw token
//! typed by a person is text. Only a catalog selection adds a native reference.
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashSet, ops::Range, sync::LazyLock};
use studio_domain::{Draft, Fields, Location, Provider, Settings};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    File,
    App,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mention {
    pub kind: Kind,
    pub name: String,
    pub path: String,
    pub token: String,
}

pub(super) fn clean(value: &str) -> bool {
    !value.is_empty() && !value.bytes().any(|b| b < 32 || b == 127)
}
fn whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}
impl Mention {
    pub(super) fn valid(&self) -> bool {
        if ![&self.name, &self.path, &self.token]
            .into_iter()
            .all(|s| clean(s))
        {
            return false;
        }
        match self.kind {
            Kind::App => {
                let word = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
                self.path
                    .strip_prefix("app://")
                    .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| word(b) || b == b'.'))
                    && self
                        .token
                        .strip_prefix('$')
                        .is_some_and(|token| !token.is_empty() && token.bytes().all(word))
            }
            Kind::File => {
                let path = self.path.as_bytes();
                let absolute = self.path.starts_with('/')
                    || self.path.starts_with(r"\\")
                    || matches!(path, [letter,b':', b'/'|b'\\', ..] if letter.is_ascii_alphabetic());
                let quoted = self
                    .name
                    .chars()
                    .any(|c| whitespace(c) || matches!(c, '(' | ')' | '[' | ']' | '\x60'));
                absolute
                    && !self.name.contains('"')
                    && self.token
                        == if quoted {
                            format!("@\"{}\"", self.name)
                        } else {
                            format!("@{}", self.name)
                        }
            }
        }
    }
    pub(super) fn matches(&self, q: &Query) -> bool {
        self.kind == q.kind
            && (q.kind == Kind::File
                || format!("{} {}", self.name, self.token)
                    .to_lowercase()
                    .contains(&q.term.to_lowercase()))
    }
}

#[derive(Default, Debug, Clone, Deserialize)]
pub(super) struct ResultSet {
    pub entries: Vec<Mention>,
    pub truncated: bool,
    pub notice: String,
}
impl ResultSet {
    pub(super) fn parse(data: Value, kind: Kind) -> Result<Self, String> {
        let error = "Could not read mention results.";
        let result: Self = serde_json::from_value(data).map_err(|_| error)?;
        if !result
            .entries
            .iter()
            .all(|item| item.kind == kind && item.valid())
        {
            return Err(error.into());
        }
        Ok(result)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Query {
    pub kind: Kind,
    pub term: String,
    /// Byte positions in the original UTF-8 input, including any tail after
    /// the caret, so completion changes only the token being edited.
    pub range: Range<usize>,
}
impl Query {
    /// The v1 relay validates these two fields as required and nullable.
    /// Omitting a missing folder or conversation is accepted by the native
    /// Option arguments, but invalid on the wire.
    pub(super) fn request(&self, mut lookup: Value) -> Value {
        let fields = lookup
            .as_object_mut()
            .expect("Workspace lookup is an object");
        fields.entry("conversationId").or_insert(Value::Null);
        fields.entry("location").or_insert(Value::Null);
        fields.insert("kind".to_owned(), json!(self.kind));
        fields.insert("query".to_owned(), json!(self.search()));
        lookup
    }
    pub(super) fn search(&self) -> &str {
        match self.kind {
            Kind::App => "",
            Kind::File => &self.term,
        }
    }
    pub(super) fn supported(&self, provider: Provider) -> bool {
        provider == Provider::Codex || provider == Provider::Claude && self.kind == Kind::File
    }
    pub(super) fn write(&self, text: &str, item: &Mention) -> (String, usize) {
        let rest = &text[self.range.end..];
        let mut replacement = item.token.clone();
        let space = rest.chars().next().filter(|c| whitespace(*c));
        if space.is_none() {
            replacement.push(' ');
        }
        let caret = self.range.start + replacement.len() + space.map(char::len_utf8).unwrap_or(0);
        (replacement, caret)
    }
}
pub(super) fn query(text: &str, caret: usize) -> Option<Query> {
    let before = text.get(..caret)?;
    if !before.contains(['@', '$']) {
        return None;
    }
    static START: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?:\A|[\s\u{feff}(\[])([@$])("[^"\n]*|[^\s\u{feff}"\x60()\[\]]*)\z"#).unwrap()
    });
    let candidate = START.captures(before)?;
    if before.bytes().filter(|&c| c == b'\x60').count() % 2 == 1 {
        return None;
    }
    let start = candidate.get(1)?.start();
    let raw = candidate.get(2)?.as_str();
    let kind = if &candidate[1] == "@" {
        Kind::File
    } else {
        Kind::App
    };
    if kind == Kind::App
        && !raw.is_empty()
        && raw.bytes().enumerate().any(|(i, c)| {
            !(c.is_ascii_alphabetic() || c == b'_' || i > 0 && (c == b'-' || c.is_ascii_digit()))
        })
    {
        return None;
    }
    let after = &text[caret..];
    let (term, tail) = if let Some(term) = raw.strip_prefix('"') {
        let tail = match after.find(['"', '\n']) {
            Some(n) if after.as_bytes()[n] == b'"' => n + 1,
            Some(_) => 0,
            None => after.len(),
        };
        (term, tail)
    } else {
        (
            raw,
            after
                .find(|c| whitespace(c) || matches!(c, '"' | '\x60' | '(' | ')' | '[' | ']'))
                .unwrap_or(after.len()),
        )
    };
    Some(Query {
        kind,
        term: term.into(),
        range: start..caret + tail,
    })
}

pub(super) fn has(text: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let mut offset = 0;
    while let Some(n) = text[offset..].find(token) {
        let start = offset + n;
        let left = text[..start].chars().next_back();
        let right = text[start + token.len()..].chars().next();
        if left.is_none_or(|c| whitespace(c) || matches!(c, '(' | '['))
            && right.is_none_or(|c| {
                whitespace(c)
                    || matches!(c, ')' | ']' | ',' | ';' | '!' | '?')
                    || c == '.' && token.starts_with('$')
            })
        {
            return true;
        }
        offset = start + token.chars().next().unwrap().len_utf8();
    }
    false
}

/// Match 1.x contextKey with an empty model. Changing a model on one
/// account is harmless, changing the account or execution folder is not.
pub(super) fn scope(s: &Settings, folder: Option<&Location>, key: &str) -> String {
    let folder = folder.filter(|item| !item.path.is_empty());
    let chat = key.strip_prefix("chat:");
    let mut result = json!([
        s.provider.id(),
        "",
        s.connection_id,
        folder.map(|l| &l.computer_id),
        folder.map(|l| &l.environment_id),
        folder.map(|l| l
            .execution_environment_id
            .as_ref()
            .unwrap_or(&l.environment_id)),
        folder.map(|l| &l.path),
        chat,
        false
    ])
    .to_string();
    result.push_str(chat.unwrap_or(key));
    result
}

#[derive(Default, Debug, Clone, PartialEq)]
pub(super) struct References {
    pub selected: Vec<Mention>,
    pub stale: Vec<String>,
}
impl References {
    pub(super) fn read(draft: Option<&Draft>, scope: &str, text: &str) -> Self {
        let Some(draft) = draft else {
            return Self::default();
        };
        let mut out = Self::default();
        if let Some(items) = draft.extra.get("staleMentions").and_then(Value::as_array) {
            out.stale
                .extend(items.iter().filter_map(Value::as_str).map(String::from));
        }
        if let Some(items) = draft.extra.get("mentions").and_then(Value::as_array) {
            let same = draft.extra.get("mentionScope").and_then(Value::as_str) == Some(scope);
            out.merge(items, same);
        }
        out.retain(text);
        out
    }
    pub(super) fn retain(&mut self, text: &str) {
        let mut seen = HashSet::new();
        self.selected
            .retain(|m| has(text, &m.token) && seen.insert(m.token.clone()));
        seen.clear();
        self.stale
            .retain(|token| has(text, token) && seen.insert(token.clone()));
    }
    pub(super) fn merge(&mut self, items: &[Value], same: bool) {
        for value in items {
            if same
                && let Ok(item) = serde_json::from_value::<Mention>(value.clone())
                && item.valid()
            {
                self.selected.push(item);
            } else if let Some(token) = value.get("token").and_then(Value::as_str) {
                self.stale.push(token.to_string());
            }
        }
    }
    pub(super) fn choose(&mut self, selected: Mention, provider: Provider) {
        self.stale.retain(|token| *token != selected.token);
        self.selected.retain(|m| m.token != selected.token);
        if provider == Provider::Codex {
            self.selected.push(selected);
        }
    }
    pub(super) fn details(&self, scope: &str) -> Fields {
        let mut fields = Fields::new();
        if !self.selected.is_empty() {
            fields.insert("mentions".into(), json!(self.selected));
            fields.insert("mentionScope".into(), json!(scope));
        }
        if !self.stale.is_empty() {
            fields.insert("staleMentions".into(), json!(self.stale));
        }
        fields
    }
    pub(super) fn inputs(&self, provider: Provider) -> Result<Vec<Value>, String> {
        if !self.stale.is_empty() {
            return Err(
                "The mention selection changed. Choose those mentions again, or remove their text."
                    .into(),
            );
        }
        Ok(self
            .selected
            .iter()
            .filter(|_| provider == Provider::Codex)
            .map(|m| json!(m))
            .collect())
    }
}
