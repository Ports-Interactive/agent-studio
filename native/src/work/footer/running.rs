//! What a reply left running, or waits for: its background work and its sub-agents, with those of the
//! replies it took over.
use crate::{
    chat::Of,
    format,
    model::{HasModel, Status, Tool, background::RunKind},
    work::{
        kept,
        lane::Lane,
        subagents::{Running, is_carried, running, taken_over},
        timeline::tool_at,
    },
};
use gpui_kit::{App, SharedString};
use std::collections::HashSet;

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
