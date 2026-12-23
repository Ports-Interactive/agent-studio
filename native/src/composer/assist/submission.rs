//! What a message comes to as it is sent: it goes with what it names, a command is done in its
//! place, or it stays, and why shows under it.
use super::{Assist, Chosen, Pending};
use crate::{
    composer::{
        commands::{self, Command, Kind},
        drafts::saved::Content,
        mentions,
    },
    model::{Mention, Provider, SkillReference},
};
use gpui_kit::{Context, SharedString};
use serde_json::Value;

/// What a message carries beside its text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    pub skills: Vec<SkillReference>,
    pub mentions: Vec<Mention>,
    pub compact: bool,
    pub goal: Option<Value>,
    pub review: Option<Value>,
}

/// What a message comes to as it is sent.
pub enum Submission {
    /// It stays, and why shows under it.
    Stays,
    Does(Chosen),
    Goes(Carried),
    /// The commands are being read, which it waits for.
    Waits(Pending),
}

impl Assist {
    fn stays(&mut self, why: impl Into<SharedString>, cx: &mut Context<Self>) -> Submission {
        self.error = Some(why.into());
        cx.notify();
        Submission::Stays
    }

    fn goes(&mut self, carried: Carried, cx: &mut Context<Self>) -> Submission {
        self.close(cx);
        Submission::Goes(carried)
    }

    /// What `content` comes to as it is sent, or why it stays.
    pub fn submit(&mut self, content: &Content, cx: &mut Context<Self>) -> Submission {
        self.error = None;
        let text = content.text.clone();
        let (asks, busy) = (self.seen.asks.clone(), self.seen.busy);
        let (provider, available) = (asks.provider, self.seen.available);
        if content
            .stale
            .iter()
            .any(|token| mentions::holds(&text, token))
        {
            let changed = "The mention selection changed. Choose those mentions again, or remove \
                           their text.";
            return self.stays(changed, cx);
        }
        let named = match provider {
            Provider::Codex => mentions::kept(&text, &content.mentions),
            _ => Vec::new(),
        };
        let Some(name) = commands::token(&text).map(str::to_owned) else {
            let carried = Carried {
                mentions: named,
                ..Carried::default()
            };
            return self.goes(carried, cx);
        };
        let rest = text[name.len() + 1..].trim();
        let own = provider == Provider::Codex;
        match name.as_str() {
            "fast" if provider != Provider::Gemini => {
                if !matches!(rest, "" | "on" | "off" | "default") {
                    let usage = "Use /fast, /fast on, /fast off or /fast default.";
                    return self.stays(usage, cx);
                }
                self.close(cx);
                let does = match rest {
                    "" => "fast".into(),
                    rest => format!("fast:{rest}").into(),
                };
                return Submission::Does(Chosen::Does(does, String::new()));
            }
            // What follows it stays in the draft, as when it is chosen from the list.
            "persistent" if own => {
                self.close(cx);
                return Submission::Does(Chosen::Does("persistent".into(), rest.to_owned()));
            }
            // Codex's goal and review, each in place of a turn of the reply's own.
            "goal" | "review" if own => return self.begins(&name, &text, cx),
            "compact" => return self.compacts(rest, cx),
            "instructions" if busy => {
                let wait = "Wait for the reply to finish before editing instructions.";
                return self.stays(wait, cx);
            }
            _ => {}
        }
        let slashed = format!("/{name}");
        let chosen = self.chosen.clone();
        let chosen = chosen.filter(|chosen| *chosen.name == *slashed);
        let skill = chosen.as_ref().filter(|it| it.kind == Kind::Skill);
        if skill.is_none() && commands::of_app(&name).is_some() {
            let done = self.choose_command(&format!("app:{name}"));
            self.close(cx);
            return done.map_or(Submission::Stays, Submission::Does);
        }
        if !available {
            let connect = "Connect the selected agent to use its commands and skills.";
            return self.stays(connect, cx);
        }
        if let Some(pending) = self.pending.clone() {
            return Submission::Waits(pending);
        }
        if let Some(trouble) = self.trouble.clone() {
            return self.stays(trouble, cx);
        }
        let all = self.commands().into_iter();
        let matches = all.filter(|command| command.kind != Kind::App && *command.name == *slashed);
        let matches: Vec<Command> = matches.collect();
        if matches.is_empty() && commands::is_session(&name) {
            let session = format!(
                "/{name} needs a persistent CLI session. Use /new for a new chat; other commands \
                 and skills are listed under /."
            );
            return self.stays(session, cx);
        }
        let same = |chosen: &&Command| matches.iter().any(|command| command.id == chosen.id);
        if skill.is_some_and(|skill| !same(&skill)) {
            let gone = "The selected skill is no longer available. Choose a skill from / again.";
            return self.stays(gone, cx);
        }
        let selected = match (chosen.as_ref().filter(same), matches.as_slice()) {
            (Some(chosen), _) => chosen,
            (None, [one]) => one,
            (None, []) => {
                let unknown = format!(
                    "Command {slashed} is unavailable for this agent. Type / to see commands and \
                     skills. Wrap literal slash text in backticks."
                );
                return self.stays(unknown, cx);
            }
            (None, _) => {
                let several = "Several skills use this name. Choose its exact source from /.";
                return self.stays(several, cx);
            }
        };
        let carried = Carried {
            skills: selected.skill.iter().cloned().collect(),
            mentions: named,
            ..Carried::default()
        };
        self.goes(carried, cx)
    }

    /// Codex's `/goal` and `/review`.
    fn begins(&mut self, name: &str, text: &str, cx: &mut Context<Self>) -> Submission {
        if self.seen.busy || !self.seen.available {
            let idle = "Goals and reviews start in an idle Codex chat on a connected computer.";
            return self.stays(idle, cx);
        }
        if name == "review" {
            let carried = Carried {
                review: commands::review(text),
                ..Carried::default()
            };
            return self.goes(carried, cx);
        }
        let goal = match commands::goal(text) {
            Some(Ok(goal)) => goal,
            Some(Err(error)) => return self.stays(error, cx),
            None => {
                let usage = "Use /goal with an objective, /goal resume or /goal clear.";
                return self.stays(usage, cx);
            }
        };
        if goal["action"] != "set" && self.seen.asks.chat.is_none() {
            let none = "This chat has no goal yet. Describe one after /goal.";
            return self.stays(none, cx);
        }
        let carried = Carried {
            goal: Some(goal),
            ..Carried::default()
        };
        self.goes(carried, cx)
    }

    fn compacts(&mut self, instructions: &str, cx: &mut Context<Self>) -> Submission {
        let seen = &self.seen;
        let provider = seen.asks.provider;
        if seen.asks.chat.is_none() || seen.busy || !seen.available || provider == Provider::Gemini
        {
            let idle = "Compaction is available in an idle Claude or Codex conversation on a \
                        connected computer.";
            return self.stays(idle, cx);
        }
        if provider == Provider::Codex && !instructions.is_empty() {
            let alone = "Codex compaction does not accept additional instructions. Use /compact \
                         on its own.";
            return self.stays(alone, cx);
        }
        let carried = Carried {
            compact: true,
            ..Carried::default()
        };
        self.goes(carried, cx)
    }
}
