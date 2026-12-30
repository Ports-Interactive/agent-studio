//! Whose a conversation is that works for another chat: a sub-agent's page and a chat an agent started
//! have a line under their head that says so, leads back to that chat and on to all else that works for
//! it (asked for on 2026-12-28: "Can you show the sub-agent like a real chat rather than opening it on
//! the right panel? (but have a clear indicator that it's a subagent not a sub-chat)", and of the line:
//! "could you additionally do the same marker for the sub-chat as well?"). Here is also what a sub-agent
//! is known by wherever it is named, and what can be done with it.
use crate::{
    format::Millis,
    frame,
    kit::{Child, El, Press, Sign, copy, el, ib_of, icon, item, menu, menu_here, tell},
    model::{Chat, HasModel, Place, Reading, Within, WorkingAgent, started},
    panels, sidebar,
    ui::ModelMark,
    work::{
        self, subagents,
        within::{self, Known, Records},
    },
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, MouseDownEvent, SharedString, Subscription,
    Task, Window,
};
use std::collections::HashMap;

/// What a sub-agent is called whose chat is yet to be read.
const UNNAMED: &str = "Sub-agent";

/// One that works for a chat, or did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Helper {
    /// A sub-agent, by its id among those of the chat's replies.
    Agent(SharedString),
    /// A chat its agent started.
    Chat(SharedString),
}

impl Helper {
    pub fn sign(&self) -> Sign {
        match self {
            Self::Agent(_) => Sign::Agent,
            Self::Chat(_) => Sign::Chat,
        }
    }

    fn word(&self) -> &'static str {
        match self {
            Self::Agent(_) => "Sub-agent",
            Self::Chat(_) => "Sub-chat",
        }
    }

    fn open(&self, chat: &SharedString, cx: &mut App) {
        match self {
            Self::Agent(id) => open_agent(chat, id, false, cx),
            Self::Chat(id) => sidebar::open(id, cx),
        }
    }
}

/// Shows the sub-agent `id` of the chat `chat` on its page, `apart` in a tab of its own.
pub fn open_agent(chat: &SharedString, id: &SharedString, apart: bool, cx: &mut App) {
    let (chat, id) = (chat.clone(), id.clone());
    frame::go(Place::Agent { chat, id }, apart, cx);
}

/// Whose `place` is, and as what it works for that chat: none for one that works for no other, or
/// whose chat is gone. A chat that stands apart from the one that started it is one by itself.
pub fn works_for(place: &Place, cx: &App) -> Option<(SharedString, Helper)> {
    let workspace = cx.model().workspace.read(cx);
    let (chat, own) = match place {
        Place::Agent { chat, id } => (chat, Helper::Agent(id.clone())),
        Place::Chat(id) => (
            started::starter(workspace.row(id)?)?,
            Helper::Chat(id.clone()),
        ),
        _ => return None,
    };
    workspace.row(chat)?;
    Some((chat.clone(), own))
}

// ---------- what a sub-agent is known by ----------
/// The sub-agent that shows on its page, as its chat records it now. What is drawn of it elsewhere goes by
/// this and not by the chat, which is heard of with every word its own reply writes.
#[derive(Default)]
pub struct OnPage {
    within: Option<Within>,
    chat: Option<(Entity<Chat>, Subscription)>,
    records: Records,
    known: Option<Known>,
}

struct Shared(Entity<OnPage>);

impl Global for Shared {}

/// The window's one, which says that there is none while another place shows.
pub fn on_page(cx: &mut App) -> Entity<OnPage> {
    if let Some(Shared(own)) = cx.try_global::<Shared>() {
        return own.clone();
    }
    let nav = cx.model().nav.clone();
    let own = cx.new(|cx| {
        cx.observe(&nav, |own: &mut OnPage, _, cx| own.follow(cx))
            .detach();
        let mut own = OnPage::default();
        own.follow(cx);
        own
    });
    cx.set_global(Shared(own.clone()));
    own
}

/// The one that shows now, where it is one of the chat `chat`.
pub fn shown_of(chat: &str, cx: &App) -> Option<Known> {
    let own = cx.try_global::<Shared>()?.0.read(cx);
    own.known(chat).cloned()
}

impl OnPage {
    /// What is known of it, where it is one of the chat `chat`.
    pub fn known(&self, chat: &str) -> Option<&Known> {
        let is_of = self.within.as_ref().is_some_and(|own| own.chat == chat);
        self.known.as_ref().filter(|_| is_of)
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let within = match cx.model().nav.read(cx).place() {
            Place::Agent { chat, id } => Some(Within {
                chat: chat.clone(),
                agent: id.clone(),
            }),
            _ => None,
        };
        if self.within == within {
            return;
        }
        let held = within.as_ref().and_then(|own| panels::whole(&own.chat, cx));
        self.chat = held.map(|held| {
            let hears = cx.observe(&held, |own: &mut Self, _, cx| own.look(cx));
            (held, hears)
        });
        self.within = within;
        self.records = Records::default();
        // Whoever asks does so by the chat, and of one in a chat and in its fork the same is known.
        cx.notify();
        self.look(cx);
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let own = self.chat.as_ref().zip(self.within.as_ref());
        let records = &mut self.records;
        let known = own.and_then(|((chat, _), own)| records.known(chat.read(cx), &own.agent));
        if self.known != known {
            self.known = known;
            cx.notify();
        }
    }
}

/// What names a sub-agent wherever it is told of.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub name: SharedString,
    /// The name of its model, and the mark of that.
    pub model: Option<SharedString>,
    pub mark: Option<ModelMark>,
    pub works: bool,
}

/// The sub-agents that were told of, by their page's name: a tab stands for one though the window lets go of
/// its chat. And the chats that are read for one nothing is known of.
#[derive(Default)]
struct Faces {
    known: HashMap<SharedString, Face>,
    reads: HashMap<SharedString, Entity<Chat>>,
}

impl Global for Faces {}

/// What names it as the window knows it: as the row of its chat has it while it works, as it was told of
/// before, or as its chat records it, which is heard of far more often than any of this changes.
fn seen(chat: &str, id: &str, cx: &App) -> Option<Face> {
    let row = cx.model().workspace.read(cx).row(chat)?;
    let faces = cx.try_global::<Faces>();
    let before = faces.and_then(|faces| faces.known.get(&named(chat, id)));
    let recorded = || {
        let own = shown_of(chat, cx).filter(|own| own.id == id);
        own.or_else(|| {
            let held = cx.model().workspace.read(cx).held(chat)?;
            within::known(held.read(cx), id)
        })
    };
    let mut working = row.agents().iter();
    if let Some(agent) = working.find(|agent| agent.id == id) {
        // The record of one that was woken again may not name it.
        let model = agent.model.clone();
        let model = model.or_else(|| match before {
            Some(face) => face.model.clone(),
            None => recorded()?.model,
        });
        return Some(Face {
            name: agent.name.clone(),
            mark: model
                .as_ref()
                .map(|model| ModelMark::of(agent.provider, model)),
            model,
            works: true,
        });
    }
    if let Some(face) = before {
        return Some(Face {
            works: false,
            ..face.clone()
        });
    }
    let own = recorded()?;
    let model = own.model.as_ref();
    Some(Face {
        mark: model.map(|model| ModelMark::of(own.provider, model)),
        model: own.model,
        works: own.works,
        name: own.name,
    })
}

fn named(chat: &str, id: &str) -> SharedString {
    format!("{chat}/{id}").into()
}

/// What names the sub-agent `id` of the chat `chat`. Its chat is read where nothing else tells, and whoever
/// draws it hears of that from the workspace.
pub fn face(chat: &SharedString, id: &SharedString, cx: &mut App) -> Face {
    if let Some(face) = seen(chat, id, cx) {
        let faces = cx.default_global::<Faces>();
        faces.reads.remove(chat);
        let key = named(chat, id);
        let known = faces.known.get(&key);
        if known.is_none_or(|known| known.model != face.model || known.name != face.name) {
            faces.known.insert(key, face.clone());
        }
        return face;
    }
    if !cx.default_global::<Faces>().reads.contains_key(chat)
        && let Some(held) = panels::whole(chat, cx)
    {
        let faces = cx.default_global::<Faces>();
        faces.reads.insert(chat.clone(), held);
    }
    Face {
        name: UNNAMED.into(),
        model: None,
        mark: None,
        works: false,
    }
}

/// What the sub-agent `id` of the chat `chat` is called.
pub fn name_of(chat: &str, id: &str, cx: &App) -> SharedString {
    seen(chat, id, cx).map_or(UNNAMED.into(), |face| face.name)
}

/// Lets go of what is known of the sub-agents of chats that are gone.
pub(super) fn forget(gone: &[SharedString], cx: &mut App) {
    let faces = cx.default_global::<Faces>();
    faces.reads.retain(|chat, _| !gone.contains(chat));
    let is_gone = |key: &str| {
        let chat = key.split_once('/').map_or(key, |(chat, _)| chat);
        gone.iter().any(|id| id == chat)
    };
    faces.known.retain(|key, _| !is_gone(key));
}

// ---------- what works for a chat ----------
/// The sub-agents the row of the chat `chat` lists, each with whether it is at work: those that are, and the
/// one that shows on its page.
pub fn listed(chat: &str, cx: &App) -> Vec<(WorkingAgent, bool)> {
    let row = cx.model().workspace.read(cx).row(chat);
    let open = shown_of(chat, cx);
    row.map(|row| within::listed(row, open.as_ref()))
        .unwrap_or_default()
}

/// All that works for the chat `chat` now, as its row lists it, and `shown`, which does or did.
fn at_work(chat: &SharedString, shown: &Helper, cx: &mut App) -> Vec<Helper> {
    let agents = listed(chat, cx).into_iter();
    let agents = agents.map(|(agent, _)| Helper::Agent(agent.id));
    let mut all: Vec<Helper> = agents.collect();
    let chats = sidebar::started_by(chat, cx).into_iter();
    let chats = chats.map(|(id, works)| (Helper::Chat(id), works));
    all.extend(
        chats
            .filter(|(own, works)| *works || own == shown)
            .map(|(own, _)| own),
    );
    all
}

/// One of all those that work for a chat, or did.
struct One {
    of: Helper,
    name: SharedString,
    works: bool,
    /// When it was done, where that is known.
    ended: Option<Millis>,
}

/// Everything that works for the chat `chat`, or did: its sub-agents and the chats its agent started.
fn everyone(chat: &SharedString, cx: &mut App) -> Vec<One> {
    let working: Vec<_> = {
        let row = cx.model().workspace.read(cx).row(chat);
        let agents = row.map(|row| row.agents()).unwrap_or_default();
        agents
            .iter()
            .map(|own| (own.id.clone(), own.name.clone()))
            .collect()
    };
    let held = cx.model().workspace.read(cx).held(chat);
    let agents = held.map(|held| within::all(held.read(cx)));
    let is_known = |id: &SharedString| working.iter().any(|(own, _)| own == id);
    let over = agents.unwrap_or_default().into_iter();
    let over: Vec<One> = over
        .filter(|own| !is_known(&own.id))
        .map(|own| One {
            works: own.works,
            ended: own.began.zip(own.took).map(|(began, took)| began + took),
            of: Helper::Agent(own.id),
            name: own.name,
        })
        .collect();
    let mut all: Vec<One> = working
        .into_iter()
        .map(|(id, name)| One {
            of: Helper::Agent(id),
            name,
            works: true,
            ended: None,
        })
        .collect();
    all.extend(over);
    let chats = sidebar::started_by(chat, cx);
    let workspace = cx.model().workspace.read(cx);
    let chats = chats.into_iter().filter_map(|(id, works)| {
        let row = workspace.row(&id)?;
        let reply = row.latest_reply();
        let began = reply.and_then(|reply| crate::format::parse(&reply.created_at));
        let took = reply.and_then(|reply| reply.duration_ms).unwrap_or(0.) as Millis;
        Some(One {
            of: Helper::Chat(id),
            name: row.title.clone(),
            works,
            ended: began.map(|began| began + took),
        })
    });
    all.extend(chats);
    all
}

/// The list of everything that works for the chat `chat`, or did, by what each is, with `shown` ticked.
fn list(chat: &SharedString, shown: &Helper, press: &Press, window: &mut Window, cx: &mut App) {
    let (chat, shown) = (chat.clone(), shown.clone());
    // Those that have ended are told of by its chat alone, which is read for that.
    let held = panels::whole(&chat, cx);
    menu("crew", press)
        .ends()
        .label("All that works under its chat")
        .open(
            move |_, cx| {
                let _ = held.as_ref().map(|held| held.read(cx));
                let all = everyone(&chat, cx);
                let (on, mut over): (Vec<One>, Vec<One>) =
                    all.into_iter().partition(|one| one.works);
                // As in Work: what ended last comes first.
                over.sort_by_key(|one| std::cmp::Reverse(one.ended));
                let (agents, chats): (Vec<One>, Vec<One>) = on
                    .into_iter()
                    .partition(|one| matches!(one.of, Helper::Agent(_)));
                let groups = [
                    ("Sub-agents", agents),
                    ("Sub-chats", chats),
                    ("Finished", over),
                ];
                let groups = groups.into_iter().filter(|(_, own)| !own.is_empty());
                let all = groups.flat_map(|(name, own)| {
                    let heading: Child = el("h5").child(name).into();
                    let rows = own.into_iter().map(|one| {
                        let (to, chat) = (one.of.clone(), chat.clone());
                        let key = match &one.of {
                            Helper::Agent(id) => format!("agent:{id}"),
                            Helper::Chat(id) => format!("chat:{id}"),
                        };
                        let row = item(one.name)
                            .keyed(key)
                            .icon(one.of.sign().icon())
                            .on(one.of == shown);
                        row.press(move |_, cx| to.open(&chat, cx)).into()
                    });
                    [heading].into_iter().chain(rows).collect::<Vec<Child>>()
                });
                vec![el("div.menu-list").children(all.collect::<Vec<_>>()).into()]
            },
            window,
            cx,
        );
}

/// One step to what works before or after it, around, and all of it behind how many there are.
fn steps(chat: &SharedString, shown: &Helper, cx: &mut App) -> Option<El> {
    let all = at_work(chat, shown, cx);
    let at = all.iter().position(|own| own == shown)?;
    let count = all.len();
    if count < 2 {
        return None;
    }
    let goes = |by: usize| {
        let (to, chat) = (all[(at + by) % count].clone(), chat.clone());
        move |_: &Press, _: &mut Window, cx: &mut App| to.open(&chat, cx)
    };
    let (own, of) = (shown.clone(), chat.clone());
    let counted = el("button.quiet")
        .key("whose/list")
        .title("All that works under its chat")
        .child(format!("{} of {count}", at + 1))
        .press(move |press, window, cx| list(&of, &own, press, window, cx));
    Some(
        el("span.whose-steps")
            .child(
                ib_of("chevron-left", 14., "The one before")
                    .key("whose/before")
                    .press(goes(count - 1)),
            )
            .child(counted)
            .child(
                ib_of("chevron-right", 14., "The next one")
                    .key("whose/next")
                    .press(goes(1)),
            ),
    )
}

/// The line under the head of `place`, which works for another chat: a sub-agent's in the accent, with its
/// robot, and in grey that of a chat, which is one like any other.
pub(super) fn line(place: &Place, cx: &mut App) -> Option<El> {
    let (chat, own) = works_for(place, cx)?;
    let title = cx.model().workspace.read(cx).row(&chat)?.title.clone();
    let back = chat.clone();
    let leads = el("button.whose-back")
        .key("whose/back")
        .title("Back to its chat")
        .child(icon("arrow-left", 14.))
        .child(icon(own.sign().icon(), 15.))
        .child(el("b").child(own.word()))
        .child(el("span").child(format!("of {title}")))
        .press(move |_, _, cx| sidebar::open(&back, cx));
    let whole = el("div.whose")
        .key("chat/whose")
        .class_if(own.sign() == Sign::Chat, "of-chat");
    let steps = steps(&chat, &own, cx);
    Some(whole.child(leads).child(el("span.gap")).children(steps))
}

// ---------- what can be done with a sub-agent ----------
/// The task the sub-agent `id` was given, where `chat` has it.
fn task_of(chat: &Chat, id: &str) -> Option<SharedString> {
    let mut replies = chat.messages.iter().rev().filter(|own| own.is_reply());
    let task = replies.find_map(|reply| subagents::find(reply, id)?.agent.task.clone())?;
    (!task.trim().is_empty()).then_some(task)
}

/// Has the CLI of its chat end the sub-agent `id`, whose row leaves the list for that.
pub fn ends_agent(
    chat: &SharedString,
    id: &SharedString,
    cx: &mut App,
) -> Task<Result<(), String>> {
    sidebar::stops(chat, cx);
    // What its CLI knows it by holds for one that was woken up again too.
    let own = shown_of(chat, cx).filter(|own| own.id == *id);
    let own = own.or_else(|| {
        let held = cx.model().workspace.read(cx).held(chat)?;
        within::known(held.read(cx), id)
    });
    let task = own.and_then(|own| own.agent_id);
    work::ends(chat, task.as_ref().unwrap_or(id), cx)
}

fn stop_agent(chat: &SharedString, id: &SharedString, cx: &mut App) {
    let ending = ends_agent(chat, id, cx);
    cx.spawn(async move |cx| {
        if let Err(error) = ending.await {
            cx.update(|cx| tell(error, cx));
        }
    })
    .detach();
}

/// What can be done with the sub-agent `id` of the chat `chat`, and for what the `part` of the window is that was
/// pressed.
pub fn agent_menu(
    chat: &SharedString,
    id: &SharedString,
    part: Option<&'static str>,
    window: &Window,
    cx: &mut App,
) -> Vec<Child> {
    let place = Place::Agent {
        chat: chat.clone(),
        id: id.clone(),
    };
    let here = *cx.model().nav.read(cx).place() == place;
    let mut all: Vec<Child> = Vec::new();
    if !here && frame::tabbed(window, cx) {
        let apart = item("Open in a tab").icon("app-window");
        all.push(
            apart
                .press(move |_, cx| frame::go(place.clone(), true, cx))
                .into(),
        );
    }
    let back = chat.clone();
    all.push(
        item("Go to its chat")
            .icon("message-circle")
            .press(move |_, cx| sidebar::open(&back, cx))
            .into(),
    );
    let held = cx.model().workspace.read(cx).held(chat);
    let task = held.and_then(|held| task_of(held.read(cx), id));
    all.push(
        item("Copy its task")
            .icon("copy")
            .off(task.is_none())
            .press(move |_, cx| copy(task.clone().unwrap_or_default(), cx))
            .into(),
    );
    if seen(chat, id, cx).is_some_and(|own| own.works) && work::can_end(chat, cx) {
        let (chat, id) = (chat.clone(), id.clone());
        all.push(el("hr").into());
        all.push(
            item("Stop")
                .icon("circle-stop")
                .danger()
                .press(move |_, cx| stop_agent(&chat, &id, cx))
                .into(),
        );
    }
    if let Some(part) = part {
        all.push(el("hr").into());
        all.push(
            item("Customize this")
                .icon("paintbrush")
                .press(move |_, cx| frame::customize(part, cx))
                .into(),
        );
    }
    all
}

/// Opens that menu where the pointer is.
pub fn open_agent_menu(
    chat: &SharedString,
    id: &SharedString,
    part: Option<&'static str>,
    event: &MouseDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let (chat, id) = (chat.clone(), id.clone());
    // Its task is in its chat, which is read for that.
    let held = panels::whole(&chat, cx);
    menu_here("agent", event.position).label(UNNAMED).open(
        move |window, cx| {
            let _ = held.as_ref().map(|held| held.read(cx));
            agent_menu(&chat, &id, part, window, cx)
        },
        window,
        cx,
    );
}

/// Whether the sub-agent of `place` is gone, or its chat: a rewind took the reply that ran it, or the chat never
/// had it.
pub(super) fn is_gone(chat: &Entity<Chat>, cx: &App) -> bool {
    let own = chat.read(cx);
    own.within.is_some() && own.reading == Reading::Whole && own.messages.is_empty()
}
