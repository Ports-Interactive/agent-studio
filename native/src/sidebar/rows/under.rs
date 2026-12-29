//! What works for a chat or a run now, under its row: sub-agents, chats their agents started, and the
//! chats of runs. What has ended is on the Work tab of the chat.
use super::{
    Drawing, act, answers, began, button, chat::open as open_row, flows::open_run, named,
    of_account, peeked, print_of, runs, stands, used,
};
use crate::{
    customize,
    kit::{El, el, icon},
    look::HasLook,
    model::{HasModel, Row, WorkingAgent},
    panels::{self, Beside},
    sidebar::{actions, lights, menus::Of, state::is_open},
    workflows,
};
use gpui_kit::{App, FocusHandle, SharedString, StatefulInteractiveElement as _};

fn sub(id: &str, current: bool) -> El {
    let own = el("div.row.sub").class_if(current, "on");
    customize::part(own, "row", customize::of(id), current)
}

/// A sub-agent at work for a chat's running reply, by the reply that runs it and its own id.
pub(in crate::sidebar) fn agent(
    chat: &SharedString,
    [message, id]: [&SharedString; 2],
    held: &FocusHandle,
    of: &Drawing,
    cx: &mut App,
) -> El {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let now = cx.now();
    let found: Option<(Row, WorkingAgent, SharedString)> = workspace.row(chat).and_then(|row| {
        let board = of.shown.board.borrow();
        let voice = board.compared.voice(row, |id| workspace.row(id), now);
        let mut agents = voice.agents().iter();
        let agent = agents.find(|agent| agent.message == *message && agent.id == *id)?;
        Some((row.clone(), agent.clone(), voice.id.clone()))
    });
    let Some((row, agent, of_chat)) = found else {
        return sub(id, false);
    };
    let own = cx.own();
    let beside = Beside::Subagent {
        message: agent.message.clone(),
        agent: agent.id.clone(),
    };
    let current = is_open(&row, cx) && panels::is_open(&of_chat, &beside, cx);
    let used = agent.model.as_ref().map(|name| {
        let connection = row.settings.connection_id.as_deref();
        of_account(name, agent.provider, connection, cx)
    });
    let time = own.row.time.then(|| runs(agent.began, cx)).flatten();
    let mark = match &used {
        Some(used) => print_of(used, 15., own.row.account),
        None => icon("bot", 15.),
    };
    let says = used.map(|used| used.label).unwrap_or_default();
    let face = button(held)
        .key(SharedString::from(format!("agent:{chat}:{message}:{id}")))
        .says(agent.name.clone())
        .aria_description(says)
        .aria_selected(current)
        .child(mark)
        .child(named(agent.name.clone(), None))
        .child(el("span.end").children(time).child(lights::working()))
        .press(move |_, _, cx| {
            actions::open(&of_chat, cx);
            panels::open(&of_chat, beside.clone(), cx);
        });
    sub(id, current).class("at-work").child(face)
}

/// A chat under another: one its agent started, or one of a run it works for.
fn chat_under(id: &SharedString, kind: &str, held: &FocusHandle, of: &Drawing, cx: &mut App) -> El {
    let Some(row) = cx.model().workspace.read(cx).row(id).cloned() else {
        return sub(id, false);
    };
    let own = cx.own();
    let light = lights::of(id, cx);
    let used = used(&row, &row, cx);
    let current = is_open(&row, cx);
    let time = match row.running().filter(|_| own.row.time) {
        Some(reply) => runs(began(reply), cx),
        None => None,
    };
    let says = match light.why.is_empty() {
        true => row.title.to_string(),
        false => format!("{}, {}", row.title, light.told()),
    };
    let (opened, within) = (id.clone(), kind == "worker");
    let face = button(held)
        .key(SharedString::from(format!("{kind}:{id}")))
        .says(says)
        .aria_description(used.label.clone())
        .aria_selected(current)
        .child(print_of(&used, 15., own.row.account))
        .child(named(row.title.clone(), None))
        .child(el("span.end").children(time).children(light.draw()))
        .press(move |press, window, cx| {
            let apart = press.event.modifiers().secondary(cx);
            match within && !apart {
                // It opens from its graph, and the lists stay where they are.
                true => actions::open_in_place(&opened, cx),
                false => open_row(&opened, apart, window, cx),
            }
        });
    let goes_on = kind == "started" && light.state == Some(lights::State::CutOff);
    let on = goes_on.then(|| super::goes_on(&format!("started:{id}/go-on"), id, &row.title));
    let archivable = kind == "started" && !goes_on && !row.archived && row.running().is_none();
    let away = archivable.then(|| {
        let own = id.clone();
        let says = format!("Move {} to history", row.title);
        act(
            format!("started:{id}/archive"),
            "archive",
            "Move to history",
            says,
            move |_, cx| {
                actions::archive(&own, cx);
            },
        )
    });
    let whole = stands(sub(id, current), &light, true)
        .child(face)
        .children(away)
        .children(on);
    let whole = match kind {
        "started" => answers(whole, Of::Started(id.clone()), of),
        _ => whole,
    };
    peeked(whole, id)
}

/// A chat another's agent started, under that chat's row.
pub(in crate::sidebar) fn started_chat(
    id: &SharedString,
    held: &FocusHandle,
    of: &Drawing,
    cx: &mut App,
) -> El {
    chat_under(id, "started", held, of, cx)
}

/// A chat of a workflow's run, under the row it works for.
pub(in crate::sidebar) fn worker(
    id: &SharedString,
    held: &FocusHandle,
    of: &Drawing,
    cx: &mut App,
) -> El {
    chat_under(id, "worker", held, of, cx)
}

/// A run none of whose chats works now, under the chat whose agent started it.
pub(in crate::sidebar) fn waiting_run(
    run: &workflows::Listed,
    held: &FocusHandle,
    cx: &mut App,
) -> El {
    let own = cx.own();
    let light = lights::of_flow(&run.id, cx);
    let glyph = if run.dynamic { "target" } else { "workflow" };
    let time = match own.row.time && !run.asks {
        true => runs(run.began, cx),
        false => None,
    };
    let opened = run.id.clone();
    let face = button(held)
        .key(SharedString::from(format!("waiting:{}", run.id)))
        .says(format!("{}, {}", run.title, light.told()))
        .child(icon(glyph, 15.))
        .child(named(run.title.clone(), None))
        .child(el("span.end").children(time).children(light.draw()))
        .press(move |_, _, cx| open_run(&opened, cx));
    let whole = sub(&run.id, workflows::shows(&run.id, cx));
    stands(whole, &light, false).child(face)
}
