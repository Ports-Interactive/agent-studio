//! The Time report as agents read it (asked for on 2026-12-24: "Can you allow the agents read the time
//! report themself?"): the tool `time_report` answers what Copy report copies, of the chat that asks,
//! of any other, or of one reply, and lists chats with where their time went.
//!
//! The windows work their report out from the chat they show (src/lib/time-report.ts and
//! native/src/usage/time). The app answers its replies' tools itself, with no window too, so it reads
//! the report from the saved chat by the same rules: `differential_tests` holds it to the page's, as
//! the native window's is. Change the three together.
//!
//! The windows leave a reply that still runs out. An agent always asks from within one, often the
//! only one of its chat, so here it counts as far as it got, by the ledger of its run.
mod apart;
mod calls;
#[cfg(test)]
mod differential_tests;
mod kinds;
mod markdown;
mod reading;
#[cfg(test)]
mod tests;
pub mod tool;

use crate::{
    chat_files::{Entry, Found, WORKSPACE},
    light, light_chats,
    providers::workflow_calls::Call,
    relay_sync::json::text,
    started_chats::matching,
    workflows::{
        host::{Host, Listed},
        supervisor,
    },
    App,
};
use markdown::{markdown, Lines};
use reading::{Reader, Report};
use serde::Deserialize;
use serde_json::{value::RawValue, Value};
use std::{collections::HashMap, path::Path, sync::Arc};
use tool::Input;

/// How much of a line an agent reads, and of what a reply was asked, which names it.
const LINES: Lines = Lines(300);
const ASKED: Lines = Lines(200);

/// A reply that still runs as it stands now, by its run and how its chat has it saved.
type Live<'a> = &'a dyn Fn(&str, Value) -> Value;

/// What a call of the agent of a chat this computer runs reads.
pub fn answer(app: &App, call: &Call) -> Result<String, String> {
    let input = Input::read(&call.input)?;
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate the saved chats.")?;
    let chats = || supervisor::host(app).chats();
    if let Some(wanted) = &input.find {
        return Ok(found(&root, chats(), wanted, input.rows));
    }
    let id = match &input.chat {
        Some(wanted) => named(&root, chats(), wanted, input.rows)?.id.clone(),
        None => call.conversation_id.clone(),
    };
    let saved = WORKSPACE.find(&root, &id).ok().flatten();
    let saved = saved.ok_or("This chat is no longer saved here.")?;
    let records = app.try_state::<crate::reply_record::Records>();
    let live = |run: &str, saved| match &records {
        Some(records) => records.so_far(run, saved),
        None => saved,
    };
    report(&saved, &live, input.reply, input.rows)
}

/// The report of a saved chat, or of the one of its replies `wanted` counts to.
fn report(saved: &str, live: Live, wanted: Option<i64>, rows: usize) -> Result<String, String> {
    let chat = Chat::read(saved).ok_or("This chat cannot be read.")?;
    let title = &chat.title;
    let none = || {
        Ok(format!("No reply of \"{title}\" recorded its time. Those of Claude and Codex do since 24 November 2026, Gemini's and imported ones do not."))
    };
    let Some(wanted) = wanted else {
        let mut whole = chat.report(live, None);
        if whole.replies == 0 {
            return none();
        }
        // Each goes by the number `reply` takes.
        for (at, reply) in whole.list.iter_mut().enumerate() {
            let still = if reply.running {
                " (still running)"
            } else {
                ""
            };
            reply.label = format!("{}. {}{still}", at + 1, ASKED.cut(&reply.label));
        }
        return Ok(markdown(&whole, title, "Whole chat", rows, LINES));
    };
    // Which replies count, and what each was asked, shows without their calls.
    let light = light::listed(saved.to_owned()).text;
    let list = Chat::read(&light).map(|chat| chat.report(live, None).list);
    let list = list.unwrap_or_default();
    if list.is_empty() {
        return none();
    }
    let count = list.len() as i64;
    let at = if wanted < 0 {
        wanted.saturating_add(count)
    } else {
        wanted - 1
    };
    let reply = usize::try_from(at).ok().and_then(|at| list.get(at));
    let reply = reply.ok_or_else(|| {
        let has = if count == 1 { "reply" } else { "replies" };
        format!("\"{title}\" has {count} {has} with a recorded time: reply goes from 1 to {count}, or from -1 back to -{count}.")
    })?;
    let asked = ASKED.cut(&reply.label);
    let scope = format!("Reply {} of {count} ({asked})", at + 1);
    let one = chat.report(live, Some(&reply.id));
    Ok(markdown(&one, title, &scope, rows, LINES))
}

/// What a message is, read without the rest of it.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Head {
    id: Option<String>,
    role: Option<String>,
    status: Option<String>,
    run_id: Option<String>,
}

/// A saved chat, each of whose messages is taken apart only as it is read: all of a long one at once
/// take several times the size of its file.
struct Chat<'a> {
    title: String,
    folder: Option<String>,
    messages: Vec<&'a RawValue>,
}

impl<'a> Chat<'a> {
    fn read(saved: &'a str) -> Option<Self> {
        let fields = light::fields(saved)?;
        let value = |name| {
            let value = light::field(&fields, name)?;
            serde_json::from_str::<Value>(value.get()).ok()
        };
        let title = value("title");
        let title = title.as_ref().and_then(Value::as_str).unwrap_or_default();
        let place = value("location");
        Some(Self {
            title: title.to_owned(),
            folder: place.and_then(|place| text(&place, "path").map(str::to_owned)),
            messages: light::list(light::field(&fields, "messages")?.get())?,
        })
    }

    /// The report of its replies, or of the one of this id.
    fn report(&self, live: Live, only: Option<&str>) -> Report {
        let mut reader = Reader::new(self.folder.as_deref(), true);
        let mut asked = None;
        for message in &self.messages {
            let head: Head = serde_json::from_str(message.get()).unwrap_or_default();
            let user = head.role.as_deref() == Some("user");
            if user {
                asked = Some(message);
            }
            let read = |message: &RawValue| serde_json::from_str::<Value>(message.get()).ok();
            if only.is_some_and(|only| user || head.id.as_deref() != Some(only)) {
                continue;
            }
            // What was asked names the one reply it reads.
            if let Some(asked) = asked
                .filter(|_| only.is_some())
                .and_then(|asked| read(asked))
            {
                reader.read(&asked);
            }
            let running = head.status.as_deref() == Some("running");
            if let Some(message) = read(message) {
                reader.read(&match head.run_id.as_deref().filter(|_| running) {
                    Some(run) => live(run, message),
                    None => message,
                });
            }
        }
        reader.done()
    }
}

/// The chat a call names: by its id, the start of it or its title, else by a text only its title
/// holds.
fn named(
    root: &Path,
    chats: Vec<Arc<Listed>>,
    wanted: &str,
    rows: usize,
) -> Result<Arc<Listed>, String> {
    let known = |chat: &Arc<Listed>| (chat.id.clone(), chat.title.clone());
    let ids: Vec<(String, String)> = chats.iter().map(known).collect();
    let mut fits = matching(&ids, wanted);
    if fits.is_empty() {
        let holds = |(_, title): &(String, String)| holds(title, wanted);
        fits = (0..ids.len()).filter(|at| holds(&ids[*at])).collect();
    }
    let mut fits: Vec<Arc<Listed>> = fits.into_iter().map(|at| chats[at].clone()).collect();
    match fits.len() {
        0 => Err(format!("No chat is called \"{wanted}\". With find, this lists the chats with a text in their title or folder.")),
        1 => Ok(fits.remove(0)),
        count => Err(format!(
            "{count} chats fit \"{wanted}\", the last used first. Name one by its id:\n{}",
            listing(root, fits, rows)
        )),
    }
}

fn holds(text: &str, wanted: &str) -> bool {
    text.to_lowercase().contains(&wanted.to_lowercase())
}

/// The folders of a chat: the one it works in, and its project's where that is a worktree.
fn folders(chat: &Listed) -> impl Iterator<Item = &str> {
    let place = chat.location.as_ref().map(|place| place.path.as_str());
    let folders = [place, chat.project.as_deref()].into_iter().flatten();
    folders.filter(|folder| !folder.is_empty())
}

/// The chats with a text in their title or folder.
fn found(root: &Path, chats: Vec<Arc<Listed>>, wanted: &str, rows: usize) -> String {
    let fits = |chat: &Arc<Listed>| {
        holds(&chat.title, wanted) || folders(chat).any(|folder| holds(folder, wanted))
    };
    let chats: Vec<Arc<Listed>> = chats.into_iter().filter(fits).collect();
    let count = match chats.len() {
        1 => "1 chat".to_owned(),
        count => format!("{count} chats"),
    };
    let with = match wanted {
        "" => String::new(),
        wanted => format!(" with \"{wanted}\" in the title or folder"),
    };
    match chats.len() {
        0 => format!("There is no chat{with}."),
        1 => format!("{count}{with}:\n{}", listing(root, chats, rows)),
        _ => format!(
            "{count}{with}, the last used first:\n{}",
            listing(root, chats, rows)
        ),
    }
}

/// A line for each chat, the last used first, with where its time went.
fn listing(root: &Path, mut chats: Vec<Arc<Listed>>, rows: usize) -> String {
    chats.sort_by(|one, other| other.updated_at.cmp(&one.updated_at));
    let entries: HashMap<String, Entry> = match WORKSPACE.read(root) {
        Ok(Found::Listed(listed)) => listed
            .chats
            .into_iter()
            .map(|entry| (entry.id.clone(), entry))
            .collect(),
        _ => HashMap::new(),
    };
    let shown = &chats[..rows.min(chats.len())];
    let mut lines = light::each(shown, |chat| {
        // Their time is told without their calls.
        let entry = entries.get(&chat.id);
        let light = entry.and_then(|entry| light_chats::read(root, entry).ok());
        let read = light.as_ref().and_then(|light| Chat::read(&light.text));
        line(chat, read.map(|chat| chat.report(&|_, saved| saved, None)))
    });
    if chats.len() > rows {
        lines.push(format!("\n{} more not listed.", chats.len() - rows));
    }
    lines.join("\n")
}

fn line(chat: &Listed, report: Option<Report>) -> String {
    let place = folders(chat).next().map(|folder| format!(", {folder}"));
    let took = match report.filter(|report| report.replies > 0) {
        Some(report) => {
            let so_far = if report.running { " so far" } else { "" };
            let replies = match report.replies {
                1 => "1 reply".to_owned(),
                count => format!("{count} replies"),
            };
            format!(
                "{}{so_far} over {replies} ({})",
                markdown::time(report.ms),
                markdown::made_of(&report.families)
            )
        }
        None => "no time recorded".into(),
    };
    format!(
        "- \"{}\" (id {}){}, last used {}: {took}",
        chat.title,
        chat.id,
        place.unwrap_or_default(),
        chat.updated_at
    )
}
