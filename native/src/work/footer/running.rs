//! What a reply left running, or waits for: its background work (BackgroundWork.svelte) and its
//! sub-agents (RunningSubagents.svelte), with those of the replies it took over.
use super::{Shows, small};
use crate::{
    chat::Of,
    format,
    look::HasLook,
    model::{HasModel, Status, Tool, background::RunKind},
    motion::fading,
    panels::{self, Beside},
    ui::{Held, Hinted, TextStyles, Touchable, icon, ringed, spinner, spoken_item},
    work::{
        action::{self, Action, Beside as Around},
        kept,
        lane::Lane,
        marks::code_drop,
        outcome,
        rows::MEASURED,
        subagents::{Running, is_carried, running, taken_over},
        timeline::tool_at,
    },
};
use gpui_kit::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, Role, SharedString, Styled, Window,
    base, div, prelude::*, px,
};
use std::{collections::HashSet, rc::Rc};

/// Work that goes on in the background.
#[derive(Clone, Debug, PartialEq)]
pub struct Aside {
    pub id: SharedString,
    pub kind: RunKind,
    pub label: SharedString,
    /// How long it had run when that was measured, and when that was, unless its reply still tells.
    elapsed: Option<i64>,
    since: Option<i64>,
}

impl Aside {
    /// How long it has run by `now`, where that was measured.
    pub fn ran(&self, now: i64) -> Option<i64> {
        let past = self.since.map_or(0, |since| (now - since).max(0));
        self.elapsed.map(|elapsed| elapsed + past)
    }

    /// A call's, by what it told of itself: its command stays out of sight.
    fn of(tool: &Tool) -> Self {
        let monitor = tool.operation.as_deref() == Some("monitor");
        let (kind, named) = match monitor {
            true => (RunKind::Monitor, "Monitor"),
            false => (RunKind::Command, "Background command"),
        };
        let detail = tool.detail.clone().filter(|detail| !detail.is_empty());
        Self {
            id: tool.id.clone(),
            kind,
            label: detail.unwrap_or(named.into()),
            elapsed: tool.elapsed_ms.map(|elapsed| elapsed as i64),
            since: None,
        }
    }
}

/// The message `id` of the same chat.
fn other(of: &Of, id: &SharedString) -> Of {
    Of {
        message: id.clone(),
        ..of.clone()
    }
}

/// The replies that this one, while it runs, took over: the nearest first.
fn earlier(of: &Of, cx: &App) -> Vec<Of> {
    let chain = taken_over(&of.chat.read(cx).messages, &of.message);
    chain.iter().map(|reply| other(of, &reply.id)).collect()
}

/// The background work a reply started that still runs, then what its computer still runs for it,
/// and for a running reply what those it took over left running (`messageBackgroundWork`). The chat's
/// latest reply lists all that computer runs for the chat, where the chat ends; one that a running
/// reply took over lists none of it meanwhile.
pub fn asides(of: &Of, cx: &mut App) -> Vec<Aside> {
    let (latest, run, runs) = {
        let messages = &of.chat.read(cx).messages;
        if is_carried(messages, &of.message) {
            return Vec::new();
        }
        let mut replies = messages.iter().rev().filter(|message| message.is_reply());
        let latest = replies.next().is_some_and(|reply| reply.id == of.message);
        let Some(message) = of.read(cx) else {
            return Vec::new();
        };
        (latest, message.run_id.clone(), message.is_running())
    };
    let mut found: Vec<Aside> = Vec::new();
    let mut listed: HashSet<SharedString> = HashSet::new();
    if runs {
        let own = calls(of, cx).into_iter().map(|tool| Aside::of(&tool));
        found.extend(own);
        listed.extend(found.iter().map(|aside| aside.id.clone()));
    }
    let hosted = |run: Option<&SharedString>, listed: &mut HashSet<SharedString>, cx: &App| {
        let background = cx.model().background.read(cx);
        let host = background.of(&of.chat_id);
        let runs = host.into_iter().flat_map(|host| {
            let at = host.at;
            host.runs.iter().map(move |run| (run, at))
        });
        let runs = runs.filter(|(of, _)| run.is_none_or(|run| of.run_id == *run));
        let runs = runs.filter(|(run, _)| listed.insert(run.id.clone()));
        let asides = runs.map(|(run, at)| Aside {
            id: run.id.clone(),
            kind: run.kind,
            label: run.label.clone(),
            elapsed: Some(run.elapsed_ms),
            since: Some(at),
        });
        asides.collect::<Vec<_>>()
    };
    if let Some(run) = &run
        && latest
    {
        found.extend(hosted(Some(run), &mut listed, cx));
    }
    if latest {
        found.extend(hosted(None, &mut listed, cx));
    }
    for earlier in earlier(of, cx) {
        let told = earlier
            .read(cx)
            .map(|reply| (reply.run_id.clone(), reply.created_at.clone()));
        let Some((run, created)) = told else { continue };
        if let Some(run) = &run {
            found.extend(hosted(Some(run), &mut listed, cx));
        }
        // No reply tells their time any more: each counts from when it began.
        let began = format::parse(&created);
        for tool in calls(&earlier, cx) {
            if !listed.insert(tool.id.clone()) {
                continue;
            }
            let since = began
                .zip(tool.start_ms)
                .map(|(began, start)| began + start as i64);
            found.push(Aside {
                elapsed: since.map(|_| 0),
                since,
                ..Aside::of(&tool)
            });
        }
    }
    found
}

/// The calls of a reply whose work still goes on in the background.
fn calls(of: &Of, cx: &mut App) -> Vec<Tool> {
    let Some(work) = kept::work(of, cx) else {
        return Vec::new();
    };
    let work = work.borrow();
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    let calls = work.background.iter();
    calls
        .filter_map(|at| tool_at(message, *at).cloned())
        .collect()
}

/// The sub-agents a running reply still runs, then those that replies it took over started and it
/// waits for.
pub fn agents(of: &Of, cx: &mut App) -> Vec<Running> {
    if !of.read(cx).is_some_and(|message| message.is_running()) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for reply in [of.clone()].into_iter().chain(earlier(of, cx)) {
        let Some(work) = kept::work(&reply, cx) else {
            continue;
        };
        let Some(message) = reply.read(cx) else {
            continue;
        };
        let inherited = (reply.message != of.message).then(|| reply.message.clone());
        let agents = running(message, &work.borrow().timeline).into_iter();
        found.extend(agents.map(|agent| Running {
            message: inherited.clone(),
            ..agent
        }));
    }
    found
}

/// The list of what runs in the background, each with how long.
pub fn asides_panel(shows: &Rc<Shows>, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let asides = asides(&shows.of, cx);
    let ticks = asides.iter().any(|aside| aside.since.is_some());
    let now = if ticks { cx.clock() } else { 0 };
    let rows: Vec<AnyElement> = asides
        .into_iter()
        .map(|aside| {
            let past = aside.since.map_or(0, |since| (now - since).max(0));
            let time = aside.elapsed.map(|elapsed| format::elapsed(elapsed + past));
            let kind = match aside.kind {
                RunKind::Command => "Command",
                RunKind::Monitor => "Monitor",
            };
            let mut says = format!("{}, {kind}", aside.label);
            if let Some(time) = &time {
                says.push_str(&format!(", {time}"));
            }
            spoken_item(aside.id.clone(), says)
                .flex()
                .items_center()
                .gap(px(9.))
                .min_w(px(0.))
                .hint(aside.label.clone())
                .child(spinner(14., look.accent_strong, cx))
                .child(div().flex_1().one_line().child(aside.label))
                .child(small(&look).child(kind).children(time.map(|time| {
                    let time = div().id("elapsed").hint(MEASURED).child(time);
                    small(&look).child("·").child(time)
                })))
                .into_any_element()
        })
        .collect();
    if rows.is_empty() {
        return div().into_any_element();
    }
    let list = div()
        .id("runs")
        .role(Role::List)
        .aria_label("Running in the background")
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(14.))
        .py(px(10.))
        .children(rows);
    let name = shows.of.key("footer/background-panel");
    super::panel(name, "Background work", list, &look)
}

/// The list of the sub-agents at work, each of which opens its conversation beside the chat.
pub fn agents_panel(shows: &Rc<Shows>, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let agents = agents(&shows.of, cx);
    let rows: Vec<AnyElement> = agents
        .iter()
        .map(|agent| row(shows, agent, window, cx))
        .collect();
    if rows.is_empty() {
        return div().into_any_element();
    }
    let list = div().px(px(14.)).py(px(10.)).child(
        div()
            .id("agents")
            .role(Role::List)
            .aria_label("Running sub-agents")
            .flex()
            .flex_col()
            .gap(px(2.))
            .mx(px(-8.))
            .children(rows),
    );
    let name = shows.of.key("footer/subagents-panel");
    super::panel(name, "Sub-agents", list, &look)
}

/// What a sub-agent does now, by its latest call.
fn does_now(lane: &Lane, agent: &Running, cx: &App) -> Option<Action> {
    let holder = match &agent.message {
        Some(id) => other(&lane.of, id),
        None => lane.of.clone(),
    };
    let tool = tool_at(holder.read(cx)?, agent.latest?)?;
    let folder = lane.folder(cx);
    let around = Around {
        folder: folder.as_deref(),
        ..Around::default()
    };
    let outcome = outcome::of_tool(tool, Status::Running);
    Some(action::action(tool, outcome, &around))
}

fn row(shows: &Rc<Shows>, agent: &Running, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let of = &shows.of;
    let beside = Beside::Subagent {
        message: agent.message.clone().unwrap_or(of.message.clone()),
        agent: agent.id.clone(),
    };
    let shown = panels::is_open(&of.chat_id, &beside, cx);
    let doing = does_now(&shows.lane, agent, cx);
    let holder = agent.message.clone().unwrap_or_default();
    let id = of.key(format_args!("footer/agent:{holder}:{}", agent.id));
    let held = Held::new(id, None, true, window, cx);
    let ground = match (shown, held.hovered()) {
        (true, _) => look.selected,
        (false, true) => look.hover,
        _ => gpui_kit::transparent_black(),
    };
    let ground = fading(&held.id, "background", ground, window, cx);
    let calls = match agent.calls {
        1 => "1 call".to_owned(),
        calls => format!("{calls} calls"),
    };
    let mut says = agent.name.to_string();
    if let Some(doing) = &doing {
        says.push_str(&format!(", {}", doing.verb));
        if let Some(target) = &doing.target {
            says.push_str(&format!(" {target}"));
        }
    }
    if agent.background {
        says.push_str(", In background");
    }
    says.push_str(&format!(", {calls}"));
    let quiet = look.text_muted;
    let drop = look.baseline(look.text_sm) - look.baseline(look.text_xs);
    let doing = doing.map(|doing| {
        div()
            .id("doing")
            .flex()
            .flex_1()
            .flex_basis(look.text_px(360.) - px(360.))
            .items_start()
            .gap(px(5.))
            .min_w(px(0.))
            .mt(drop)
            .overflow_hidden()
            .sized(look.text_xs, &look)
            .text_color(quiet)
            .when_some(doing.hint.clone(), |this, hint| this.hint(hint))
            .child(div().flex_none().child(doing.verb.clone()))
            .children(doing.target.clone().map(|target| {
                div()
                    .text_color(look.text_secondary)
                    .when(doing.code, |this| {
                        this.font(look.code.font(FontWeight(400.)))
                            .line_height(look.code.line(look.text_xs, look.scale))
                            .mt(code_drop(look.text_xs, look.text_xs, &look))
                    })
                    .one_line()
                    .child(target)
            }))
    });
    let chat = of.chat_id.clone();
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(says)
        .aria_selected(shown)
        .relative()
        .block()
        .w_full()
        .rounded(look.radius_md)
        .bg(ground)
        .text_color(look.text_secondary)
        .cursor_pointer()
        .hint("Open this sub-agent’s conversation beside the chat")
        .on_click(move |_, _, cx| panels::open(&chat, beside.clone(), cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(9.))
                .px(px(8.))
                .py(px(6.))
                .sized(look.text_sm, &look)
                .child(spinner(14., look.accent_strong, cx))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .flex_1()
                        .items_start()
                        .gap_x(px(8.))
                        .min_w(px(0.))
                        .whitespace_nowrap()
                        .child(
                            div()
                                .flex_none()
                                .max_w(gpui_kit::relative(0.6))
                                .one_line()
                                .weight(500.)
                                .text_color(look.text)
                                .child(agent.name.clone()),
                        )
                        .children(doing),
                )
                .child(
                    small(&look)
                        .children(
                            agent
                                .background
                                .then(|| small(&look).child("In background").child("·")),
                        )
                        .child(calls),
                )
                .child(icon("panel-right-open", 13.).color(look.text_faint)),
        );
    ringed(button, &held, look.radius_md).into_any_element()
}
