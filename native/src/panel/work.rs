//! The work of the chat: its small instruments, its pull requests, what it does now, the plan of its
//! reply, all it has started, what runs in the background, and what it wrote to other chats.
use super::{Of, Pulls, changes, crew, pull, show_context, show_limits, show_time, time};
use crate::{
    chat::open_chat,
    context, format,
    kit::{Child, El, el, ib_of, icon, state_dot, time as took},
    look::{
        HasLook,
        arranged::{Tab, Tile},
    },
    model::{HasModel, Message, Status, StepStatus, background::RunKind},
    panels, sidebar,
    usage::panel::{Shown, context_tile, limits_tile},
    work::{self, plan},
};
use gpui_kit::{App, SharedString, Window};
use std::rc::Rc;

/// How many pull requests show here, and how many of the last messages with other chats.
const PULLS: usize = 3;
const MAIL: usize = 4;

pub fn tile_name(tile: Tile) -> &'static str {
    match tile {
        Tile::Context => "Context",
        Tile::Limits => "Limits",
        Tile::Time => "Time and cost",
        Tile::Changes => "Changes",
    }
}

/// The instruments, each of which opens what it sums up.
fn tiles(of: &Of, cx: &mut App) -> Option<El> {
    let own = cx.own().tiles.clone();
    if own.is_empty() {
        return None;
    }
    let reads = |tile: &Tile| matches!(tile, Tile::Context | Tile::Limits);
    let shown = own.iter().any(reads).then(|| Shown::now(cx)).flatten();
    let mut all: Vec<El> = Vec::new();
    for tile in &own {
        let holds = match tile {
            Tile::Context => shown.as_ref().map(context_tile).unwrap_or_default(),
            Tile::Limits => shown.as_ref().map(limits_tile).unwrap_or_default(),
            Tile::Time => time::tile(of, cx),
            Tile::Changes => changes::tile(of, cx),
        };
        let warns = context::warning(cx).filter(|_| *tile == Tile::Context);
        let (tile, id) = (*tile, of.id.clone());
        let button = el("button")
            .key(SharedString::from(format!("tile/{}", tile.word())))
            .title(tile_name(tile))
            .children(holds)
            .children(warns.map(state_dot))
            .press(move |_, _, cx| match tile {
                Tile::Context => show_context(&id, cx),
                Tile::Limits => show_limits(&id, cx),
                Tile::Time => show_time(&id, None, cx),
                Tile::Changes => panels::show(&id, Tab::Changes, None, cx),
            });
        all.push(button);
    }
    let tiles = el("div.tiles3").style(format!("--n:{}", own.len()));
    Some(tiles.children(all))
}

/// What stopped the chat, which waits for its user or for its limit since.
fn stopped_line(of: &Of, cx: &mut App) -> Option<El> {
    let reply = of.chat.read(cx).messages.last()?;
    let reply = Some(reply).filter(|reply| reply.is_reply() && reply.status == Status::Error)?;
    let ran = reply.duration_ms;
    let error = reply.error.as_deref().and_then(work::first_line);
    let light = sidebar::light_alone(&of.id, cx);
    let (says, light) = match light.waits() {
        true => (light.brief.clone(), light.draw()),
        // Its own would be gone once it is read.
        false => (error?, Some(el("i.light.needs.bad").child("!"))),
    };
    let line = el("div.now-line")
        .key("now-line")
        .children(light)
        .child(el("span.name").child(el("span").child(says)))
        .children(ran.map(|ran| el("time").child(took(ran / 1000.))));
    Some(line)
}

/// What the chat does now.
fn now_line(of: &Of, cx: &mut App) -> Option<El> {
    if of.chat.read(cx).running().is_none() {
        return stopped_line(of, cx);
    }
    let running = of.chat.read(cx).running()?;
    let (began, now) = (format::parse(&running.created_at), work::does(running));
    let light = sidebar::light_alone(&of.id, cx);
    let does = if light.waits() {
        light.brief.clone()
    } else {
        now
    };
    let since = began.map(|began| (cx.clock() - began).max(0));
    let light = light.draw().unwrap_or_else(|| el("i.light.work"));
    let line = el("div.now-line")
        .key("now-line")
        .child(light)
        .child(el("span.name").child(el("span").child(does)))
        .children(since.map(|since| el("time").child(took(since as f64 / 1000.))));
    Some(line)
}

/// The plan of a reply: what its agent wrote of it, and its steps with how each came out, or how it stands while
/// the plan is `live`.
fn plan_of(reply: &Message, live: bool) -> Option<Vec<Child>> {
    let steps = plan::steps(reply).filter(|steps| !steps.is_empty())?;
    let said = reply.plan.as_ref().filter(|_| reply.workflow.is_none());
    let said = said.and_then(|plan| plan.explanation.clone());
    let said = said.filter(|said| !said.trim().is_empty());
    let stands = if live { Status::Running } else { reply.status };
    let rows = steps.iter().map(|step| {
        let class = match step.status {
            StepStatus::Complete => "done",
            StepStatus::Running if live => "now",
            _ => "",
        };
        let name = step
            .active
            .clone()
            .filter(|_| class == "now" && step.title.is_empty());
        let came = match step.status {
            StepStatus::Error => "Failed",
            status => plan::step_label(status, stands),
        };
        // One that is done, or still to come, shows that by its mark.
        let tells = step.status == StepStatus::Error || !live && class.is_empty();
        el("li")
            .class_if(!class.is_empty(), class)
            .role("listitem")
            .says(format!("{}, {came}", step.title))
            .child(el("i"))
            .child(name.unwrap_or(step.title.clone()))
            .children(tells.then(|| el("small").child(came)))
    });
    let rows = el("ul.steps").children(rows.collect::<Vec<_>>());
    let said = said.map(|said| Child::from(el("p.said").child(said)));
    Some(said.into_iter().chain([rows.into()]).collect())
}

/// The plan its agent goes through with its last reply, and until that makes one of its own the plan before it,
/// which is over.
fn last_plan(of: &Of, cx: &mut App) -> Option<Vec<Child>> {
    // The reply that made it may have ended: its agent goes on with it while the chat works or waits.
    let amid = sidebar::light_alone(&of.id, cx).plan.is_some();
    let chat = of.chat.read(cx);
    let replies = chat.messages.iter().rev();
    let mut replies = replies.filter(|message| message.is_reply());
    match chat.planned(&replies.next()?.id) {
        Some(reply) => plan_of(reply, amid || reply.is_running()),
        None => plan_of(chat.planned(&replies.next()?.id)?, false),
    }
}

/// The plan of the reply `id`, and what it is called.
pub fn plan(of: &Of, id: &str, cx: &App) -> Option<(SharedString, Vec<Child>)> {
    let messages = &of.chat.read(cx).messages;
    let at = messages.iter().position(|message| message.id == id)?;
    let name = plan::progress(&messages[at])?.title;
    let asked = time::asked(messages, at).map(|asked| el("small").child(asked).into());
    let plan = plan_of(&messages[at], messages[at].is_running())?;
    Some((name, asked.into_iter().chain(plan).collect()))
}

/// What runs in the background: commands and monitors its replies left running.
fn background(of: &Of, cx: &mut App) -> Vec<Child> {
    let latest = {
        let messages = of.chat.read(cx).messages.iter().rev();
        let mut replies = messages.filter(|message| message.is_reply());
        replies.next().map(|reply| reply.id.clone())
    };
    let Some(latest) = latest else {
        return Vec::new();
    };
    let asides = work::asides(&of.message(&latest), cx);
    if asides.is_empty() {
        return Vec::new();
    }
    let now = cx.clock();
    let ends = work::can_end(&of.id, cx);
    let mut all: Vec<Child> = vec![el("h4").child("In the background").into()];
    all.extend(asides.into_iter().map(|aside| {
        let name = match aside.kind {
            RunKind::Command => "terminal",
            RunKind::Monitor => "eye",
        };
        let ran = aside
            .ran(now)
            .map(|ran| el("time").child(took(ran as f64 / 1000.)));
        let stop = ends.then(|| {
            let (chat, id) = (of.id.clone(), aside.id.clone());
            ib_of("circle-stop", 14., "Stop it")
                .key(SharedString::from(format!("aside/{}/stop", aside.id)))
                .press(move |_, _, cx| work::end(&chat, &id, cx))
        });
        let row = el("div.line")
            .key(SharedString::from(format!("aside/{}", aside.id)))
            .title(aside.label.clone())
            .child(icon(name, 16.))
            .child(el("span.name").child(el("code").child(aside.label.clone())))
            .children(ran)
            .children(stop);
        Child::from(row)
    }));
    all
}

/// A message between this chat and another.
struct Mail {
    id: SharedString,
    out: bool,
    chat: Option<SharedString>,
    name: SharedString,
    text: SharedString,
    at: Option<format::Millis>,
}

fn mail(of: &Of, cx: &App) -> Vec<Mail> {
    let workspace = cx.model().workspace.read(cx);
    let mut all = Vec::new();
    for message in of.chat.read(cx).messages.iter().rev() {
        if all.len() >= MAIL {
            break;
        }
        let at = format::parse(&message.created_at);
        if let Some(from) = &message.from_chat {
            let row = from.chat_id.as_ref().and_then(|id| workspace.row(id));
            all.push(Mail {
                id: message.id.clone(),
                out: false,
                chat: row.map(|row| row.id.clone()),
                name: row.map_or(from.name.clone(), |row| row.title.clone()),
                text: message.text().into(),
                at,
            });
        }
        let sent = message
            .tools()
            .filter(|tool| tool.operation.as_deref() == Some("sendMessage"));
        let mut own: Vec<Mail> = Vec::new();
        for tool in sent {
            let Some(to) = tool.detail.clone() else {
                continue;
            };
            let text = tool.facts.iter().find(|fact| fact.label == "Message");
            let Some(text) = text.map(|fact| fact.value.clone()) else {
                continue;
            };
            let row = crate::chat::addressed(&to, workspace);
            own.push(Mail {
                id: tool.id.clone(),
                out: true,
                chat: row.map(|row| row.id.clone()),
                name: row.map_or(to, |row| row.title.clone()),
                text,
                at: at
                    .zip(tool.start_ms)
                    .map(|(at, start)| at + start as format::Millis)
                    .or(at),
            });
        }
        all.extend(own.into_iter().rev());
    }
    all.truncate(MAIL);
    all
}

fn mails(of: &Of, cx: &App) -> Vec<Child> {
    let (mail, now) = (mail(of, cx), cx.now());
    if mail.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<Child> = vec![el("h4").child("Messages with other chats").into()];
    all.extend(mail.into_iter().map(|own| {
        let text = own.text.replace(['`', '*'], "");
        let first = text
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default();
        let name = el("span.name")
            .child(el("span").child(own.name.clone()))
            .child(el("small").child(first.to_owned()));
        let row = el("button.line")
            .key(SharedString::from(format!("mail/{}", own.id)))
            .disabled(own.chat.is_none())
            .child(icon(if own.out { "arrow-up-right" } else { "mail" }, 15.))
            .child(name)
            .children(own.at.map(|at| el("time").child(super::when(at, now))))
            .press(move |_, _, cx| {
                if let Some(chat) = &own.chat {
                    open_chat(chat.clone(), cx);
                }
            });
        Child::from(row)
    }));
    all
}

pub fn draw(of: &Of, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let mut all: Vec<Child> = Vec::new();
    all.extend(tiles(of, cx).map(Child::from));
    let tiles = all.len();
    let pulls: Vec<Rc<super::Pull>> = Pulls::of(cx).read(cx).of_chat(&of.id).to_vec();
    if !pulls.is_empty() {
        let now = cx.now();
        let minis = pulls.iter().take(PULLS).map(|own| pull::mini(of, own, now));
        all.push(
            el("div.pr-minis")
                .children(minis.collect::<Vec<_>>())
                .into(),
        );
    }
    all.extend(now_line(of, cx).map(Child::from));
    if let Some(plan) = last_plan(of, cx) {
        all.push(el("h4").child("Plan").into());
        all.extend(plan);
    }
    let started = crew::started(&of.id, Some(of.chat.read(cx)), cx);
    all.extend(crew::list(&of.side, &of.id, started, window, cx));
    all.extend(background(of, cx));
    all.extend(mails(of, cx));
    if all.len() == tiles {
        all.push(el("p.none").child("Nothing runs here.").into());
    }
    all
}
