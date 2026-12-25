//! What a message can begin with `/` for (src/lib/commands.ts): the app's own shortcuts, an agent's
//! commands and skills, and Codex's goals and reviews (src/lib/codex-goals.ts).
use super::offers::Offer;
use crate::{
    model::{
        Goal, Provider, SkillReference,
        accounts::ModelInfo,
        sources::{self, Inventory, Standing},
        settings::InputTemplate,
    },
};
use gpui_kit::SharedString;
use serde_json::{Value, json};

/// What a command does once it is chosen or sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// The app does it, and the rest of the draft stays.
    #[default]
    App,
    /// The agent's CLI does, given the text as it is.
    Native,
    Skill,
    Compact,
    Goal,
    Review,
    /// One of the user's templates, which is filled in and written.
    Template,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Command {
    pub id: SharedString,
    pub name: SharedString,
    pub detail: SharedString,
    pub kind: Kind,
    pub skill: Option<SkillReference>,
}

const APP: [(&str, &str); 17] = [
    ("new", "New chat"),
    ("model", "Who answers"),
    ("plan", "Plan first"),
    ("rewind", "Take messages back"),
    ("undo", "Undo edits"),
    ("instructions", "Instructions for this chat"),
    ("context", "Context"),
    ("usage", "Usage: limits"),
    ("costs", "Usage: costs"),
    ("time", "Time and cost"),
    ("import", "Bring chats in"),
    ("screens", "Screens"),
    ("settings", "Settings"),
    ("reasoning", "Reasoning"),
    ("reservations", "Builds and reservations"),
    ("connections", "Accounts and computers"),
    ("help", "Every command"),
];

/// Commands of a CLI's terminal session. A chat's CLI may start anew between replies, so none is
/// offered as one that works.
const SESSION: [&str; 21] = [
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

fn command(id: impl Into<String>, name: &str, detail: impl Into<String>, kind: Kind) -> Command {
    Command {
        id: id.into().into(),
        name: format!("/{name}").into(),
        detail: detail.into().into(),
        kind,
        skill: None,
    }
}

/// The app's own command called `name`, without its slash.
pub fn of_app(name: &str) -> Option<Command> {
    let found = APP.iter().find(|(known, _)| *known == name)?;
    Some(command(format!("app:{name}"), name, found.1, Kind::App))
}

/// Whether `name` belongs to a CLI's terminal session alone.
pub fn is_session(name: &str) -> bool {
    SESSION.contains(&name)
}

fn of_name(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, '_' | ':' | '.' | '-')
}

/// The command `text` begins with, without its slash.
pub fn token(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('/')?;
    let end = rest.find(|letter| !of_name(letter)).unwrap_or(rest.len());
    let ends = rest[end..].chars().next().is_none_or(char::is_whitespace);
    (end > 0 && ends).then(|| &rest[..end])
}

/// What of a command is written before the caret, while it is still in it.
pub fn query(text: &str, caret: usize) -> Option<&str> {
    let written = text.get(..caret)?.strip_prefix('/')?;
    written.chars().all(of_name).then_some(written)
}

/// Every command a chat of `provider` takes now, what its agent is given among them. `persistent`: its
/// model offers Codex's Persistent mode, or the chat is in it.
pub fn choices(provider: Provider, given: Option<&Inventory>, persistent: bool) -> Vec<Command> {
    let mut all: Vec<Command> = APP.iter().filter_map(|(name, _)| of_app(name)).collect();
    if matches!(provider, Provider::Claude | Provider::Codex) {
        // Beside how the next message goes.
        let after = all.iter().position(|command| &*command.name == "/plan");
        let at = after.map_or(all.len(), |at| at + 1);
        let fast = command("app:fast", "fast", "Fast: on, off or default", Kind::App);
        let compact = command("compact", "compact", "Compact this chat", Kind::Compact);
        all.splice(at..at, [fast, compact]);
    }
    if persistent {
        let detail = "Persistent reasoning";
        all.push(command("app:persistent", "persistent", detail, Kind::App));
    }
    if provider == Provider::Codex {
        let detail = "Set a goal to keep pursuing";
        all.push(command("goal", "goal", detail, Kind::Goal));
        let detail = "Review current changes";
        all.push(command("review", "review", detail, Kind::Review));
    }
    let Some(given) = given.filter(|given| given.provider == provider) else {
        return all;
    };
    // A computer of a release from before skills in messages names none, and is offered none.
    let Some(commands) = &given.commands else {
        return all;
    };
    match provider {
        Provider::Claude => {
            for native in commands {
                let name = format!("/{}", native.name);
                if is_session(&native.name) || all.iter().any(|known| *known.name == *name) {
                    continue;
                }
                let says = match &*native.description {
                    "" => "Command or skill",
                    says => says,
                };
                let detail = match &*native.argument_hint {
                    "" => says.to_owned(),
                    hint => format!("{says} · {hint}"),
                };
                let id = format!("native:{}", native.name);
                all.push(command(id, &native.name, detail, Kind::Native));
            }
        }
        Provider::Codex => {
            let skills = given.of(sources::Kind::Skills).filter(|entry| {
                entry.status == Standing::Reported
                    && !entry.name.is_empty()
                    && entry.name.chars().all(of_name)
            });
            all.extend(skills.map(|entry| Command {
                skill: Some(SkillReference {
                    name: entry.name.clone(),
                    path: entry.path.clone(),
                }),
                ..command(
                    format!("skill:{}", entry.path),
                    &entry.name,
                    entry.scope.to_string(),
                    Kind::Skill,
                )
            }));
        }
        Provider::Gemini => {}
    }
    all
}

/// The user's templates, as commands of their own names.
pub fn of_templates(templates: &[InputTemplate]) -> impl Iterator<Item = Command> {
    templates.iter().map(|template| Command {
        id: format!("template:{}", template.id).into(),
        name: template.name.clone(),
        kind: Kind::Template,
        ..Command::default()
    })
}

/// The commands that hold what is written, those that begin with it first.
pub fn filtered(all: &[Command], written: &str) -> Vec<Command> {
    let term = written.to_lowercase();
    let holds = |command: &&Command| {
        command.name.to_lowercase().contains(&term) || command.detail.to_lowercase().contains(&term)
    };
    let mut found: Vec<Command> = all.iter().filter(holds).cloned().collect();
    let begins = |command: &Command| {
        let name = command.name.strip_prefix('/').unwrap_or(&command.name);
        name.to_lowercase().starts_with(&term)
    };
    found.sort_by_key(|command| (command.group().0, !begins(command)));
    found
}

impl Command {
    /// The group it stands in, by its place among them, with its name and the icon of what is in it.
    fn group(&self) -> (u8, &'static str, &'static str) {
        match self.kind {
            Kind::Template => (1, "Templates", "file-text"),
            Kind::Native | Kind::Skill => (2, "Skills", "sparkles"),
            _ => (0, "Commands", "terminal"),
        }
    }
}

/// The commands as a list shows them.
pub fn listed(commands: &[Command]) -> Vec<Offer> {
    let offer = |command: &Command| {
        let (_, group, icon) = command.group();
        Offer {
            id: command.id.clone(),
            group: group.into(),
            icon,
            name: command.name.clone(),
            note: Some(command.detail.clone()).filter(|detail| !detail.is_empty()),
            title: None,
        }
    };
    commands.iter().map(offer).collect()
}

/// `text` after the command `name` it begins with, or none where it begins with another.
fn after<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let text = text.trim();
    (token(text)? == name).then(|| text[name.len() + 1..].trim())
}

/// A message that is Codex's `/goal`: with an objective it sets one, `resume` and `clear` act on
/// the chat's. None for another message, and an error for `/goal` alone.
pub fn goal(text: &str) -> Option<Result<Value, &'static str>> {
    Some(match after(text, "goal")? {
        "" => Err("Describe the goal after /goal, or use /goal resume or /goal clear."),
        action @ ("resume" | "clear") => Ok(json!({ "action": action })),
        objective => Ok(json!({ "action": "set", "objective": objective })),
    })
}

/// A message that is Codex's `/review`: of uncommitted changes, or by its instructions.
pub fn review(text: &str) -> Option<Value> {
    Some(match after(text, "review")? {
        "" => json!({}),
        instructions => json!({ "instructions": instructions }),
    })
}

/// What a goal's state reads as, in the words of Codex's own app.
pub fn goal_label(status: &str) -> &'static str {
    match status {
        "active" => "Pursuing goal",
        "paused" => "Paused goal",
        "complete" => "Goal achieved",
        "budgetLimited" => "Goal limited",
        "usageLimited" => "Goal usage limited",
        "blocked" => "Goal stalled",
        _ => "Goal",
    }
}

/// Why an account cannot use the model's Fast mode, in Claude's own words for the reasons that last
/// until the account changes (`fastModeBlock`).
pub fn fast_block(model: &ModelInfo) -> Option<&'static str> {
    Some(match model.fast_mode_blocked.as_deref()? {
        "extra_usage_disabled" => "Fast mode requires usage credits",
        "free" => "Fast mode requires a paid subscription",
        "preference" => "Fast mode has been disabled by your organization",
        _ => return None,
    })
}

/// What the Fast toggle says: why the account cannot use it, else what it gives at what cost.
pub fn fast_hint(model: &ModelInfo) -> String {
    match fast_block(model) {
        Some(why) => why.into(),
        None => {
            let detail = model.fast_mode_detail.as_deref();
            let detail = detail.unwrap_or("Faster replies at a higher cost");
            format!("Fast mode · {detail}")
        }
    }
}

/// Whether a goal that stopped can go on: not one achieved, nor one Codex still pursues.
pub fn goal_resumes(goal: &Goal) -> bool {
    !matches!(&*goal.status, "active" | "complete")
}

/// Tokens as a goal's progress shows them: 1.8K, or 1.8K / 50K with a budget.
pub fn goal_tokens(goal: &Goal) -> String {
    let short = |count: u64| {
        let (of, sign) = match count {
            1_000_000.. => (1_000_000., "M"),
            1000.. => (1000., "K"),
            _ => return count.to_string(),
        };
        let written = format!("{:.1}", count as f64 / of);
        format!("{}{sign}", written.strip_suffix(".0").unwrap_or(&written))
    };
    match goal.token_budget {
        Some(budget) => format!("{} / {}", short(goal.tokens_used), short(budget)),
        None => format!("{} tokens", short(goal.tokens_used)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog(provider: &str, entries: Value, commands: Value) -> Inventory {
        let snapshot = json!({ "provider": provider, "entries": entries, "commands": commands });
        serde_json::from_value(snapshot).unwrap()
    }

    fn skill(path: &str, status: &str) -> Value {
        json!({ "name": "review-it", "path": path, "kind": "skills", "status": status,
            "scope": "User", "detail": "" })
    }

    fn names(all: &[Command], kind: Kind) -> Vec<&str> {
        let of_kind = all.iter().filter(|command| command.kind == kind);
        of_kind.map(|command| command.name.as_ref()).collect()
    }

    #[test]
    fn a_command_is_known_at_the_caret_and_not_in_paths_or_prose() {
        assert_eq!(query("/skill rest", 4), Some("ski"));
        assert_eq!(query("/skill rest", 8), None);
        assert_eq!(query("/", 1), Some(""));
        for text in ["//example", "/tmp/file", "text /skill", "`/skill`", "/"] {
            assert_eq!(token(text), None, "{text}");
        }
        assert_eq!(token("/plugin:skill arg"), Some("plugin:skill"));
    }

    #[test]
    fn each_agent_is_offered_its_own() {
        let named = |provider, name: &str| {
            let all = choices(provider, None, false);
            all.into_iter()
                .find(|command| command.name == name)
                .map(|command| command.kind)
        };
        for provider in [Provider::Claude, Provider::Codex] {
            assert_eq!(named(provider, "/fast"), Some(Kind::App));
            assert_eq!(named(provider, "/compact"), Some(Kind::Compact));
        }
        assert_eq!(named(Provider::Gemini, "/fast"), None);
        assert_eq!(named(Provider::Codex, "/goal"), Some(Kind::Goal));
        assert_eq!(named(Provider::Codex, "/review"), Some(Kind::Review));
        assert_eq!(named(Provider::Claude, "/goal"), None);
        assert_eq!(named(Provider::Codex, "/persistent"), None);
        let persists = choices(Provider::Codex, None, true);
        assert!(persists.iter().any(|command| command.name == "/persistent"));
    }

    #[test]
    fn a_catalog_offers_confirmed_skills_each_by_its_own_file() {
        let entries = json!([
            skill("/a/SKILL.md", "reported"),
            skill("/b/SKILL.md", "reported"),
            skill("/c/SKILL.md", "disabled"),
            { "later": true },
        ]);
        let codex = catalog("codex", entries.clone(), json!([]));
        let all = choices(Provider::Codex, Some(&codex), false);
        let found = filtered(&all, "review-it");
        assert_eq!(found.len(), 2);
        assert_ne!(found[0].id, found[1].id);
        assert_eq!(found[1].skill.as_ref().unwrap().path, "/b/SKILL.md");
        // Another agent's catalog, and one from before skills went with messages, offer none.
        let claude = choices(Provider::Claude, Some(&codex), false);
        assert!(names(&claude, Kind::Skill).is_empty());
        let old = catalog("codex", entries, Value::Null);
        assert!(names(&choices(Provider::Codex, Some(&old), false), Kind::Skill).is_empty());
        let commands = json!([
            { "name": "plugin:review", "description": "Review files", "argumentHint": "[file]" },
            { "name": "compact" }, { "name": "clear" }, { "name": "plain" },
        ]);
        let claude = catalog("claude", json!([]), commands);
        let all = choices(Provider::Claude, Some(&claude), false);
        assert_eq!(names(&all, Kind::Native), ["/plugin:review", "/plain"]);
        let details: Vec<_> = all
            .iter()
            .rev()
            .take(2)
            .map(|c| c.detail.as_ref())
            .collect();
        assert_eq!(
            details,
            [
                "Command or skill",
                "Review files · [file]"
            ]
        );
    }

    #[test]
    fn what_begins_with_the_words_comes_first() {
        let all = choices(Provider::Codex, None, false);
        let found = filtered(&all, "re");
        let first: Vec<_> = found.iter().take(4).map(|c| c.name.as_ref()).collect();
        assert_eq!(first, ["/rewind", "/reasoning", "/reservations", "/review"]);
        let usage = filtered(&all, "usage");
        assert!(usage.iter().any(|command| command.name == "/costs"), "by what it says");
    }

    #[test]
    fn goals_and_reviews_read_as_codex_reads_them() {
        assert_eq!(
            goal("/goal Ship the notes\nwith a changelog"),
            Some(Ok(
                json!({ "action": "set", "objective": "Ship the notes\nwith a changelog" })
            ))
        );
        assert_eq!(
            goal("/goal resume"),
            Some(Ok(json!({ "action": "resume" })))
        );
        assert_eq!(
            goal("  /goal clear "),
            Some(Ok(json!({ "action": "clear" })))
        );
        assert!(goal("/goal").unwrap().is_err());
        for other in ["/goals x", "goal x", "Set a /goal"] {
            assert_eq!(goal(other), None);
        }
        assert_eq!(review("/review"), Some(json!({})));
        assert_eq!(
            review("/review Look at the parser"),
            Some(json!({ "instructions": "Look at the parser" }))
        );
        assert_eq!(review("/reviews"), None);
    }

    #[test]
    fn a_goal_says_how_it_stands() {
        let goal = |status: &str, token_budget| Goal {
            status: status.to_owned().into(),
            tokens_used: 1800,
            token_budget,
            ..Goal::default()
        };
        assert_eq!(goal_label("blocked"), "Goal stalled");
        assert_eq!(goal_label("somethingNew"), "Goal");
        assert_eq!(goal_tokens(&goal("active", None)), "1.8K tokens");
        assert_eq!(goal_tokens(&goal("active", Some(50_000))), "1.8K / 50K");
        assert!(goal_resumes(&goal("paused", None)));
        assert!(!goal_resumes(&goal("active", None)) && !goal_resumes(&goal("complete", None)));
    }
}
