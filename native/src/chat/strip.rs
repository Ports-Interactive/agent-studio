//! One quiet line over the message box: how long the last reply took so far, where that time went, and
//! what it changed. A press on the line goes to that moment of the reply. What the side panel tells
//! already is not said twice.
use super::{Of, list::MessageList, story};
use crate::{
    frame::{self, Fit},
    kit::{Child, El, el, icon, kept, nums, time},
    look::{HasLook, arranged::Tab},
    model::{Chat, HasModel, Message},
    panel::{Line, time_bar},
    work::{
        self,
        plan::{progress, progress_while},
        visual,
    },
};
use gpui_kit::{App, Entity, IntoElement as _, SharedString, Window, px};
use std::collections::HashMap;

/// What the reply did so many milliseconds into it.
fn did(message: &Message, at: f64) -> String {
    let calls = message.tools().filter(|tool| tool.parent_id.is_none());
    // What another chat wrote is nothing it did.
    let calls = calls.filter(|tool| !visual::does(tool, "receivedMessage"));
    let mut before = calls
        .rev()
        .filter(|tool| tool.start_ms.is_some_and(|from| from as f64 <= at));
    before
        .next()
        .map_or("Began".into(), |tool| work::doing(tool).to_string())
}

/// The entries of a reply that show on their line, each with when it began and by the place it has among
/// them, as they were for its changes and what was open in it.
#[derive(Default)]
struct Entries {
    of: Option<(SharedString, u64, u64)>,
    began: Vec<u64>,
    places: HashMap<SharedString, usize>,
}

/// From when and to when, or to its end, the part of the reply `of` goes that is on screen while its reader
/// is elsewhere in it than at its end, in milliseconds.
fn view(
    of: &Of,
    list: &Entity<MessageList>,
    window: &mut Window,
    cx: &mut App,
) -> Option<(u64, Option<u64>)> {
    let runs = of.read(cx)?.is_running();
    if runs && list.read(cx).is_at_its_end() {
        return None;
    }
    let stamp = (
        of.message.clone(),
        of.read(cx)?.changes,
        work::generation(&of.message, cx),
    );
    let kept = window.use_keyed_state("strip/entries", cx, |_, _| Entries::default());
    if kept.read(cx).of.as_ref() != Some(&stamp) {
        let all = story::entries(of, cx).into_iter().enumerate();
        let (began, places) = all.map(|(at, (key, began))| (began, (key, at))).unzip();
        let of = Some(stamp);
        kept.update(cx, |kept, _| *kept = Entries { of, began, places });
    }
    let Entries { began, places, .. } = kept.read(cx);
    let shown = list.read(cx).keys_on_screen();
    let mut on_screen = shown.filter_map(|key| places.get(&key).copied());
    let one = on_screen.next()?;
    let (first, last) = on_screen.fold((one, one), |(first, last), at| {
        (first.min(at), last.max(at))
    });
    let whole = last + 1 - first == began.len();
    (!whole).then(|| (began[first], began.get(last + 1).copied()))
}

/// The last reply of `chat`, and whether it runs. One that only compacted the chat leaves the line to the one before.
fn last_of(chat: &Entity<Chat>, cx: &App) -> Option<(Of, bool)> {
    let own = chat.read(cx);
    let reply = own.latest_work()?;
    let last = own.messages.last().is_some_and(|last| last.id == reply.id);
    let of = Of {
        chat: chat.clone(),
        chat_id: own.owner().clone(),
        message: reply.id.clone(),
        last,
        read_only: false,
    };
    Some((of, reply.is_running()))
}

/// The line of the last reply of `chat`, `wide` wide, whether it still runs or not, so that nothing moves as
/// it ends. It is drawn again as that reply does something, and as another part of it comes on screen.
pub fn strip(
    chat: &Entity<Chat>,
    list: Option<&Entity<MessageList>>,
    wide: f32,
    window: &mut Window,
    cx: &mut App,
) -> Option<Child> {
    if !cx.own().chat.strip {
        return None;
    }
    let (of, runs) = last_of(chat, cx)?;
    // Of one cut short before its time was told there is nothing to say.
    if !runs && of.read(cx)?.duration_ms.is_none() {
        return None;
    }
    let view = list.and_then(|list| view(&of, list, window, cx));
    let chat = chat.clone();
    let draw = move |window: &mut Window, cx: &mut App| {
        let line = drawn(&chat, view, window, cx);
        line.unwrap_or_else(|| el("div.strip-time"))
            .into_any_element()
    };
    Some(kept(
        "strip",
        "strip/kept",
        px(wide),
        view,
        draw,
        window,
        cx,
    ))
}

fn drawn(
    chat: &Entity<Chat>,
    view: Option<(u64, Option<u64>)>,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    let (of, runs) = last_of(chat, cx)?;
    let now = if runs { cx.clock() } else { 0 };
    let line = Line::of(of.read(cx)?, now);
    let took = story::took(of.read(cx)?, now) * 1000.;
    let view = view.map(|(from, to)| [from as f64, to.map_or(took, |to| to as f64)]);
    let (leads, tells) = (of.clone(), of.clone());
    let said = move |at: f64, cx: &App| tells.read(cx).map_or(String::new(), |own| did(own, at));
    let bar = time_bar("strip/line", &line)
        .view(view)
        .leads(said, move |at, _, cx| {
            super::go_to_moment(&leads, at as u64, cx)
        })
        .draw(window, cx);
    // The panel tells of the time and the cost of its chat alone.
    let within = of.within(cx).is_some();
    let total = time((took / 1000.).max(0.));
    let total = match within {
        true => el("span.st-total")
            .key("strip/total")
            .role("note")
            .says(format!("Time {total}"))
            .child(total),
        false => el("button.st-total")
            .key("strip/total")
            .title("Time and cost")
            .child(total)
            .press(|_, _, cx| {
                frame::show_in_panel(Tab::Work, Some(frame::At::new("time")), cx);
            }),
    };
    let fit = Fit::of(window);
    let beside = {
        let frame = cx.model().frame.read(cx);
        let panel = frame.panel(&of.chat_id, cx);
        !fit.slim()
            && frame.shows_panel(&of.chat_id, fit, cx)
            && panel.tab == Tab::Work
            && panel.at.is_none()
    };
    let facts = (!beside && !within).then(|| facts(&of, cx));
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
    let edited = edited.files.edited();
    let message = of.message.clone();
    let changed = (edited.files > 0).then(|| {
        el("button")
            .key("strip/files")
            .title("Its changes")
            .child(icon("file-pen", 14.))
            .child(edited.files.to_string())
            .child(nums(edited.added as usize, edited.removed as usize))
            .press(move |_, _, cx| {
                let at = frame::At::of("reply", message.clone());
                frame::show_in_panel(Tab::Changes, Some(at), cx);
            })
    });
    let plan = match of.read(cx) {
        // It goes through that of the chat, whichever reply made it.
        Some(own) if own.is_running() => {
            let planned = of.chat.read(cx).planned(&own.id);
            planned.and_then(|reply| progress_while(reply, true))
        }
        own => own.and_then(progress),
    };
    let plan = plan.map(|plan| {
        el("button")
            .key("strip/plan")
            .title(plan.current.clone().unwrap_or("Its plan".into()))
            .child(icon("flag", 14.))
            .child(format!("{}/{}", plan.count, plan.total))
            .press(|_, _, cx| frame::show_in_panel(Tab::Work, None, cx))
    });
    el("span.st-facts").children(changed).children(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_another_chat_wrote_is_nothing_the_reply_did() {
        let call = |operation: &str, more: &str, at: u64| {
            json!({ "type": "activity", "text": "", "tool": { "id": operation, "name": "Call",
                "category": "tool", "status": "complete", "operation": operation,
                "command": more, "detail": "Fix the build", "startMs": at } })
        };
        let reply: Message = serde_json::from_value(json!({
            "id": "r", "role": "assistant", "status": "running",
            "blocks": [call("command", "npm test", 1_000), call("receivedMessage", "", 5_000)],
        }))
        .unwrap();
        assert_eq!(did(&reply, 500.), "Began");
        assert_ne!(did(&reply, 2_000.), "Began");
        assert_eq!(did(&reply, 9_000.), did(&reply, 2_000.));
    }
}
