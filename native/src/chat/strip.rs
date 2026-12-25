//! One quiet line over the message box: how long the last reply took so far, where that time went, and
//! what it changed. A press on the line goes to that moment of the reply. What the side panel tells
//! already is not said twice.
use super::{Of, list::MessageList, story};
use crate::{
    frame::{self, Fit},
    kit::{El, el, icon, nums, time},
    look::{HasLook, arranged::Tab},
    model::{Chat, HasModel, Message},
    panel::{Line, time_bar},
    work::{self, plan::progress},
};
use gpui_kit::{App, Entity, SharedString, Window};
use std::rc::Rc;

/// What the reply did, and when it began that, in milliseconds.
fn calls(message: &Message) -> Vec<(f64, String)> {
    let calls = message.tools().filter(|tool| tool.parent_id.is_none());
    let calls = calls.filter_map(|tool| Some((tool.start_ms? as f64, work::doing(tool).to_string())));
    calls.collect()
}

/// The entries of a reply that show on their line, each with when it began, as they were for its changes
/// and what was open in it.
#[derive(Default)]
struct Entries {
    of: Option<(SharedString, u64, u64)>,
    all: Rc<Vec<(SharedString, u64)>>,
}

/// The part of the reply `of` that is on screen while its reader is elsewhere in it than at its end.
fn view(
    of: &Of,
    list: &Entity<MessageList>,
    took: f64,
    window: &mut Window,
    cx: &mut App,
) -> Option<[f64; 2]> {
    let runs = of.read(cx)?.is_running();
    if runs && list.read(cx).is_at_its_end() {
        return None;
    }
    let stamp = (of.message.clone(), of.read(cx)?.changes, work::generation(&of.message, cx));
    let kept = window.use_keyed_state("strip/entries", cx, |_, _| Entries::default());
    if kept.read(cx).of.as_ref() != Some(&stamp) {
        let all = Rc::new(story::entries(of, cx));
        kept.update(cx, |kept, _| *kept = Entries { of: Some(stamp), all });
    }
    let all = kept.read(cx).all.clone();
    let shown = list.read(cx).keys_on_screen();
    let sees = |own: &(SharedString, u64)| shown.contains(&own.0);
    let (first, last) = (all.iter().position(sees)?, all.iter().rposition(sees)?);
    if last + 1 - first == all.len() {
        return None;
    }
    let to = all.get(last + 1).map_or(took, |next| next.1 as f64);
    Some([all[first].1 as f64, to])
}

/// The line of the last reply of `chat`, whether it still runs or not, so that nothing moves as it ends.
pub fn strip(
    chat: &Entity<Chat>,
    list: Option<&Entity<MessageList>>,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    if !cx.own().chat.strip {
        return None;
    }
    let (of, runs) = {
        let own = chat.read(cx);
        let reply = own.messages.iter().rev().find(|message| message.is_reply())?;
        let last = own.messages.last().is_some_and(|last| last.id == reply.id);
        let of = Of {
            chat: chat.clone(),
            chat_id: own.id.clone(),
            message: reply.id.clone(),
            last,
            read_only: false,
        };
        (of, reply.is_running())
    };
    let now = if runs { cx.clock() } else { 0 };
    let line = Line::of(of.read(cx)?, now);
    let took = story::took(of.read(cx)?, now) * 1000.;
    // Of one cut short before its time was told there is nothing to say.
    if !runs && took < 1000. {
        return None;
    }
    let view = list.and_then(|list| view(&of, list, took, window, cx));
    let leads = of.clone();
    let said = {
        let calls = calls(of.read(cx)?);
        move |at: f64| {
            let last = calls.iter().rev().find(|(from, _)| *from <= at);
            last.map_or("Began".into(), |(_, does)| does.clone())
        }
    };
    let bar = time_bar("strip/line", &line)
        .view(view)
        .leads(said, move |at, _, cx| super::go_to_moment(&leads, at as u64, cx))
        .draw(window, cx);
    let total = el("button.st-total")
        .key("strip/total")
        .title("Time and cost")
        .child(time((took / 1000.).max(0.)))
        .press(|_, _, cx| {
            frame::show_in_panel(Tab::Work, Some(frame::At::new("time")), cx);
        });
    let fit = Fit::of(window);
    let beside = {
        let frame = cx.model().frame.read(cx);
        let panel = frame.panel(&of.chat_id, cx);
        !fit.slim()
            && frame.shows_panel(&of.chat_id, fit, cx)
            && panel.tab == Tab::Work
            && panel.at.is_none()
    };
    let facts = (!beside).then(|| facts(&of, cx));
    Some(
        el("div.strip-time")
            .key("strip")
            .child(total)
            .child(bar)
            .children(facts),
    )
}

/// What the reply changed, and how far its plan is.
fn facts(of: &Of, cx: &mut App) -> El {
    let edited = work::edited_by(of, cx);
    let files = &edited.files.files;
    let counts = files.iter().filter_map(|file| file.counts);
    let (add, del) = counts.fold((0, 0), |(add, del), own| (add + own.0, del + own.1));
    let message = of.message.clone();
    let changed = (!files.is_empty()).then(|| {
        el("button")
            .key("strip/files")
            .title("Its changes")
            .child(icon("file-pen", 14.))
            .child(files.len().to_string())
            .child(nums(add as usize, del as usize))
            .press(move |_, _, cx| {
                let at = frame::At::of("reply", message.clone());
                frame::show_in_panel(Tab::Changes, Some(at), cx);
            })
    });
    let plan = of.read(cx).and_then(progress).map(|plan| {
        el("button")
            .key("strip/plan")
            .title(plan.current.clone().unwrap_or("Its plan".into()))
            .child(icon("flag", 14.))
            .child(format!("{}/{}", plan.count, plan.total))
            .press(|_, _, cx| frame::show_in_panel(Tab::Work, None, cx))
    });
    el("span.st-facts").children(changed).children(plan)
}
