//! What a file tells an agent, by where it lies and what it is called.
use crate::memories;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A CLAUDE.md or an AGENTS.md.
    Instructions,
    /// The list an agent keeps of its memories, `MEMORY.md`.
    List,
    Rule,
    Memory,
    Skill,
}

/// When its text reaches a model.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Loads {
    /// As a chat begins, whatever that is about.
    Start,
    /// Once the agent works on certain files.
    Touch,
    /// When the agent looks it up.
    Look,
    /// When it is used. What it is about is told at every start.
    Use,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }
}

/// `path` with slashes alone, one between two names each.
pub fn slashed(path: &str) -> String {
    memories::slashed(path)
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether the parts of a slashed path hold `folder` with `within` beneath, in a CLI's own folder or in
/// that of an account that keeps to itself.
fn holds(path: &str, agent: &str, within: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let is = |at: usize, name: &str| {
        let part = parts.get(at);
        part.is_some_and(|part| part.eq_ignore_ascii_case(name))
    };
    let dotted = format!(".{agent}");
    (0..parts.len()).any(|at| {
        is(at, &dotted) && is(at + 1, within)
            || is(at, "profiles") && is(at + 1, agent) && is(at + 3, within)
    })
}

/// What the file at a slashed path is to an agent, none for one that tells it nothing.
pub fn kind_of(path: &str) -> Option<Kind> {
    let name = file_name(path).to_ascii_lowercase();
    let text = name.strip_suffix(".md").or(name.strip_suffix(".mdc"));
    let stem = text.filter(|stem| !stem.is_empty())?;
    if memories::folder_of(path).is_some() {
        return Some(match memories::is_list(path) {
            true => Kind::List,
            false => Kind::Memory,
        });
    }
    match stem {
        "skill" => Some(Kind::Skill),
        "claude" | "claude.local" | "agents" | "agents.override" => Some(Kind::Instructions),
        _ if holds(path, "claude", "rules") => Some(Kind::Rule),
        _ => None,
    }
}

/// Which agent alone reads the instructions of this name.
pub fn agent_of(name: &str) -> Agent {
    match name.to_ascii_lowercase().starts_with("agents") {
        true => Agent::Codex,
        false => Agent::Claude,
    }
}

/// The key Claude Code keeps a folder's sessions and memories under: its path with every character but
/// letters and digits a dash.
pub fn project_key(path: &str) -> String {
    let plain = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    path.encode_utf16()
        .map(|unit| char::from_u32(unit.into()).map_or('-', plain))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_told_by_its_place_and_its_name() {
        for (path, kind) in [
            ("C:/work/app/CLAUDE.md", Some(Kind::Instructions)),
            ("/home/me/app/src/AGENTS.md", Some(Kind::Instructions)),
            ("C:/work/app/CLAUDE.local.md", Some(Kind::Instructions)),
            (
                "C:/Users/me/.codex/AGENTS.override.md",
                Some(Kind::Instructions),
            ),
            ("C:/work/app/.claude/rules/web/forms.md", Some(Kind::Rule)),
            ("D:/data/profiles/claude/1/rules/tests.md", Some(Kind::Rule)),
            (
                "C:/work/app/.claude/skills/draw/SKILL.md",
                Some(Kind::Skill),
            ),
            (
                "C:/Users/me/.claude/projects/C--work-app/memory/a.md",
                Some(Kind::Memory),
            ),
            (
                "C:/Users/me/.claude/projects/C--work-app/memory/MEMORY.md",
                Some(Kind::List),
            ),
            (
                "/home/me/.codex/memories/rollout_summaries/x.md",
                Some(Kind::Memory),
            ),
            ("C:/work/app/docs/rules/tests.md", None),
            ("C:/work/app/README.md", None),
            ("C:/work/app/.claude/rules/tests.txt", None),
            ("C:/work/app/.md", None),
        ] {
            assert_eq!(kind_of(path), kind, "{path}");
        }
    }

    #[test]
    fn a_folder_has_the_key_claude_code_gives_it() {
        assert_eq!(
            project_key("D:\\Unreal Projects\\blue.vox"),
            "D--Unreal-Projects-blue-vox"
        );
        assert_eq!(project_key("/home/me/caf\u{e9}"), "-home-me-caf-");
        // One sign that takes two units in JavaScript is two dashes there.
        assert_eq!(project_key("/a/\u{1f600}"), "-a---");
    }
}
