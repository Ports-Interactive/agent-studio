//! What the agent of the chat the window shows is given (ModelContext.svelte), while its lists show: what
//! was read last shows at once while it is read again, and stays when that fails.
use super::{
    is_running,
    parts::{Pressed as _, named, quiet, trouble},
    plugins::{self, Plugins},
    prompt::Prompt,
    servers::{Done, Servers},
    sizes::{self, Warning},
};
use crate::{
    client::Host,
    composer, format,
    kit::{self, Child, El, el, field, ib_of, icon, item, menu},
    model::{
        HasModel, Provider,
        sources::{Changed, Inventory, Kind, Selection, Source, Standing},
    },
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, SharedString, Task, Window,
    base::input::InputState,
};
use std::{path::PathBuf, sync::Arc};

/// From how many on a list has a field to find by.
const LONG: usize = 9;

/// One of the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Of(Kind),
    Plugins,
    /// The instructions its session recorded.
    Prompt,
}

impl List {
    pub const ALL: [Self; 7] = [
        Self::Of(Kind::Instructions),
        Self::Of(Kind::Skills),
        Self::Of(Kind::Mcps),
        Self::Of(Kind::Memories),
        Self::Of(Kind::Hooks),
        Self::Plugins,
        Self::Prompt,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Of(Kind::Instructions) => "Instructions",
            Self::Of(Kind::Skills) => "Skills",
            Self::Of(Kind::Mcps) => "Servers",
            Self::Of(Kind::Memories) => "Memories",
            Self::Of(Kind::Hooks) => "Hooks",
            Self::Plugins => "Plugins",
            Self::Prompt => "Recorded prompt",
        }
    }

    pub fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|list| list.name() == name)
    }
}

/// What a list that is more than what was found keeps while it shows.
enum Page {
    List,
    Prompt(Entity<Prompt>),
    Plugins(Entity<Plugins>),
    Servers(Entity<Servers>),
}

pub struct Reads {
    pub selection: Selection,
    inventory: Option<Arc<Inventory>>,
    loading: bool,
    error: Option<SharedString>,
    list: Option<List>,
    page: Page,
    search: Option<Entity<InputState>>,
    /// The skill being turned on or off.
    changing: Option<SharedString>,
    _reading: Option<Task<()>>,
}

impl Reads {
    /// What the agent of the chat the window shows is given, read once what was changed in the chat is
    /// saved: its computer reads the chat from there.
    pub fn new(cx: &mut App) -> Option<Entity<Self>> {
        let model = cx.model().clone();
        let selection = Selection::next(model.workspace.read(cx), model.next.read(cx), cx)?;
        Some(cx.new(|cx| {
            cx.observe(&model.next, |reads: &mut Self, _, cx| reads.follow(cx))
                .detach();
            cx.observe(&model.workspace, |reads, _, cx| reads.follow(cx))
                .detach();
            cx.subscribe(&model.sources, |reads, _, _: &Changed, cx| reads.read(cx))
                .detach();
            let mut reads = Self {
                inventory: model.sources.read(cx).known(&selection),
                selection,
                loading: false,
                error: None,
                list: None,
                page: Page::List,
                search: None,
                changing: None,
                _reading: None,
            };
            reads.read(cx);
            reads
        }))
    }

    /// Goes on with what the next message goes with now, once that is something else.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let now = Selection::next(model.workspace.read(cx), model.next.read(cx), cx);
        match now {
            Some(now) if now != self.selection => {
                self.selection = now;
                self.changing = None;
                self.page = Page::List;
                self.list = None;
                self.read(cx);
            }
            _ => cx.notify(),
        }
    }

    /// Reads the inventory again, with what is known of it shown meanwhile.
    fn read(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        self.inventory = model.sources.read(cx).known(&self.selection);
        self.error = None;
        self.loading = true;
        let saved = model.workspace.read(cx).saved();
        let selection = self.selection.clone();
        self._reading = Some(cx.spawn(async move |reads, cx| {
            saved.await;
            let sources = model.sources.clone();
            let reading = sources.update(cx, |sources, cx| sources.read(&selection, cx));
            let read = reading.await;
            let _ = reads.update(cx, |reads, cx| {
                reads.loading = false;
                match read {
                    Ok(inventory) => reads.inventory = Some(inventory),
                    Err(error) => reads.error = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// How many a list holds, where that is known.
    pub fn count(&self, list: List, cx: &App) -> Option<usize> {
        match list {
            List::Of(kind) => Some(self.inventory.as_ref()?.of(kind).count()),
            List::Plugins => match &self.page {
                Page::Plugins(plugins) => plugins.read(cx).count(),
                _ => None,
            },
            List::Prompt => None,
        }
    }

    /// The instruction files that are large, or that the agent reads only part of.
    pub fn warnings(&self, cx: &App) -> Vec<Warning> {
        let inventory = self.inventory.as_ref();
        inventory.map_or(Vec::new(), |own| sizes::shown(own, &self.selection, cx))
    }

    /// The profile of the CLI that was read, and when.
    pub fn from(&self) -> Option<(SharedString, format::Millis)> {
        let own = self.inventory.as_ref()?;
        (!own.profile.is_empty()).then(|| (own.profile.clone(), own.checked_at))
    }

    pub fn running(&self, cx: &App) -> bool {
        is_running(self.selection.chat.as_deref(), cx)
    }

    /// Shows `list` from its beginning.
    fn show(&mut self, list: List, cx: &mut Context<Self>) {
        let selection = self.selection.clone();
        self.list = Some(list);
        self.search = None;
        self.page = match list {
            List::Prompt => Page::Prompt(cx.new(|cx| Prompt::new(selection, cx))),
            List::Plugins => Page::Plugins(cx.new(|cx| Plugins::new(selection, cx))),
            List::Of(Kind::Mcps) => {
                let servers = cx.new(|cx| Servers::new(selection, cx));
                cx.subscribe(&servers, |reads, _, _: &Done, cx| reads.read(cx))
                    .detach();
                Page::Servers(servers)
            }
            List::Of(_) => Page::List,
        };
        // What was read before shows until its files were looked at again.
        if self.inventory.is_some() && !self.loading {
            let reads = cx.entity();
            cx.defer(move |cx| reads.update(cx, |reads, cx| reads.read(cx)));
        }
    }

    /// Turns a skill of Codex's on or off in the selected profile.
    fn turn_skill(&mut self, path: SharedString, on: bool, cx: &mut Context<Self>) {
        self.changing = Some(path.clone());
        self.error = None;
        let action = plugins::Action::Skill { path, enabled: on };
        let changed = plugins::manage(&self.selection, action, cx);
        let of = self.selection.clone();
        cx.spawn(async move |reads, cx| {
            let changed = changed.await;
            let _ = reads.update(cx, |reads, cx| {
                if reads.selection == of {
                    reads.changing = None;
                    if let Err(error) = changed {
                        reads.error = Some(error);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The field that finds one of a long list, and what is sought in lower case.
    fn finds(
        &mut self,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Option<El>, String) {
        if count <= LONG && self.search.is_none() {
            return (None, String::new());
        }
        let search = self.search.get_or_insert_with(|| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
            cx.observe(&search, |_, _, cx| cx.notify()).detach();
            search
        });
        let sought = search.read(cx).value().to_lowercase();
        (Some(field(search, "Find")), sought)
    }

    /// The path of a file on this computer, if it is one.
    fn local(&self, path: &str, cx: &App) -> Option<PathBuf> {
        let workspace = cx.model().workspace.read(cx);
        let host = workspace.host_of(self.selection.connection.as_deref());
        // A path of a distribution is none Windows knows.
        let own = path.contains(":\\") || !cfg!(windows) && path.starts_with('/');
        (host == Host::Here && own).then(|| PathBuf::from(path))
    }

    /// What a file's row offers.
    fn file_menu(
        path: SharedString,
        local: Option<PathBuf>,
        dismiss: Option<Warning>,
        press: &kit::Press,
        window: &mut Window,
        cx: &mut App,
    ) {
        menu("file", press).ends().label("This file").open(
            move |_, _| {
                let mut all: Vec<Child> = Vec::new();
                if let Some(local) = &local {
                    let (opens, shows) = (local.clone(), local.clone());
                    let open = item("Open in the editor").icon("external-link");
                    all.push(open.press(move |_, cx| cx.open_with_system(&opens)).into());
                    let show = item("Show in its folder").icon("folder");
                    all.push(show.press(move |_, cx| cx.reveal_path(&shows)).into());
                }
                let copied = path.clone();
                let copy = item("Copy the path").icon("copy").press(move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
                    kit::tell("Copied.", cx);
                });
                all.push(copy.into());
                if let Some(warning) = dismiss.clone() {
                    all.push(el("hr").into());
                    let quiet = item("It may be this large")
                        .icon("bell")
                        .press(move |_, cx| {
                            sizes::dismiss(std::slice::from_ref(&warning), cx);
                        });
                    all.push(quiet.into());
                }
                all
            },
            window,
            cx,
        );
    }

    /// An instruction file, a memory or a hook.
    fn file(&self, entry: &Source, warning: Option<&Warning>, cx: &App) -> El {
        let size = entry.bytes.map(format::bytes);
        let stands = match entry.status {
            Standing::Discovered | Standing::Reported => None,
            status => Some(status.name().to_owned()),
        };
        let cut = warning.map(|warning| match warning.cut {
            Some(cut) => cut.text(),
            None => format!(
                "Large, about {} tokens",
                kit::tokens(sizes::tokens(warning.chars))
            ),
        });
        let parts = [Some(entry.scope.to_string()), stands, cut];
        let parts: Vec<String> = parts
            .into_iter()
            .flatten()
            .filter(|own| !own.is_empty())
            .collect();
        let mark = match warning {
            Some(warning) => icon("triangle-alert", 15.).style(match warning.cut {
                Some(_) => "color:var(--danger)",
                None => "color:var(--warning)",
            }),
            None => icon("file-text", 15.),
        };
        let title = match entry.detail.is_empty() {
            true => entry.path.to_string(),
            false => format!("{}\n{}", entry.path, entry.detail),
        };
        let (path, local) = (entry.path.clone(), self.local(&entry.path, cx));
        let dismiss = warning.filter(|warning| warning.cut.is_none()).cloned();
        el("button.line")
            .key(SharedString::from(format!(
                "{:?}/{}/{}",
                entry.kind, entry.path, entry.name
            )))
            .title(title)
            .child(mark)
            .child(named(entry.name.clone(), parts.join(", ")))
            .children(size.map(|size| el("small").child(size)))
            .press(move |press, window, cx| {
                Self::file_menu(
                    path.clone(),
                    local.clone(),
                    dismiss.clone(),
                    press,
                    window,
                    cx,
                );
            })
    }

    /// A skill: used with the next message, and one of Codex's turned on or off.
    fn skill(&self, entry: &Source, running: bool, cx: &mut Context<Self>) -> El {
        let on = entry.status != Standing::Disabled;
        let under = match entry.detail.is_empty() {
            true => entry.scope.clone(),
            false => entry.detail.clone(),
        };
        let uses = entry.clone();
        let own = el("div.line")
            .key(SharedString::from(format!(
                "skill/{}/{}",
                entry.path, entry.name
            )))
            .title(entry.path.clone())
            .child(named(entry.name.clone(), under));
        let (path, local) = (entry.path.clone(), self.local(&entry.path, cx));
        let more = ib_of("ellipsis", 14., "More")
            .key(SharedString::from(format!("skill/{}/more", entry.path)))
            .says(format!("More of {}", entry.name))
            .press(move |press, window, cx| {
                Self::file_menu(path.clone(), local.clone(), None, press, window, cx);
            });
        let own = match self.selection.provider == Provider::Gemini {
            true => own,
            false => own.child(
                el("button.quiet")
                    .key(SharedString::from(format!("skill/{}/use", entry.path)))
                    .says(format!("Use {}", entry.name))
                    .disabled(!on)
                    .child("Use")
                    .press(move |_, _, cx| {
                        let quoted = |text: &str| serde_json::to_string(text).unwrap_or_default();
                        let (name, path) = (quoted(&uses.name), quoted(&uses.path));
                        let text = format!("Use the skill {name} at {path} for this request.\n\n");
                        composer::prepend(&text, cx);
                        composer::focus(cx);
                    }),
            ),
        };
        let own = own.child(more);
        let known = matches!(entry.status, Standing::Reported | Standing::Disabled);
        if self.selection.provider != Provider::Codex || !known {
            return own;
        }
        let path = entry.path.clone();
        let held = running || self.loading || self.changing.is_some();
        own.child(
            checked(&entry.name, on, held).press(
                cx.pressed(move |reads: &mut Self, cx| reads.turn_skill(path.clone(), !on, cx)),
            ),
        )
    }

    /// What was found of `kind`.
    fn found(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) -> Vec<Child> {
        let mut all: Vec<Child> = Vec::new();
        let inventory = self.inventory.clone();
        let own: Vec<Source> = inventory.map_or(Vec::new(), |own| own.of(kind).cloned().collect());
        let (field, sought) = self.finds(own.len(), window, cx);
        all.extend(field.map(Child::from));
        let has = |entry: &&Source| {
            let of = [&entry.name, &entry.path, &entry.scope, &entry.detail];
            let of = of.map(|part| part.as_ref()).join(" ").to_lowercase();
            sought.is_empty() || of.contains(&sought)
        };
        let listed: Vec<&Source> = own.iter().filter(has).collect();
        if listed.is_empty() {
            let says = match () {
                () if self.loading && self.inventory.is_none() => "Reading…",
                () if !sought.is_empty() => "Nothing found.",
                () if kind == Kind::Hooks && self.selection.provider == Provider::Gemini => {
                    "This agent tells of none."
                }
                () => "None.",
            };
            all.push(quiet(says).into());
        }
        let running = self.running(cx);
        let warnings = self.warnings(cx);
        for entry in listed {
            all.push(match kind {
                Kind::Skills => self.skill(entry, running, cx).into(),
                _ => {
                    let warning = warnings.iter().find(|own| own.path == entry.path);
                    self.file(entry, warning, cx).into()
                }
            });
        }
        all
    }

    /// The list `list`, as it stands inside the side panel.
    pub fn draw(&mut self, list: List, window: &mut Window, cx: &mut Context<Self>) -> Vec<Child> {
        if self.list != Some(list) {
            self.show(list, cx);
        }
        let running = self.running(cx);
        let mut all: Vec<Child> = Vec::new();
        all.extend(self.error.clone().map(|error| Child::from(trouble(error))));
        let page = match &self.page {
            Page::List => None,
            Page::Prompt(page) => Some(page.update(cx, |page, cx| page.draw(cx))),
            Page::Plugins(page) => Some(page.update(cx, |page, cx| page.draw(running, window, cx))),
            Page::Servers(page) => {
                let found = self.inventory.as_ref();
                let found = found.map(|found| found.of(Kind::Mcps).cloned().collect());
                let (found, loading) = (found.unwrap_or_default(), self.loading);
                Some(page.update(cx, |page, cx| page.draw(found, loading, window, cx)))
            }
        };
        match (page, list) {
            (Some(page), _) => all.extend(page),
            (None, List::Of(kind)) => all.extend(self.found(kind, window, cx)),
            _ => {}
        }
        if list == List::Prompt || list == List::Plugins {
            return all;
        }
        if let Some(inventory) = self.inventory.clone() {
            let more = inventory
                .truncated
                .then(|| "There may be more than these.".into());
            let notes = more.into_iter().chain(inventory.notes.iter().cloned());
            all.extend(notes.map(|note: SharedString| Child::from(quiet(note))));
        }
        if self.error.is_some() {
            let again = el("button.soft")
                .key("reads/again")
                .child("Read again")
                .press(cx.pressed(|reads: &mut Self, cx| reads.read(cx)));
            all.push(el("div.acts").child(again).into());
        }
        all
    }
}

/// A box that is ticked, for what is on or off.
pub fn checked(name: &str, on: bool, held: bool) -> El {
    el("input")
        .key(SharedString::from(format!("on/{name}")))
        .attr("type", "checkbox")
        .role("checkbox")
        .says(name.to_owned())
        .checked(on)
        .aria(on)
        .disabled(held)
}
