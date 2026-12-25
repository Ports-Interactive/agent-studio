//! A sub-agent's conversation (SubagentPanel.svelte): the task it was given, its messages among its own
//! calls, the sub-agents it started and what it came to. It follows its reply as that runs, and stays
//! where its reader left it while its chat is away or it is closed.
use super::{SidePanels, frame::Room};
use crate::{
    chat::{
        Of, Piece,
        column::{Handle, Lies, Messages, column},
    },
    look::{HasLook, Tokens},
    model::{ActivityStatus, Chat, HasModel, Message, Provider, Status},
    text::markdown,
    ui::{
        Button, Hinted, MarkShape, ModelMark, TextStyles, aloud, bar_room, icon, layered, measured,
        model_mark, spinner,
    },
    work::{
        self,
        outcome::{self, Outcome},
        subagents,
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Div, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    base::ScrollbarHandle, div, prelude::*, px, relative,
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
    /// What closes it, which has the keyboard as it opens.
    pub close: FocusHandle,
}

impl Conversation {
    pub fn new(
        chat: &SharedString,
        message: SharedString,
        agent: SharedString,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| Self {
            chat: chat.clone(),
            message,
            agent,
            column: None,
            close: cx.focus_handle(),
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
    name: SharedString,
    parent: Option<SharedString>,
    model: Option<(SharedString, ModelMark)>,
    reasoning: Option<SharedString>,
    calls: usize,
    live: bool,
    outcome: Outcome,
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
            name: agent.name.clone(),
            parent: subagents::delegating(holder, agent).map(|parent| parent.name.clone()),
            model,
            reasoning: runs.reasoning,
            calls: message
                .tools()
                .filter(|tool| tool.parent_id.as_deref() == Some(id))
                .count(),
            live,
            outcome: outcome::of_agent(agent, reply),
            task: agent.task.clone().filter(|task| !task.is_empty()),
            truncated: agent.messages_truncated == Some(true),
            interrupted: subagents::is_interrupted(agent),
            result: result.map(Into::into),
        })
    }
}

/// How the sub-agent stands, in the panel's own words.
fn says(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Background => "Running in the background",
        outcome => outcome.label(),
    }
}

pub fn draw(
    conversation: &Entity<Conversation>,
    room: Room,
    window: &mut Window,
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
    let about = About::read(of.read(cx)?, &agent, work::is_carried(&of, cx))?;
    let head = header(conversation, &about, cx);
    let live = about.live;
    let handle = conversation.update(cx, |own, _| own.column(live));
    let says = Rc::new(Says {
        of,
        agent: agent.clone(),
    });
    let lies = Lies {
        widest: room.width,
        aside: px(20.),
        above: px(16.),
        below: px(24.),
    };
    // The scrollbar takes room of its own only while there is one.
    let fits = handle.content_size().height <= handle.viewport_bounds().size.height;
    let aside = if fits { -bar_room(window) } else { px(0.) };
    let id = SharedString::from(format!("{ID}/{agent}"));
    Some(
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .mr(aside)
                    .child(layered(column(id, &handle, says, lies, live))),
            )
            .into_any_element(),
    )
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
        made.finish()
    }

    fn changes(&self, _: usize, _: &SharedString, cx: &mut App) -> u64 {
        self.of.read(cx).map_or(0, |message| message.changes)
    }

    fn opened(&self, _: usize, _: &SharedString, cx: &mut App) -> u64 {
        work::generation(&self.of.message, cx)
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
        if let Some(text) = about.task.clone() {
            pieces.push(self.piece("task", 0., text.len() as u64, move |cx| task(&text, cx)));
        }
        let work = crate::chat::agent_work(&self.of, &self.agent, cx);
        let divided = !work.is_empty();
        if divided && !pieces.is_empty() {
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
            pieces.push(self.piece(&format!("note-{at}"), above, 0, move |cx| note(text, cx)));
        }
        if let Some(text) = about.result.clone() {
            let key = self.key("answer");
            let version = (text.len() as u64) << 1 | u64::from(divided);
            let above = above(&pieces);
            pieces.push(self.piece("result", above, version, move |cx| {
                result(key.clone(), &text, divided, cx)
            }));
        } else if !about.live {
            let text = "No result was reported for this sub-agent.";
            let above = above(&pieces);
            pieces.push(self.piece("no-result", above, 0, move |cx| note(text, cx)));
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
        draw: impl Fn(&App) -> AnyElement + 'static,
    ) -> Piece {
        Piece::new(self.key(part), version, move |_, cx| {
            div().pt(px(above)).child(draw(cx)).into_any_element()
        })
    }
}

/// The task the sub-agent was given, as the message that began it.
fn task(text: &SharedString, cx: &App) -> AnyElement {
    let look = cx.look();
    let radius = look.bubble_radius;
    let bubble = div()
        .min_w(px(0.))
        .max_w(look.chat_px(560.))
        .px(px(15.))
        .py(px(10.))
        .rounded_tl(radius.top_left)
        .rounded_tr(radius.top_right)
        .rounded_br(radius.bottom_right)
        .rounded_bl(radius.bottom_left)
        .border_1()
        .border_color(look.bubble_border)
        .bg(look.bubble_bg)
        .font(look.chat.font(FontWeight(400.)))
        .text_size(look.chat_px(13.))
        .leading(look.leading_prose - 0.1)
        .text_color(look.bubble_text)
        .child(aloud(text.clone()));
    div()
        .id("task")
        .role(Role::Region)
        .aria_label("Task")
        .flex()
        .flex_col()
        .items_end()
        .gap(px(4.))
        .pb(px(8.))
        .child(
            div()
                .sized(look.text_xs, &look)
                .weight(500.)
                .text_color(look.text_muted)
                .child(aloud("Task")),
        )
        // It leaves some of the panel's width free, however long it is.
        .child(
            div()
                .flex()
                .justify_end()
                .w(relative(0.92))
                .child(measured(SharedString::from(format!("{ID}/task")), bubble)),
        )
        .into_any_element()
}

fn note(text: &'static str, cx: &App) -> AnyElement {
    let look = cx.look();
    div()
        .py(px(4.))
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(aloud(text))
        .into_any_element()
}

/// What the sub-agent came to, `divided` from what it said and did before.
fn result(key: SharedString, text: &SharedString, divided: bool, cx: &App) -> AnyElement {
    let look = cx.look();
    div()
        .id("result")
        .role(Role::Region)
        .aria_label("Result")
        .when(divided, |this| {
            this.pt(px(14.)).border_t_1().border_color(look.border)
        })
        .child(measured(
            SharedString::from(format!("{ID}/result")),
            markdown(key, text.clone()),
        ))
        .into_any_element()
}

/// Its model's mark, as a reply's avatar shows the model that ran it, its name, and how it stands.
fn header(conversation: &Entity<Conversation>, about: &About, cx: &App) -> Div {
    let look: Rc<Tokens> = cx.look();
    let own = conversation.read(cx);
    let mark = match &about.model {
        Some((_, mark)) => div()
            .flex()
            .flex_none()
            .min_h(px(32.))
            .child(model_mark(mark.clone(), MarkShape::Tile).side(px(32.))),
        None => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded(look.radius_md)
            .bg(look.surface_2)
            .child(icon("bot", 18.).color(look.text_secondary)),
    };
    let color = match about.outcome {
        _ if about.live => look.accent_text,
        outcome if outcome.failed() => look.danger,
        _ => look.text_muted,
    };
    let sign = match about.outcome {
        _ if about.live => spinner(13., color, cx),
        Outcome::Complete => icon("check", 13.).color(color).into_any_element(),
        Outcome::Left => icon("layers", 13.).color(color).into_any_element(),
        _ => icon("circle-alert", 13.).color(color).into_any_element(),
    };
    let row = |gap: f32| div().flex().flex_none().items_center().gap(px(gap));
    let calls = match about.calls {
        1 => "1 call".to_owned(),
        calls => format!("{calls} calls"),
    };
    let from = match &about.parent {
        Some(parent) => format!("Delegated by {parent}"),
        None => "Sub-agent".to_owned(),
    };
    let meta = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(12.))
        .gap_y(px(2.))
        .mt(px(3.))
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(
            row(5.)
                .text_color(color)
                .child(sign)
                .child(aloud(says(about.outcome))),
        )
        .children(about.model.as_ref().map(|(name, _)| aloud(name.clone())))
        .children(about.reasoning.as_ref().map(|level| {
            row(4.)
                .id("reasoning")
                .role(Role::Label)
                .aria_label(format!("Reasoning {level}"))
                .hint("Reasoning")
                .child(icon("brain", 13.).color(look.text_muted))
                .child(level.clone())
        }))
        .child(aloud(from))
        .child(aloud(calls));
    let chat = own.chat.clone();
    let close = Button::icon(
        SharedString::from(format!("{ID}/close")),
        icon("x", 19.),
        "Close sub-agent",
    )
    .track_focus(&own.close)
    .on_click(move |_, _, cx| close(&chat, cx));
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(12.))
        .pt(px(14.))
        .pr(px(14.))
        .pb(px(12.))
        .pl(px(20.))
        .border_b_1()
        .border_color(look.border)
        .child(measured(SharedString::from(format!("{ID}/mark")), mark))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .text_size(look.text_lg)
                        .leading(look.leading_tight)
                        .weight(600.)
                        .letter_spacing(look.tracking_tight, &look)
                        .child(aloud(about.name.clone())),
                )
                .child(measured(SharedString::from(format!("{ID}/meta")), meta)),
        )
        .child(close)
}

/// Closes the sub-agent the chat `chat` shows.
pub fn close(chat: &SharedString, cx: &mut App) {
    SidePanels::of(cx).update(cx, |sides, cx| sides.close_subagent(chat, cx));
}
