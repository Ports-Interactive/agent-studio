//! A reply (MessageView.svelte): its heading beside its model's mark, its work, its answer and what
//! came with it, in parts where the user steered it or its agent wrote to them on the way.
use super::{
    Of, Piece, answer,
    bubble::steer,
    days::{clock, clock_within},
    message::{AVATAR, BESIDE, Room, collapsed, is_fresh, padded},
    parts::{Part, divided},
    pulse::dots,
    started, stopped,
    switches::{Switch, switch_at},
};
use crate::{
    look::{HasLook, Tokens},
    model::{HasModel, names},
    panels, questions,
    reservations::{self, LiveSign},
    ui::{
        Hinted, MarkShape, ModelMark, TextStyles, account_color, account_dot, icon, measured,
        model_mark, spinner, spoken,
    },
    work,
};
use gpui_kit::{
    AnyElement, App, Hsla, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    Styled, div, prelude::*, px,
};

/// The room above a reply that goes on after a message its agent sent, and around a steer: as far
/// below as a reply begins below any other message.
const FOLLOWS: f32 = 30.;
const STEER_ABOVE: f32 = 14.;
const STEER_BELOW: f32 = 48.;
/// How far a steer comes back up to the one it follows.
const TOGETHER: f32 = -24.;
/// How far below its heading a model's mark reaches at most, as high as a version makes it.
const MARK: f32 = 32.;

pub fn pieces(of: &Of, at: usize, cx: &mut App) -> Vec<Piece> {
    let workspace = cx.model().workspace.clone();
    let chat = of.chat.read(cx);
    let Some(message) = chat.messages.get(at) else {
        return Vec::new();
    };
    let switch = switch_at(&chat.messages, at, &workspace.read(cx).settings().fleet);
    let compact = message.compact;
    let mut pieces: Vec<Piece> = switch
        .map(|switch| switched(of, switch))
        .into_iter()
        .collect();
    if compact {
        pieces.extend(work::compaction_row(of, cx).map(Piece::beside));
        return padded(pieces, 8., 14.);
    }
    let Some(divided) = divided(of, cx) else {
        return Vec::new();
    };
    let count = divided.parts.len();
    // The first part that shows opens the reply.
    let opening = divided.parts.iter().position(Part::shows);
    let opening = opening.unwrap_or(count - 1);
    let mut told = answer::Shown::beside(&divided.places);
    // Whether a steer stands right above, and nothing of the reply since.
    let mut after_steer = false;
    for (index, part) in divided.parts.iter().enumerate() {
        let last = index + 1 == count;
        let fresh = part.since.as_ref().is_some_and(|at| is_fresh(at, cx));
        let mut own = Vec::new();
        if part.steer.is_some() {
            let above = match () {
                () if after_steer => STEER_ABOVE + TOGETHER,
                () if pieces.iter().all(|piece| piece.key.ends_with("/switch")) => 0.,
                () => STEER_ABOVE,
            };
            own.extend(steer(of, part, above, STEER_BELOW, cx));
            after_steer = true;
        }
        // One without work shows only as the steer that began it, unless the reply ends there.
        if last || part.shows() {
            let above = if index > 0 && part.steer.is_none() {
                FOLLOWS
            } else {
                0.
            };
            let mut said = part_pieces(of, part, last, index == opening, &mut told, cx);
            if last {
                let shown = Outcome {
                    answer: divided.answer.clone(),
                    steered: count > 1 && !part.works,
                };
                said.extend(outcome(of, shown, &mut told, cx));
            }
            own.extend(padded(collapsed(said), above, 0.));
            after_steer = false;
        }
        if fresh {
            own = own.into_iter().map(Piece::entering).collect();
        }
        pieces.extend(own);
    }
    padded(pieces, 18., 18.)
}

/// What a reply ran otherwise than the one before (`.reply-switch`).
fn switched(of: &Of, switch: Switch) -> Piece {
    Piece::new(of.key("switch"), 0, move |_, cx| {
        let look = cx.look();
        let dot = switch.account.as_ref().map(|connection| {
            let color = color_of(connection, &look, cx);
            div()
                .flex()
                .flex_none()
                .items_center()
                .mr(px(5.))
                .child(account_dot(color))
        });
        let row = div()
            .id("switched")
            .role(Role::Status)
            .aria_label(format!("Switched to {}", switch.words))
            .flex()
            .items_center()
            .gap(px(7.))
            .pl(px(BESIDE))
            .sized(look.text_xs, &look)
            .leading(look.leading_normal)
            .text_color(look.text_muted)
            .child(icon("arrow-right-left", 13.).color(look.text_muted))
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w(px(0.))
                    .child(div().flex_none().child("Switched to\u{a0}"))
                    .children(dot)
                    .child(div().min_w(px(0.)).child(switch.words.clone())),
            );
        measured("switch", row).into_any_element()
    })
    .within(Room {
        below: 12.,
        ..Room::default()
    })
}

/// The color of the account `connection` signs in to.
pub fn color_of(connection: &str, look: &Tokens, cx: &App) -> Hsla {
    let settings = cx.model().workspace.read(cx).settings();
    let account = settings.fleet.account_of(connection).map(|it| &it.id);
    let color = account.and_then(|id| {
        let mut colors = settings.account_colors.iter();
        colors.find(|color| color.account_id == *id)
    });
    account_color(color.map(|color| color.color.as_ref()), look)
}

/// A part of the reply: its heading, its work, and the message to the user that ends it.
fn part_pieces(
    of: &Of,
    part: &Part,
    last: bool,
    opening: bool,
    told: &mut answer::Shown,
    cx: &mut App,
) -> Vec<Piece> {
    let mut pieces = vec![heading(of, part, last, opening, cx)];
    pieces.extend(
        work::pieces_of(of, &part.key, cx)
            .into_iter()
            .map(Piece::beside),
    );
    if let Some(told_now) = &part.told {
        let key = format!("told/{}", told_now.id);
        let said = answer::told(of, &key, told_now, last, told, cx);
        pieces.extend(said.into_iter().map(Piece::beside));
    }
    if last {
        // The first stands in the row of the call that waits, where one does (work).
        let taken = usize::from(reservations::takes_row(of, cx).is_some());
        let cards = reservations::pieces(of, cx).into_iter().skip(taken);
        pieces.extend(cards.map(Piece::beside));
    }
    pieces
}

/// When a part began, as its heading shows it: a message to the user by the time it was sent.
fn began(of: &Of, part: &Part, cx: &App) -> Option<SharedString> {
    let created = &of.read(cx)?.created_at;
    let sent = part.told.as_ref().and_then(|told| told.at.as_ref());
    let at = match sent {
        Some(at) => at,
        None if part.key.is_empty() => return clock(created),
        None => part.since.as_ref()?,
    };
    clock_within(at, created)
}

/// Who answers and since when, and while it runs what it does now (`.message-heading`).
fn heading(of: &Of, part: &Part, last: bool, opening: bool, cx: &App) -> Piece {
    let key = match part.key.as_ref() {
        "" => of.key("heading"),
        part => of.key(format!("heading/{part}")),
    };
    let began = began(of, part, cx);
    let reroutes = opening && of.read(cx).and_then(names::mismatch).is_some();
    let of = of.clone();
    let heading = Piece::new(key, u64::from(last), move |_, cx| {
        let look = cx.look();
        let Some(message) = of.read(cx) else {
            return div().into_any_element();
        };
        let name = names::reply_model_name(message);
        let provider = message
            .settings
            .as_ref()
            .map_or(of.chat.read(cx).settings.provider, |own| own.provider);
        let mark = ModelMark::of(provider, &name);
        let mismatch = names::mismatch(message).filter(|_| opening);
        let runs = last && message.is_running();
        let status = runs.then(|| status(&of, cx));
        let says = match &began {
            Some(began) => format!("{name}, {began}"),
            None => name.to_string(),
        };
        let heading = div()
            .id("who")
            .role(Role::Heading)
            .aria_label(says)
            .flex()
            .flex_wrap()
            .items_center()
            .content_center()
            .gap_x(px(8.))
            .min_h(px(AVATAR))
            .child(
                div()
                    .sized(look.text_base, &look)
                    .weight(600.)
                    .text_color(look.text)
                    .one_line()
                    .child(name),
            )
            .children(began.clone().map(|began| {
                div()
                    .sized(look.text_xs, &look)
                    .font_features(look.interface.with(&[("tnum", 1)]))
                    .text_color(look.text_faint)
                    .whitespace_nowrap()
                    .child(began)
            }))
            .children(status);
        let mismatch = mismatch.map(|mismatch| {
            let says = format!("Ran {} instead of {}", mismatch.ran, mismatch.picked);
            spoken("mismatch", says.clone())
                .flex()
                .items_center()
                .gap(px(6.))
                .mt(px(4.))
                .sized(look.text_xs, &look)
                .leading(look.leading_normal)
                .text_color(look.warning)
                .when_some(mismatch.reason, |this, reason| this.hint(reason))
                .child(icon("circle-alert", 13.).color(look.warning))
                .child(says)
        });
        div()
            .relative()
            .w_full()
            .pl(px(BESIDE))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .child(measured("mark", model_mark(mark, MarkShape::Tile))),
            )
            .child(measured("heading", heading))
            .children(mismatch)
            .into_any_element()
    });
    let below = if reroutes { 8. } else { 4. };
    heading.margins(0., below).reaches(MARK)
}

/// What a running reply does now, at the end of its heading (`.live-label`).
fn status(of: &Of, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let Some(message) = of.read(cx) else {
        return div().into_any_element();
    };
    let waits_for_user = message.held_for_answer();
    let (rests, idle) = (message.rests().is_some(), message.background_wait.is_some());
    let latest = message.compactions.last();
    let compacts = latest.is_some_and(|latest| latest.status == "running");
    let held = (!waits_for_user)
        .then(|| reservations::live_label(of, cx))
        .flatten();
    let still = |name: &'static str, color: Hsla| icon(name, 13.).color(color).into_any_element();
    let turns = |cx: &App| spinner(13., look.accent_text, cx);
    let (mark, words, color, hint): (_, SharedString, _, Option<&'static str>) = match held {
        _ if waits_for_user => (
            still("message-circle-question-mark", look.warning),
            "Waiting for you".into(),
            look.warning,
            None,
        ),
        Some(held) => {
            let (mark, color) = match held.sign {
                LiveSign::Runs => (turns(cx), look.accent_text),
                LiveSign::Ready => (still("hourglass", look.accent_text), look.accent_text),
                LiveSign::Waits => (still("hourglass", look.warning), look.warning),
            };
            (mark, held.says, color, None)
        }
        None if rests => (
            still("moon", look.text_muted),
            "Resting".into(),
            look.text_muted,
            Some("A message sent now wakes it."),
        ),
        None if idle => (
            still("hourglass", look.text_muted),
            "Waiting for background work".into(),
            look.text_muted,
            Some("A message sent now goes at once."),
        ),
        None => {
            let words = if compacts {
                "Compacting context"
            } else {
                "Responding"
            };
            (turns(cx), words.into(), look.accent_text, None)
        }
    };
    let label = spoken("status", words.clone())
        .ml_auto()
        .flex()
        .items_center()
        .gap(px(7.))
        .sized(look.text_xs, &look)
        .font_features(look.interface.with(&[("tnum", 1)]))
        .weight(500.)
        .text_color(color)
        .when_some(hint, |this, hint| this.hint(hint))
        .child(mark)
        .child(words);
    measured("status", label).into_any_element()
}

/// What a reply shows after its work.
struct Outcome {
    answer: SharedString,
    /// Nothing of its work came since the user steered it, or since it last wrote to them.
    steered: bool,
}

fn outcome(of: &Of, outcome: Outcome, told: &mut answer::Shown, cx: &mut App) -> Vec<Piece> {
    let Outcome {
        answer: text,
        steered,
    } = outcome;
    let mut pieces = answer::pieces(of, &text, told, cx);
    let answered = !pieces.is_empty();
    pieces.extend(questions::pieces(of, cx));
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    let drafts = message.run_id.as_ref().is_some_and(|run| {
        let drafts = of.chat.read(cx).question_drafts.get(run);
        drafts.is_some_and(|drafts| drafts.iter().any(|draft| draft.closed != Some(true)))
    });
    if message.is_running() && !answered && !drafts && (message.blocks.is_empty() || steered) {
        pieces.push(waiting(of));
    }
    pieces.extend(stopped::pieces(of, message));
    let pages = panels::pieces(of, cx);
    let extras = started::extras(of, pages, cx);
    pieces.extend(extras.map(|extras| extras.margins(16., 4.)));
    pieces.extend(work::footer(of, cx));
    pieces.into_iter().map(Piece::beside).collect()
}

/// Nothing came yet: three dots that light up one after the other (`.reply-waiting`).
fn waiting(of: &Of) -> Piece {
    Piece::new(of.key("waiting"), 0, |_, cx| {
        let row = div().flex().items_center().min_h(px(28.));
        row.child(dots(cx.look().accent_strong)).into_any_element()
    })
}
