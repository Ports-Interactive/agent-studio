//! Files a message names with `@` and Codex's apps with `$` (src/lib/mentions.ts): the one being
//! written at the caret, those a text still holds, and where they were chosen. Offsets are bytes of
//! the text.
use crate::model::{ChatSettings, Location, Mention};
use agent_studio_core::mentions::{Mention as Checked, valid};
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    App,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::App => "app",
        }
    }
}

/// A mention being written: its sign and what follows it, with the text it takes the place of.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub kind: Kind,
    pub written: String,
    pub start: usize,
    pub end: usize,
}

/// What ends a mention that is in no quotes.
fn ends(letter: char) -> bool {
    letter.is_whitespace() || matches!(letter, '"' | '`' | '(' | ')' | '[' | ']')
}

/// The mention the caret is in, or none within code or after a letter, as in an address.
pub fn query(text: &str, caret: usize) -> Option<Query> {
    let before = text.get(..caret)?;
    if before.matches('`').count() % 2 == 1 {
        return None;
    }
    let opens = |at: usize| {
        let ahead = text[..at].chars().next_back();
        ahead.is_none_or(|letter| letter.is_whitespace() || matches!(letter, '(' | '['))
    };
    let reaches = |raw: &str| match raw.strip_prefix('"') {
        Some(quoted) => !quoted.contains(['"', '\n']),
        None => !raw.contains(ends),
    };
    // The first sign whose words reach the caret: quotes may hold another.
    let mut signs = before.char_indices();
    let (start, sign) = signs.find(|(at, letter)| {
        matches!(letter, '@' | '$') && opens(*at) && reaches(&before[at + 1..])
    })?;
    let raw = &before[start + 1..];
    let kind = if sign == '@' { Kind::File } else { Kind::App };
    let named = |raw: &str| {
        let mut letters = raw.chars();
        let first = letters.next();
        first.is_none_or(|first| first.is_ascii_alphabetic() || first == '_')
            && letters.all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-'))
    };
    if kind == Kind::App && !named(raw) {
        return None;
    }
    let after = &text[caret..];
    let tail = match raw.starts_with('"') {
        true => match after.find(['"', '\n']) {
            Some(at) if after[at..].starts_with('"') => at + 1,
            // A quote that is not closed on its line ends where it is.
            Some(_) => 0,
            None => after.len(),
        },
        false => after.find(ends).unwrap_or(after.len()),
    };
    Some(Query {
        kind,
        written: raw.strip_prefix('"').unwrap_or(raw).to_owned(),
        start,
        end: caret + tail,
    })
}

/// Whether `text` holds the mention `token` by itself, not as a part of a longer word.
pub fn holds(text: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let ends = |letter: char| {
        letter.is_whitespace()
            || matches!(letter, ')' | ']' | ',' | ';' | '!' | '?')
            || (letter == '.' && token.starts_with('$'))
    };
    let mut from = 0;
    while let Some(at) = text[from..].find(token) {
        let (start, end) = (from + at, from + at + token.len());
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if before.is_none_or(|letter| letter.is_whitespace() || matches!(letter, '(' | '['))
            && after.is_none_or(ends)
        {
            return true;
        }
        from = start + text[start..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// The mentions `text` still holds, each once.
pub fn kept(text: &str, mentions: &[Mention]) -> Vec<Mention> {
    let mut kept: Vec<Mention> = Vec::new();
    for mention in mentions {
        let known = kept.iter().any(|known| known.token == mention.token);
        if !known && holds(text, &mention.token) {
            kept.push(mention.clone());
        }
    }
    kept
}

/// Whether a saved mention is one a message can carry (`mentionSchema`).
pub fn is_valid(mention: &Mention) -> bool {
    valid(&Checked {
        kind: mention.kind.to_string(),
        name: mention.name.to_string(),
        path: mention.path.to_string(),
        token: mention.token.to_string(),
    })
}

/// Where mentions are chosen: the account, folder and chat. Those of another place are chosen
/// again. Every device writes it the same, since drafts carry it (`contextKey`).
pub fn scope(
    settings: &ChatSettings,
    location: Option<&Location>,
    chat: Option<&str>,
    scratch: &str,
) -> String {
    let location = location.filter(|location| location.has_folder());
    let place = json!([
        settings.provider.id(),
        "",
        settings.connection_id,
        location.map(|location| &location.computer_id),
        location.map(|location| &location.environment_id),
        location.map(Location::execution),
        location.map(|location| &location.path),
        chat,
        false,
    ]);
    match chat {
        Some(chat) => format!("{place}{chat}"),
        None => format!("{place}scratch:{scratch}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mention(kind: &str, name: &str, path: &str, token: &str) -> Mention {
        let [kind, name, path, token] =
            [kind, name, path, token].map(|part| part.to_owned().into());
        Mention {
            kind,
            name,
            path,
            token,
        }
    }

    fn file() -> Mention {
        let path = "/project/src/my file.ts";
        mention("file", "src/my file.ts", path, "@\"src/my file.ts\"")
    }

    fn app() -> Mention {
        mention("app", "Demo App", "app://demo-id", "$demo-app")
    }

    #[test]
    fn the_token_around_the_caret_is_found_and_not_in_code_or_addresses() {
        let at =
            |text: &str, caret| query(text, caret).map(|q| (q.kind, q.written, q.start, q.end));
        let file = |written: &str, start, end| Some((Kind::File, written.to_owned(), start, end));
        assert_eq!(at("Review @src/file.ts next", 11), file("src", 7, 19));
        assert_eq!(at("Review @\"my file.ts\" next", 12), file("my ", 7, 20));
        assert_eq!(at("Use $demo", 9).unwrap().0, Kind::App);
        assert_eq!(at("(@a", 3), file("a", 1, 3));
        assert_eq!(at("é @src", 7), file("src", 3, 7));
        for text in ["a@b", "`@src", "```\n@file", "cost $1.00", "Use @done next"] {
            assert_eq!(at(text, text.len()), None, "{text}");
        }
        // A quote left open takes the rest of its line only where it is the last.
        assert_eq!(at("@\"my file", 9), file("my file", 0, 9));
        assert_eq!(at("@\"my\nnext", 4), file("my", 0, 4));
    }

    #[test]
    fn mentions_go_with_their_tokens() {
        let text = format!("Read {} and {}.", file().token, app().token);
        assert_eq!(kept(&text, &[file(), app(), file()]), [file(), app()]);
        assert!(kept("$demo-app-other @\"src/my file.ts.old\"", &[file(), app()]).is_empty());
        assert!(!holds("email$demo-app", "$demo-app"));
        assert!(!holds("@src/file.ts.bak", "@src/file.ts"));
        assert!(holds("@a @a.b @a", "@a"));
    }

    #[test]
    fn only_a_mention_a_message_can_carry_is_kept() {
        assert!(is_valid(&file()) && is_valid(&app()));
        let with = |of: Mention, path: &str| Mention {
            path: path.to_owned().into(),
            ..of
        };
        assert!(!is_valid(&with(file(), "relative")));
        assert!(!is_valid(&with(app(), "https://app")));
        assert!(!is_valid(&with(app(), "app://x?secret=y")));
        assert!(!is_valid(&mention("tool", "x", "/x", "@x")));
    }

    #[test]
    fn a_place_is_written_as_every_device_writes_it() {
        let settings = ChatSettings {
            provider: crate::model::Provider::Codex,
            connection_id: Some("c1".into()),
            model: "gpt".into(),
            ..ChatSettings::default()
        };
        let folder = Location {
            computer_id: "pc".into(),
            environment_id: "win".into(),
            path: r"C:\atlas".into(),
            ..Location::default()
        };
        assert_eq!(
            scope(&settings, Some(&folder), None, "s1"),
            r#"["codex","","c1","pc","win","win","C:\\atlas",null,false]scratch:s1"#
        );
        // Standalone is no place of its own.
        let standalone = Location {
            path: "".into(),
            ..folder
        };
        assert_eq!(
            scope(&settings, Some(&standalone), Some("chat"), ""),
            r#"["codex","","c1",null,null,null,null,"chat",false]chat"#
        );
    }
}
