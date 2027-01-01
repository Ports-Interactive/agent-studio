//! The work of the chat: its small instruments, its pull requests, what it does now, the plan of its
//! reply, all it has started, what runs in the background, and what it and other chats wrote to each other.
use super::{Of, Pulls, changes, crew, pull, show_context, show_limits, show_time, time};
use crate::{
    chat::{addressed, begins_with, open_chat, told_from, writer},
    context, format,
    kit::{self, Child, El, apart, el, ib_of, icon, state_dot, time as took},
    look::{
        HasLook,
        arranged::{Tab, Tile},
    },
    model::{
        ActivityStatus, HasModel, Message, Row, Status, StepStatus, Tool, Workspace,
        background::RunKind,
    },
    panels, sidebar,
    usage::panel::{Shown, context_tile, limits_tile, limits_told},
    work::{
        self, plan,
        visual::{Mark, fact},
    },
};
use gpui_kit::{App, SharedString, Window};
use std::{cell::OnceCell, cmp::Reverse, collections::HashSet, rc::Rc};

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
        let told = shown.as_ref().filter(|_| *tile == Tile::Limits);
        let told = told.map(limits_told).filter(|told| !told.is_empty());
        let (tile, id) = (*tile, of.id.clone());
        let button = el("button")
            .key(SharedString::from(format!("tile/{}", tile.word())))
            .title(told.map_or(tile_name(tile).into(), SharedString::from))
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
            .child(el("span").child(name.unwrap_or(step.title.clone())))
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
            let key = SharedString::from(format!("aside/{}/stop", aside.id));
            let own = ib_of("circle-stop", 14., "Stop it").key(key);
            kit::asks(own, format!("stop/{chat}/{id}"), cx, move |_, cx| {
                work::end(&chat, &id, cx)
            })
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
    /// The other chat, where the window has it.
    chat: Option<SharedString>,
    name: SharedString,
    /// Its words, or what its agent summed them up as.
    text: SharedString,
    at: Option<format::Millis>,
}

/// The other chat of a message by what its record calls that: as the core names chats, or as its agent did the one
/// it wrote to with `chat_message`. None for what is no chat, as Agent Studio itself.
fn other<'a>(
    with: &SharedString,
    out: bool,
    workspace: &'a Workspace,
) -> Option<(Option<&'a Row>, SharedString)> {
    if let Some((id, name)) = told_from(with) {
        let row = id.and_then(|id| begins_with(id, workspace));
        return Some((row, name.to_owned().into()));
    }
    out.then(|| (addressed(with, workspace), with.clone()))
}

/// The session a call of Claude Code's own SendMessage wrote to up to 2.0.3, when its record kept no words, nor whose
/// session that is. None where it wrote to an agent of the chat's own, or was one's.
fn session_of(call: &Tool, is_agent: &dyn Fn(&str) -> bool) -> Option<SharedString> {
    let its_own = call.parent_id.as_ref().is_some_and(|by| !by.is_empty());
    let to = fact(call, "Recipient").filter(|_| !its_own)?;
    if to.starts_with("uds:") {
        return Some("Another Claude session".into());
    }
    // Claude Code calls a session by its folder and two digits.
    let (_, digits) = to.rsplit_once('-')?;
    let is_session = digits.len() == 2 && digits.bytes().all(|own| own.is_ascii_hexdigit());
    (is_session && !is_agent(to)).then(|| to.clone())
}

impl Mail {
    /// The message the call `tool` of `reply` sent, or stands for where one came while that ran. What Agent
    /// Studio told its agent is from no chat, and what was refused went nowhere. `is_agent` tells the names of the
    /// chat's sub-agents.
    fn of(
        reply: &Message,
        tool: &Tool,
        is_agent: &dyn Fn(&str) -> bool,
        workspace: &Workspace,
    ) -> Option<Self> {
        let out = match tool.operation.as_deref()? {
            "sendMessage" if tool.status == ActivityStatus::Complete => true,
            "receivedMessage" => false,
            _ => return None,
        };
        let says = fact(tool, "Summary").or_else(|| fact(tool, "Message"));
        let ((row, name), text) = match says {
            Some(says) => (other(tool.detail.as_ref()?, out, workspace)?, says.clone()),
            None => {
                let summary = tool.detail.clone().unwrap_or_default();
                ((None, session_of(tool, is_agent)?), summary)
            }
        };
        // What came is numbered anew each time the app starts.
        let id = format!("{}/{}", reply.id, tool.id);
        Some(Self::with(row, name, id.into(), out, text))
    }

    /// One with the chat of `row`, or with one that was called `name`.
    fn with(
        row: Option<&Row>,
        name: SharedString,
        id: SharedString,
        out: bool,
        text: SharedString,
    ) -> Self {
        Self {
            id,
            out,
            chat: row.map(|row| row.id.clone()),
            name: row.map_or(name, |row| row.title.clone()),
            text,
            at: None,
        }
    }
}

/// When the call before `tool` was done, in milliseconds into the reply.
fn done_before(message: &Message, tool: &Tool) -> Option<u64> {
    let mut before = message.tools().rev().skip_while(|own| own.id != tool.id);
    before.find_map(|own| {
        let took = own.elapsed_ms.filter(|_| own.background != Some(true));
        Some(own.start_ms? + took.unwrap_or(0))
    })
}

/// The last messages between this chat and others, the newest first.
fn mail(of: &Of, cx: &App) -> Vec<Mail> {
    let workspace = cx.model().workspace.read(cx);
    let row = workspace.row(&of.id);
    let starter = row.and_then(|row| Some(row.started_by.as_ref()?.chat_id.as_ref()));
    let chat = of.chat.read(cx);
    let agents = OnceCell::new();
    let is_agent = |name: &str| {
        let all = agents.get_or_init(|| {
            let calls = chat.messages.iter().flat_map(Message::tools);
            let agents = calls.flat_map(|call| &call.agents);
            agents
                .map(|own| own.name.as_ref())
                .collect::<HashSet<&str>>()
        });
        all.contains(name)
    };
    let mut all: Vec<Mail> = Vec::new();
    for message in chat.messages.iter().rev() {
        let began = format::parse(&message.created_at);
        // One that had it answer.
        if let Some((from, name)) = writer(message, starter) {
            let row = from.and_then(|id| workspace.row(&id));
            let text = message.text().into();
            all.push(Mail {
                at: began,
                ..Mail::with(row, name, message.id.clone(), false, text)
            });
        }
        // When the call after began.
        let mut next = None;
        for tool in message.tools().rev() {
            if all.len() == MAIL {
                break;
            }
            if let Some(own) = Mail::of(message, tool, &is_agent, workspace) {
                // One went as its call was done, which may have waited for those before it.
                let done = tool.start_ms.map(|at| at + tool.elapsed_ms.unwrap_or(0));
                // Up to 2.0.3 nothing was kept of when one came. Its agent went on once it had read it.
                let into = done.or(next).or_else(|| done_before(message, tool));
                let at = began.zip(into);
                let at = at.map(|(began, into)| began + into as format::Millis);
                all.push(Mail { at, ..own });
            }
            next = tool.start_ms.or(next);
        }
        if all.len() == MAIL {
            break;
        }
    }
    all.sort_by_key(|own| Reverse(own.at));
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
        let says = (!first.is_empty()).then(|| el("small").child(first.to_owned()));
        let name = el("span.name")
            .child(el("span").child(own.name.clone()))
            .children(says);
        let (mark, way) = match own.out {
            true => (Mark::Message, "Sent"),
            false => (Mark::Received, "Received"),
        };
        // Which chat that is may change though nothing else here does, as others come to have its name.
        let row = el("button.line")
            .key(SharedString::from(format!("mail/{}", own.id)))
            .leads(&own.chat)
            .title(way)
            .disabled(own.chat.is_none())
            .child(icon(mark.icon(), 15.))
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

/// Each of these is a part of its own: something in one of them changes with every second that a reply runs, and with
/// whatever any chat does.
pub fn draw(of: &Of, window: &mut Window, cx: &mut App) -> Vec<Child> {
    apart("panel/part", &of.id, all(of, window, cx), window)
}

fn all(of: &Of, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let mut all: Vec<Child> = Vec::new();
    all.extend(tiles(of, cx).map(Child::from));
    let tiles = all.len();
    let known = Pulls::of(cx).read(cx);
    let pulls: Vec<Rc<super::Pull>> = known.of_chat(&of.id).to_vec();
    let (late, pulls): (Vec<_>, Vec<_>) = pulls
        .into_iter()
        .partition(|own| known.came_late(&of.id, &own.url));
    let now = cx.now();
    let minis = |pulls: &[Rc<super::Pull>]| {
        let minis = pulls.iter().take(PULLS).map(|own| pull::mini(of, own, now));
        let minis: Vec<_> = minis.collect();
        (!minis.is_empty()).then(|| Child::from(el("div.pr-minis").children(minis)))
    };
    all.extend(minis(&pulls));
    all.extend(now_line(of, cx).map(Child::from));
    if let Some(plan) = last_plan(of, cx) {
        all.push(el("h4").child("Plan").into());
        all.extend(plan);
    }
    let started = crew::started(&of.id, Some(of.chat.read(cx)), cx);
    all.extend(crew::list(&of.side, &of.id, started, window, cx));
    all.extend(background(of, cx));
    all.extend(mails(of, cx));
    all.extend(minis(&late));
    if all.len() == tiles {
        all.push(el("p.none").child("Nothing runs here.").into());
    }
    all
}
