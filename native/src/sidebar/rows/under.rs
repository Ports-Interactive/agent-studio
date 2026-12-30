//! What works for a chat or a run now, under its row: sub-agents, chats their agents started, and the
//! chats of runs. What has ended is on the Work tab of the chat, but for what shows in the window.
use super::{
    Drawing, act, answers, began, button, chat::open as open_row, flows::open_run, named,
    of_account, peeked, print_of, runs, signed_of, stands, used,
};
use crate::{
    chat, composer, customize, frame,
    kit::{self, El, Sign, el, icon},
    look::{self, HasLook},
    model::{HasModel, Row, WorkingAgent, started},
    sidebar::{
        actions, lights,
        menus::Of,
        state::{is_agent_open, is_open},
    },
    workflows,
};
use gpui_kit::{App, FocusHandle, SharedString, StatefulInteractiveElement as _, Window};

fn sub(id: &str, current: bool) -> El {
    let own = el("div.row.sub").class_if(current, "on");
    customize::part(own, "row", customize::of(id), current)
}

/// Opens the page of a sub-agent as a chat of a row is opened.
fn open_agent(
    chat: &SharedString,
    id: &SharedString,
    apart: bool,
    window: &mut Window,
    cx: &mut App,
) {
    chat::open_agent(chat, id, apart, cx);
    if look::acts(cx).opened && !frame::Fit::of(window).phone() {
        composer::focus(cx);
    }
}

/// A sub-agent at work for a chat's running reply, or the one that shows on its page, by the reply that ran it
/// and its own id.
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
    let found: Option<(Row, WorkingAgent, bool)> = workspace.row(chat).and_then(|row| {
        let board = of.shown.board.borrow();
        let voice = board.compared.voice(row, |id| workspace.row(id), now);
        let mut agents = chat::listed(&voice.id, cx).into_iter();
        let (agent, works) =
            agents.find(|(agent, _)| agent.message == *message && agent.id == *id)?;
        Some((voice.clone(), agent, works))
    });
    let Some((row, agent, works)) = found else {
        return sub(id, false);
    };
    let current = is_agent_open(&row.id, id, cx);
    let model = agent.model.clone();
    let model = model.or_else(|| chat::face(&row.id, id, cx).model);
    let own = cx.own();
    let used = model.as_ref().map(|name| {
        let connection = row.settings.connection_id.as_deref();
        of_account(name, agent.provider, connection, cx)
    });
    let time = own.row.time && works;
    let time = time.then(|| runs(agent.began, cx)).flatten();
    let mark = match &used {
        Some(used) => signed_of(used, 15., own.row.account, Sign::Agent),
        None => icon(Sign::Agent.icon(), 15.),
    };
    let says = [
        "Sub-agent".into(),
        used.map(|used| used.label).unwrap_or_default(),
    ];
    let says: Vec<String> = says.into_iter().filter(|own| !own.is_empty()).collect();
    let end = el("span.end")
        .children(time)
        .children(works.then(lights::working));
    let (opened, apart) = ((row.id.clone(), id.clone()), (row.id.clone(), id.clone()));
    let line = SharedString::from(format!("agent:{chat}:{message}:{id}"));
    let face = button(held)
        .key(line.clone())
        .says(agent.name.clone())
        .aria_description(says.join(" · "))
        .aria_selected(current)
        .child(mark)
        .child(named(agent.name.clone(), None))
        .child(end)
        .press(move |press, window, cx| {
            let apart = press.event.modifiers().secondary(cx);
            open_agent(&opened.0, &opened.1, apart, window, cx);
        });
    let what = Of::Agent {
        chat: row.id.clone(),
        id: id.clone(),
        line,
    };
    let whole = sub(id, current).class_if(works, "at-work").child(face);
    kit::middle(answers(whole, what, of), move |window, cx| {
        open_agent(&apart.0, &apart.1, true, window, cx);
    })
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
    // A chat of a run is the workflow's, and one an agent of it started is that chat's.
    let mark = match started::starter(&row) {
        Some(_) => signed_of(&used, 15., own.row.account, Sign::Chat),
        None => print_of(&used, 15., own.row.account),
    };
    let face = button(held)
        .key(SharedString::from(format!("{kind}:{id}")))
        .says(says)
        .aria_description(used.label.clone())
        .aria_selected(current)
        .child(mark)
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
    let apart = id.clone();
    let whole = kit::middle(whole, move |window, cx| {
        open_row(&apart, true, window, cx);
    });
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
