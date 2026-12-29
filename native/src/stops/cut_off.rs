//! The end of a chat that a stop of the computer or of Agent Studio cut off: what stopped and when, what
//! its agent was at, and what has it go on from there. Nothing goes on by itself: what a chat ran may be
//! what stops the computer.
use super::tell;
use crate::{
    chat::{
        Of, said_at,
        story::tree::{Leaf, leaf},
    },
    format, history,
    kit::{El, el, icon, soft},
    model::{
        ActivityStatus, Block, HasModel, Message, Question, QuestionAnswer,
        cut_off::{self, CutOff},
    },
    questions::Send,
    sidebar::{self, LightState},
    text::Said,
    ui::made_of,
    work,
};
use futures::{FutureExt as _, channel::oneshot, future::BoxFuture};
use gpui_kit::{App, AsyncApp, SharedString, Window};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{rc::Rc, time::Duration};

/// How long the window waits for a chat it had go on to show that, before its light says again that it
/// was cut off.
const SHOWS_WITHIN: Duration = Duration::from_secs(5);
/// The same for one that did not take an answer.
const HEARS_WITHIN: Duration = Duration::from_secs(1);
const LOOKS_EVERY: Duration = Duration::from_millis(40);

/// A chat that did not go on, and why.
#[derive(Deserialize)]
struct Stayed {
    chat: SharedString,
    error: String,
}

/// What a reply was at as a stop cut it off, in a few words.
pub fn was_doing(reply: &Message) -> SharedString {
    let last = reply.blocks.iter().rev().find_map(|block| match block {
        Block::Activity(own) => {
            let tool = own.tool.as_ref()?;
            let cut = matches!(
                tool.status,
                ActivityStatus::Running | ActivityStatus::Cancelled
            );
            // Between two calls its model thinks.
            Some(match cut {
                true => work::doing(tool),
                false => "Thinking".into(),
            })
        }
        Block::Reasoning(_) => Some("Thinking".into()),
        Block::Markdown { .. } => Some("Writing".into()),
    });
    last.filter(|does| !does.is_empty())
        .unwrap_or("Thinking".into())
}

/// What the card says of a stop.
fn heading(cut: &CutOff, again: Option<(usize, i64)>) -> String {
    match again {
        Some((count, minutes)) => {
            let count = match count {
                2 => "twice".to_owned(),
                more => format!("{more} times"),
            };
            let minutes = match minutes {
                1 => "a minute".to_owned(),
                more => format!("{more} minutes"),
            };
            format!("Cut off {count} in {minutes}")
        }
        None => cut.title().into(),
    }
}

/// A chat that was cut off, with the reply it ends in as its user sees it: the app goes on from no other.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Cut {
    chat: SharedString,
    reply: SharedString,
}

impl Cut {
    fn of(chat: &SharedString, cx: &App) -> Option<Self> {
        let workspace = cx.model().workspace.read(cx);
        let reply = workspace.row(chat)?.cut_off()?.id.clone();
        let chat = chat.clone();
        Some(Self { chat, reply })
    }

    /// That it goes on, with what its user chose for it last, and what they answer to what it had asked.
    fn asks(&self, answer: Option<&QuestionAnswer>, cx: &App) -> Value {
        let settings = cx.model().workspace.read(cx).raw_settings(&self.chat);
        let mut asked = json!({ "chat": self.chat, "reply": self.reply, "settings": settings });
        if let Some(answer) = answer {
            asked["answer"] = json!(answer);
        }
        asked
    }
}

/// The chats a stop cut off that wait for their user to go on, as the lists have them.
fn waiting(cx: &mut App) -> Vec<Cut> {
    let listed = sidebar::active_chats(cx);
    let mut all = Vec::new();
    for id in listed {
        all.extend(sidebar::stands_for(&id, cx));
        all.extend(sidebar::under(&id, cx));
    }
    let all = keeps_waiting(all, cx);
    all.iter().filter_map(|id| Cut::of(id, cx)).collect()
}

/// Those of these chats that go on with one press.
fn keeps_waiting(mut all: Vec<SharedString>, cx: &mut App) -> Vec<SharedString> {
    let cut = |id: &SharedString, cx: &App| {
        let workspace = cx.model().workspace.read(cx);
        let row = workspace.row(id);
        row.is_some_and(|row| cut_off::waits(row, |id| workspace.row(id)))
    };
    all.retain(|id| cut(id, cx));
    // What asks its user something goes on with their answer.
    all.retain(|id| sidebar::light_alone(id, cx).state == Some(LightState::CutOff));
    all
}

/// What stands at the end of a reply that was cut off, or nothing: `None` for any other reply. One whose
/// chat ends in it has it go on. Of one that asks what it had asked still, or whose user went on with words
/// of their own, a line says what became of it: where the app had it go on the message after it does.
pub fn card(of: &Of, cx: &mut App) -> Option<Option<Leaf>> {
    let message = of.read(cx)?;
    let cut = message.cut_off()?.clone();
    if !of.last {
        let messages = &of.chat.read(cx).messages;
        let at = messages.iter().position(|own| own.id == of.message)?;
        let next = messages.get(at + 1);
        let is_told = next.is_some_and(|next| next.after_stop.is_some());
        return Some((!is_told).then(|| aside(of, message.changes, &cut)));
    }
    let asks = message.still_asks().is_some();
    let restarts = cx.model().computer.read(cx).restart().is_some();
    if restarts && cut.saved {
        return Some(None);
    }
    if asks || of.read_only || history::is_answering(&of.chat_id, cx) {
        return Some(Some(aside(of, message.changes, &cut)));
    }
    let doing = match cut.saved {
        true => "saved where it stood".to_owned(),
        false => format::within(&was_doing(message)),
    };
    let changes = message.changes;
    let at = said_at(&cut.at, cx.now());
    let more = match &at {
        Some(at) => format!("{at}, {doing}"),
        None => doing,
    };
    let title = heading(&cut, cut_off::in_a_row(&of.chat.read(cx).messages));
    // A chat an agent started goes on alone, or with the chat that started it.
    let others = waiting(cx);
    let is_listed = others.iter().any(|own| own.chat == of.chat_id);
    let started = {
        let workspace = cx.model().workspace.read(cx);
        let row = workspace.row(&of.chat_id);
        row.is_some_and(|row| row.started_by.is_some())
    };
    let others = if is_listed && !started && others.len() > 1 {
        others
    } else {
        Vec::new()
    };
    let version = made_of((changes, &title, &more, &others));
    let (own, said) = (of.clone(), SharedString::from(title.clone()));
    let draw = move |card: El, _: &mut Window, _: &mut App| {
        let words = el("span")
            .child(el("b").child(title.clone()))
            .child(el("small").child(more.clone()));
        // From the stop that is shown, whatever became of the chat by the press.
        let cut = Cut {
            chat: own.chat_id.clone(),
            reply: own.message.clone(),
        };
        let goes = el("button.go")
            .key(own.key("cut/go-on"))
            .child("Continue")
            .press(move |_, _, cx| go_on_from(std::slice::from_ref(&cut), cx));
        let all = (!others.is_empty()).then(|| {
            let others = others.clone();
            soft(format!("All {}", others.len()))
                .key(own.key("cut/all"))
                .says(format!("Continue: All {} chats", others.len()))
                .press(move |_, _, cx| go_on_from(&others, cx))
        });
        card.role("status")
            .child(icon("unplug", 17.))
            .child(words)
            .child(goes)
            .children(all)
    };
    let card = leaf(of.key("cut"), version, || el("div.hold.is-cut"), draw);
    Some(Some(card.says(move |_| Said::one(said.clone()))))
}

/// The line that says what cut off a reply whose chat went on.
fn aside(of: &Of, changes: u64, cut: &CutOff) -> Leaf {
    let words = SharedString::from(cut.title());
    let said = words.clone();
    let draw = move |own: El, _: &mut Window, _: &mut App| {
        own.child(icon("unplug", 14.))
            .child(el("span").child(words.clone()))
    };
    leaf(of.key("cut"), changes, || el("p.aside"), draw)
        .told_whole()
        .says(move |_| Said::one(said.clone()))
}

/// Has the chat of a row or a card go on, or each run of the comparison that stands for which a stop cut off.
pub fn go_on_from_row(id: &SharedString, cx: &mut App) {
    let runs = sidebar::stands_for(id, cx);
    let those = match runs.len() {
        1 => runs,
        _ => keeps_waiting(runs, cx),
    };
    go_on(&those, cx);
}

/// Has these chats go on from where a stop cut them off, those their agents had started with them.
pub fn go_on(chats: &[SharedString], cx: &mut App) {
    let cut: Vec<Cut> = chats.iter().filter_map(|id| Cut::of(id, cx)).collect();
    go_on_from(&cut, cx);
}

/// The same from the replies named. Each chat works from the press on, as far as its light tells.
fn go_on_from(chats: &[Cut], cx: &mut App) {
    let free = |own: &&Cut| !history::is_busy(&own.chat, cx);
    let chats: Vec<Cut> = chats.iter().filter(free).cloned().collect();
    if chats.is_empty() {
        return;
    }
    let asked = chats.iter().map(|own| own.asks(None, cx)).collect();
    let chats = chats.into_iter().map(|own| own.chat).collect();
    let asked = asks(chats, asked, cx);
    cx.spawn(async move |cx| {
        let stayed = asked.await;
        cx.update(|cx| match stayed.as_deref() {
            Ok([]) => {}
            Ok([one]) => tell(told(one, cx), cx),
            Ok([first, rest @ ..]) => {
                let first = told(first, cx);
                tell(format!("{first} And {} more.", rest.len()), cx);
            }
            Err(error) => tell(error.clone(), cx),
        });
    })
    .detach();
}

fn titled(stayed: &Stayed, cx: &App) -> SharedString {
    let workspace = cx.model().workspace.read(cx);
    let title = workspace.row(&stayed.chat).map(|row| row.title.clone());
    title.unwrap_or_else(|| "A chat".into())
}

fn told(stayed: &Stayed, cx: &App) -> String {
    format!("{} could not go on. {}", titled(stayed, cx), stayed.error)
}

/// Asks the core to go on with chats as `asked` says, and answers those that did not. It does so after
/// what was changed here before, as a message is sent.
fn called(asked: Vec<Value>, cx: &App) -> BoxFuture<'static, Result<Vec<Stayed>, String>> {
    let client = cx.model().client.clone();
    let (answers, answer) = oneshot::channel();
    let send = move || {
        let asked = json!({ "chats": asked });
        let stayed = client.call::<Vec<Stayed>>("go_on_after_stop", asked);
        async move {
            let _ = answers.send(stayed.await);
        }
        .boxed()
    };
    let workspace = cx.model().workspace.read(cx);
    workspace.sends_after_saves(send, cx);
    async move { answer.await.map_err(|gone| gone.to_string())? }.boxed()
}

/// The same, holding them until they show that they go on.
fn asks(
    chats: Vec<SharedString>,
    asked: Vec<Value>,
    cx: &mut App,
) -> gpui_kit::Task<Result<Vec<Stayed>, String>> {
    let archived = |id: &&SharedString| {
        let row = cx.model().workspace.read(cx).row(id);
        row.is_some_and(|row| row.archived)
    };
    // Its card among the chats that are back leaves for that.
    let back: Vec<SharedString> = chats.iter().filter(archived).cloned().collect();
    if !back.is_empty() {
        sidebar::acts_on(&back, cx);
    }
    for id in &chats {
        history::answers(id, cx);
    }
    let went = called(asked, cx);
    cx.spawn(async move |cx| {
        let stayed = went.await;
        let left = stayed.as_deref().unwrap_or_default();
        let went = chats.iter().filter(|id| {
            let mut left = left.iter();
            stayed.is_ok() && !left.any(|own| own.chat == **id)
        });
        let went: Vec<SharedString> = went.cloned().collect();
        shows(&went, cx).await;
        cx.update(|cx| {
            for id in &chats {
                history::answered(id, cx);
            }
        });
        stayed
    })
}

/// Returns once the window has read that these chats went on, or after a while.
async fn shows(chats: &[SharedString], cx: &mut AsyncApp) {
    for _ in 0..SHOWS_WITHIN.as_millis() / LOOKS_EVERY.as_millis() {
        let waits = cx.update(|cx| {
            let workspace = cx.model().workspace.read(cx);
            let mut rows = chats.iter().filter_map(|id| workspace.row(id));
            rows.any(|row| row.cut_off().is_some())
        });
        if !waits {
            return;
        }
        cx.background_executor().timer(LOOKS_EVERY).await;
    }
}

/// Whether what the reply `of` had asked can still be answered: a stop cut it off, and its chat ends in it.
pub fn asks_again(of: &Of, cx: &App) -> bool {
    of.last && of.read(cx).is_some_and(|own| own.still_asks().is_some())
}

/// Takes an answer to what the reply `reply` of the chat `chat`, which was cut off, had asked: the chat goes on
/// with it once all of that is answered.
pub fn answers(chat: SharedString, reply: SharedString) -> Send {
    let own = Cut { chat, reply };
    Rc::new(move |answer: QuestionAnswer, cx: &mut App| {
        let more = {
            let workspace = cx.model().workspace.read(cx);
            let last = workspace.row(&own.chat).and_then(|row| row.cut_off());
            let others = |asked: &Question| asked.id != answer.request_id;
            last.is_some_and(|last| last.asks_still(others).is_some())
        };
        let asked = vec![own.asks(Some(&answer), cx)];
        let asked = match more {
            // It waits for the others.
            true => called(asked, cx),
            false => asks(vec![own.chat.clone()], asked, cx).boxed(),
        };
        let (own, (answers, answer)) = (own.clone(), oneshot::channel());
        cx.spawn(async move |cx| {
            let stayed = asked.await.map(|mut stayed| stayed.pop());
            // Where the chat went on without it what it had asked is gone from here, and the answer with it, so
            // that the window says what became of that.
            if let Ok(Some(stayed)) = &stayed
                && !still_ends(&own, cx).await
            {
                cx.update(|cx| tell(format!("{}: {}", titled(stayed, cx), stayed.error), cx));
            }
            let _ = answers.send(match stayed {
                Ok(None) => Ok(()),
                Ok(Some(stayed)) => Err(stayed.error),
                Err(error) => Err(error),
            });
        })
        .detach();
        async move { answer.await.map_err(|gone| gone.to_string())? }.boxed()
    })
}

/// Whether the chat still ends in that reply, once the window heard what became of it.
async fn still_ends(own: &Cut, cx: &mut AsyncApp) -> bool {
    for _ in 0..HEARS_WITHIN.as_millis() / LOOKS_EVERY.as_millis() {
        if cx.update(|cx| Cut::of(&own.chat, cx).as_ref() != Some(own)) {
            return false;
        }
        cx.background_executor().timer(LOOKS_EVERY).await;
    }
    true
}
