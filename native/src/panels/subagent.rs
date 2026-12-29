//! A sub-agent's conversation (SubagentPanel.svelte): the task it was given, its messages among its own
//! calls, the sub-agents it started and what it came to. It follows its reply as that runs, and stays
//! where its reader left it while its chat is away or it is closed.
use crate::{
    chat::{
        Of, Piece,
        column::{Handle, Lies, Messages, column},
    },
    format,
    kit::{Child, El, el, icon, many, print, soft, time},
    look::HasLook,
    model::{ActivityStatus, Chat, HasModel, Message, Provider, Status},
    text::markdown,
    ui::{ModelMark, layered, measured},
    work::{
        self,
        outcome::{self, Outcome},
        subagents,
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, IntoElement, ParentElement, Pixels, SharedString,
    Styled, Window, base::ScrollbarHandle, div, px,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

/// The names of its parts, and of itself.
pub const ID: &str = "subagent-panel";
/// The room between two parts of the conversation.
const GAP: f32 = 4.;

pub struct Conversation {
    chat: SharedString,
    pub message: SharedString,
    pub agent: SharedString,
    /// Where its reader is, once it was shown.
    column: Option<Handle>,
}

impl Conversation {
    pub fn new(
        chat: &SharedString,
        message: SharedString,
        agent: SharedString,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|_| Self {
            chat: chat.clone(),
            message,
            agent,
            column: None,
        })
    }

    /// Whether the chat still holds the reply and its sub-agent.
    pub fn is_held(&self, chat: &Chat) -> bool {
        let message = chat.message(&self.message);
        message.is_some_and(|message| subagents::find(message, &self.agent).is_some())
    }

    pub fn name(&self, cx: &App) -> SharedString {
        let held = cx.model().workspace.read(cx).held(&self.chat);
        let name = held.and_then(|held| {
            let found = subagents::find(held.read(cx).message(&self.message)?, &self.agent)?;
            Some(found.agent.name.clone())
        });
        name.unwrap_or_else(|| "Sub-agent".into())
    }

    #[cfg(test)]
    pub fn place(&self) -> Option<crate::chat::column::Place> {
        self.column.as_ref()?.with(|column| column.place())
    }

    /// Its column, which opens at its end and follows that while the sub-agent runs, and at the task
    /// of one that is done.
    fn column(&mut self, live: bool) -> Handle {
        let agent = self.agent.clone();
        let made = self.column.get_or_insert_with(|| {
            let handle = match live {
                true => Handle::default(),
                false => Handle::from_the_beginning(),
            };
            handle.set_messages(std::iter::once((agent, 400.)));
            handle
        });
        made.clone()
    }
}

/// What the panel says of its sub-agent.
struct About {
    parent: Option<SharedString>,
    model: Option<(SharedString, ModelMark)>,
    reasoning: Option<SharedString>,
    calls: usize,
    live: bool,
    outcome: Outcome,
    /// When it began, and how long it ran, where that is known.
    began: Option<format::Millis>,
    took: Option<format::Millis>,
    task: Option<SharedString>,
    truncated: bool,
    interrupted: bool,
    result: Option<SharedString>,
}

impl About {
    /// What `message` says of the sub-agent `id`, `carried` by a later reply that waits for it.
    fn read(message: &Message, id: &str, carried: bool) -> Option<Self> {
        let found = subagents::find(message, id)?;
        let (holder, agent) = (found.holder, found.agent);
        let reply = if carried {
            Status::Running
        } else {
            message.status
        };
        let live = agent.status == ActivityStatus::Running && reply == Status::Running;
        let runs = subagents::runs(agent);
        // The call that holds it is its provider's: claude:agents, codex:agents.
        let provider = holder.id.split(':').next().and_then(Provider::of);
        let model = runs.model.map(|name| {
            let mark = ModelMark::of(provider.unwrap_or(Provider::Claude), &name);
            (name, mark)
        });
        let result = (!live).then(|| subagents::result(agent)).flatten();
        Some(Self {
            parent: subagents::delegating(holder, agent).map(|parent| parent.name.clone()),
            model,
            reasoning: runs.reasoning,
            calls: message
                .tools()
                .filter(|tool| tool.parent_id.as_deref() == Some(id))
                .count(),
            live,
            outcome: outcome::of_agent(agent, reply),
            began: format::parse(&message.created_at)
                .zip(agent.start_ms)
                .map(|(began, start)| began + start as format::Millis),
            took: agent.elapsed_ms.map(|took| took as format::Millis),
            task: agent.task.clone().filter(|task| !task.is_empty()),
            truncated: agent.messages_truncated == Some(true),
            interrupted: subagents::is_interrupted(agent),
            result: result.map(Into::into),
        })
    }
}

/// Its conversation, `wide` wide, in a column that scrolls by itself.
pub fn draw(
    conversation: &Entity<Conversation>,
    wide: Pixels,
    _: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let own = conversation.read(cx);
    let (chat, message, agent) = (own.chat.clone(), own.message.clone(), own.agent.clone());
    let workspace = cx.model().workspace.clone();
    let held = workspace.update(cx, |workspace, cx| workspace.hold(&chat, cx))?;
    let of = Of {
        last: held.read(cx).messages.last().map(|last| &last.id) == Some(&message),
        chat: held,
        chat_id: chat,
        message,
        read_only: false,
    };
    let live = About::read(of.read(cx)?, &agent, work::is_carried(&of, cx))?.live;
    let handle = conversation.update(cx, |own, _| own.column(live));
    let says = Rc::new(Says {
        of,
        agent: agent.clone(),
    });
    let lies = Lies {
        widest: wide,
        aside: px(14.),
        above: px(12.),
        below: px(22.),
    };
    // Its scrollbar lies over it and takes no room.
    let _ = handle.content_size();
    let id = SharedString::from(format!("{ID}/{agent}"));
    let column = div()
        .size_full()
        .child(layered(column(id, &handle, says, lies, live)));
    Some(column.into_any_element())
}

/// The conversation as its column asks for it.
struct Says {
    of: Of,
    agent: SharedString,
}

impl Messages for Says {
    fn generation(&self, _: usize, _: &SharedString, cx: &mut App) -> u64 {
        let changes = self.of.read(cx).map(|message| message.changes);
        let mut made = DefaultHasher::new();
        changes.hash(&mut made);
        work::generation(&self.of.message, cx).hash(&mut made);
        work::is_carried(&self.of, cx).hash(&mut made);
        cx.own().chat.thoughts.hash(&mut made);
        made.finish()
    }

    fn changes(&self, _: usize, _: &SharedString, cx: &mut App) -> u64 {
        let own = self.of.read(cx).map_or(0, |message| message.changes);
        own.wrapping_add(work::came(&self.of.message, cx))
    }

    fn opened(&self, _: usize, _: &SharedString, cx: &mut App) -> u64 {
        work::opens(&self.of.message, cx)
    }

    fn arrived(&self, _: usize, _: &SharedString, cx: &mut App) -> u64 {
        work::arrived(&self.of.message, cx)
    }

    fn pieces(&self, _: usize, _: &SharedString, _: &mut Window, cx: &mut App) -> Vec<Piece> {
        let carried = work::is_carried(&self.of, cx);
        let about = self.of.read(cx);
        let about = about.and_then(|message| About::read(message, &self.agent, carried));
        let Some(about) = about else {
            return Vec::new();
        };
        let mut pieces: Vec<Piece> = Vec::new();
        let above = |pieces: &[Piece]| if pieces.is_empty() { 0. } else { GAP };
        let (of, agent) = (self.of.clone(), self.agent.clone());
        let color = of
            .read(cx)
            .and_then(|message| message.settings.as_ref()?.connection_id.clone());
        pieces.push(self.piece("about", 0., about.calls as u64, move |cx| {
            let carried = work::is_carried(&of, cx);
            let about = of
                .read(cx)
                .and_then(|own| About::read(own, &agent, carried));
            match about {
                Some(about) => {
                    let ends = about.live && work::can_end(&of.chat_id, cx);
                    let stop = ends.then(|| {
                        let (chat, agent) = (of.chat_id.clone(), agent.clone());
                        soft("Stop")
                            .class("small")
                            .key(of.key(format_args!("subagent/{agent}/stop")))
                            .press(move |_, _, cx| work::end(&chat, &agent, cx))
                    });
                    let says = says(&about, color.as_ref(), cx);
                    says.child(el("span.gap")).children(stop).into_any_element()
                }
                None => div().into_any_element(),
            }
        }));
        if let Some(text) = about.task.clone() {
            pieces.push(self.piece("task", 9., text.len() as u64, move |_| task(&text)));
        }
        let work = crate::chat::agent_work(&self.of, &self.agent, cx);
        let divided = !work.is_empty();
        if divided {
            pieces.push(self.piece("gap", GAP, 0, |_| div().into_any_element()));
        }
        pieces.extend(work);
        let notes = [
            (
                about.live && !divided,
                "Waiting for the sub-agent’s first update…",
            ),
            (
                about.truncated,
                "Older versions kept only 16 of its messages.",
            ),
            (about.interrupted, "A message stopped before it finished."),
        ];
        for (at, (_, text)) in notes.iter().enumerate().filter(|(_, (is, _))| *is) {
            let text = *text;
            let above = above(&pieces);
            pieces.push(self.piece(&format!("note-{at}"), above, 0, move |_| note(text)));
        }
        if let Some(text) = about.result.clone() {
            let key = self.key("answer");
            let version = (text.len() as u64) << 1 | u64::from(divided);
            let above = above(&pieces);
            pieces.push(self.piece("result", above, version, move |_| {
                result(key.clone(), &text)
            }));
        } else if !about.live {
            let text = "No result was reported for this sub-agent.";
            let above = above(&pieces);
            pieces.push(self.piece("no-result", above, 0, move |_| note(text)));
        }
        pieces
    }
}

impl Says {
    fn key(&self, part: &str) -> SharedString {
        self.of.key(format!("subagent/{}/{part}", self.agent))
    }

    /// A piece of the panel's own, `above` beneath what comes before it.
    fn piece(
        &self,
        part: &str,
        above: f32,
        version: u64,
        draw: impl Fn(&mut App) -> AnyElement + 'static,
    ) -> Piece {
        Piece::new(self.key(part), version, move |_, cx| {
            div().pt(px(above)).child(draw(cx)).into_any_element()
        })
        .slides()
    }
}

/// What it is: its model, how hard that thinks, how long it ran, and how it ended.
fn says(about: &About, connection: Option<&SharedString>, cx: &mut App) -> El {
    let look = cx.look();
    let settings = cx.model().workspace.read(cx).settings();
    let account = connection.and_then(|id| settings.fleet.connection(id));
    let account = account.map(|own| own.account_id.clone());
    let account = account.map(|id| crate::ui::account_color(settings.account_color(&id), &look));
    let mark: Child = match &about.model {
        Some((_, mark)) => print(mark, 28., account).into(),
        None => icon("bot", 28.).into(),
    };
    let ran = match about.live {
        true => about.began.map(|began| (cx.clock() - began).max(0)),
        false => about.took,
    };
    let ended = about.began.zip(about.took).filter(|_| !about.live);
    let now = cx.now();
    let word = match about.outcome {
        _ if about.live => None,
        Outcome::Complete => None,
        outcome => Some(outcome.label().to_owned()),
    };
    let parts = [
        about.reasoning.as_ref().map(ToString::to_string),
        ran.map(|ran| time(ran as f64 / 1000.)),
        (about.calls > 0).then(|| many(about.calls, "call", "calls")),
        about
            .parent
            .as_ref()
            .map(|parent| format!("started by {parent}")),
        word,
        ended.map(|(began, took)| crate::panel::ago(began + took, now).to_lowercase()),
    ];
    let small: Vec<String> = parts.into_iter().flatten().collect();
    let name = about
        .model
        .as_ref()
        .map_or("Sub-agent".into(), |(name, _)| name.clone());
    el("div.sub-agent").child(mark).child(
        el("div")
            .child(el("b").child(name))
            .child(el("small").child(small.join(", "))),
    )
}

/// The task the sub-agent was given, as the message that began it.
fn task(text: &SharedString) -> AnyElement {
    let bubble = el("div.mine.bubble")
        .role("region")
        .says("Task")
        .child(el("p").child(text.clone()));
    let row = el("div.mine-row").key("task").child(bubble);
    measured(SharedString::from(format!("{ID}/task")), row).into_any_element()
}

fn note(text: &'static str) -> AnyElement {
    // Within another, by which assistive technology is told of it.
    el("div")
        .child(el("p.none").key(text).child(text))
        .into_any_element()
}

/// What the sub-agent came to.
fn result(key: SharedString, text: &SharedString) -> AnyElement {
    let result = div().pt(px(8.)).child(markdown(key, text.clone()));
    measured(SharedString::from(format!("{ID}/result")), result).into_any_element()
}
