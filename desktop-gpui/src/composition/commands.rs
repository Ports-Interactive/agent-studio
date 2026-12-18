//! Equivalent of commands.ts and ComposerCommands.svelte. This layer can
//! decide what would be sent without changing an editor or starting a turn.
use super::mentions::clean;
use serde_json::{Value, json};
use studio_domain::Provider;

const LOCAL: &[(&str, &str)] = &[
    ("help", ""),
    ("new", ""),
    ("model", ""),
    ("reasoning", ""),
    ("instructions", ""),
    ("context", "Model context"),
    ("usage", ""),
    ("costs", "Cost report"),
    ("time", "Time report"),
    ("reservations", "Computer reservations"),
    ("rewind", ""),
    ("undo", "Undo file edits"),
    ("import", "Import chats"),
    ("screens", ""),
    ("connections", ""),
    ("settings", ""),
];
const SESSION: &[&str] = &[
    "clear",
    "resume",
    "fork",
    "exit",
    "quit",
    "workflows",
    "color",
    "config",
    "effort",
    "fast",
    "heapdump",
    "mcp",
    "reload-plugins",
    "reload-skills",
    "rename",
    "recap",
    "skill-doctor",
    "__remote-workflow",
    "workflow-launch-exec",
    "context-window",
    "loop",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Type {
    App,
    Native,
    Skill(String),
    Compact,
    Goal,
    Review,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Command {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub kind: Type,
}

pub(super) fn query(text: &str, caret: usize) -> Option<&str> {
    text.get(..caret)?
        .strip_prefix('/')
        .filter(|s| valid_name(s))
}
fn valid_name(value: &str) -> bool {
    value
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b':' | b'.' | b'-'))
}
pub(super) fn token(text: &str) -> Option<&str> {
    let raw = text.strip_prefix('/')?;
    let name = raw.split(char::is_whitespace).next()?;
    (!name.is_empty() && valid_name(name)).then_some(name)
}

impl Command {
    fn local(name: &str, detail: &str, kind: Type) -> Self {
        let id = if kind == Type::App {
            format!("app:{name}")
        } else {
            name.to_owned()
        };
        Self {
            id,
            name: name.to_string(),
            detail: detail.to_string(),
            kind,
        }
    }
    pub(super) fn native(name: &str, description: &str, hint: &str) -> Option<Self> {
        if name.is_empty() || !valid_name(name) || SESSION.contains(&name) {
            return None;
        }
        let info = if description.is_empty() {
            "Command or skill"
        } else {
            description
        };
        let mut detail = format!("Claude · {info}");
        if !hint.is_empty() {
            detail.push_str(" · ");
            detail.push_str(hint);
        }
        Some(Self {
            id: format!("native:{name}"),
            name: name.into(),
            detail,
            kind: Type::Native,
        })
    }
    pub(super) fn skill(name: &str, path: &str, scope: &str) -> Option<Self> {
        if name.is_empty() || !valid_name(name) || !clean(path) {
            return None;
        }
        Some(Self {
            id: format!("skill:{path}"),
            name: name.into(),
            detail: format!("Skill · {scope}"),
            kind: Type::Skill(path.to_string()),
        })
    }

    pub(super) fn title(&self) -> String {
        format!("/{}", self.name)
    }
}

#[derive(Default, Debug, Clone)]
pub(super) struct Catalog {
    pub extra: Vec<Command>,
    pub pending: bool,
    pub fault: Option<String>,
}
impl Catalog {
    pub(super) fn read(provider: Provider, raw: &Value) -> Result<Self, String> {
        if raw.get("provider").and_then(Value::as_str) != Some(provider.id()) {
            return Err("The command catalog was for a different agent.".into());
        }
        let Some(native) = raw["commands"].as_array() else {
            return Err(
                "Update Agent Studio on the selected computer to use commands and skills.".into(),
            );
        };
        let mut extra = Vec::new();
        match provider {
            Provider::Claude => {
                for row in native {
                    if let Some(cmd) = Command::native(
                        row["name"].as_str().unwrap_or_default(),
                        row["description"].as_str().unwrap_or_default(),
                        row["argumentHint"].as_str().unwrap_or_default(),
                    ) {
                        extra.push(cmd);
                    }
                }
            }
            Provider::Codex => {
                for item in raw["entries"].as_array().into_iter().flatten() {
                    if item["kind"] == "skills"
                        && item["status"] == "reported"
                        && let Some(cmd) = Command::skill(
                            item["name"].as_str().unwrap_or_default(),
                            item["path"].as_str().unwrap_or_default(),
                            item["scope"].as_str().unwrap_or_default(),
                        )
                    {
                        extra.push(cmd);
                    }
                }
            }
            Provider::Gemini => {}
        }
        Ok(Self {
            extra,
            ..Self::default()
        })
    }
    pub(super) fn choices(&self, context: Context) -> Vec<Command> {
        let mut items = LOCAL
            .iter()
            .map(|(name, detail)| Command::local(name, detail, Type::App))
            .collect::<Vec<_>>();
        if context.persistent {
            items.push(Command::local(
                "persistent",
                "Persistent reasoning",
                Type::App,
            ));
        }
        if matches!(context.provider, Provider::Codex | Provider::Claude) {
            items.push(Command::local(
                "fast",
                "Fast mode · on, off or default",
                Type::App,
            ));
            items.push(Command::local("compact", "Compact context", Type::Compact));
        }
        if context.provider == Provider::Codex {
            items.push(Command::local(
                "goal",
                "Set a goal to keep pursuing",
                Type::Goal,
            ));
            items.push(Command::local(
                "review",
                "Review current changes",
                Type::Review,
            ));
        }
        if context.available {
            for command in &self.extra {
                let valid = match command.kind {
                    Type::Native => {
                        context.provider == Provider::Claude
                            && !items.iter().any(|c| c.name == command.name)
                    }
                    Type::Skill(_) => context.provider == Provider::Codex,
                    _ => false,
                };
                if valid {
                    items.push(command.clone());
                }
            }
        }
        if context.busy {
            items.retain(|item| item.name != "instructions");
        }
        items
    }
    pub(super) fn filtered(&self, context: Context, needle: &str) -> Vec<Command> {
        let query = needle.to_lowercase();
        let mut choices = self.choices(context);
        if query.is_empty() {
            return choices;
        }
        choices.retain(|cmd| {
            cmd.name.to_lowercase().contains(&query) || cmd.detail.to_lowercase().contains(&query)
        });
        choices.sort_by_key(|cmd| !cmd.name.to_lowercase().starts_with(&query));
        choices
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Context {
    pub provider: Provider,
    pub busy: bool,
    pub available: bool,
    pub persistent: bool,
    pub existing: bool,
    pub compact: bool,
    pub attached: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Extras {
    pub skills: Vec<Value>,
    pub compact: bool,
    pub goal: Option<Value>,
    pub review: Option<Value>,
}
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Outcome<'a> {
    Local(&'a str, &'a str),
    Send(Extras),
    Waiting,
}

pub(super) fn goal(rest: &str) -> Result<Value, String> {
    Ok(match rest.trim() {
        "" => {
            return Err(
                "Describe the goal after /goal, or use /goal resume or /goal clear.".into(),
            );
        }
        action @ ("resume" | "clear") => json!({"action":action}),
        objective => json!({"action":"set","objective":objective}),
    })
}
pub(super) fn review(rest: &str) -> Value {
    if rest.trim().is_empty() {
        json!({})
    } else {
        json!({"instructions":rest.trim()})
    }
}

pub(super) fn resolve<'a>(
    text: &'a str,
    c: Context,
    selected: Option<&Command>,
    catalog: &Catalog,
) -> Result<Outcome<'a>, String> {
    let Some(name) = token(text) else {
        return Ok(Outcome::Send(Extras::default()));
    };
    let rest = text[1 + name.len()..].trim_start();
    match name {
        "fast" if c.provider != Provider::Gemini => {
            let arg = rest.trim_end();
            if !matches!(arg, "" | "on" | "off" | "default") {
                return Err("Use /fast, /fast on, /fast off or /fast default.".into());
            }
            return Ok(Outcome::Local(name, arg));
        }
        "persistent" if c.provider == Provider::Codex => return Ok(Outcome::Local(name, rest)),
        "goal" | "review" if c.provider == Provider::Codex => {
            if !c.available || c.busy {
                return Err(
                    "Goals and reviews start in an idle Codex chat on a connected computer.".into(),
                );
            }
            let mut extras = Extras::default();
            if name == "goal" {
                let action = goal(rest)?;
                if !c.existing && action["action"] != "set" {
                    return Err("This chat has no goal yet. Describe one after /goal.".into());
                }
                extras.goal = Some(action);
            } else {
                extras.review = Some(review(rest));
            }
            return Ok(Outcome::Send(extras));
        }
        "compact" => {
            if !c.existing || !c.available || c.busy || c.provider == Provider::Gemini {
                return Err("Compaction is available in an idle Claude or Codex conversation on a connected computer.".into());
            }
            if c.provider == Provider::Codex && !rest.is_empty() {
                return Err("Codex compaction does not accept additional instructions. Use /compact on its own.".into());
            }
            if !c.compact || c.attached {
                return Err("Compaction needs an idle chat without attachments and a reply since any account switch or rewind.".into());
            }
            return Ok(Outcome::Send(Extras {
                compact: true,
                ..Extras::default()
            }));
        }
        "instructions" if c.busy => {
            return Err("Wait for the reply to finish before editing instructions.".into());
        }
        _ => {}
    }
    let picked = selected.filter(|cmd| cmd.name == name);
    if LOCAL.iter().any(|&(n, _)| name == n)
        && !picked.is_some_and(|cmd| matches!(cmd.kind, Type::Skill(_)))
    {
        return Ok(Outcome::Local(name, rest));
    }
    if !c.available {
        return Err("Connect the selected agent to use its commands and skills.".into());
    }
    if catalog.pending {
        return Ok(Outcome::Waiting);
    }
    if let Some(e) = &catalog.fault {
        return Err(e.clone());
    }
    let options = catalog.choices(c);
    let mut found = options
        .iter()
        .filter(|cmd| cmd.name == name && cmd.kind != Type::App);
    let selected = if let Some(selected) = picked {
        found
            .find(|cmd| cmd.id == selected.id)
            .ok_or("The selected skill is no longer available. Choose a skill from / again.")?
    } else {
        let Some(result) = found.next() else {
            return Err(if SESSION.contains(&name) {
                format!(
                    "/{name} needs a persistent CLI session. Use /new for a new chat. Other commands and skills are listed under /."
                )
            } else {
                format!(
                    "Command /{name} is unavailable for this agent. Type / to see commands and skills. Wrap literal slash text in backticks."
                )
            });
        };
        if found.next().is_some() {
            return Err("Several skills use this name. Choose its exact source from /.".into());
        }
        result
    };
    let mut extras = Extras::default();
    if let Type::Skill(path) = &selected.kind {
        extras.skills.push(json!({"name":name,"path":path}));
    }
    Ok(Outcome::Send(extras))
}
