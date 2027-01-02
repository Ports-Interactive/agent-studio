//! The field that finds everything: chats, places, settings and what can be done, by the words of it.
//! The arrows go through what is found and Enter opens it, in a tab of its own with Ctrl.
use crate::{
    active, comparisons, composer, customize,
    frame::{self, keys},
    history,
    kit::{self, Child, El, el, icon, print, scrolled_by, typed},
    look::{self, HasLook, arranged::LOOKS},
    model::{HasModel, Place, Start},
    screens, sidebar, stops,
    ui::ModelMark,
    workflows,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable, Hsla, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Render, ScrollHandle, SharedString,
    Styled as _, Subscription, Window,
    base::input::{InputEvent, InputState},
    canvas,
};
use std::{cell::Cell, rc::Rc};

const PALETTE: &str = "palette";
/// How many of what is found are drawn at once: the next come as the list is scrolled to them.
const AT_ONCE: usize = 60;

pub fn is_open(cx: &App) -> bool {
    cx.model().nav.read(cx).is_open(PALETTE)
}

/// Opens the field, or puts it away.
pub fn toggle(window: &mut Window, cx: &mut App) {
    if is_open(cx) {
        return shut(cx);
    }
    let view = cx.new(|cx| Palette::new(window, cx));
    kit::open_dialog(PALETTE, view, window, cx);
}

fn shut(cx: &mut App) {
    kit::shut_dialog(PALETTE, cx);
}

#[derive(Clone)]
enum Mark {
    Icon(&'static str),
    Print(ModelMark, Option<Hsla>),
}

/// Does what was found, in a tab of its own where that is asked for.
type Run = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq)]
enum Near {
    Named,
    Around,
}

/// Something that can be found.
#[derive(Clone)]
struct Found {
    group: &'static str,
    name: SharedString,
    note: SharedString,
    /// More words it is found by.
    words: &'static str,
    /// What a chat is found by after everything of that name: its agent, its account and where it is.
    around: String,
    keys: SharedString,
    mark: Mark,
    /// Listed only once something is looked for.
    deep: bool,
    run: Run,
}

impl Found {
    fn new(
        group: &'static str,
        name: impl Into<SharedString>,
        icon: &'static str,
        run: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            group,
            name: name.into(),
            note: SharedString::default(),
            words: "",
            around: String::new(),
            keys: SharedString::default(),
            mark: Mark::Icon(icon),
            deep: false,
            run: Rc::new(run),
        }
    }

    fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = note.into();
        self
    }

    fn keys(mut self, does: keys::Does, cx: &App) -> Self {
        self.keys = keys::of(does, cx);
        self
    }

    fn deep(mut self) -> Self {
        self.deep = true;
        self
    }

    /// How near `words` are to it: in its name, or around it alone. None where one is in neither.
    fn holds(&self, words: &[&str]) -> Option<Near> {
        let own = format!("{} {} {} {}", self.group, self.name, self.words, self.note);
        let own = own.to_lowercase();
        if words.iter().all(|word| own.contains(word)) {
            return Some(Near::Named);
        }
        let all = words
            .iter()
            .all(|word| own.contains(word) || self.around.contains(word));
        all.then_some(Near::Around)
    }
}

/// The pages of Settings, by the name of each with the words it is found by.
pub const SETTINGS: [(&str, &str, &str, &str); 7] = [
    (
        "accounts",
        "Accounts and computers",
        "plug",
        "connections sign in login wsl servers",
    ),
    (
        "agents",
        "Agents",
        "bot",
        "new chats instructions auto-compaction idle compaction least used",
    ),
    (
        "look",
        "Look and behavior",
        "paintbrush",
        "appearance theme colors fonts customize shortcuts",
    ),
    (
        "alerts",
        "Alerts",
        "bell",
        "notifications chime sound phone",
    ),
    (
        "computer",
        "This computer",
        "laptop",
        // What keeping it active is for, which its name leaves out.
        match active::OFFERED {
            true => {
                "background tray worktrees reuse clean up reservations start slack discord away idle awake"
            }
            false => "background tray worktrees reuse clean up reservations start",
        },
    ),
    (
        "data",
        "Sync and data",
        "refresh-cw",
        "import export relay workspaces administration pairing",
    ),
    (
        "about",
        "About",
        "info",
        "version app updates changelog license",
    ),
];

/// A single setting by its name, the page it is on, and where that is on the page of Look and behavior: the part of the
/// window and the tab of what one can choose of that.
type Single = (
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
);

const SINGLE: [Single; 24] = [
    ("Builds and tests at once", "computer", None),
    ("Memory kept free for you", "computer", None),
    ("Compact idle chats", "agents", None),
    ("Compact Claude chats at", "agents", None),
    ("Instructions for every chat", "agents", None),
    ("Start on the least used account", "agents", None),
    ("Add an account", "accounts", None),
    ("Sign in", "accounts", None),
    ("WSL", "accounts", None),
    ("Theme", "look", Some(("window", "colors"))),
    (
        "Letters and their size",
        "look",
        Some(("window", "letters")),
    ),
    ("Shortcuts", "look", Some(("do", "keys"))),
    ("Chime", "alerts", None),
    ("Tray", "computer", None),
    (active::NAME, "computer", None),
    ("Worktrees folder", "computer", None),
    ("Reuse worktrees", "computer", None),
    ("Clean up worktrees", "computer", None),
    ("CLI updates", "computer", None),
    ("Import chats", "data", None),
    ("Export", "data", None),
    ("Workspaces", "data", None),
    ("App updates", "about", None),
    ("Changelog", "about", None),
];

/// Those this computer has: a Mac does not say how much memory is free, so none is kept there.
pub fn single() -> impl Iterator<Item = Single> {
    let lacks = |name: &str| match name {
        "Memory kept free for you" => cfg!(target_os = "macos"),
        active::NAME => !active::OFFERED,
        _ => false,
    };
    SINGLE.into_iter().filter(move |own| !lacks(own.0))
}

fn chats(cx: &mut App) -> Vec<Found> {
    let workspace = cx.model().workspace.read(cx);
    let mut rows: Vec<_> = workspace
        .rows()
        .filter(|row| !workflows::owns(&row.id, cx))
        .cloned()
        .collect();
    rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let (active, away): (Vec<_>, Vec<_>) = rows.into_iter().partition(|row| !row.archived);
    let found = |group: &'static str, row: &crate::model::Row, cx: &mut App| {
        let used = sidebar::used(row, row, cx);
        let light = sidebar::light_of(&row.id, cx);
        let folder = row.project();
        let folder = folder.map(|own| crate::model::folder_name(&own.path).to_owned());
        let id = row.id.clone();
        let run = move |apart: bool, window: &mut Window, cx: &mut App| {
            let focuses = look::acts(cx).found && !frame::Fit::of(window).phone();
            frame::go(Place::Chat(id.clone()), apart, cx);
            if focuses {
                composer::focus(cx);
            }
        };
        let note: SharedString = match light.stands() {
            stands if group == "Chats" && !stands.is_empty() => stands.into(),
            _ => folder.map(Into::into).unwrap_or_default(),
        };
        Found {
            mark: Mark::Print(used.mark, used.account),
            around: around(row, cx),
            ..Found::new(group, row.title.clone(), "message-square", run)
        }
        .note(note)
    };
    let mut all: Vec<Found> = active.iter().map(|row| found("Chats", row, cx)).collect();
    let next = cx.model().next.read(cx);
    let drafts = next.scratches().iter().filter(|draft| draft.filled);
    let drafts = drafts.map(|draft| {
        let id = draft.id.clone();
        let opens = move |_: bool, _: &mut Window, cx: &mut App| sidebar::open_draft(&id, cx);
        Found::new("Drafts", draft.title.clone(), "pencil", opens)
    });
    all.extend(drafts.collect::<Vec<_>>());
    all.extend(away.iter().map(|row| found("History", row, cx).deep()));
    all
}

/// What a chat is found by beside its name: the agent, the model and the account that answer in it, and
/// the folder, the worktree and the computer it works in.
fn around(row: &crate::model::Row, cx: &App) -> String {
    let settings = cx.model().workspace.read(cx).settings();
    let fleet = &settings.fleet;
    let connection = row.settings.connection_id.as_ref();
    let account = connection.and_then(|id| fleet.account_of(id));
    let location = row.location.as_ref();
    let computer = location.map(|own| fleet.computer_of(own));
    let views = fleet.computer_views();
    let computer = views
        .iter()
        .find(|view| Some(&view.id) == computer.as_ref());
    let worktree = row.worktree.as_ref();
    let all = [
        Some(row.settings.provider.name()),
        Some(&*row.settings.model),
        account.map(|own| &*own.name),
        location.map(|own| &*own.path),
        worktree.map(|own| &*own.folder),
        computer.map(|own| &*own.name),
    ];
    let all: Vec<&str> = all.into_iter().flatten().collect();
    all.join(" ").to_lowercase()
}

fn everything(window: &Window, cx: &mut App) -> Vec<Found> {
    let mut all = chats(cx);
    let place = |name: &'static str, icon, place: Place| {
        Found::new("Go to", name, icon, move |apart, _, cx| {
            frame::go(place.clone(), apart, cx);
        })
    };
    let usage = |name: &'static str, icon, page: &'static str| {
        Found::new("Go to", name, icon, move |_, _, cx| {
            frame::go_usage(page, cx)
        })
    };
    all.push(place("Now", "inbox", Place::Now).keys(keys::Does::Now, cx));
    all.push(
        Found::new("Go to", "New chat", "plus", |_, _, cx| {
            composer::new_chat(Start::default(), cx);
        })
        .keys(keys::Does::New, cx),
    );
    if let Some(last) = frame::leads_back(window, cx) {
        let back = Found::new("Go to", "Go back", "arrow-left", |_, window, cx| {
            frame::go_back(window, cx);
        });
        let back = back.note(last).keys(keys::Does::Back, cx);
        all.push(back.deep());
    }
    all.push(usage("Usage: limits", "chart-column", "limits"));
    all.push(usage("Usage: costs", "chart-column", "costs"));
    all.push(usage("Usage: time", "clock", "time"));
    all.push(usage("Usage: this computer", "cpu", "computer"));
    all.push(usage("Usage: context", "layers", "context"));
    for flow in workflows::listed(cx) {
        let to = Place::Workflow(flow.id.clone());
        let icon = if flow.dynamic { "target" } else { "workflow" };
        let own = Found::new("Go to", flow.title.clone(), icon, move |apart, _, cx| {
            frame::go(to.clone(), apart, cx);
        });
        all.push(own.note("Workflow"));
    }
    for (environment, id, name) in screens::known(cx) {
        let to = Place::Screen { environment, id };
        let own = Found::new("Go to", name, "layout-dashboard", move |apart, _, cx| {
            frame::go(to.clone(), apart, cx);
        });
        all.push(own.note("Screen"));
    }
    for (page, name, icon, words) in SETTINGS {
        all.push(Found {
            words,
            ..Found::new("Settings", name, icon, move |_, _, cx| {
                frame::go_setting(page, cx)
            })
        });
    }
    for (name, page, within) in single() {
        let Some((_, on, icon, _)) = SETTINGS.iter().find(|own| own.0 == page) else {
            continue;
        };
        let own = Found::new("Settings", name, icon, move |_, window, cx| match within {
            Some((part, tab)) => customize::opens_at(part, tab, window, cx),
            None => frame::go_setting(page, cx),
        });
        all.push(own.note(*on).deep());
    }
    let does = |name: &'static str, icon, act: fn(&mut Window, &mut App)| {
        Found::new("Do", name, icon, move |_, window, cx| act(window, cx))
    };
    let window = does("Customize the window", "paintbrush", |_, cx| {
        frame::go_setting("look", cx)
    });
    let acts = does("Customize its behavior", "mouse-pointer-2", |_, cx| {
        frame::customize("do", cx);
    });
    all.extend([window, acts]);
    for part in customize::named_as("") {
        // What the window does is above.
        if part.id != "do" {
            let name = format!("Customize: {}", part.name);
            let own = Found::new("Looks", name, part.icon, move |_, _, cx| {
                frame::customize(part.id, cx)
            });
            all.push(own.deep());
        }
    }
    all.push(does("Plan first", "list-checks", |_, cx| {
        composer::toggle_plan(cx);
    }));
    if let Some(chat) = cx.model().nav.read(cx).chat().cloned() {
        let on = |name: &'static str, icon, act: fn(&SharedString, &mut App)| {
            let chat = chat.clone();
            Found::new("Do", name, icon, move |_, _, cx| act(&chat, cx))
        };
        all.push(on("Compact this chat", "fold-vertical", composer::compact));
        all.push(on("Snooze this chat", "alarm-clock", sidebar::snooze));
        all.push(on("Fork this chat", "git-fork", |chat, cx| {
            history::fork(chat, None, cx)
        }));
        all.push(on("Rewind this chat", "undo-2", |chat, cx| {
            history::rewind(chat, None, cx)
        }));
    }
    all.push(does("Compare models", "columns-3", |_, cx| {
        comparisons::toggle(cx)
    }));
    all.push(does("Import chats", "download", |_, cx| {
        history::import(cx)
    }));
    // Nobody sits at a server to turn it on again.
    let server = cx.model().workspace.read(cx).installation();
    if server.and_then(|here| here.server) != Some(true) {
        let on = sidebar::shutdown(cx).read(cx).is_on();
        let shuts = does("Shut down when all finish", "power", |_, cx| {
            let shutdown = sidebar::shutdown(cx);
            let says = match shutdown.read(cx).is_on() {
                true => "The computer stays on.",
                false => "Shuts down when all finish.",
            };
            shutdown.update(cx, |shutdown, cx| shutdown.toggle(cx));
            kit::tell(says, cx);
        });
        all.push(shuts.note(if on { "On" } else { "" }));
    }
    if cx.model().computer.read(cx).restart().is_some() {
        all.push(does("Restarting the computer", "refresh-cw", |_, cx| {
            stops::ask_to_restart(cx);
        }));
    }
    let tabs = does("Top tabs", "app-window", |_, cx| {
        let on = cx.own().top.tabs;
        look::set("top.tabs", !on, cx);
    });
    all.push(tabs);
    for own in &LOOKS {
        let wears = own.own;
        let name = format!("Look: {}", own.name);
        let own = Found::new("Looks", name, "paintbrush", move |_, _, cx| {
            look::wear(&wears(), cx)
        });
        all.push(own.deep());
    }
    for own in look::mine(cx).iter() {
        let wears = own.look.clone();
        let name = format!("Look: {}", own.name);
        let own = Found::new("Looks", name, "paintbrush", move |_, _, cx| {
            look::wear(&wears, cx)
        });
        all.push(own.deep());
    }
    all
}

struct Palette {
    field: Entity<InputState>,
    all: Vec<Found>,
    found: Vec<usize>,
    at: usize,
    drawn: usize,
    scroll: ScrollHandle,
    _hears: Subscription,
}

impl Palette {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field =
            cx.new(|cx| InputState::new(window, cx).placeholder("A chat, a setting, a command"));
        let hears = cx.subscribe(&field, |own: &mut Self, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                own.look(cx);
            }
        });
        let mut own = Self {
            field,
            all: everything(window, cx),
            found: Vec::new(),
            at: 0,
            drawn: AT_ONCE,
            scroll: ScrollHandle::new(),
            _hears: hears,
        };
        own.look(cx);
        own
    }

    /// Finds what the words that are written stand in.
    fn look(&mut self, cx: &mut Context<Self>) {
        let written = self.field.read(cx).value().to_lowercase();
        let words: Vec<&str> = written.split_whitespace().collect();
        let fits = |own: &Found| match words.is_empty() {
            true => (!own.deep).then_some(Near::Named),
            false => own.holds(&words),
        };
        let all = self.all.iter().enumerate();
        let near: Vec<_> = all.filter_map(|(at, own)| Some((at, fits(own)?))).collect();
        // What has the words in its name comes before the chats that have them around it.
        let of = |near: &[(usize, Near)], how| -> Vec<usize> {
            near.iter()
                .filter(|own| own.1 == how)
                .map(|own| own.0)
                .collect()
        };
        self.found = [of(&near, Near::Named), of(&near, Near::Around)].concat();
        (self.at, self.drawn) = (0, AT_ONCE);
        self.scroll.set_offset(Default::default());
        cx.notify();
    }

    fn step(&mut self, on: bool, cx: &mut Context<Self>) {
        let count = self.found.len().max(1);
        self.at = if on {
            (self.at + 1) % count
        } else {
            (self.at + count - 1) % count
        };
        self.drawn = self.drawn.max(self.at + 2);
        cx.notify();
    }

    fn run(&self, at: usize, apart: bool, window: &mut Window, cx: &mut App) {
        let Some(own) = self.found.get(at).map(|at| &self.all[*at]) else {
            return;
        };
        let run = own.run.clone();
        shut(cx);
        // Once the field is gone and gave the keyboard back.
        window.defer(cx, move |window, cx| run(apart, window, cx));
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let mut group = "";
        let mut rows: Vec<Child> = Vec::new();
        let chosen: Rc<Cell<Option<gpui_kit::Bounds<Pixels>>>> = Rc::default();
        for (place, at) in self.found.iter().take(self.drawn).enumerate() {
            let own = &self.all[*at];
            if own.group != group {
                group = own.group;
                rows.push(el("h5").child(group).into());
            }
            let mark = match &own.mark {
                Mark::Icon(name) => icon(name, 16.),
                Mark::Print(mark, account) => print(mark, 17., *account),
            };
            let view = cx.entity();
            let row = el("button.item")
                .key(("found", place))
                .class_if(place == self.at, "on")
                .tab(false)
                .child(mark)
                .child(el("span").child(own.name.clone()))
                .children((!own.note.is_empty()).then(|| el("small").child(own.note.clone())))
                .children((!own.keys.is_empty()).then(|| el("kbd").child(own.keys.clone())))
                .press(move |press, window, cx| {
                    let apart = press.event.modifiers().secondary(cx);
                    let own = view.clone();
                    own.update(cx, |own, cx| own.run(place, apart, window, cx));
                });
            let row = match place == self.at {
                true => {
                    let chosen = chosen.clone();
                    row.lies(move |bounds, _, _| chosen.set(Some(bounds)))
                }
                false => row,
            };
            rows.push(row.into());
        }
        if self.found.is_empty() {
            rows.push(el("p.none").child("Nothing found.").into());
        }
        // The chosen one stays in sight, and what comes next is drawn as the list comes to its end.
        let (scroll, view, more) = (self.scroll.clone(), cx.weak_entity(), self.found.len());
        let (at, drawn) = (self.at, self.drawn);
        let last = window.use_keyed_state("palette-seen", cx, |_, _| usize::MAX);
        let follows = canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                let seen = scroll.bounds();
                if let Some(row) = chosen.get()
                    && *last.read(cx) != at
                {
                    last.update(cx, |last, _| *last = at);
                    let by = if row.top() < seen.top() {
                        seen.top() - row.top()
                    } else if row.bottom() > seen.bottom() {
                        seen.bottom() - row.bottom()
                    } else {
                        gpui_kit::px(0.)
                    };
                    if by != gpui_kit::px(0.) {
                        let mut offset = scroll.offset();
                        offset.y += by;
                        scroll.set_offset(offset);
                        window.refresh();
                    }
                }
                let left = scroll.max_offset().y + scroll.offset().y;
                if drawn < more && left < seen.size.height {
                    let view = view.clone();
                    window.defer(cx, move |_, cx| {
                        let _ = view.update(cx, |own, cx| {
                            own.drawn += AT_ONCE;
                            cx.notify();
                        });
                    });
                }
            },
        )
        .absolute();
        let list = el("div.found").role("listbox").says("Found").children(rows);
        scrolled_by("palette-found", &self.scroll.clone(), list, window, cx).still(follows)
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.field.focus_handle(cx);
        let standing = crate::ui::stands_with(&"palette-stands".into(), Some(&focus), window, cx);
        let lies: Rc<Cell<gpui_kit::Bounds<Pixels>>> = Rc::default();
        let (own, beside) = (lies.clone(), lies);
        let outside = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    let left = phase.bubble() && event.button == MouseButton::Left;
                    if left && !beside.get().contains(&event.position) {
                        shut(cx);
                    }
                });
            },
        )
        .absolute();
        let label = el("label").child(icon("search", 16.)).child(
            el("input")
                .key("command")
                .child(typed(&self.field, "Search or run")),
        );
        let list = self.list(window, cx);
        let panel = el("div.palette")
            .key("palette")
            .role("dialog")
            .says("Search or run")
            .track_focus(&standing.focus)
            .lies(move |bounds, _, _| own.set(bounds))
            .capture_key_down(cx.listener(|own, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => shut(cx),
                    "down" => own.step(true, cx),
                    "up" => own.step(false, cx),
                    "enter" => {
                        let apart = event.keystroke.modifiers.secondary(cx);
                        own.run(own.at, apart, window, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(label)
            .child(list);
        el("div.veil").occlude().beneath(outside).child(panel)
    }
}

#[cfg(test)]
mod tests;
