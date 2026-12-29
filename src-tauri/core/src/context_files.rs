//! Everything an environment of this computer tells its agents, in one place (asked for on 2026-12-27:
//! "manage all my claude.mds, projects claude.md, memories and skills in one place, where I see their
//! usages, when was written, from where was written, why …, how much they add to the context, etc (so I
//! can see the big picture of all the context I have on my PC and I can manage it (and separated per
//! PC"): the instructions, rules, skills and memories of Claude Code and Codex.
//!
//! What there is (`found`) is gone through with each look, and what each file says (`told`, `tokens`).
//! How it is used comes from the saved chats (`uses`, `ledger`, `tally`), and what a chat begins with
//! from the CLIs' own records (`starts`) and their own word (`lists`). `overview` puts it together.
mod change;
mod expression;
mod found;
mod globs;
mod ground;
mod keeper;
mod keys;
pub(crate) mod kinds;
mod ledger;
mod lists;
mod look;
mod opened;
mod overview;
mod propose;
mod script;
mod starts;
mod switches;
mod tally;
pub(crate) mod tokens;
mod told;
mod uses;

pub use keeper::{is_proposal, is_writing, keeps, keeps_codex, serves, PATCH, UNKEPT, WRITES};
pub use kinds::{Agent, Kind, Loads};
pub use look::{Home, Places};

use change::{At, Changing, Left};
pub(crate) use look::Where;
pub(crate) use overview::led_to;
use overview::Item;
use serde::Deserialize;
use serde_json::{json, Value};
use switches::Off;

/// What a window asks of an environment's files, or another device through the relay.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    /// All there is, with how it is used. `again` goes through it anew at once.
    Look {
        #[serde(default)]
        again: bool,
    },
    /// One file with its text and how it came to be.
    Open {
        path: String,
    },
    /// What the context of a chat held along its replies (context_history.rs), by when each began, and all
    /// there is of it as the one at `one` left it.
    History {
        conversation_id: String,
        replies: Vec<i64>,
        #[serde(default)]
        one: Option<usize>,
    },
    /// Has a file say `text`, which its reader made of the version `was`.
    Write {
        path: String,
        text: String,
        was: String,
    },
    Delete {
        files: Vec<At>,
    },
    /// Takes memories to another project, by its folder.
    Move {
        files: Vec<At>,
        to: String,
    },
    /// Has agents begin without these, with the names of skills alone, or with all of them again.
    Switch {
        files: Vec<Shown>,
        #[serde(default)]
        to: Option<Off>,
    },
    /// Names memories in the list of their folder.
    List {
        files: Vec<At>,
    },
    /// Takes links to nothing out of memories.
    Mend {
        files: Vec<At>,
    },
    /// Lets go of the memories of projects that are gone, by their folders, each with all it held as its
    /// reader saw it.
    Drop {
        folders: Vec<At>,
    },
    /// Takes back the change of this id.
    Undo {
        id: String,
    },
    /// Makes the copies an agent looks into, and answers what it is started with.
    Ask(propose::Ask),
    /// Says which chat that agent is of.
    Begun {
        id: String,
        chat: String,
    },
    /// What it proposes by now.
    Proposal {
        id: String,
    },
    /// Makes these changes of it.
    Accept {
        id: String,
        changes: Vec<String>,
    },
    /// Lets go of it, whose reader would let these changes go, or knows that nobody can read its copies.
    Dismiss {
        id: String,
        #[serde(default)]
        changes: Vec<String>,
        #[serde(default)]
        unread: bool,
    },
}

/// A file as its reader saw it called: what a skill is switched by is its name, which its text says.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shown {
    pub path: String,
    pub name: String,
}

impl Request {
    /// Whether it changes files, so that it is done once however often it is asked.
    pub fn acts(&self) -> bool {
        !matches!(
            self,
            Self::Look { .. } | Self::Open { .. } | Self::History { .. } | Self::Proposal { .. }
        )
    }
}

/// How many of something, as `1 memory` and `2 memories`.
fn many(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

/// Answers a window's request about the files of one of this computer's environments.
pub async fn manage(
    app: crate::App,
    environment_id: String,
    request: Request,
) -> Result<Value, String> {
    let of = Where::new(app, environment_id)?;
    Ok(match request {
        Request::Look { again } => json!(look::look(&of, again).await?),
        Request::Open { path } => json!(look::open(&of, &path).await?),
        Request::History {
            conversation_id,
            replies,
            one,
        } => json!(crate::context_history::read(&of, &conversation_id, replies, one).await?),
        Request::Write { path, text, was } => {
            let done = look::change(&of, move |files, environment, data| {
                let mut changing = Changing::new(files, environment, data);
                let name = kinds::file_name(&path).to_owned();
                changing.write(&At::new(&path, was), &text);
                let mut done = changing.ends(|_| format!("Changed {name}"));
                if let Some(left) = done.left.pop() {
                    return Err(left.why);
                }
                // What the next change of its writer goes over: another may have written it since.
                done.version = Some(crate::memories::files::version(&text));
                Ok(done)
            });
            json!(done.await??)
        }
        Request::Delete { files } => {
            json!(changes(&of, move |changing| changing.delete(&files), "Deleted").await?)
        }
        Request::Move { files, to } => {
            let done = look::change(&of, move |all, environment, data| {
                let mut changing = Changing::new(all, environment, data);
                changing.move_to(&files, &to)?;
                Ok::<_, String>(
                    changing.ends(|count| format!("Moved {}", many(count, "memory", "memories"))),
                )
            });
            json!(done.await??)
        }
        Request::List { files } => {
            json!(changes(&of, move |changing| changing.list(&files), "Listed").await?)
        }
        Request::Mend { files } => {
            json!(changes(&of, move |changing| changing.mend(&files), "Mended").await?)
        }
        Request::Drop { folders } => {
            let done = look::change(&of, move |files, environment, data| {
                let mut changing = Changing::new(files, environment, data);
                changing.drop_left(&folders);
                changing.ends(|count| {
                    format!(
                        "Deleted the memories of {}",
                        many(count, "folder", "folders")
                    )
                })
            });
            json!(done.await?)
        }
        Request::Switch { files, to } => json!(switch(&of, files, to).await?),
        Request::Undo { id } => {
            // By what there is now, as whoever made it: another skill may be called so since.
            look::look(&of, true).await?;
            let known = id.clone();
            let turn = look::Turn::new(&of).await;
            let codex =
                turn.apart(move |environment, data| change::codex_of(data, environment, &known));
            let (_, refused) = look::switch_codex(&of, &codex.await??).await?;
            let done = turn.change(move |files, environment, data| {
                let done = change::undo(files, environment, data, &id, &refused)?;
                if done.left.is_empty() {
                    propose::is_undone(data, &id);
                }
                Ok::<_, String>(done)
            });
            json!(done.await??)
        }
        Request::Ask(ask) => {
            let asked = look::with(&of, move |files, _, told, of| {
                propose::begin(files, told, &ask, &of.id, &of.data)
            });
            json!(asked.await??)
        }
        Request::Begun { id, chat } => {
            let noted = look::apart(&of, move |environment, data| {
                propose::has_begun(data, environment, &id, &chat)
            });
            json!(noted.await??)
        }
        Request::Proposal { id } => {
            // What its chat wrote by now is told of beside it.
            look::follow(&of, false);
            let works = replies(&of);
            let read = look::with(&of, move |files, ledger, told, of| {
                // Asked before its copies are read: one that ends meanwhile is read once more.
                let known = propose::chat_of(&of.data, &of.id, &id)?;
                let works = known.is_some_and(|chat| works(&chat));
                let read = propose::read(files, ledger, told, (&of.data, &of.id), &id)?;
                Ok::<_, String>(propose::Proposal { works, ..read })
            });
            json!(read.await??)
        }
        Request::Accept { id, changes } => {
            // By what there is now: a skill that came a moment ago may be called as one that is switched.
            let own = look::look(&of, true).await?;
            let works = replies(&of);
            let done = look::change(&of, move |files, environment, data| {
                propose::accept(
                    files,
                    environment,
                    data,
                    &id,
                    &changes,
                    &own.overview,
                    &works,
                )
            });
            json!(done.await??)
        }
        Request::Dismiss {
            id,
            changes,
            unread,
        } => {
            let gone = look::apart(&of, move |environment, data| {
                propose::dismiss(data, environment, &id, &changes, unread)
            });
            json!(gone.await??)
        }
    })
}

/// Whether a chat replies now on this computer, which runs the agents of its proposals.
fn replies(of: &Where) -> impl Fn(&str) -> bool + Send + 'static {
    let app = of.app.clone();
    move |chat| {
        let runs = app.try_state::<crate::runner::Runs>();
        runs.is_some_and(|runs| runs.replies_in(chat))
    }
}

async fn changes(
    of: &Where,
    work: impl FnOnce(&mut Changing) + Send + 'static,
    did: &'static str,
) -> Result<change::Done, String> {
    let done = look::change(of, move |files, environment, data| {
        let mut changing = Changing::new(files, environment, data);
        work(&mut changing);
        changing.ends(|count| format!("{did} {}", many(count, "file", "files")))
    });
    done.await
}

/// The file its reader saw called so. One that is called otherwise by now is another to its agent, and the last look
/// may be some seconds old.
fn called(files: &look::Files, items: &[Item], shown: &Shown) -> Result<Item, &'static str> {
    const OTHER: &str = "It is called otherwise by now.";
    let item = items.iter().find(|item| item.path == shown.path);
    let item = item.ok_or("This file is not there any more.")?;
    if item.name != shown.name {
        return Err(OTHER);
    }
    let mut all = files.found.files.iter();
    if let Some(file) = all.find(|file| file.path == item.path) {
        let text = files.ground.text(&item.path);
        let text = text.ok_or("This file is not there any more.")?;
        let told = told::Told::of(&text, item.kind, item.agent);
        if overview::name(file, &told) != shown.name {
            return Err(OTHER);
        }
    }
    Ok(item.clone())
}

/// Switches skills, rules and instructions, each kind in its own way.
async fn switch(of: &Where, shown: Vec<Shown>, to: Option<Off>) -> Result<change::Done, String> {
    let is_codex = |item: &Item| (item.kind, item.agent) == (Kind::Skill, Agent::Codex);
    // By what there is now: a skill that came a moment ago may be called as one of these.
    let items = std::sync::Arc::new(look::look(of, true).await?.overview.items);
    // All of it in one turn, or what Codex has yet to do could be taken back meanwhile.
    let turn = look::Turn::new(of).await;
    // Codex keeps its own switches and changes them itself: how each was is written down before it does.
    let codex = items.iter().filter(|item| is_codex(item));
    let codex = codex.filter(|item| shown.iter().any(|own| own.path == item.path));
    let codex: Vec<Item> = codex.cloned().collect();
    let paused = match codex.is_empty() {
        true => change::Paused::default(),
        false => {
            let own = shown.clone();
            let begins = turn.change(move |files, environment, data| {
                let mut changing = Changing::new(files, environment, data);
                for item in own.iter().filter_map(|own| called(files, &codex, own).ok()) {
                    changing.codex(&item.path, to.is_none());
                }
                changing.pauses()
            });
            begins.await?
        }
    };
    let (codex, refused) = match look::switch_codex(of, &paused.codex).await {
        Ok(own) => own,
        Err(why) => {
            turn.apart(move |_, data| change::forgets(data, &paused))
                .await?;
            return Err(why);
        }
    };
    let done = turn.change(move |files, environment, data| {
        let failed: Vec<String> = paused.left().iter().map(|own| own.path.clone()).collect();
        let mut changing = Changing::goes_on(files, environment, data, paused, &codex);
        let found = shown.iter().map(|own| (own, called(files, &items, own)));
        let found: Vec<(&Shown, Result<Item, &str>)> = found.collect();
        // Only those that are what their reader saw are switched with one another.
        let chosen = found.iter().filter_map(|(_, own)| own.as_ref().ok());
        let chosen: Vec<String> = chosen.map(|item| item.path.clone()).collect();
        let skills = files.called_now(&items, &[]);
        for (own, item) in found {
            let path = &own.path;
            let leaves = |why: &str| Left {
                path: path.clone(),
                why: why.into(),
            };
            let item = match item {
                Ok(item) => item,
                Err(why) => {
                    changing.left.push(leaves(why));
                    continue;
                }
            };
            match (item.kind, item.agent) {
                // Several of one name are switched together: what is so by the first is nothing to do for the next, but
                // for what its own folder is called.
                (Kind::Skill, Agent::Claude) => match switches::skill(&item, &skills, &chosen) {
                    Ok(skill) => changing.skills(&[skill], to),
                    Err(why) => changing.left.push(leaves(&why)),
                },
                (Kind::Skill, Agent::Codex) => match refused.iter().find(|own| own.path == *path) {
                    Some(left) => changing.left.push(left.clone()),
                    None if failed.contains(path) => {}
                    // Codex switched it, or it was so already.
                    None => changing.done += 1,
                },
                (Kind::Rule | Kind::Instructions, Agent::Claude) => {
                    changing.leave_out(std::slice::from_ref(path), to.is_some());
                }
                _ => changing
                    .left
                    .push(leaves("Its agent has no switch for it.")),
            }
        }
        let did = match to {
            Some(Off::Off) => "Turned off",
            Some(Off::Name) => "Listed by name alone",
            None => "Turned on",
        };
        changing.ends(|count| format!("{did}: {count}"))
    });
    done.await
}

#[cfg(test)]
mod tests;
