//! What a file of context says of itself: what it is about, why it is there, which files it is for and
//! what it leads to.
use super::{
    kinds::{Agent, Kind},
    tokens::tokens,
};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::LazyLock};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub bytes: u64,
    pub chars: u64,
    pub lines: u64,
    pub tokens: u64,
    /// Which text it is, whatever file holds it.
    pub hash: [u8; 12],
    /// What its head calls it and says it is about.
    pub name: Option<String>,
    pub about: Option<String>,
    /// The line that says why it was written.
    pub why: Option<String>,
    /// Which session of its agent it came from.
    pub session: Option<String>,
    /// The files it is for, where it names any.
    pub paths: Vec<String>,
    /// The files it names, each as it does: `other-note`, `other-note.md`, `docs/x.md`.
    pub links: Vec<String>,
}

/// The head of a text between two lines of dashes, and the text below it.
pub fn parted(text: &str) -> (Option<&str>, &str) {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut at = 0;
    let mut begins = None;
    for line in text.split_inclusive('\n') {
        let dashes = line.trim_end() == "---";
        match begins {
            None if dashes => begins = Some(at + line.len()),
            None => return (None, text),
            Some(from) if dashes => return (Some(&text[from..at]), &text[at + line.len()..]),
            Some(_) => {}
        }
        at += line.len();
    }
    (None, text)
}

/// A value as YAML writes one in a line.
fn plain(value: &str) -> String {
    let value = value.trim();
    let within = |quote: char| {
        let own = value.strip_prefix(quote)?.strip_suffix(quote)?;
        Some(own)
    };
    if let Some(own) = within('"') {
        return own.replace("\\\"", "\"").replace("\\\\", "\\");
    }
    if let Some(own) = within('\'') {
        return own.replace("''", "'");
    }
    // What follows a sharp is a remark.
    value
        .split(" #")
        .next()
        .unwrap_or(value)
        .trim_end()
        .to_owned()
}

/// The fields of a head, those within another one too: a memory has its session under `metadata`.
fn fields(head: &str) -> HashMap<&str, Vec<String>> {
    static FIELD: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^(\s*)([\w-]+):(?:\s+(.*))?$").expect("a field"));
    let mut found: HashMap<&str, Vec<String>> = HashMap::new();
    let mut lines = head.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(own) = FIELD.captures(line.trim_end()) else {
            continue;
        };
        let (depth, name) = (own[1].len(), own.get(2).map_or("", |name| name.as_str()));
        let value = own.get(3).map_or("", |value| value.as_str().trim());
        let mut values = Vec::new();
        // Its text goes on below: folded into one line, or as it stands.
        let block = value.starts_with(['>', '|']);
        if block || value.is_empty() {
            let mut below = Vec::new();
            while let Some(next) = lines.peek() {
                let deep = next.len() - next.trim_start().len();
                let item = next.trim_start().strip_prefix("- ");
                let stays = next.trim().is_empty() || deep > depth || item.is_some();
                if !stays || !block && item.is_none() {
                    break;
                }
                below.push(match item.filter(|_| !block) {
                    Some(item) => plain(item),
                    None => next.trim().to_owned(),
                });
                lines.next();
            }
            match block {
                true => values.push(below.join(" ").trim().to_owned()),
                false => values = below,
            }
        } else if let Some(list) = value
            .strip_prefix('[')
            .and_then(|own| own.strip_suffix(']'))
        {
            values = apart(list).iter().map(|own| plain(own)).collect();
        } else {
            // A long one may go on in the lines below it.
            let mut whole = value.to_owned();
            while let Some(next) = lines.peek() {
                let deep = next.len() - next.trim_start().len();
                if deep <= depth || FIELD.is_match(next) || next.trim_start().starts_with("- ") {
                    break;
                }
                whole.push(' ');
                whole.push_str(next.trim());
                lines.next();
            }
            values.push(plain(&whole));
        }
        values.retain(|value| !value.is_empty());
        found.entry(name).or_insert(values);
    }
    found
}

/// The parts of a list written in a line, whose braces may hold commas: `src/*.{ts,js}, docs/**`.
fn apart(list: &str) -> Vec<&str> {
    let (mut deep, mut from, mut parts) = (0, 0, Vec::new());
    for (at, c) in list.char_indices() {
        match c {
            '{' => deep += 1,
            '}' => deep -= 1,
            ',' if deep <= 0 => {
                parts.push(&list[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&list[from..]);
    parts.retain(|part| !part.trim().is_empty());
    parts
}

/// Why it was written, where it says so: what follows `**Why:**`, to the end of that paragraph.
fn why(body: &str) -> Option<String> {
    static WHY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?m)^(?:[-*]\s+)?\*\*Why:?\*\*:?[ \t]*").expect("a why")
    });
    let from = WHY.find(body)?.end();
    let mut lines = body[from..].lines();
    let mut said = vec![lines.next()?.trim()];
    // Up to an empty line, or one that begins something else.
    let on = lines.map(str::trim);
    said.extend(on.take_while(|line| !line.is_empty() && !line.starts_with(['#', '-', '*', '|'])));
    let said = said.join(" ").trim().to_owned();
    (!said.is_empty()).then_some(said)
}

/// The files a text names: `[[note]]`, `[Note](note.md)`, `` `rule.md` `` and `@docs/more.md`, each once.
pub fn links(body: &str) -> Vec<String> {
    static LINK: LazyLock<regex::Regex> = LazyLock::new(|| {
        let link = r"\[\[([^\[\]|#\n]+)(?:[|#][^\[\]\n]*)?\]\]|\]\(<?([^()<>\s]+?\.mdc?)(?:#[^()\s]*)?>?\)|`([^`\s]+?\.mdc?)`|(?:^|\s)@([\w./~-]+\.mdc?)\b";
        regex::Regex::new(link).expect("a link")
    });
    let mut found: Vec<String> = Vec::new();
    for own in LINK.captures_iter(body) {
        let Some(name) = own.iter().skip(1).flatten().next() else {
            continue;
        };
        let name = name.as_str().trim();
        // A page of the web is none of these files, and a wildcard is many.
        if name.contains("://") || name.contains(['*', '{', '<']) || name.is_empty() {
            continue;
        }
        if !found.iter().any(|known| known == name) {
            found.push(name.to_owned());
        }
    }
    found
}

impl Told {
    pub fn of(text: &str, kind: Kind, agent: Agent) -> Self {
        let (head, body) = parted(text);
        let mut head = head.map(fields).unwrap_or_default();
        let mut one = |name: &str| head.remove(name).and_then(|own| own.into_iter().next());
        let (name, about) = (one("name"), one("description"));
        let session = one("originSessionId");
        let paths = match kind {
            Kind::Rule => head.remove("paths").or(head.remove("globs")),
            _ => None,
        };
        // Several may stand in one text: `paths: src/**, docs/**`.
        let paths = paths.unwrap_or_default();
        let paths = paths.iter().flat_map(|own| apart(own));
        let hash = Sha256::digest(text.as_bytes());
        Self {
            bytes: text.len() as u64,
            chars: text.chars().count() as u64,
            lines: text.trim_end().split('\n').count() as u64,
            tokens: tokens(text, agent),
            hash: hash[..12].try_into().unwrap_or_default(),
            name,
            about,
            why: why(body),
            session,
            paths: paths.map(plain).collect(),
            links: links(body),
        }
    }

    /// Which version of its file this is, as whoever changes it says it saw it (`memories::files`).
    pub fn version(&self) -> String {
        self.hash.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(text: &str) -> Told {
        Told::of(text, Kind::Memory, Agent::Claude)
    }

    #[test]
    fn a_memory_says_what_it_is_about_and_why() {
        let own = told("---\nname: work-here\ndescription: \"Say \\\"yes\\\": then go\"\nmetadata:\n  node_type: memory\n  originSessionId: 68229b43\n---\n\nWork here.\n\n**Why:** They asked\nfor it twice.\n**How to apply:** Always, see [[other-note]] and [Third](third.md).\n");
        assert_eq!(own.name.as_deref(), Some("work-here"));
        assert_eq!(own.about.as_deref(), Some("Say \"yes\": then go"));
        assert_eq!(own.session.as_deref(), Some("68229b43"));
        assert_eq!(own.why.as_deref(), Some("They asked for it twice."));
        assert_eq!(own.links, ["other-note", "third.md"]);
        assert_eq!(own.version().len(), 24);
        // A text that merely begins with a rule across has no head.
        assert_eq!(told("---\nno end").about, None);
        assert_eq!(told("Plain.\n---\nname: x\n---\n").name, None);
    }

    #[test]
    fn a_skill_says_in_several_lines_what_it_is_for() {
        let folded = told("---\nname: draw\ndescription: >-\n  Draws a picture\n  of anything.\nlicense: MIT\n---\nBody");
        assert_eq!(
            folded.about.as_deref(),
            Some("Draws a picture of anything.")
        );
        let goes_on =
            told("---\ndescription: Draws a picture\n  of anything.\nname: draw\n---\nBody");
        assert_eq!(
            goes_on.about.as_deref(),
            Some("Draws a picture of anything.")
        );
        assert_eq!(goes_on.name.as_deref(), Some("draw"));
    }

    #[test]
    fn a_rule_says_for_which_files_it_is() {
        let of = |head: &str| {
            let text = format!("---\n{head}\n---\nBody");
            Told::of(&text, Kind::Rule, Agent::Claude).paths
        };
        assert_eq!(
            of("paths:\n  - \"src/**\"\n  - docs/*.md # all"),
            ["src/**", "docs/*.md"]
        );
        assert_eq!(of("paths:\n- a.rs\n- b.rs"), ["a.rs", "b.rs"]);
        assert_eq!(
            of("paths: src/**/*.{ts,js}, docs/**"),
            ["src/**/*.{ts,js}", "docs/**"]
        );
        assert_eq!(
            of("paths: [\"a/{b,c}.rs\", 'd.rs']"),
            ["a/{b,c}.rs", "d.rs"]
        );
        assert!(of("name: x").is_empty());
        // Those of any other file are none of a rule.
        assert!(told("---\npaths: src/**\n---\n").paths.is_empty());
    }

    #[test]
    fn the_files_a_text_names_are_told_once() {
        let own = told("`rules.md` and `docs/A B.md`, @docs/more.md, [x](https://a.b/c.md), [y](a.md#part), [[note|that]], [[note]], `*.md`, `rules.md`, mail me@there.md");
        assert_eq!(own.links, ["rules.md", "docs/more.md", "a.md", "note"]);
    }
}
