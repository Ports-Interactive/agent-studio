//! Messages of the user's side that the user did not write: what Agent Studio sent as a usage limit
//! reset, what a chat's background work or the chats it started reported, what another chat's
//! agent or a workflow wrote. Each is a quiet line, or stands at the left as its sender's own.
use super::{
    Act, Of, Piece,
    bubble::bubble,
    days::clock,
    message::{AVATAR, BESIDE, Room, padded},
    quiet::quiet,
    readable::readable,
    recall,
};
use crate::{
    look::HasLook,
    model::{HasModel, Place, Sender, started},
    text::Said,
    ui::{TextStyles, disclosure, icon, measured, spoken, spoken_item},
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px,
};

/// The pieces of such a message, or none where the user wrote it.
pub fn pieces(of: &Of, cx: &mut App) -> Option<Vec<Piece>> {
    let message = of.read(cx)?;
    let (text, changes) = (SharedString::from(message.text()), message.changes);
    if message.sent_by.as_deref() == Some("limit") {
        let line = line(
            of,
            changes,
            "timer-reset",
            "Continued after the usage limit reset".into(),
        );
        return Some(continued(vec![line]));
    }
    if message.idle_compact {
        // The row of its reply tells of it.
        return Some(Vec::new());
    }
    if let Some(work) = &message.from_work {
        let mark = match work.kind.as_ref() {
            "monitor" => "activity",
            "command" => "square-terminal",
            _ => "layers",
        };
        return Some(continued(vec![line(of, changes, mark, text)]));
    }
    let starter = {
        let row = cx.model().workspace.read(cx).row(&of.chat_id);
        row.and_then(|row| Some(row.started_by.as_ref()?.chat_id.clone()))
    };
    let ended = started::ended(message, starter.as_deref());
    if !ended.is_empty() {
        return Some(continued(vec![endings(of, changes, ended)]));
    }
    let (from, name) = match (&message.from_chat, message.senders.first()) {
        (Some(from), _) => (from.chat_id.clone(), from.name.clone()),
        (_, Some(sender)) => (Some(sender.chat_id.clone()), sender.name.clone()),
        _ if message.sent_by.as_deref() == Some("workflow") => {
            let sent = clock(&message.created_at);
            return Some(update(of, changes, text, sent));
        }
        _ => return None,
    };
    let sent = clock(&message.created_at);
    Some(letter(of, changes, from, name, sent, text))
}

/// What stands just above the reply it starts (`.message.continued`).
fn continued(pieces: Vec<Piece>) -> Vec<Piece> {
    padded(pieces, 14., -6.)
}

/// A quiet line, its icon beside the first of its rows (`.reply-switch`).
fn line(of: &Of, changes: u64, mark: &'static str, words: SharedString) -> Piece {
    let said = words.clone();
    let line = Piece::new(of.key("note"), changes, move |_, cx| {
        let look = cx.look();
        let row = div()
            .flex()
            .items_start()
            .gap(px(7.))
            .pl(px(BESIDE))
            .sized(look.text_xs, &look)
            .leading(look.leading_normal)
            .text_color(look.text_muted)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(look.text_xs * look.leading_normal)
                    .child(icon(mark, 13.).color(look.text_muted)),
            )
            .child(readable("words", words.clone()).min_w(px(0.)));
        measured("note", row).into_any_element()
    });
    line.says(move |_| Said::one(said.clone()))
}

/// The chat `id` where the window has it, by its title, which opens as it is pressed.
fn opens(id: &str, cx: &App) -> Option<SharedString> {
    let workspace = cx.model().workspace.read(cx);
    workspace.row(id).map(|row| row.title.clone())
}

/// Shows the chat `id`.
pub fn open_chat(id: SharedString, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Chat(id), cx));
}

/// Chats this chat's agent started that ended, whose replies it goes on with below.
fn endings(of: &Of, changes: u64, ended: Vec<Sender>) -> Piece {
    let key = of.key("note");
    let name = key.clone();
    Piece::new(key, changes, move |_, cx| {
        let look = cx.look();
        let row = |(at, sender): (usize, &Sender)| {
            let ending = match sender.result.as_deref() {
                Some("error") => "failed",
                Some("cancelled") => "stopped",
                Some("limited") => "stopped at a usage limit",
                _ => "finished",
            };
            let known = opens(&sender.chat_id, cx);
            let named = known.clone().unwrap_or_else(|| sender.name.clone());
            let named = match named.is_empty() {
                true => "A chat".into(),
                false => named,
            };
            let says = format!("{named} {ending}");
            let chat = match known {
                Some(title) => {
                    let id = sender.chat_id.clone();
                    let open = move |_: &mut _, cx: &mut App| open_chat(id.clone(), cx);
                    let link = quiet((name.clone(), at), title, open);
                    link.accent().bare().into_any_element()
                }
                None => named.into_any_element(),
            };
            spoken_item(("ended", at), says)
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("mail", 13.).color(look.text_muted))
                .child(div().flex().gap(px(4.)).child(chat).child(ending))
        };
        let rows: Vec<_> = ended.iter().enumerate().map(row).collect();
        let lines = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(4.))
            .pl(px(BESIDE))
            .sized(look.text_xs, &look)
            .leading(look.leading_normal)
            .text_color(look.text_muted)
            .children(rows);
        measured("note", lines).into_any_element()
    })
}

/// The heading of what stands at the left as its sender's own: its icon where a reply has its
/// model's mark, who wrote it, and when.
fn heading(
    mark: &'static str,
    name: AnyElement,
    sent: Option<SharedString>,
    cx: &App,
) -> AnyElement {
    let look = cx.look();
    let avatar = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(AVATAR))
        .rounded(look.radius_md)
        .bg(look.surface_2)
        .child(icon(mark, 15.).color(look.accent_text));
    let heading = div()
        .flex()
        .flex_1()
        .min_w(px(0.))
        .flex_wrap()
        .items_center()
        .gap_x(px(8.))
        .min_h(px(AVATAR))
        .mb(px(4.))
        .child(name)
        .children(sent.map(|sent| {
            spoken("sent", sent.clone())
                .sized(look.text_xs, &look)
                .font_features(look.interface.with(&[("tnum", 1)]))
                .text_color(look.text_faint)
                .whitespace_nowrap()
                .child(sent)
        }));
    div()
        .flex()
        .items_start()
        .gap(px(BESIDE - AVATAR))
        .child(avatar)
        .child(measured("sender", heading))
        .into_any_element()
}

/// A message another chat's agent sent this chat, which its agent answers below.
fn letter(
    of: &Of,
    changes: u64,
    from: Option<SharedString>,
    name: SharedString,
    sent: Option<SharedString>,
    text: SharedString,
) -> Vec<Piece> {
    let key = of.key("sender");
    let id = key.clone();
    let head = Piece::new(key, changes, move |_, cx| {
        let look = cx.look();
        let known = from.clone();
        let known = known.and_then(|id| Some((opens(&id, cx)?, id)));
        let who = match known {
            Some((title, chat)) => {
                let open = move |_: &mut _, cx: &mut App| open_chat(chat.clone(), cx);
                sender_link(id.clone(), title, open).into_any_element()
            }
            None => {
                let name = match name.is_empty() {
                    true => "Another chat".into(),
                    false => name.clone(),
                };
                spoken("who", name.clone())
                    .sized(look.text_base, &look)
                    .weight(600.)
                    .child(name)
                    .into_any_element()
            }
        };
        heading("mail", who, sent.clone(), cx)
    });
    let said = text.clone();
    let words = Piece::new(of.key("letter"), changes, move |_, cx| {
        let look = cx.look();
        measured("letter", bubble(text.clone(), &look)).into_any_element()
    });
    let words = words.says(move |_| Said::one(said.clone()));
    padded(vec![head, words.beside()], 18., 18.)
}

/// The name of the chat that wrote a message, which opens it (`.sender-chat`).
fn sender_link(
    id: SharedString,
    title: SharedString,
    open: impl Fn(&mut gpui_kit::Window, &mut App) + 'static,
) -> impl IntoElement {
    SenderLink {
        id,
        title,
        open: std::rc::Rc::new(open),
    }
}

#[derive(IntoElement)]
struct SenderLink {
    id: SharedString,
    title: SharedString,
    open: Act,
}

impl gpui_kit::RenderOnce for SenderLink {
    fn render(self, window: &mut gpui_kit::Window, cx: &mut App) -> impl IntoElement {
        use crate::ui::{Held, Touchable, ringed};
        let look = cx.look();
        let held = Held::new(self.id, None, true, window, cx);
        let open = self.open;
        let button = gpui_kit::base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(self.title.clone())
            .px(px(2.))
            .py(px(3.))
            .rounded(look.radius_xs)
            .sized(look.text_base, &look)
            .weight(600.)
            .text_color(look.text)
            .when(held.hovered(), |this| this.underline())
            .cursor_pointer()
            .child(div().child(self.title))
            .on_click(move |_, window, cx| open(window, cx));
        ringed(button, &held, look.radius_xs)
    }
}

/// A message a workflow wrote: what happened first, over all of it once opened.
fn update(of: &Of, changes: u64, text: SharedString, sent: Option<SharedString>) -> Vec<Piece> {
    let head = Piece::new(of.key("sender"), changes, move |_, cx| {
        let look = cx.look();
        let who = spoken("who", "Workflow")
            .sized(look.text_base, &look)
            .weight(600.)
            .child("Workflow");
        heading("workflow", who.into_any_element(), sent.clone(), cx)
    });
    let (chat, key) = (of.chat_id.clone(), of.key("update"));
    let first = SharedString::from(match first_event(&text) {
        first if first.is_empty() => "Update".into(),
        first => first,
    });
    let (within, name, said) = (chat.clone(), key.clone(), text.clone());
    let words = Piece::new(key.clone(), changes, move |_, cx| {
        let look = cx.look();
        let open = recall::is_open(&chat, &key, cx);
        let (first, text) = (first.clone(), text.clone());
        let (kept, name) = (chat.clone(), key.clone());
        let says = first.clone();
        let update = disclosure(key.clone(), first.clone(), open)
            .heading(move |heading, cx| {
                let look = cx.look();
                div()
                    .flex()
                    .items_center()
                    .sized(look.text_sm, &look)
                    .text_color(look.text_muted)
                    .child(heading.triangle(look.text_sm, look.text_muted, &look))
                    .child(div().one_line().child(says.clone()))
            })
            .content(move |_, cx| {
                let look = cx.look();
                div().mt(px(6.)).child(bubble(text.clone(), &look))
            })
            .on_change(move |open, _, cx| recall::set_open(&kept, &name, open, cx));
        div()
            .text_color(look.text_secondary)
            .child(update)
            .into_any_element()
    });
    let words = words.says(move |cx| match recall::is_open(&within, &name, cx) {
        true => Said::one(said.clone()),
        false => Vec::new(),
    });
    padded(
        vec![
            head,
            words.within(Room {
                before: BESIDE,
                ..Room::default()
            }),
        ],
        18.,
        18.,
    )
}

/// What an update says happened: its first event without the ids of chats written for the
/// orchestrator, and how many more it lists, or else its first line of substance.
fn first_event(text: &str) -> String {
    let is_heading = |line: &str| matches!(line.trim(), "[Workflow update]" | "[Mission update]");
    let lines: Vec<&str> = text.lines().collect();
    let events: Vec<&str> = match lines.iter().position(|line| is_heading(line)) {
        Some(at) => {
            let listed = lines[at + 1..].iter().copied();
            listed.take_while(|line| line.starts_with("- ")).collect()
        }
        None => Vec::new(),
    };
    let mut others = lines.iter().copied();
    let first = events
        .first()
        .copied()
        .or_else(|| others.find(|line| !line.trim().is_empty() && !is_heading(line)));
    let first = first.unwrap_or_default();
    let first = first.trim_start_matches(|letter: char| {
        letter == '-' || letter == '#' || letter.is_whitespace()
    });
    let first = without_ids(first);
    match events.len() {
        0 | 1 => first,
        count => format!("{first} · {} more", count - 1),
    }
}

/// `text` without the ids in brackets after what they are of.
fn without_ids(text: &str) -> String {
    let is_id = |part: &str| {
        part.len() == 36
            && part.char_indices().all(|(at, letter)| match at {
                8 | 13 | 18 | 23 => letter == '-',
                _ => letter.is_ascii_hexdigit(),
            })
    };
    let mut said = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let inside = &rest[open + 1..];
        match inside.find(')') {
            Some(close) if is_id(&inside[..close]) => {
                said.push_str(rest[..open].trim_end());
                rest = &inside[close + 1..];
            }
            _ => {
                said.push_str(&rest[..=open]);
                rest = inside;
            }
        }
    }
    said.push_str(rest);
    said.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_is_told_by_what_happened_first() {
        let update = "[Workflow update]\n\
            - Step \"Build\" finished (1b2c3d4e-0000-4000-8000-000000000001)\n\
            - Step \"Test\" started\n- Step \"Lint\" started\n\nThe agent wrote:\n- not an event";
        assert_eq!(first_event(update), "Step \"Build\" finished · 2 more");
        assert_eq!(
            first_event("Context for you\n[Mission update]\n- All done (yes)"),
            "All done (yes)"
        );
        assert_eq!(
            first_event("\n## Begin with the plan\nand go on"),
            "Begin with the plan"
        );
        assert_eq!(first_event(""), "");
    }
}
