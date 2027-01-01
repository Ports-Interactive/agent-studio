//! The user's chats as an agent reads them, so that it finds the one to read or to write to: chat_read
//! with `list` or `search`. A line for each, the last used first, without those that belong to workflows,
//! which nobody else writes to.
use super::{given, has_id, id_named, matching, title_named, ReadInput};
use crate::{
    relay_sync::json::text,
    sends::places,
    workflows::{
        host::{Host, Listed},
        js,
        studio::Studio,
        supervisor::{self, Workflows},
    },
    App,
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// How many a list names where its agent asks for no number: the answer says how many there are.
const LISTED: usize = 40;
/// How much of a chat's id tells it from the others, as pc_status has them.
const SHORT_ID: usize = 8;

/// Which of the user's lists.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum List {
    Chats,
    History,
}

/// The chats that belong to workflows: those their runs and assistants work in, and those that agents
/// there started (`withStarted` in src/lib/started-chats.ts).
fn of_workflows(app: &App, heads: &[Arc<Listed>]) -> HashSet<String> {
    let Some(flows) = app.try_state::<Workflows>() else {
        return HashSet::new();
    };
    let mut theirs = supervisor::workflow_chats(&flows);
    // Until its store is read, a chat a workflow began is taken for one.
    if !supervisor::is_settled(&flows) {
        let began = heads.iter().filter(|head| head.by_workflow);
        theirs.extend(began.map(|head| head.id.clone()));
    }
    let starter = |head: &Listed| {
        let by = head.started_by.as_ref().filter(|by| by["apart"] != true)?;
        text(by, "chatId").map(str::to_owned)
    };
    let started: Vec<(&str, String)> = heads
        .iter()
        .filter_map(|head| Some((head.id.as_str(), starter(head)?)))
        .collect();
    while !theirs.is_empty() {
        let more: Vec<&(&str, String)> = started
            .iter()
            .filter(|(id, by)| theirs.contains(by) && !theirs.contains(*id))
            .collect();
        if more.is_empty() {
            break;
        }
        theirs.extend(more.iter().map(|(id, _)| (*id).to_owned()));
    }
    theirs
}

/// Whether a chat belongs to a workflow, which alone writes to it.
pub(super) fn is_a_workflow_s(app: &App, studio: &Studio, chat: &str) -> bool {
    of_workflows(app, &studio.chats()).contains(chat)
}

fn short(id: &str) -> &str {
    id.get(..SHORT_ID).unwrap_or(id)
}

/// When a chat was last used, on this computer's clock.
fn used(head: &Listed) -> Option<String> {
    let at = js::parse_date(&head.updated_at)?;
    let at = jiff::Timestamp::from_millisecond(at).ok()?;
    let zoned = at.to_zoned(js::local_zone());
    Some(zoned.strftime("%Y-%m-%d %H:%M").to_string())
}

/// What its folder is called.
fn folder(head: &Listed) -> &str {
    let path = head.project.as_deref().unwrap_or_default();
    let name = path.trim_end_matches(['/', '\\']);
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    match name {
        "" => "Standalone",
        name => name,
    }
}

/// A chat of the user's in a line.
fn line(studio: &Studio, head: &Listed, titles: &HashMap<&str, &str>) -> String {
    let model = text(&head.settings, "model").unwrap_or_default();
    let model = match model {
        "" => super::agent_name(text(&head.settings, "provider").unwrap_or("claude")).to_owned(),
        model => places::model_name(model),
    };
    let host = studio.chat_host(head);
    let elsewhere = host
        .filter(|host| *host != studio.here().environment)
        .map(|host| studio.computer_name(&host))
        .map(|name| format!("on {}", name.as_deref().unwrap_or("another computer")));
    let starter = head.started_by.as_ref().and_then(|by| text(by, "chatId"));
    let starter = starter.and_then(|id| titles.get(id));
    let parts = [
        Some(head.stands.to_owned()),
        used(head).map(|at| format!("last used {at}")),
        Some(folder(head).to_owned()),
        Some(model),
        elsewhere,
        starter.map(|title| format!("started by the chat \"{title}\"")),
        head.archived.then(|| "in History".to_owned()),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    format!(
        "- \"{}\" (id {}): {}",
        head.title,
        short(&head.id),
        parts.join(", ")
    )
}

/// Those of these chats that have the most of these words in their title and folder, and how many that is:
/// agents search for what a chat is about in their own words, of which its title may have one.
fn searched<'a>(chats: Vec<&'a Arc<Listed>>, words: &[String]) -> (usize, Vec<&'a Arc<Listed>>) {
    let fits = |head: &Listed| {
        let told = format!("{} {}", head.title, folder(head)).to_lowercase();
        let had = words.iter().filter(|word| told.contains(word.as_str()));
        had.count()
    };
    let chats: Vec<(usize, &Arc<Listed>)> =
        chats.into_iter().map(|head| (fits(head), head)).collect();
    let most = chats.iter().map(|(fits, _)| *fits).max().unwrap_or(0);
    let best = chats.into_iter().filter(|(fits, _)| *fits == most);
    (most, best.map(|(_, head)| head).collect())
}

/// The same as it was read without the work of its replies, if it was.
pub(super) fn read(light: Option<Arc<Value>>, head: &Listed) -> Result<Arc<Value>, String> {
    light.ok_or_else(|| format!("\"{}\" could not be read.", head.title))
}

/// The user's chats that `input` asks for, but for the one that asks. A search that finds none says so and
/// names those that come nearest, or all of them.
pub(super) fn text_of(app: &App, studio: &Studio, own: &str, input: &ReadInput) -> String {
    let heads = studio.chats();
    let hidden = of_workflows(app, &heads);
    let titles: HashMap<&str, &str> = heads
        .iter()
        .map(|head| (head.id.as_str(), head.title.as_str()))
        .collect();
    let words: Vec<String> = given(input.search.as_ref())
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let within = |list: Option<List>| -> Vec<&Arc<Listed>> {
        heads
            .iter()
            .filter(|head| head.id != own && !hidden.contains(&head.id))
            .filter(|head| match list {
                Some(List::Chats) => !head.archived,
                Some(List::History) => head.archived,
                None => true,
            })
            .collect()
    };
    let mut list = input.list;
    let (mut fits, mut found) = searched(within(list), &words);
    if fits == 0 && !words.is_empty() && list.is_some() {
        // It may lie in the other list, which its line says.
        let (elsewhere, all) = searched(within(None), &words);
        if elsewhere > 0 {
            (fits, found, list) = (elsewhere, all, None);
        }
    }
    found.sort_by(|a, b| js::compare(&b.updated_at, &a.updated_at));
    let place = match list {
        Some(List::Chats) => " in Chats",
        Some(List::History) => " in History",
        None => "",
    };
    if found.is_empty() {
        return format!("The user has no other chat{place}.");
    }
    let named = words.join(" ");
    let heading = match fits {
        _ if words.is_empty() => format!("The user's chats{place}"),
        fits if fits == words.len() => format!("The user's chats{place} named so (\"{named}\")"),
        0 => format!("No chat of the user's has any of these words (\"{named}\") in its title or folder. The user's chats{place}"),
        _ => format!("No chat of the user's{place} has all of these words (\"{named}\") in its title or folder. Those with most of them"),
    };
    let all = found.len();
    let most = input.count.map_or(LISTED, |count| count as usize);
    let lines: Vec<String> = found
        .into_iter()
        .take(most)
        .map(|head| line(studio, head, &titles))
        .collect();
    let of = match lines.len() < all {
        true => format!(
            "the last {} of {all}; count lists more, and search finds words of a title or a folder",
            lines.len()
        ),
        false => "the last used first".into(),
    };
    format!("{heading}, {of}:\n{}", lines.join("\n"))
}

/// The chat an agent names: one it started, or any other of the user's. Those of workflows are left out, but for
/// those that are `also` for it, by their ids. It never gets one that it may not have meant: where a name could be
/// that of another, it hears which there are.
pub(super) fn find(
    app: &App,
    studio: &Studio,
    own: &str,
    wanted: &str,
    also: &dyn Fn(&str) -> bool,
) -> Result<Arc<Listed>, String> {
    let (id, title) = (id_named(wanted), title_named(wanted));
    let heads = studio.chats();
    // Those that cannot be read just now, each with what it was called when it last could.
    let unread = studio.unread(&heads);
    let known = heads.iter();
    let known = known.map(|head| (head.id.clone(), head.title.clone()));
    let known: Vec<(String, String)> = known.chain(unread.iter().cloned()).collect();
    let found = matching(&known, wanted);
    if found.iter().any(|at| *at >= heads.len()) {
        return Err(format!(
            "\"{title}\" cannot be read right now. Try again in a moment, or name another chat by its id."
        ));
    }
    let found: Vec<&Arc<Listed>> = found.into_iter().map(|at| &heads[at]).collect();
    let hidden = of_workflows(app, &heads);
    let is_open = |head: &&Arc<Listed>| {
        let is_open = head.is_started_by(own) || !hidden.contains(&head.id) || also(&head.id);
        head.id != own && is_open
    };
    let mut theirs: Vec<&Arc<Listed>> = found.iter().copied().filter(is_open).collect();
    let lines = |chats: &[&Arc<Listed>]| {
        let titles = HashMap::new();
        let lines = chats.iter().map(|head| line(studio, head, &titles));
        lines.collect::<Vec<_>>().join("\n")
    };
    if !theirs.iter().any(|head| has_id(&head.id, &id)) {
        let is_unknown = |(_, title): &(String, String)| title.is_empty();
        if !theirs.is_empty() && unread.iter().any(is_unknown) {
            return Err(format!(
                "Not all of the user's chats can be read right now, and another one may be called \"{title}\" as well. Try again in a moment, or name the one you mean by its id:\n{}",
                lines(&theirs)
            ));
        }
        // One it started itself comes first where several have the name.
        if theirs.iter().any(|head| head.is_started_by(own)) {
            theirs.retain(|head| head.is_started_by(own));
        }
    }
    match theirs.as_slice() {
        [one] => Ok(Arc::clone(one)),
        [] if found.iter().any(|head| head.id == own) => Err("That is this chat.".into()),
        [] if !found.is_empty() => Err(format!(
            "\"{title}\" belongs to a workflow, which alone writes to it. workflow_status reads a run."
        )),
        [] if !unread.is_empty() => Err(format!(
            "No chat of the user's that can be read right now is called \"{title}\", and not all of them can be. Try again in a moment."
        )),
        [] => Err(format!(
            "The user has no chat called \"{title}\". chat_read lists their chats: list says which, and search finds words of a title."
        )),
        several => {
            let whose = match several.iter().all(|head| head.is_started_by(own)) {
                true => "you started",
                false => "of the user's",
            };
            Err(format!(
                "Several chats {whose} are called \"{title}\". Name one by its id:\n{}",
                lines(several)
            ))
        }
    }
}
