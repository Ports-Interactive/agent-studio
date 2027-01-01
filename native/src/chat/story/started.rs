//! The chats and the runs of workflows a reply's agent started, as cards: each opens what it stands for
//! and says how that stands meanwhile.
use super::tree::{Leaf, leaf};
use crate::{
    chat::{Of, notes::open_chat},
    format,
    kit::{El, el, icon, print, time},
    model::{
        HasModel, Message, Row,
        started::{Standing, standing},
    },
    sidebar,
    ui::made_of,
    workflows::{self, Listed},
};
use gpui_kit::{App, SharedString, Window};

/// What a card says of how its chat stands, but for one at work, of which it says what it does.
fn words(stands: Standing) -> &'static str {
    match stands {
        Standing::Working => "Working",
        Standing::Asking => "Needs you",
        Standing::Idle => "",
        Standing::Complete => "Finished",
        Standing::Error => "Failed",
        Standing::Cancelled => "Stopped",
        Standing::Limited => "Usage limit",
    }
}

/// The chats the reply `of` started, the oldest first.
fn started_by(of: &Of, cx: &App) -> Vec<SharedString> {
    let run = of.read(cx).and_then(|message| message.run_id.clone());
    let Some(run) = run else {
        return Vec::new();
    };
    let workspace = cx.model().workspace.read(cx);
    let all = workspace.all();
    let mut started: Vec<&Row> = all
        .started()
        .filter(|row| {
            let by = row.started_by.as_ref();
            by.is_some_and(|by| by.chat_id == of.chat_id && by.run_id.as_ref() == Some(&run))
        })
        .collect();
    started.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    started.into_iter().map(|row| row.id.clone()).collect()
}

/// A card for each chat the reply started.
pub fn cards(of: &Of, cx: &App) -> Vec<Leaf> {
    let own = started_by(of, cx).into_iter().map(|id| {
        let key = of.key(format_args!("started/{id}"));
        let name = key.clone();
        leaf(
            key,
            made_of(&id),
            || el("button.card"),
            move |card, window, cx| draw(&id, card.key(name.clone()), window, cx),
        )
    });
    own.collect()
}

/// The runs the reply `of` started, the oldest first: those that began while it ran, which its chat has
/// until its next message.
fn runs_of(of: &Of, cx: &App) -> Vec<Listed> {
    let messages = &of.chat.read(cx).messages;
    let own = messages.iter().position(|message| message.id == of.message);
    let Some(own) = own else {
        return Vec::new();
    };
    let at = |message: &Message| format::parse(&message.created_at);
    let (began, next) = (at(&messages[own]), messages[own + 1..].iter().find_map(at));
    let mut runs = workflows::started_by(&of.chat_id, cx);
    runs.retain(|run| {
        let within =
            |at| began.is_some_and(|began| at >= began) && next.is_none_or(|next| at < next);
        run.began.is_some_and(within)
    });
    runs
}

/// A card for each run of a workflow the reply started.
pub fn runs(of: &Of, cx: &App) -> Vec<Leaf> {
    let own = runs_of(of, cx).into_iter().map(|run| {
        let key = of.key(format_args!("started/{}", run.id));
        let (name, id) = (key.clone(), run.id.clone());
        leaf(
            key,
            made_of(&run.id),
            || el("button.card"),
            move |card, _, cx| draw_run(&id, card.key(name.clone()), cx),
        )
    });
    own.collect()
}

/// What the card of a run says of it by the color of its icon, unless that is done: one that waits or was stopped is
/// neither at work nor done.
fn stands(goes: bool, status: &str) -> Option<&'static str> {
    match status {
        _ if goes => Some("goes"),
        "completed" => None,
        "failed" => Some("bad"),
        _ => Some("rests"),
    }
}

fn draw_run(id: &SharedString, card: El, cx: &mut App) -> El {
    let Some(run) = workflows::run(id, cx) else {
        return card;
    };
    // Drawn again each second while it goes on, as a chat at work is.
    if run.is_on() {
        cx.clock();
    }
    let light = sidebar::flow_light_of(id, cx);
    let opened = id.clone();
    let title = el("b").child(run.title.clone());
    let says = el("small").child(run.says());
    let stands = stands(light.is_at_work(), &run.status);
    card.class_if(stands.is_some(), stands.unwrap_or_default())
        .child(icon(if run.dynamic { "target" } else { "workflow" }, 17.))
        .child(el("span.both").child(title).child(says))
        .children(light.draw())
        .press(move |_: &crate::kit::Press, _: &mut Window, cx| workflows::open(&opened, cx))
}

fn draw(id: &SharedString, card: El, window: &mut Window, cx: &mut App) -> El {
    let workspace = cx.model().workspace.clone();
    let Some(row) = workspace.read(cx).row(id).cloned() else {
        return card;
    };
    let light = sidebar::light_of(id, cx);
    let used = sidebar::used(&row, &row, cx);
    let stands = standing(&row);
    let reply = row.latest_reply().filter(|_| stands == Standing::Working);
    let began = reply.and_then(|reply| format::parse(&reply.created_at));
    let runs = began.map(|began| (cx.clock() - began).max(0) as f64 / 1000.);
    let does = match stands {
        Standing::Idle => None,
        Standing::Working => crate::work::doing_now(id, window, cx),
        stands => Some(words(stands).into()),
    };
    let chat = id.clone();
    let title = el("b").child(row.title.clone());
    let says = match does {
        Some(does) => el("span.both").child(title).child(el("small").child(does)),
        None => title,
    };
    card.child(print(&used.mark, 18., used.account))
        .child(says)
        .children(runs.map(|runs| el("time").child(time(runs))))
        .children(light.draw())
        .press(move |_: &crate::kit::Press, _: &mut Window, cx| open_chat(chat.clone(), cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_done_by_its_icon_only_where_it_is() {
        assert_eq!(stands(true, "running"), Some("goes"));
        assert_eq!(stands(false, "completed"), None);
        assert_eq!(stands(false, "failed"), Some("bad"));
        for status in ["stopped", "paused", "running"] {
            assert_eq!(stands(false, status), Some("rests"), "{status}");
        }
    }
}
