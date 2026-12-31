//! Now: every chat that needs its user, works, waits or has ended, as columns or as a list, each with what
//! it asks answered in place, and those that were read until they are put away; this computer and the accounts
//! at a glance; and what happened.
mod feed;
#[cfg(test)]
mod tests;
mod tile;

pub use feed::{News, Of, feed};

use crate::{
    format::Millis,
    frame,
    kit::{El, Tone, el, icon, item, menu_here, meter, scrolled_by, slides_but_for, switch, time},
    look::{HasLook, arranged::NowKind},
    model::{Chat, HasModel, Place, Reading, Resources, resources::Split},
    sidebar::{self, LightState, Standing},
    ui::{draws, made_of},
    usage, work, workflows,
};
use agent_studio_markup::stays_out_of_view;
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, MouseButton, Render, ScrollHandle, SharedString, Subscription, Task, Window,
};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

/// How often the accounts are read while the page shows.
const AGAIN: Duration = Duration::from_secs(60);
/// How much of what happened shows.
const NEWS: usize = 6;

/// A chat Now shows more of than the lists hold.
struct Held {
    chat: Entity<Chat>,
    /// What its running reply does.
    does: Option<SharedString>,
    _follows: Subscription,
}

fn does(chat: &Chat) -> Option<SharedString> {
    chat.running().map(work::does)
}

pub struct Now {
    scroll: ScrollHandle,
    /// The chats a card needs whole, as long as one does, and those that did as the board was drawn last.
    held: HashMap<SharedString, Held>,
    needed: HashSet<SharedString>,
    /// Counts what they went on to do: every word of theirs would have the board drawn again.
    turns: usize,
    /// The chats that ended and can be put away, in their order, and the place for the keyboard on what does that.
    away: Vec<SharedString>,
    places: HashMap<SharedString, FocusHandle>,
    _rounds: Task<()>,
}

/// The page, as the window goes to it.
pub fn page(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Now::new(window, cx)).into()
}

/// The window goes to it again: the chats it shows more of than the lists hold are read before it shows.
pub fn comes_back(page: &AnyView, cx: &mut App) {
    if let Ok(now) = page.clone().downcast::<Now>() {
        now.update(cx, Now::expects);
    }
}

/// Whether some of those are on their way, where `page` is it.
pub fn awaits(page: &AnyView, cx: &App) -> bool {
    page.clone().downcast::<Now>().is_ok_and(|now| {
        let mut held = now.read(cx).held.values();
        held.any(|held| held.chat.read(cx).reading == Reading::Reading)
    })
}

fn shows(cx: &App) -> bool {
    *cx.model().nav.read(cx).place() == Place::Now
}

/// What the chats of a column do, with its name.
fn column_of(what: Standing) -> (&'static str, &'static str) {
    match what {
        Standing::Needs => ("needs", "Needs you"),
        Standing::Works => ("work", "Working"),
        Standing::Waits => ("wait", "Waiting"),
        Standing::Done => ("done", "Finished"),
    }
}

const COLUMNS: [Standing; 4] = [
    Standing::Needs,
    Standing::Works,
    Standing::Waits,
    Standing::Done,
];

/// The heading of what stands together, with how many those are.
fn heading(light: Option<El>, name: &'static str, count: usize) -> El {
    el("h3")
        .children(light)
        .child(name)
        .child(el("small").child(count.to_string()))
}

impl Now {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        let watch = sidebar::pending_watch(cx);
        cx.observe(&watch, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.workspace, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&model.replies, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.reservations, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&model.computer, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.flows, |_, _, cx| cx.notify()).detach();
        let feed = feed(cx);
        cx.observe(&feed, |_, _, cx| cx.notify()).detach();
        let read = |_: &mut Self, cx: &mut Context<Self>| {
            if cx.own().now.accounts {
                usage::read_all(false, cx);
            }
        };
        let rounds = usage::while_shown(shows, AGAIN, read, window, cx);
        // Out of sight it holds no chat whole and follows none.
        cx.observe(&model.nav, |now, _, cx| {
            if !shows(cx) {
                now.held.clear();
            }
        })
        .detach();
        if cx.own().now.accounts {
            usage::read_all(false, cx);
        }
        let mut now = Self {
            scroll: ScrollHandle::new(),
            held: HashMap::new(),
            needed: HashSet::new(),
            turns: 0,
            away: Vec::new(),
            places: HashMap::new(),
            _rounds: rounds,
        };
        now.expects(cx);
        now
    }

    /// Has the chats read that the board shows more of than the lists hold: what they ask or do.
    fn expects(&mut self, cx: &mut Context<Self>) {
        for (_, id, light) in sidebar::standings(cx) {
            if matches!(
                light.state,
                Some(
                    LightState::Asks | LightState::Failed | LightState::CutOff | LightState::Works
                )
            ) {
                let of = match light.state {
                    Some(LightState::Asks) => id,
                    _ => light.by.unwrap_or(id),
                };
                self.hold(&of, cx);
            }
        }
    }

    /// The chat `id` whole, for what it asks or does.
    fn hold(&mut self, id: &SharedString, cx: &mut Context<Self>) -> Option<&Held> {
        self.needed.insert(id.clone());
        if !self.held.contains_key(id) {
            let workspace = cx.model().workspace.clone();
            let chat = workspace.update(cx, |workspace, cx| workspace.hold(id, cx))?;
            let own = id.clone();
            let follows = cx.observe(&chat, move |now, chat, cx| {
                let does = does(chat.read(cx));
                if let Some(held) = now.held.get_mut(&own).filter(|held| held.does != does) {
                    held.does = does;
                    now.turns += 1;
                    cx.notify();
                }
            });
            let does = does(chat.read(cx));
            let held = Held {
                chat,
                does,
                _follows: follows,
            };
            self.held.insert(id.clone(), held);
        }
        self.held.get(id)
    }

    /// This computer and the accounts at a glance.
    fn instruments(&mut self, _: &mut Window, cx: &mut Context<Self>) -> El {
        let own = cx.own().now.clone();
        let whole = el("div.instruments");
        let resources = cx.model().resources.clone();
        let usage = own
            .computer
            .then(|| Resources::read(&resources, cx))
            .flatten();
        let computer = usage.map(|usage| {
            let held = usage.memory;
            let all = if held.total > 0. { held.total } else { 1. };
            let used = |split: Split| split.total;
            let gauges = [
                Some(("CPU", used(usage.cpu))),
                Some(("Memory", held.used / all * 100.)),
                usage.gpu.map(|gpu| ("Graphics", used(gpu))),
            ];
            let gauges: Vec<(&str, f64)> = gauges.into_iter().flatten().collect();
            let says = gauges
                .iter()
                .fold(String::from("This computer"), |says, (name, used)| {
                    format!("{says}, {name} {}%", used.round())
                });
            let gauges = gauges.into_iter().map(|(name, used)| {
                el("span")
                    .title(format!("{name} {}%", used.round()))
                    .child(el("small").child(name))
                    .child(meter(used, None, Tone::Plain))
            });
            el("button")
                .key("now/computer")
                .title("This computer")
                .says(says)
                .child(icon("cpu", 16.))
                .child(el("span.trio").children(gauges))
                .press(|_, _, cx| frame::go_usage("computer", cx))
        });
        let accounts = own.accounts.then(|| usage::purses(cx)).flatten();
        whole.children(computer).children(accounts)
    }

    /// The chats and workflows by what they do.
    fn board(&mut self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let all = sidebar::standings(cx);
        #[cfg(test)]
        tests::films(&all);
        self.needed.clear();
        let ended = all.iter();
        let ended = ended.filter(|own| matches!(own.0, None | Some(Standing::Done)));
        self.finds_away(ended.map(|own| own.1.clone()).collect(), cx);
        let runs = sidebar::runs(cx);
        let mut columns: Vec<El> = Vec::new();
        for what in COLUMNS {
            let (class, name) = column_of(what);
            let mut tiles: Vec<El> = Vec::new();
            for (_, id, light) in all.iter().filter(|own| own.0 == Some(what)) {
                tiles.extend(self.tile(id, light, window, cx));
            }
            let runs = runs.iter().filter(|own| own.0 == what);
            tiles.extend(runs.map(|(_, run)| Self::flow(run, cx)));
            let light = match what {
                Standing::Needs => el("i.light.needs").child("?"),
                Standing::Works => el("i.light.work"),
                Standing::Waits => sidebar::waiting(),
                Standing::Done => sidebar::finished(),
            };
            let head = heading(Some(light), name, tiles.len());
            let none = tiles.is_empty() && cx.model().workspace.read(cx).is_ready();
            let none = none.then(|| el("p.none").child("Nothing"));
            columns.push(
                el("section")
                    .key(SharedString::from(format!("now/{class}")))
                    .role("group")
                    .says(name)
                    .child(head)
                    .children(tiles)
                    .children(none),
            );
        }
        // Whoever read one is done with it as they put it away, not before: it stands beneath what is new.
        let read = all.iter().filter(|own| own.0.is_none());
        let read: Vec<El> = read.filter_map(|own| self.read(&own.1, cx)).collect();
        let read = (!read.is_empty()).then(|| {
            el("section")
                .key("now/read")
                .role("group")
                .says("Read")
                .child(heading(None, "Read", read.len()))
                .children(read)
        });
        let ended = columns.pop();
        columns.push(el("div.ended").children(ended).children(read));
        let needed = &self.needed;
        self.held.retain(|id, _| needed.contains(id));
        let list = cx.own().now.kind == NowKind::List;
        el("div.board").class_if(list, "as-list").children(columns)
    }

    /// Has a place for the keyboard on what puts each of `chats` away, the one it had: none where that cannot
    /// go yet, as while a chat its agent started still replies.
    fn finds_away(&mut self, chats: Vec<SharedString>, cx: &mut Context<Self>) {
        let can = chats.into_iter().filter(|id| sidebar::can_archive(id, cx));
        self.away = can.collect();
        let mut known = std::mem::take(&mut self.places);
        for id in &self.away {
            let place = known.remove(id);
            let place = place.unwrap_or_else(|| cx.focus_handle().tab_stop(true));
            self.places.insert(id.clone(), place);
        }
    }

    /// Puts the chat `id` away, by the pointer or not, and has the keyboard go on to what does that to the one in
    /// its place, else to the one before it: of those that are left, since what its agent started goes along.
    fn put_away(
        &mut self,
        id: &SharedString,
        pointed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.away.iter().position(|own| own == id);
        let (before, after) = self.away.split_at(at.unwrap_or(0));
        let near: Vec<SharedString> = after.iter().chain(before.iter().rev()).cloned().collect();
        if !sidebar::archive(id, cx) {
            return;
        }
        let workspace = cx.model().workspace.read(cx);
        let is_left = |id: &&SharedString| workspace.row(id).is_some_and(|row| !row.archived);
        let next = near.iter().find(is_left);
        let Some(next) = next.and_then(|next| self.places.get(next)).cloned() else {
            return;
        };
        // Whoever has the pointer on it sees the page stay as it is under that.
        if pointed {
            stays_out_of_view(&next, window, cx);
        }
        next.focus(window, cx);
    }

    fn news(&mut self, _: &mut Window, cx: &mut Context<Self>) -> El {
        let news = feed(cx).read(cx).news().to_vec();
        let now = cx.now();
        let lines = news.into_iter().take(NEWS).enumerate().map(|(at, own)| {
            let name = match &own.of {
                Of::Chat(id) => {
                    let row = cx.model().workspace.read(cx).row(id);
                    row.map_or_else(|| "A chat".into(), |row| row.title.clone())
                }
                Of::Flow(id) => workflows::title(id, cx),
            };
            let of = own.of.clone();
            let says = el("span")
                .child(name)
                .child(" ")
                .child(el("small").child(own.says.clone()));
            el("button.line")
                .key(SharedString::from(format!("now/news/{at}")))
                .child(icon(own.icon, 15.))
                .child(el("span.name").child(says))
                .child(el("time").child(when(own.at, now)))
                .press(move |_, _, cx| match &of {
                    Of::Chat(id) => sidebar::open(id, cx),
                    Of::Flow(id) => frame::go(Place::Workflow(id.clone()), false, cx),
                })
        });
        el("section.feed")
            .child(el("h3").child("What happened"))
            .children(lines.collect::<Vec<_>>())
    }

    /// The switch that turns the computer off once every chat has finished.
    fn power(cx: &mut Context<Self>) -> El {
        let shutdown = sidebar::shutdown(cx);
        let (on, hint) = (shutdown.read(cx).is_on(), shutdown.read(cx).hint());
        switch(
            "Shut down when all finish",
            None,
            on,
            true,
            move |_, _, cx| {
                shutdown.update(cx, |shutdown, cx| shutdown.toggle(cx));
            },
        )
        .key("shut-down")
        .title(hint)
    }
}

/// When something happened: `now` within a minute, else at what time.
fn when(at: Millis, now: Millis) -> String {
    match now - at < 60_000 {
        true => "now".into(),
        false => usage::at(at, now),
    }
}

impl Render for Now {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("now");
        let own = cx.own().now.clone();
        let shutdown = sidebar::shutdown(cx);
        let server = cx.model().workspace.read(cx).installation();
        let server = server.and_then(|here| here.server) == Some(true);
        let power = (!server).then(|| Self::power(cx));
        let does = [el("span.gap")].into_iter().chain(power).collect();
        let head = frame::page_head("Now", Some("inbox"), does, window, cx);
        let (wide, measures) = usage::wide_in("now", window, cx);
        let shown = shutdown.read(cx).is_on();
        // Each is drawn again for what it shows alone, not for this page, which is drawn as it scrolls.
        let but_for = &[cx.entity_id()][..];
        let glance = (made_of((own.computer, own.accounts)), but_for);
        let board = (
            made_of((shown, own.kind == NowKind::List, self.turns)),
            but_for,
        );
        let parts = [
            (own.computer || own.accounts).then(|| {
                let name = "now/glance";
                slides_but_for(name, name, wide, glance, Self::instruments, window, cx)
            }),
            Some(slides_but_for(
                "now/board",
                "now/board",
                wide,
                board,
                Self::board,
                window,
                cx,
            )),
            (own.feed && !feed(cx).read(cx).news().is_empty()).then(|| {
                let name = "now/news";
                slides_but_for(name, name, wide, (0, but_for), Self::news, window, cx)
            }),
        ];
        let page = el("div.page.now")
            .key("now-page")
            .child(el("div").put(measures))
            .children(parts.into_iter().flatten())
            .on_mouse_down(MouseButton::Right, |event, window, cx| {
                cx.stop_propagation();
                menu_here("part", event.position).label("Now").open(
                    |_, _| {
                        let customize = item("Customize this").icon("paintbrush");
                        vec![customize.press(|_, cx| frame::customize("now", cx)).into()]
                    },
                    window,
                    cx,
                );
            });
        el("div.view").key("now").child(head).child(scrolled_by(
            "now/scroll",
            &self.scroll,
            page,
            window,
            cx,
        ))
    }
}

/// How long since `began`, counted on while it is on screen.
fn runs(began: Option<Millis>, cx: &mut App) -> Option<El> {
    let passed = cx.clock() - began?;
    Some(el("time").child(time(passed.max(0) as f64 / 1000.)))
}
