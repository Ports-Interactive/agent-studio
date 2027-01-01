//! What stands in a chat beside its replies: what its user wrote, and what others sent it, which are its
//! agent's to answer: another chat, a workflow, its own background work, or the app as a limit reset or its
//! user had it go on after a stop.
use super::tree::{Leaf, leaf};
use crate::{
    chat::{
        Of,
        days::clock,
        face,
        notes::{first_event, open_chat},
        open_agent,
        parts::Part,
        recall,
    },
    history,
    kit::{El, copy, el, ib, icon, print},
    look::{HasLook, arranged::Mine},
    model::{About, HasModel, Image, Message, Row, Sender, Tool, Workspace, started},
    sidebar,
    text::{Said, markdown, selectable},
    ui::made_of,
    viewers,
    work::{visual::Mark, within},
};
use gpui_kit::{App, SharedString, Window};
use serde_json::Value;

/// The images `ids` names among those of the message, or all of them.
fn images(of: &Of, ids: Option<&[SharedString]>, cx: &App) -> Vec<Image> {
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    let of_these = |image: &&Image| ids.is_none_or(|ids| ids.contains(&image.id));
    message.images.iter().filter(of_these).cloned().collect()
}

/// Words of the user's in their bubble, or as they are marked otherwise, with their images over them.
fn bubble(id: SharedString, text: &SharedString, images: &[Image], cx: &mut App) -> El {
    let plain = cx.own().chat.mine == Mine::Plain;
    let held = viewers::attached(images, cx);
    el("div.mine")
        .key(format!("{id}/bubble"))
        .class(if plain { "plain" } else { "bubble" })
        .children(held)
        .children((!text.is_empty()).then(|| el("p").put(selectable(id, text.clone()))))
}

/// The sub-agent that what the user wrote is about, over their words, which they wrote on its page: a press
/// leads there.
fn about(of: &Of, about: &About, id: &str) -> El {
    let (chat, agent) = (of.chat_id.clone(), about.id.clone());
    let leads = el("button.link")
        .key(of.key(format_args!("about/{id}")))
        .child(format!("About {}", about.name))
        .press(move |press, _, cx| {
            let apart = press.event.modifiers().secondary(cx);
            open_agent(&chat, &agent, apart, cx);
        });
    el("small.by").child(icon("bot", 13.)).child(leads)
}

/// What the user wrote.
pub fn mine(of: &Of, cx: &App) -> Option<Leaf> {
    let message = of.read(cx)?;
    let text = SharedString::from(message.text());
    let sent = clock(&message.created_at);
    let runs = of.chat.read(cx).running().is_some();
    let free = !of.read_only && !runs && !history::is_held(&of.chat_id, cx);
    let version = made_of((message.changes, free, cx.own().chat.mine));
    let (own, said) = (of.clone(), text.clone());
    let of_one = message.about.clone();
    let row = leaf(
        of.key("mine"),
        version,
        || el("div.mine-row"),
        move |row, _, cx| {
            let of = &own;
            let images = images(of, None, cx);
            let name = match &sent {
                Some(sent) => format!("You, {sent}"),
                None => "You".into(),
            };
            let words = bubble(of.key("mine/words"), &text, &images, cx);
            let copied = text.clone();
            let copies = ib("copy", "Copy")
                .key(of.key("mine/copy"))
                .press(move |_, _, cx| copy(copied.to_string(), cx));
            let rewinds = free.then(|| {
                let (chat, message) = (of.chat_id.clone(), of.message.clone());
                ib("undo-2", "Rewind here")
                    .key(of.key("rewind"))
                    .press(move |_, _, cx| history::rewind(&chat, Some(&message), cx))
            });
            let row = row.role("article").says(name);
            row.children(of_one.as_ref().map(|one| about(of, one, "mine")))
                .child(words)
                .child(el("span.mine-acts").child(copies).children(rewinds))
        },
    );
    Some(row.told_whole().says(move |_| Said::one(said.clone())))
}

/// What the user told the reply that runs, which stands between two parts of it. To a sub-agent, which
/// takes nothing else from them, it is a message as any.
pub fn steered(of: &Of, part: &Part, cx: &App) -> Option<Leaf> {
    let message = of.read(cx)?;
    let steer = message.steering.get(part.steer?)?;
    let mut places = message.steering_places.iter();
    let place = places.find(|place| place.id == steer.id);
    let carried = place.and_then(|place| place.images.clone());
    let of_one = place.and_then(|place| place.about.clone());
    let (text, id) = (steer.text.clone(), steer.id.clone());
    let at = part.since.as_ref().and_then(|at| clock(at));
    let steers = of.within(cx).is_none();
    let version = made_of((&text, &carried, &at, &of_one, cx.own().chat.mine));
    let (own, said) = (of.clone(), text.clone());
    let row = leaf(
        of.key(format_args!("steer/{id}")),
        version,
        || el("div.mine-row.steered"),
        move |row, _, cx| {
            let images = match &carried {
                Some(ids) => images(&own, Some(ids), cx),
                None => Vec::new(),
            };
            let name = if steers {
                "Steering message, you"
            } else {
                "You"
            };
            let name = match &at {
                Some(at) => format!("{name}, {at}"),
                None => name.into(),
            };
            let words = own.key(format_args!("steer/{id}/words"));
            let by = match &of_one {
                Some(one) => Some(about(&own, one, &id)),
                None => steers.then(|| {
                    el("small.by")
                        .child(icon("ship-wheel", 13.))
                        .child("Steered")
                }),
            };
            row.role("group")
                .says(name)
                .children(by)
                .child(bubble(words, &text, &images, cx))
        },
    );
    Some(row.told_whole().says(move |_| Said::one(said.clone())))
}

/// A message its user did not write, or none where they did. The app's own while a chat was idle shows
/// nothing: the row of its reply tells of it.
pub fn others(of: &Of, cx: &App) -> Option<Option<Leaf>> {
    let message = of.read(cx)?;
    let text = SharedString::from(message.text());
    if of.within(cx).is_some() {
        return Some(Some(task(of, message, text, cx)));
    }
    if message.sent_by.as_deref() == Some("limit") {
        let words = "Went on once the limit reset".into();
        return Some(Some(aside(of, message, "gauge", words)));
    }
    if let Some(after) = &message.after_stop {
        let said = SharedString::from(after.says());
        let sign = || el("p.aside.went-on");
        return Some(Some(line(of, message, sign, "rotate-cw", said)));
    }
    if message.idle_compact {
        return Some(None);
    }
    if let Some(work) = &message.from_work {
        let mark = match work.kind.as_ref() {
            "monitor" => "activity",
            "command" => "square-terminal",
            _ => "layers",
        };
        return Some(Some(aside(of, message, mark, text)));
    }
    let starter = {
        let row = cx.model().workspace.read(cx).row(&of.chat_id);
        row.and_then(|row| Some(row.started_by.as_ref()?.chat_id.clone()))
    };
    if let Some((from, name)) = writer(message, starter.as_deref()) {
        return Some(Some(letter(of, message, from, name, text)));
    }
    let ended = started::ended(message, starter.as_deref());
    if !ended.is_empty() {
        return Some(Some(endings(of, message, ended)));
    }
    let workflow = message.sent_by.as_deref() == Some("workflow");
    workflow.then(|| Some(update(of, message, text, cx)))
}

/// The chat whose agent wrote a message, by its id where that is known, and what it was called: none for what its
/// user, the app or a workflow wrote, nor for what the chats this one started came to. `starter` is the chat that
/// started this one.
pub fn writer(
    message: &Message,
    starter: Option<&str>,
) -> Option<(Option<SharedString>, SharedString)> {
    let app = message.sent_by.as_deref() == Some("limit")
        || message.after_stop.is_some()
        || message.idle_compact
        || message.from_work.is_some()
        || started::wakes(message.writers(), starter);
    if app {
        return None;
    }
    match (&message.from_chat, message.senders.first()) {
        (Some(from), _) => Some((from.chat_id.clone(), from.name.clone())),
        (_, Some(sender)) => Some((Some(sender.chat_id.clone()), sender.name.clone())),
        _ => None,
    }
}

/// A quiet line of what happened.
fn aside(of: &Of, message: &Message, mark: &'static str, words: SharedString) -> Leaf {
    line(of, message, || el("p.aside"), mark, words)
}

fn line(
    of: &Of,
    message: &Message,
    sign: fn() -> El,
    mark: &'static str,
    words: SharedString,
) -> Leaf {
    let (id, said) = (of.key("note/words"), words.clone());
    let draw = move |own: El, _: &mut Window, _: &mut App| {
        let words = selectable(id.clone(), words.clone());
        own.child(icon(mark, 14.)).child(el("span").put(words))
    };
    leaf(of.key("note"), message.changes, sign, draw)
        .told_whole()
        .says(move |_| Said::one(said.clone()))
}

/// The title of the chat `id`, where the window has it.
fn title_of(id: &str, cx: &App) -> Option<SharedString> {
    let workspace = cx.model().workspace.read(cx);
    workspace.row(id).map(|row| row.title.clone())
}

/// The print of what the chat `id` uses, in the color of its account.
fn print_of(id: &str, size: f32, cx: &App) -> Option<El> {
    let workspace = cx.model().workspace.read(cx);
    let row = workspace.row(id)?.clone();
    let used = sidebar::used(&row, &row, cx);
    Some(print(&used.mark, size, used.account))
}

/// A message another chat's agent sent this chat, or one of its own sent to another.
pub fn mail(
    way: &'static str,
    with: Option<SharedString>,
    name: SharedString,
    text: SharedString,
    id: SharedString,
    row: El,
    cx: &App,
) -> El {
    let known = with.and_then(|id| Some((title_of(&id, cx)?, id)));
    let (mark, to) = match way {
        "out" => (Mark::Message, "To "),
        _ => (Mark::Received, "From "),
    };
    let title = match (&known, name.is_empty()) {
        (Some((title, _)), _) => title.clone(),
        (None, true) => "a chat that is gone".into(),
        (None, false) => name,
    };
    let head = el("small").child(to).child(el("b").child(title.clone()));
    let head = match &known {
        Some((_, chat)) => {
            let chat = chat.clone();
            let opens = el("button.mail-from").key(SharedString::from(format!("{id}/open")));
            opens
                .says(title)
                .child(head)
                .press(move |_, _, cx| open_chat(chat.clone(), cx))
        }
        None => head,
    };
    let words = el("span").put(markdown(id, text));
    row.class(way)
        .child(icon(mark.icon(), 15.))
        .child(el("span").child(head).child(words))
        .children(known.and_then(|(_, chat)| print_of(&chat, 17., cx)))
}

/// What the agent wrote to another chat by the call `tool`: nothing where what it sent is not known.
pub fn sent(of: &Of, tool: &Tool, cx: &App) -> Option<Leaf> {
    let input: Value = serde_json::from_str(tool.input.as_ref()?).ok()?;
    let text = SharedString::from(input["message"].as_str()?.trim().to_owned());
    let named = input["chat"].as_str()?.trim();
    let workspace = cx.model().workspace.read(cx);
    let to = addressed(named, workspace).map(|row| row.id.clone());
    let name = SharedString::from(named.to_owned());
    let (id, said) = (of.key(format_args!("sent/{}", tool.id)), text.clone());
    let version = made_of((&text, &to));
    let words = SharedString::from(format!("{id}/words"));
    let draw = move |row: El, _: &mut Window, cx: &mut App| {
        mail(
            "out",
            to.clone(),
            name.clone(),
            text.clone(),
            words.clone(),
            row,
            cx,
        )
    };
    let own = leaf(id, version, || el("div.mail"), draw);
    Some(own.says(move |cx| vec![Said::markdown(&said, Default::default(), cx)]))
}

/// What the agent wrote to one of its sub-agents by the call `tool`, in the few words it summed that up in, for the
/// rest stays out of every record: a press leads to that one's page. Nothing where the chat has none it names.
pub fn told(of: &Of, tool: &Tool, cx: &App) -> Option<Leaf> {
    let (agent, name) = within::told_one(of.chat.read(cx), tool)?;
    let text = tool.detail.clone().unwrap_or_default();
    let (id, said) = (of.key(format_args!("told/{}", tool.id)), text.clone());
    let version = made_of((&text, &agent, &name));
    let (chat, key) = (of.chat_id.clone(), id.clone());
    let draw = move |row: El, _: &mut Window, cx: &mut App| {
        let mark = face(&chat, &agent, cx).mark;
        let leads = (chat.clone(), agent.clone());
        let head = el("button.mail-from")
            .key(SharedString::from(format!("{key}/open")))
            .says(format!("To {name}"))
            .child(el("small").child("To ").child(el("b").child(name.clone())))
            .press(move |press, _, cx| {
                let apart = press.event.modifiers().secondary(cx);
                open_agent(&leads.0, &leads.1, apart, cx);
            });
        let words = (!text.is_empty()).then(|| {
            let words = SharedString::from(format!("{key}/words"));
            el("span").put(selectable(words, text.clone()))
        });
        row.class("out")
            .child(icon(Mark::Message.icon(), 15.))
            .child(el("span").child(head).children(words))
            .children(mark.map(|mark| print(&mark, 17., None)))
    };
    let own = leaf(id, version, || el("div.mail"), draw);
    Some(own.says(move |_| match said.is_empty() {
        true => Vec::new(),
        false => Said::one(said.clone()),
    }))
}

/// The chat an agent wrote to: by its title or its id, or the beginning of that, as agents are told of
/// them.
pub fn addressed<'a>(named: &str, workspace: &'a Workspace) -> Option<&'a Row> {
    const SHORT: usize = 8;
    let is_it = |row: &&Row| {
        let begins = named.len() >= SHORT && row.id.starts_with(named);
        row.title == named || row.id == named || begins
    };
    workspace.rows().find(is_it)
}

/// The chat whose id begins with `id`: none where several do.
pub fn begins_with<'a>(id: &str, workspace: &'a Workspace) -> Option<&'a Row> {
    let mut rows = workspace.rows().filter(|row| row.id.starts_with(id));
    rows.next().filter(|_| rows.next().is_none())
}

/// The chat, or session of Claude Code's, that the core says a message an agent read is from
/// (`Broker::named`): the beginning of its id, which a session has none of, and what it is called. None for
/// all else that tells an agent something, as Agent Studio itself.
pub fn told_from(said: &str) -> Option<(Option<&str>, &str)> {
    let ends = said.strip_suffix(')');
    let (who, id) = match ends.and_then(|said| said.rsplit_once(" (id ")) {
        Some((who, id)) => (who, Some(id)),
        None => (said, None),
    };
    let named = |of: &str| who.strip_prefix(of)?.strip_suffix('"');
    let name = match who {
        "another chat" => "Another chat",
        "another Claude session" => "Another Claude session",
        _ => named("the chat \"").or_else(|| named("the Claude session \""))?,
    };
    Some((id, name))
}

fn letter(
    of: &Of,
    message: &Message,
    from: Option<SharedString>,
    name: SharedString,
    text: SharedString,
) -> Leaf {
    let (id, said) = (of.key("letter"), text.clone());
    let draw = move |row: El, _: &mut Window, cx: &mut App| {
        let (from, name, text) = (from.clone(), name.clone(), text.clone());
        mail("in", from, name, text, id.clone(), row, cx)
    };
    let row = leaf(
        of.key("sender"),
        message.changes,
        || el("div.mail.as-item"),
        draw,
    );
    row.says(move |cx| vec![Said::markdown(&said, Default::default(), cx)])
}

/// How long a task can be to stand whole: more shows from its beginning until one asks for all of it.
const WHOLE: usize = 420;
const WHOLE_LINES: usize = 6;

/// What the agent of its chat gave a sub-agent to do, or wrote to it as it woke that up again.
fn task(of: &Of, message: &Message, text: SharedString, cx: &App) -> Leaf {
    let first = of.chat.read(cx).messages.first();
    let begins = first.is_some_and(|first| first.id == message.id);
    let from = of.chat_id.clone();
    let (page, key) = (of.page(cx), of.key("task"));
    let long = text.len() > WHOLE || text.lines().count() > WHOLE_LINES;
    let (within, name, said) = (page.clone(), key.clone(), text.clone());
    // One that another sub-agent started has its task from that.
    let by = message.senders.first().cloned();
    let draw = move |row: El, _: &mut Window, cx: &mut App| {
        let open = !long || recall::is_open(&page, &key, cx);
        let title = match &by {
            Some(by) => by.name.clone(),
            None => title_of(&from, cx).unwrap_or("a chat that is gone".into()),
        };
        let (mark, says) = match begins {
            true => ("bot", "Task from "),
            false => (Mark::Received.icon(), "From "),
        };
        let print = match &by {
            Some(by) => {
                let mark = face(&from, &by.chat_id, cx).mark;
                mark.map(|mark| print(&mark, 17., None))
            }
            None => print_of(&from, 17., cx),
        };
        let (chat, by) = (from.clone(), by.as_ref().map(|by| by.chat_id.clone()));
        let link = el("button.link")
            .key(SharedString::from(format!("{key}/open")))
            .child(title.clone())
            .press(move |_, _, cx| match &by {
                Some(id) => open_agent(&chat, id, false, cx),
                None => open_chat(chat.clone(), cx),
            });
        let words = match open {
            true => {
                let words = SharedString::from(format!("{key}/words"));
                el("span.letter-text").put(selectable(words, text.clone()))
            }
            false => {
                let short: Vec<&str> = text.split_whitespace().collect();
                el("span.letter-text.is-cut").child(short.join(" "))
            }
        };
        let more = long.then(|| {
            let (page, key) = (page.clone(), key.clone());
            el("button.quiet")
                .key(SharedString::from(format!("{key}/more")))
                .expanded(open)
                .child(if open { "Show less" } else { "Show all of it" })
                .press(move |_, _, cx| recall::set_open(&page, &key, !open, cx))
        });
        // The record of one that another sub-agent started may have no task.
        let words = (!text.is_empty()).then_some(words);
        let letter = el("span")
            .child(el("small").child(says).child(link))
            .children(words)
            .children(more);
        row.role("article")
            .says(format!("{says}{title}"))
            .child(icon(mark, 15.))
            .child(letter)
            .children(print)
    };
    let row = leaf(
        of.key("sender"),
        message.changes,
        || el("div.mail.as-item.letter-in"),
        draw,
    );
    row.says(
        move |cx| match !long || recall::is_open(&within, &name, cx) {
            true => Said::one(said.clone()),
            false => Vec::new(),
        },
    )
}

/// Chats this chat's agent started that ended, whose replies it goes on with below.
fn endings(of: &Of, message: &Message, ended: Vec<Sender>) -> Leaf {
    let key = of.key("ended");
    let draw = move |list: El, _: &mut Window, cx: &mut App| {
        let rows = ended.iter().enumerate().map(|(at, sender)| {
            let ending = match sender.result.as_deref() {
                Some("error") => "failed",
                Some("cancelled") => "stopped",
                Some("limited") => "stopped at a usage limit",
                _ => "finished",
            };
            let known = title_of(&sender.chat_id, cx);
            let name = known.clone().unwrap_or(sender.name.clone());
            let name = match name.is_empty() {
                true => "A chat".into(),
                false => name,
            };
            let row = el("p.aside").child(icon("mail", 14.));
            let row = match known {
                Some(_) => {
                    let chat = sender.chat_id.clone();
                    let opens = el("button.quiet").key(SharedString::from(format!("{key}/{at}")));
                    let opens = opens.child(name);
                    row.child(opens.press(move |_, _, cx| open_chat(chat.clone(), cx)))
                }
                None => row.child(name),
            };
            row.child(ending)
        });
        let rows: Vec<El> = rows.collect();
        list.children(rows)
    };
    leaf(of.key("note"), message.changes, || el("div.asides"), draw)
}

/// What a workflow wrote: what happened first, over all of it once opened.
fn update(of: &Of, message: &Message, text: SharedString, cx: &App) -> Leaf {
    let first = SharedString::from(match first_event(&text) {
        first if first.is_empty() => "Update".into(),
        first => first,
    });
    let (chat, key, said) = (of.page(cx), of.key("update"), text.clone());
    let (within, name) = (chat.clone(), key.clone());
    let draw = move |row: El, _: &mut Window, cx: &mut App| {
        let open = recall::is_open(&chat, &key, cx);
        let (kept, name) = (chat.clone(), key.clone());
        let head = el("button.st-head")
            .key(key.clone())
            .expanded(open)
            .child(el("span.st-what").child(el("span").child(first.clone())))
            .press(move |_, _, cx| recall::set_open(&kept, &name, !open, cx));
        let words = SharedString::from(format!("{key}/words"));
        let words = open.then(|| el("p").put(selectable(words, text.clone())));
        let by = el("small.by")
            .child(icon("workflow", 13.))
            .child("Workflow");
        let own = el("div.mine").class("bubble").child(head).children(words);
        row.child(by).child(own)
    };
    // It opens and closes with nothing of the message changed.
    let row = leaf(
        of.key("sender"),
        message.changes,
        || el("div.mine-row"),
        draw,
    );
    row.says(move |cx| match recall::is_open(&within, &name, cx) {
        true => Said::one(said.clone()),
        false => Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::told_from;

    /// As `Broker::named` of the core has them, which the records of messages keep.
    #[test]
    fn who_a_message_is_from_is_read_as_the_core_says_it() {
        for (said, id, name) in [
            (
                "the chat \"Fix the build\" (id 3f2a91c0)",
                Some("3f2a91c0"),
                "Fix the build",
            ),
            // A title may have the same signs in it.
            (
                "the chat \"Is \"x\" (id 7) \"y\"?\" (id 3f2a91c0)",
                Some("3f2a91c0"),
                "Is \"x\" (id 7) \"y\"?",
            ),
            (
                "another chat (id 3f2a91c0)",
                Some("3f2a91c0"),
                "Another chat",
            ),
            ("the Claude session \"notes-3f\"", None, "notes-3f"),
            ("another Claude session", None, "Another Claude session"),
        ] {
            assert_eq!(told_from(said), Some((id, name)), "{said}");
        }
        for no_chat in [
            "Agent Studio",
            "the merge train of studio",
            "a workflow's command (id workflow:1:2)",
            "",
        ] {
            assert_eq!(told_from(no_chat), None, "{no_chat}");
        }
    }
}
