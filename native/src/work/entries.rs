//! What stands between the calls of a reply's work: comments on its progress, notes, reasoning, and
//! where its context was compacted.
use super::{
    body,
    compaction::{is_running, label, sizes},
    lane::Lane,
    links,
    marks::{colored, room_for, told},
    subagents,
    timeline::{self, Entry},
};
use crate::{
    format,
    look::HasLook,
    model::{Block, Reasoning},
    text::{Artifacts, Said, TextBlock, markdown},
    ui::{Hinted, TextStyles, icon, measured, selectable, spinner},
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, Role, SharedString, Styled, Window, div,
    prelude::*, px,
};
use std::rc::Rc;

/// Draws something of a lane.
pub type Draws = Box<dyn Fn(&Rc<Lane>, &mut Window, &mut App) -> AnyElement>;

/// Draws the entry at `at` by `draw`.
pub fn of(at: usize, draw: fn(&Rc<Lane>, usize, &Window, &App) -> AnyElement) -> Draws {
    Box::new(move |lane, window, cx| draw(lane, at, window, cx))
}

fn nothing() -> AnyElement {
    div().into_any_element()
}

/// The text of an entry, as it is drawn.
pub fn text_of(lane: &Lane, entry: &Entry, cx: &mut App) -> Vec<Said> {
    let words = match entry {
        Entry::Comment(at) => commented(lane, *at, cx),
        Entry::Said(at) => said_by(lane, *at, cx).map(|text| (text, Artifacts::Code)),
        Entry::Reasoning(at) => {
            let reasoning = reasoned(lane, *at, cx);
            reasoning.map(|reasoning| (reasoning.text.clone(), Artifacts::Code))
        }
        Entry::Note(at) => return Said::one(noted(lane, *at, cx)),
        Entry::Calls(_) | Entry::Compaction(_) | Entry::Shown(_) => None,
    };
    let said = words.map(|(text, artifacts)| Said::markdown(&text, artifacts, cx));
    said.into_iter().collect()
}

/// What the agent said of its progress, and how the pages in it show.
pub fn commented(lane: &Lane, at: usize, cx: &App) -> Option<(SharedString, Artifacts)> {
    let message = lane.message(cx)?;
    let Some(Block::Activity(activity)) = message.blocks.get(at) else {
        return None;
    };
    // A sub-agent's text keeps its code: the pages of the reply's own show as cards.
    let artifacts = match (&lane.agent, message.is_running()) {
        (Some(_), _) => Artifacts::Code,
        (None, true) => Artifacts::Writing,
        (None, false) => Artifacts::Cards,
    };
    Some((activity.text.clone(), artifacts))
}

pub fn comment(lane: &Rc<Lane>, at: usize, _: &Window, cx: &App) -> AnyElement {
    let Some((text, artifacts)) = commented(lane, at, cx) else {
        return nothing();
    };
    let id = lane.key(format_args!("comment/{at}"));
    progress(lane, id, text, artifacts)
}

/// What a sub-agent said among its calls.
fn said_by(lane: &Lane, at: usize, cx: &App) -> Option<SharedString> {
    let found = subagents::find(lane.message(cx)?, lane.agent.as_ref()?)?;
    Some(found.agent.messages.as_ref()?.get(at)?.text.clone())
}

pub fn said(lane: &Rc<Lane>, at: usize, _: &Window, cx: &App) -> AnyElement {
    match said_by(lane, at, cx) {
        Some(text) => {
            let id = lane.key(format_args!("said/{at}"));
            progress(lane, id, text, Artifacts::Code)
        }
        None => nothing(),
    }
}

fn progress(
    lane: &Rc<Lane>,
    id: SharedString,
    text: SharedString,
    artifacts: Artifacts,
) -> AnyElement {
    let words = markdown(id.clone(), text).comment().artifacts(artifacts);
    let words = words.on_failure(links::failing(lane));
    measured(id, div().w_full().child(words)).into_any_element()
}

/// Some blocks of a comment one below the other, between what its markers place.
pub fn words(
    lane: &Rc<Lane>,
    name: &SharedString,
    blocks: &[TextBlock],
    artifacts: Artifacts,
) -> AnyElement {
    let blocks = blocks.iter().map(|block| {
        let words = block.draw(SharedString::from(format!("{name}/{}", block.key())));
        let words = words.comment().artifacts(artifacts).apart(true, true);
        words.on_failure(links::failing(lane))
    });
    let column = div().flex().flex_col().w_full().children(blocks);
    measured(name.clone(), column).into_any_element()
}

/// Something the reply noted of itself.
fn noted(lane: &Lane, at: usize, cx: &App) -> SharedString {
    let said = lane.message(cx).and_then(|message| message.blocks.get(at));
    said.map(timeline::note).unwrap_or_default()
}

pub fn note(lane: &Rc<Lane>, at: usize, _: &Window, cx: &App) -> AnyElement {
    let look = cx.look();
    let words = lane.key(format_args!("note/{at}/words"));
    let line = div()
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(look.text_faint)
        .child(selectable(words, noted(lane, at, cx)));
    let line = measured(lane.key(format_args!("note/{at}")), line);
    div().py(px(2.)).child(line).into_any_element()
}

/// Reasoning as its provider reported it.
fn reasoned<'a>(lane: &Lane, at: usize, cx: &'a App) -> Option<&'a Reasoning> {
    match lane.message(cx)?.blocks.get(at)? {
        Block::Reasoning(reasoning) => Some(reasoning),
        _ => None,
    }
}

/// It is quieter prose beside its mark.
pub fn reasoning(lane: &Rc<Lane>, at: usize, _: &Window, cx: &App) -> AnyElement {
    let look = cx.look();
    let Some(reasoning) = reasoned(lane, at, cx) else {
        return nothing();
    };
    let size = look.chat_px(13.);
    let mark = div()
        .id(lane.key(format_args!("reasoning/{at}/mark")))
        .flex()
        .flex_none()
        .items_center()
        .w(look.control_px(16.))
        .h(size * look.leading_prose)
        .hint("Reasoning reported by the provider")
        .child(icon("brain", 16.).color(look.text_faint));
    let name = lane.key(format_args!("reasoning/{at}"));
    let text = markdown(name.clone(), reasoning.text.clone()).reasoning();
    let text = text.on_failure(links::failing(lane));
    let row = div().id(name.clone()).role(Role::Group);
    let row = row.aria_label("Reasoning").flex().w_full().gap(px(8.));
    let row = row
        .child(mark)
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(text)
                .when(reasoning.truncated, |this| {
                    let limit = "Reasoning display limit reached. This section is incomplete.";
                    this.child(told(body::note(&look), limit).child(limit))
                }),
        );
    measured(name, row).into_any_element()
}

/// A quiet row where the reply's context was compacted.
pub fn compaction(lane: &Rc<Lane>, at: usize, window: &Window, cx: &App) -> AnyElement {
    let look = cx.look();
    let found = lane.message(cx).and_then(|message| {
        let compaction = message.compactions.get(at)?;
        Some((message.status, compaction))
    });
    let Some((status, compaction)) = found else {
        return nothing();
    };
    let mark = match lane.live && is_running(compaction) {
        true => spinner(16., look.text_muted, cx),
        false => icon("fold-vertical", 16.)
            .color(look.text_muted)
            .into_any_element(),
    };
    let label = label(compaction, status).to_string();
    let sizes = sizes(compaction, None).map(|sizes| format!(" · {sizes}"));
    let whole = format!("{label}{}", sizes.as_deref().unwrap_or_default());
    let room = room_for(whole.clone(), look.text_base, look.font(400.), window);
    let sizes = sizes.map(|sizes| (sizes.into(), Some(look.text_muted)));
    let label = (label.into(), None);
    let before = compaction
        .pre_tokens
        .map(|before| format!("{} tokens before", format::count(before as i64)));
    let name = lane.key(format_args!("compaction/{at}"));
    let row = div()
        .id(name.clone())
        .role(Role::Group)
        .aria_label("Context compaction")
        .flex()
        .items_center()
        .w_full()
        .gap(px(8.))
        .py(px(4.))
        .text_size(look.text_base)
        .leading(look.leading_normal)
        .text_color(look.text_secondary)
        .when_some(before, |this, before| this.hint(before))
        .child(mark)
        .child(told(room, whole).child(colored([label].into_iter().chain(sizes))));
    measured(name, row).into_any_element()
}
