//! What a call brought into the context, by what it opened or ran: the kind the window shows it under and
//! its name there.
use super::held::Kind;
use crate::{
    command_reads::{self, Act},
    memories::{folder_of, is_list},
};

/// Something a call brought: its kind, its name and, of what an agent is told, its file.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub kind: Kind,
    pub name: String,
    pub path: Option<String>,
}

impl Named {
    pub fn new(kind: Kind, name: impl Into<String>) -> Self {
        Self {
            kind,
            name: name.into(),
            path: None,
        }
    }
}

/// The skill whose folder a file lies in, if in any: one of a CLI's own, of a plugin or of a project.
fn skill_of(path: &str) -> Option<&str> {
    let mut parts = path.split('/').peekable();
    let mut owned = false;
    while let Some(part) = parts.next() {
        match part {
            "skills" if owned => {
                let name = parts.next()?;
                return parts.peek().is_some().then_some(name);
            }
            // Those that come with Claude Code: its version, a mark of them all, and each by its name.
            "bundled-skills" => {
                let name = parts.nth(2)?;
                return parts.peek().is_some().then_some(name);
            }
            _ => owned |= part.starts_with('.') || part == "plugins",
        }
    }
    None
}

/// What a file is to an agent, by its path: some of what it is told, or a file like any other.
pub fn file(path: &str) -> Named {
    let path = path.replace('\\', "/");
    let name = path.rsplit('/').next().unwrap_or(&path);
    let stem = name.strip_suffix(".md").unwrap_or(name);
    let told = |kind: Kind, name: &str| Named {
        kind,
        name: name.to_owned(),
        path: Some(path.clone()),
    };
    if folder_of(&path).is_some() {
        return told(Kind::Memory, if is_list(&path) { name } else { stem });
    }
    let is = |own: &str| name.eq_ignore_ascii_case(own);
    let instructs = [
        "claude.md",
        "claude.local.md",
        "agents.md",
        "agents.override.md",
    ];
    if instructs.iter().any(|own| is(own)) {
        return told(Kind::Instructions, name);
    }
    if path.contains(".claude/rules/") {
        return told(Kind::Instructions, stem);
    }
    if let Some(skill) = skill_of(&path) {
        return told(Kind::Skills, skill);
    }
    Named::new(Kind::Files, name)
}

/// What a command brought, called `title`: what it read where that is some of what an agent is told, each
/// by itself, and otherwise a look into files, or a command like any other.
pub fn command(text: &str, shell: Option<&str>, title: &str) -> Vec<Named> {
    let title = match title.trim() {
        "" => {
            let mut lines = text.lines().map(str::trim);
            let first = lines.find(|line| !line.is_empty() && !line.starts_with('#'));
            first.unwrap_or("Command").chars().take(120).collect()
        }
        title => title.to_owned(),
    };
    let Some(reads) = command_reads::reads(text, shell) else {
        return vec![Named::new(Kind::Commands, title)];
    };
    let mut told: Vec<Named> = Vec::new();
    for look in reads.looks.iter().filter(|look| look.act == Act::Read) {
        // Which files a wildcard is, only the shell knew.
        let path = look.path.as_deref();
        let own = path
            .filter(|path| !path.contains(['*', '?', '$']))
            .map(file);
        match own.filter(|own| own.kind != Kind::Files) {
            Some(own) if told.contains(&own) => {}
            Some(own) => told.push(own),
            None => return vec![Named::new(Kind::Files, title)],
        }
    }
    match told.is_empty() {
        true => vec![Named::new(Kind::Files, title)],
        false => told,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_what_its_path_says() {
        let of = |path: &str| {
            let own = file(path);
            (own.kind, own.name)
        };
        let memory = r"C:\Users\me\.claude\projects\C--app\memory\one-icon.md";
        for (path, kind, name) in [
            (memory, Kind::Memory, "one-icon"),
            (
                "/home/me/.claude/projects/-app/memory/MEMORY.md",
                Kind::Memory,
                "MEMORY.md",
            ),
            ("CLAUDE.md", Kind::Instructions, "CLAUDE.md"),
            ("/app/AGENTS.md", Kind::Instructions, "AGENTS.md"),
            ("/app/.claude/rules/native.md", Kind::Instructions, "native"),
            (
                "/home/me/.claude/skills/draw/SKILL.md",
                Kind::Skills,
                "draw",
            ),
            (
                "/tmp/bundled-skills/2.1/5726/dataviz/references/a.md",
                Kind::Skills,
                "dataviz",
            ),
            ("/app/src/skills/list.rs", Kind::Files, "list.rs"),
            ("/app/.claude/skills/README.md", Kind::Files, "README.md"),
            ("/app/src/main.rs", Kind::Files, "main.rs"),
        ] {
            assert_eq!(of(path), (kind, name.to_owned()), "{path}");
        }
        assert_eq!(file("/app/src/main.rs").path, None);
    }

    #[test]
    fn a_command_is_what_it_read() {
        let of = |text: &str, title: &str| {
            let own = command(text, Some("bash"), title).into_iter();
            own.map(|own| (own.kind, own.name)).collect::<Vec<_>>()
        };
        let m = "/home/me/.claude/projects/-app/memory";
        assert_eq!(
            of(&format!("cat {m}/a.md {m}/b.md"), "Read two notes"),
            [(Kind::Memory, "a".into()), (Kind::Memory, "b".into())]
        );
        // One among other files is a look into files, as is one nobody can name.
        for text in [format!("cat {m}/a.md src/a.rs"), format!("cat {m}/*.md")] {
            assert_eq!(of(&text, "Look"), [(Kind::Files, "Look".into())]);
        }
        assert_eq!(
            of("rg -n fn src", ""),
            [(Kind::Files, "rg -n fn src".into())]
        );
        assert_eq!(
            of("# now\ncargo build", ""),
            [(Kind::Commands, "cargo build".into())]
        );
    }
}
