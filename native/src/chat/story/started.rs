//! The chats and the runs of workflows a reply's agent started, as cards under what it said: each opens
//! what it stands for and says how that stands meanwhile. Of many that are done the first show, and the
//! rest once asked for.
use super::tree::{Leaf, leaf};
use crate::{
    chat::{Of, notes::open_chat, recall},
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
    let mut started: Vec<&Row> = workspace
        .rows()
        .filter(|row| {
            let by = row.started_by.as_ref();
            by.is_some_and(|by| by.chat_id == of.chat_id && by.run_id.as_ref() == Some(&run))
        })
        .collect();
    started.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    started.into_iter().map(|row| row.id.clone()).collect()
}

/// How many chats that are done show until the rest are asked for, once a reply is over.
const FEW: usize = 4;

/// A card for each chat the reply started, those that are done beyond the first few of them behind a
/// button once it is `over`.
pub fn cards(of: &Of, over: bool, cx: &mut App) -> Vec<Leaf> {
    let mut all = started_by(of, cx);
    let done: Vec<SharedString> = {
        let workspace = cx.model().workspace.read(cx);
        let done = |id: &&SharedString| {
            let row = workspace.row(id);
            row.is_some_and(|row| matches!(standing(row), Standing::Complete | Standing::Idle))
        };
        all.iter().filter(done).skip(FEW).cloned().collect()
    };
    // One alone takes no less room behind a button.
    let folds = over && done.len() > 1;
    let key = of.key("started");
    let open = folds && recall::is_open(&of.chat_id, &key, cx);
    if folds && !open {
        all.retain(|id| !done.contains(id));
    }
    let more = folds.then(|| {
        let (chat, name, count) = (of.chat_id.clone(), key.clone(), done.len());
        let version = made_of((open, count));
        leaf(
            key,
            version,
            || el("div.more-cards"),
            move |line, _, _| {
                let says = match open {
                    true => "Show less".into(),
                    false => format!("Show {count} more"),
                };
                let (chat, name) = (chat.clone(), name.clone());
                let button = el("button.quiet")
                    .key(name.clone())
                    .expanded(open)
                    .child(says);
                line.child(button.press(move |_, _, cx| recall::set_open(&chat, &name, !open, cx)))
            },
        )
    });
    let own = all.into_iter().map(|id| {
        let key = of.key(format_args!("started/{id}"));
        let name = key.clone();
        leaf(
            key,
            made_of(&id),
            || el("button.card"),
            move |card, window, cx| draw(&id, card.key(name.clone()), window, cx),
        )
    });
    own.collect::<Vec<_>>().into_iter().chain(more).collect()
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
    card.child(icon(if run.dynamic { "target" } else { "workflow" }, 17.))
        .child(el("b").child(run.title.clone()))
        .child(el("small").child(run.says()))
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
    card.child(print(&used.mark, 18., used.account))
        .child(el("b").child(row.title.clone()))
        .children(does.map(|does| el("small").child(does)))
        .children(runs.map(|runs| el("time").child(time(runs))))
        .children(light.draw())
        .press(move |_: &crate::kit::Press, _: &mut Window, cx| open_chat(chat.clone(), cx))
}
