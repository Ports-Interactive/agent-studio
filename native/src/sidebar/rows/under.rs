//! What works for a chat or a run, under its row: sub-agents, chats their agents started, and the
//! chats of runs.
use super::{
    Drawing, Says, Stands, Tail, began,
    flows::{open_run, run_end, run_state},
    limited_mark, of_account, presses, question, running_time, surface, title, unread_dot, used,
    uses_mark,
};
use crate::{
    look::{HasLook, Tokens},
    model::{HasModel, Message, Row, WorkingAgent, limits, started},
    panels::{self, Beside},
    sidebar::{actions, menus::Of, state::is_open, watch::watch},
    ui::{Held, icon, part, ringed, shows_focus},
    workflows,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, Pixels, SharedString, Styled, Window, div,
    prelude::*, px,
};

/// The room before an under-row's title.
fn under_left(look: &Tokens) -> Pixels {
    px(15.) + look.control_px(14.) + px(8.) + look.control_px(16.)
}

fn under_icon(name: &'static str, look: &Tokens) -> impl IntoElement + use<> {
    div()
        .absolute()
        .left(px(15.) + look.control_px(15.5))
        .top(gpui_kit::relative(0.5))
        .mt(-look.control_px(6.5))
        .child(icon(name, 13.).color(look.text_muted))
}

/// A sub-agent at work for a chat's running reply.
pub(in crate::sidebar) fn agent(
    chat: &SharedString,
    at: usize,
    held: Held,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let now = model.clock.read(cx).now();
    let found: Option<(Row, WorkingAgent, SharedString)> = workspace.row(chat).and_then(|row| {
        let board = of.shown.board.borrow();
        let voice = board.compared.voice(row, |id| workspace.row(id), now);
        Some((
            row.clone(),
            voice.agents().get(at)?.clone(),
            voice.id.clone(),
        ))
    });
    let Some((row, agent, of_chat)) = found else {
        return div().into_any_element();
    };
    let look = cx.look();
    let beside = Beside::Subagent {
        message: agent.message.clone(),
        agent: agent.id.clone(),
    };
    let current = is_open(&row, cx) && panels::is_open(&of_chat, &beside, cx);
    let used = agent.model.as_ref().map(|name| {
        let connection = row.settings.connection_id.as_deref();
        of_account(name, agent.provider, connection, cx)
    });
    let parts = [Some(agent.name.clone()), agent.model.clone()];
    let parts: Vec<String> = parts
        .into_iter()
        .flatten()
        .map(|part| part.to_string())
        .collect();
    let says = Says {
        hint: parts.join(" · "),
        name: Some(agent.name.to_string()),
        about: used.as_ref().map(|used| used.label.clone()),
    };
    let stands = Stands {
        current,
        quiet: false,
        under: true,
    };
    let element = held.id.clone();
    let ends = (under_left(&look), px(10.));
    let end = running_time(agent.began, false, cx);
    let mark = match &used {
        Some(used) => uses_mark(&element, used, true, cx).into_any_element(),
        None => under_icon("bot", &look).into_any_element(),
    };
    let face = surface(&held, stands, says, ends, window, cx)
        .child(mark)
        .child(title(agent.name.clone()))
        .child(end)
        .on_click(move |_, _, cx| {
            actions::open(&of_chat, cx);
            panels::open(&of_chat, beside.clone(), cx);
        });
    ringed(face, &held, look.radius_sm).into_any_element()
}

/// A chat another's agent started, under that chat's row.
pub(in crate::sidebar) fn started_chat(
    id: &SharedString,
    held: Held,
    of: &Drawing,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let Some(row) = workspace.row(id).cloned() else {
        return div().into_any_element();
    };
    let look = cx.look();
    let now = model.clock.read(cx).now();
    let reply = row.running();
    let asking = reply.is_some_and(Message::awaits_answer);
    let limited = reply.is_none() && limits::at_limit(&row, now);
    let for_starter = started::ends_for_starter(&row, |id| workspace.row(id));
    let unread = watch(cx).read(cx).is_unread(id);
    let finished = reply.is_none() && !limited && unread && !for_starter;
    let mut notes: Vec<String> = Vec::new();
    notes.extend(asking.then(|| "Waiting for you".to_owned()));
    if limited {
        notes.extend(limits::notes(&row, now));
    }
    notes.extend(finished.then(|| "New reply".to_owned()));
    let hint = [vec![row.title.to_string()], notes.clone()].concat();
    let notes = notes.iter().map(|note| note.to_lowercase());
    let name: Vec<String> = [row.title.to_string()].into_iter().chain(notes).collect();
    let used = used(&row, &row, cx);
    let element = held.id.clone();
    let end = if limited {
        Some(limited_mark(&row, cx))
    } else if asking {
        Some(question(&element, cx))
    } else {
        reply.map(|reply| running_time(began(reply), false, cx))
    };
    let archivable = !row.archived && reply.is_none();
    let away = part(&element, "archive");
    let (over_away, on_away) = Tail::touched(&away, window, cx);
    let shows = held.hovered() || over_away || on_away || shows_focus(&held.focus, window);
    let right = if archivable && shows {
        px(8.) + look.control_px(24.)
    } else {
        px(10.)
    };
    let stands = Stands {
        current: is_open(&row, cx),
        quiet: reply.is_none(),
        under: true,
    };
    let says = Says {
        hint: hint.join(" · "),
        name: Some(name.join(", ")),
        about: Some(used.label.clone()),
    };
    let ends = (under_left(&look), right);
    let opened = id.clone();
    let face = surface(&held, stands, says, ends, window, cx)
        .child(uses_mark(&element, &used, true, cx))
        .child(title(row.title.clone()))
        .children(end)
        .when(finished, |face| face.child(unread_dot(&look)));
    let face = presses(face, &held.focus, Of::Started(id.clone()), of)
        .on_click(move |_, _, cx| actions::open(&opened, cx));
    let tail = Tail {
        id: away,
        icon: "archive",
        icon_size: 14.,
        turned: 0.,
        name: format!("Move {} to history", row.title),
        hint: "Move to history".into(),
        right: px(3.),
        shows,
        expanded: None,
    };
    let id = id.clone();
    let tail = archivable.then(|| {
        tail.draw(
            move |_, cx| {
                actions::archive(&id, cx);
            },
            window,
            cx,
        )
    });
    div()
        .relative()
        .size_full()
        .child(ringed(face, &held, look.radius_sm))
        .children(tail)
        .into_any_element()
}

/// Those in History, beside the ones in use, which show once the reader asks.
pub(in crate::sidebar) fn earlier(
    host: &SharedString,
    count: usize,
    held: Held,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let text = SharedString::from(format!("{count} in History"));
    let stands = Stands {
        quiet: true,
        under: true,
        ..Stands::default()
    };
    let says = Says {
        name: Some(text.to_string()),
        ..Says::default()
    };
    let key = SharedString::from(format!("chat:{host}"));
    let ends = (under_left(&look), px(10.));
    let face = surface(&held, stands, says, ends, window, cx)
        .child(under_icon("rotate-ccw-clock", &look))
        .child(title(text))
        .on_click(move |_, _, cx| {
            let lists = crate::sidebar::state::lists(cx);
            lists.update(cx, |lists, cx| lists.show_earlier(&key, cx));
        });
    ringed(face, &held, look.radius_sm).into_any_element()
}

/// A chat of a workflow's run, under the row it works for.
pub(in crate::sidebar) fn worker(
    id: &SharedString,
    held: Held,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(row) = cx.model().workspace.read(cx).row(id).cloned() else {
        return div().into_any_element();
    };
    let look = cx.look();
    let reply = row.running();
    let asking = reply.is_some_and(Message::awaits_answer);
    let used = used(&row, &row, cx);
    let element = held.id.clone();
    let end = if asking {
        Some(question(&element, cx))
    } else {
        reply.map(|reply| running_time(began(reply), false, cx))
    };
    let says = Says {
        hint: match asking {
            true => format!("{} · Waiting for you", row.title),
            false => row.title.to_string(),
        },
        name: Some(match asking {
            true => format!("{}, waiting for you", row.title),
            false => row.title.to_string(),
        }),
        about: Some(used.label.clone()),
    };
    let stands = Stands {
        current: is_open(&row, cx),
        quiet: reply.is_none(),
        under: true,
    };
    let ends = (under_left(&look), px(10.));
    let opened = id.clone();
    let face = surface(&held, stands, says, ends, window, cx)
        .child(uses_mark(&element, &used, true, cx))
        .child(title(row.title.clone()))
        .children(end)
        // It opens from its graph, and the sidebar stays where it is.
        .on_click(move |_, _, cx| actions::open_in_place(&opened, cx));
    ringed(face, &held, look.radius_sm).into_any_element()
}

/// A run whose chats have not started, under the chat whose agent started it.
pub(in crate::sidebar) fn waiting_run(
    run: &workflows::Listed,
    held: Held,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let state = run_state(run);
    let says = Says {
        hint: format!("{} · {state}", run.title),
        name: Some(format!("{}, {}", run.title, state.to_lowercase())),
        about: None,
    };
    let stands = Stands {
        current: workflows::shows(&run.id, cx),
        quiet: false,
        under: true,
    };
    let glyph = if run.dynamic { "target" } else { "workflow" };
    let element = held.id.clone();
    let end = run_end(&element, run, cx);
    let ends = (under_left(&look), px(10.));
    let opened = run.id.clone();
    let face = surface(&held, stands, says, ends, window, cx)
        .child(under_icon(glyph, &look))
        .child(title(run.title.clone()))
        .child(end)
        .on_click(move |_, _, cx| open_run(&opened, cx));
    ringed(face, &held, look.radius_sm).into_any_element()
}
