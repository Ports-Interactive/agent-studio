//! What can be done with a reply once it ended (`.message-actions` of MessageView.svelte): taking back
//! the files it edited, a chat of its own from there, and answering again. And the one row of a
//! `/compact` reply (CompactionRow.svelte), which has the last of these alone.
use crate::{
    chat::{Of, Piece},
    composer,
    format::{self, Look as Format},
    history,
    look::HasLook,
    model::{HasModel, Message, Status, limits::limit_of},
    motion::{EASE, fading, moving},
    ui::{DISABLED, Held, Hinted, TextStyles, Touchable, faded, icon, measured, ringed, spinner},
    work::{
        compaction::{Row, row},
        marks::{figures, room_for, told},
        pieces::version,
    },
};
use gpui_kit::{
    AnyElement, App, Hsla, IntoElement, ParentElement, Role, SharedString, Styled, Window, base,
    div, prelude::*, px,
};

const UNDONE: &str = "File edits undone";

/// What a reply takes from its reader now.
#[derive(Clone, Copy, Debug, Hash, PartialEq)]
struct Offers {
    /// Its edits were taken back.
    undone: bool,
    undo: bool,
    fork: bool,
    retry: bool,
    /// What the chat was cannot change now: a reply of it runs, messages wait for that, or it changes
    /// already.
    busy: bool,
}

impl Offers {
    fn of(of: &Of, message: &Message, cx: &App) -> Self {
        let chat = of.chat.read(cx);
        let busy = chat.running().is_some();
        let settings = cx.model().workspace.read(cx).settings();
        let mut waiting = settings.queued_messages.iter();
        let waits =
            waiting.any(|queued| queued.conversation_id == of.chat_id && queued.held != Some(true));
        let ended = !message.is_running();
        let edits = message
            .file_changes
            .as_ref()
            .is_some_and(|changes| !changes.edits.is_empty());
        let ours = !of.read_only;
        Self {
            undone: ended && message.files_undone,
            undo: ended && ours && edits && message.run_id.is_some() && !message.files_undone,
            fork: ended && ours,
            retry: retries(of, message, busy, cx),
            busy: busy || waits || history::is_busy(&of.chat_id, cx),
        }
    }
}

/// Whether the message before a reply that failed or was stopped can be answered again: the last of
/// its chat, and one the user sent rather than another chat or a report of background work.
fn retries(of: &Of, message: &Message, busy: bool, cx: &App) -> bool {
    let messages = &of.chat.read(cx).messages;
    let last = messages.last().is_some_and(|last| last.id == message.id);
    let before = messages.len().checked_sub(2).map(|at| &messages[at]);
    let others = before.is_some_and(|sent| sent.from_chat.is_some() || sent.from_work.is_some());
    let failed = matches!(message.status, Status::Error | Status::Cancelled);
    failed && last && !of.read_only && !others && !busy
}

/// The row of what can be done with the reply, or nothing.
pub fn actions(of: &Of, cx: &mut App) -> Option<Piece> {
    let offers = Offers::of(of, of.read(cx)?, cx);
    let any = offers.undone || offers.undo || offers.fork || offers.retry;
    let of = of.clone();
    any.then(|| {
        Piece::new(of.key("actions"), version(offers), move |window, cx| {
            draw(&of, window, cx)
        })
    })
}

fn draw(of: &Of, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    // As it is now: another reply can have begun since the piece was made.
    let Some(offers) = of.read(cx).map(|message| Offers::of(of, message, cx)) else {
        return div().into_any_element();
    };
    let mut row: Vec<AnyElement> = Vec::new();
    let mut act =
        |name: &str, icon, label, hint, usable, does: Does, window: &mut _, cx: &mut _| {
            let act = Act {
                id: of.key(format_args!("actions/{name}")),
                icon,
                label,
                hint,
                usable,
            };
            row.push(act.button([look.text_muted, look.text], look.text_xs, does, window, cx));
        };
    let (chat, message) = (of.chat_id.clone(), of.message.clone());
    let run = of.read(cx).and_then(|message| message.run_id.clone());
    if offers.undo {
        let chat = chat.clone();
        let does: Does = Box::new(move |cx| history::undo_files(&chat, run.as_ref(), cx));
        act(
            "undo",
            "undo-2",
            "Undo edits",
            None,
            !offers.busy,
            does,
            window,
            cx,
        );
    }
    if offers.fork {
        let free = !history::is_busy(&chat, cx);
        let chat = chat.clone();
        let does: Does = Box::new(move |cx| history::fork(&chat, Some(&message), cx));
        let hint = Some("Start a separate chat through this reply");
        act(
            "fork",
            "git-fork",
            "Fork from here",
            hint,
            free,
            does,
            window,
            cx,
        );
    }
    if offers.retry {
        let goes = composer::can_send(&chat, cx);
        let does: Does = Box::new(move |cx| composer::retry(&chat, cx));
        act("retry", "rotate-ccw", "Retry", None, goes, does, window, cx);
    }
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .w_full()
        .gap_x(px(14.))
        .gap_y(px(4.))
        .pt(px(6.))
        .sized(look.text_xs, &look)
        .text_color(look.text_muted)
        .children(offers.undone.then(|| told(div(), UNDONE).child(UNDONE)))
        .children(row)
        .into_any_element()
}

type Does = Box<dyn Fn(&mut App)>;

/// An action among text (`.text-button`).
struct Act {
    id: SharedString,
    icon: &'static str,
    label: &'static str,
    hint: Option<&'static str>,
    usable: bool,
}

impl Act {
    fn button(
        self,
        [rest, hovered]: [Hsla; 2],
        size: gpui_kit::Pixels,
        does: Does,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let held = Held::new(self.id, None, self.usable, window, cx);
        let color = if held.hovered() { hovered } else { rest };
        let color = fading(&held.id, "color", color, window, cx);
        let opacity = if self.usable { 1. } else { DISABLED };
        let over = look.duration_fast;
        let opacity = moving(&held.id, "opacity", opacity, over, EASE, window, cx);
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .disabled(!self.usable)
            .accessibility_label(self.label)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .px(px(2.))
            .py(px(3.))
            .rounded(look.radius_xs)
            .sized(size, &look)
            .weight(500.)
            .whitespace_nowrap()
            .text_color(color)
            .when(self.usable, |this| this.cursor_pointer())
            .when(!self.usable, |this| this.cursor_not_allowed())
            .when_some(self.hint, |this, hint| this.hint(hint))
            .on_click(move |_, _, cx| does(cx))
            .child(icon(self.icon, 13.).color(color))
            .child(self.label);
        faded(ringed(button, &held, look.radius_xs), opacity).into_any_element()
    }
}

/// The one quiet row of a `/compact` reply, the user's or the app's own while the chat was idle, in
/// place of a reply of its own: how it went, what it compacted and left, and a line that runs on to
/// the edge, for what came before is a summary now.
pub fn compaction_row(of: &Of, cx: &mut App) -> Option<Piece> {
    let message = of
        .read(cx)
        .filter(|message| message.is_reply() && message.compact)?;
    let retry = retries(of, message, of.chat.read(cx).running().is_some(), cx);
    let made_of = version((message.changes, retry));
    let of = of.clone();
    Some(Piece::new(
        of.key("compaction"),
        made_of,
        move |window, cx| draw_compaction(&of, window, cx),
    ))
}

/// When it ran, why where the app compacted the chat, the exact counts and how long it took.
fn hint(message: &Message, row: &Row) -> String {
    let at = format::parse(&message.created_at).map(|at| format::time(at, Format::DateTime));
    let idle = message.idle_compact;
    let idle = idle.then(|| "Compacted before the prompt cache expired".to_owned());
    let counts = row.before.map(|before| {
        let after = row
            .after
            .map(|after| format!(", {} after", format::number(after, 3)));
        let before = format::count(before as i64);
        format!("{before} tokens before{}", after.unwrap_or_default())
    });
    let took = message.duration_ms.filter(|_| !message.is_running());
    let took = took.map(|ms| format!("Took {}", format::reply_time(ms)));
    let lines: Vec<String> = [at, idle, counts, took].into_iter().flatten().collect();
    lines.join("\n")
}

fn draw_compaction(of: &Of, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let Some((row, hint, running, idle, began)) = of.read(cx).map(|message| {
        let row = row(message, limit_of(message));
        let hint = hint(message, &row);
        let began = format::parse(&message.created_at);
        (row, hint, message.is_running(), message.idle_compact, began)
    }) else {
        return div().into_any_element();
    };
    let at_work = running && !row.done;
    // The user's is a reply at work while it runs, and the app's own stays grey.
    let color = match (row.failed, running && !idle) {
        (true, _) => look.danger,
        (false, true) => look.accent_text,
        _ => look.text_muted,
    };
    let mark = match (at_work, row.failed) {
        (true, _) => spinner(13., color, cx),
        (false, true) => icon("circle-alert", 13.).color(color).into_any_element(),
        _ => icon("fold-vertical", 13.).color(color).into_any_element(),
    };
    let time = began.filter(|_| at_work).map(|began| {
        div()
            .ml(px(7.))
            .child(format::elapsed((cx.clock() - began).max(0)))
    });
    let detail = row.detail.as_ref().map(|detail| format!(" · {detail}"));
    let words = format!("{}{}", row.label, detail.unwrap_or_default());
    let mut font = look.font(400.);
    font.features = figures(&look);
    let room = room_for(words.clone(), look.text_xs, font, window);
    let retry = of
        .read(cx)
        .is_some_and(|message| retries(of, message, of.chat.read(cx).running().is_some(), cx));
    let retry = retry.then(|| {
        let chat = of.chat_id.clone();
        let act = Act {
            id: of.key("compaction/retry"),
            icon: "rotate-ccw",
            label: "Retry",
            hint: None,
            usable: composer::can_send(&chat, cx),
        };
        let colors = [look.accent_text, look.accent_hover];
        let does: Does = Box::new(move |cx| composer::retry(&chat, cx));
        act.button(colors, look.text_sm, does, window, cx)
    });
    let line = div()
        .id(of.key("compaction"))
        .role(Role::Group)
        .aria_label("Context compaction")
        .flex()
        .items_center()
        .w_full()
        .gap(px(7.))
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(color)
        .hint(hint)
        .child(mark)
        .child(
            div()
                .flex()
                .min_w(px(0.))
                .font_features(figures(&look))
                .child(told(room, words.clone()).child(words))
                .children(time),
        )
        .child(div().flex_1().min_w(px(24.)).h(px(1.)).bg(look.border))
        .children(retry);
    measured(of.key("compaction"), line).into_any_element()
}
