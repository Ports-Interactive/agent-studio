//! The dialog itself: the way to the folder shown, what it holds, and the keyboard over both.
mod drawn;

use super::{Entry, FolderAsk, Listing, NAME, Place, paths};
use crate::{
    kit::Opens,
    model::{HasModel, Location, settings::Environment},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, Global, KeyDownEvent,
    ListAlignment, ListState, ScrollHandle, SharedString, Task, Window, base::input::InputState,
    px,
};
use serde_json::json;
use std::{cell::Cell, collections::HashMap, rc::Rc};

/// Whether hidden folders show, as this device keeps it.
const HIDDEN: &str = "studio-folder-browser-hidden";
/// How much more of a long list than shows is laid out.
const OVERDRAW: f32 = 200.;

/// The folders as they were listed last in this window, by their environment and the path that was asked for: they show
/// at once as one opens them again, and are read anew meanwhile.
#[derive(Default)]
struct Listed(HashMap<(SharedString, SharedString), Listing>);

impl Global for Listed {}

/// A row of the list.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    /// The path the filter holds, to open.
    Jump(SharedString),
    /// The folder at this place of the listing.
    Folder(usize),
    /// Why there are none.
    Says(SharedString),
    Loads,
}

pub struct FolderDialog {
    ask: FolderAsk,
    runs: Option<SharedString>,
    recent: Vec<Location>,
    /// The environment whose folders show, by its id.
    environment: SharedString,
    /// The folder asked for, whose way is told even where it could not be opened.
    path: SharedString,
    /// Where the way to it is scrolled to, and whether that goes to its end as it is laid out next.
    way: (ScrollHandle, Rc<Cell<bool>>),
    listing: Option<Listing>,
    /// Where one goes to most, by environment.
    places: HashMap<SharedString, Vec<Place>>,
    loading: Option<Task<()>>,
    /// The folder that shows is read again.
    reading: Option<Task<()>>,
    saving: Option<Task<()>>,
    error: Option<SharedString>,
    hidden: bool,
    filter: Entity<InputState>,
    query: String,
    lines: Vec<Line>,
    rows: ListState,
    list: FocusHandle,
    /// The line the keyboard is at.
    at: usize,
    opens: Opens,
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(NAME, cx));
}

impl FolderDialog {
    pub fn new(
        ask: FolderAsk,
        runs: Option<SharedString>,
        recent: Vec<Location>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let says = "Filter, or paste a path";
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(says));
        cx.observe(&filter, |this, _, cx| this.typed_on(cx))
            .detach();
        let from = ask.from.as_ref();
        let of = |place: &Environment| {
            from.filter(|from| {
                from.environment_id == place.id && from.computer_id == place.computer_id
            })
        };
        let mut environments = ask.environments.iter();
        let shown = environments.clone().find(|place| of(place).is_some());
        let shown = shown.or_else(|| environments.next());
        let start = shown.and_then(of).map(|from| from.path.clone());
        let start = start.unwrap_or_default();
        let environment = shown.map(|place| place.id.clone()).unwrap_or_default();
        let hidden = cx.model().device.read(cx).get(HIDDEN) == Some("1");
        let mut this = Self {
            ask,
            runs,
            recent,
            environment,
            path: SharedString::default(),
            way: Default::default(),
            listing: None,
            places: HashMap::new(),
            loading: None,
            reading: None,
            saving: None,
            error: None,
            hidden,
            filter,
            query: String::new(),
            lines: Vec::new(),
            rows: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            list: cx.focus_handle(),
            at: 0,
            opens: Opens::new(cx, |own: &mut Self| &mut own.opens),
        };
        match this.environment.is_empty() {
            true => this.opens.came(),
            false => this.load(start, window, cx),
        }
        this.relist();
        this
    }

    fn environment(&self) -> Option<&Environment> {
        let mut environments = self.ask.environments.iter();
        environments.find(|place| place.id == self.environment)
    }

    fn busy(&self) -> bool {
        self.loading.is_some() || self.saving.is_some()
    }

    fn home(&self) -> Option<&SharedString> {
        let places = self.places.get(&self.environment)?;
        let home = places.iter().find(|place| place.kind == "home");
        home.map(|home| &home.path)
    }

    /// The folder open now, where it can be chosen.
    fn usable(&self) -> Option<&SharedString> {
        let listing = self.listing.as_ref()?;
        (!self.busy() && self.path == listing.path).then_some(&listing.path)
    }

    fn parent(&self) -> Option<SharedString> {
        let parent = self.listing.as_ref()?.parent.clone();
        parent.filter(|parent| !parent.is_empty() && !self.busy())
    }

    /// Opens the folder at `path` on the computer that has it: nothing for the home folder.
    fn load(&mut self, path: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let environment = self.environment.clone();
        let model = cx.model().clone();
        let host = model.workspace.read(cx).host_of_environment(&environment);
        let asked = model.client.at::<Listing>(
            &host,
            "list_folders",
            json!({ "environmentId": environment, "path": path }),
        );
        let of = (environment, path.clone());
        self.error = None;
        let known = cx.try_global::<Listed>();
        let known = known.and_then(|listed| listed.0.get(&of).cloned());
        let shows = known.is_some();
        match known {
            Some(known) => self.loaded(Ok(known), window, cx),
            None => self.go(path),
        }
        // One opened after it takes its place.
        let reading = cx.spawn_in(window, async move |this, cx| {
            let found = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Ok(found) = &found {
                    let listed = &mut cx.default_global::<Listed>().0;
                    listed.insert(of, found.clone());
                }
                match found {
                    // What was typed since, and the line the keyboard is at, stay.
                    Ok(found) if shows => this.anew(found, cx),
                    found => this.loaded(found, window, cx),
                }
            });
        });
        match shows {
            true => self.reading = Some(reading),
            false => self.loading = Some(reading),
        }
        self.relist();
        cx.notify();
    }

    /// The folder that shows was read again.
    fn anew(&mut self, found: Listing, cx: &mut Context<Self>) {
        self.reading = None;
        if self.listing.as_ref() == Some(&found) {
            return;
        }
        let at = self.at;
        self.listing = Some(found);
        self.relist();
        self.at = at.min(self.lines.len().saturating_sub(1));
        cx.notify();
    }

    /// Tells the way to `path`, whose end is in sight.
    fn go(&mut self, path: SharedString) {
        self.path = path;
        self.way.1.set(true);
    }

    fn loaded(
        &mut self,
        found: Result<Listing, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        (self.loading, self.reading) = (None, None);
        self.opens.came();
        match found {
            Ok(listing) => {
                self.go(listing.path.clone());
                if !listing.places.is_empty() {
                    let places = listing.places.clone();
                    self.places.insert(self.environment.clone(), places);
                }
                self.listing = Some(listing);
                self.query.clear();
                self.filter
                    .update(cx, |filter, cx| filter.set_value("", window, cx));
                // Typing right after opening a folder filters it.
                self.filter.focus_handle(cx).focus(window, cx);
            }
            Err(error) => {
                self.listing = None;
                self.error = Some(error.into());
            }
        }
        self.relist();
        cx.notify();
    }

    fn typed_on(&mut self, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).value().to_string();
        if query != self.query {
            self.query = query;
            self.relist();
        }
        cx.notify();
    }

    /// The path the filter holds, where it is one.
    fn jumps(&self) -> Option<SharedString> {
        let home = self.home().map(|home| home.as_ref());
        let path = paths::expand_home(&self.query, home);
        paths::is_absolute(&path).then(|| path.into())
    }

    /// Lists the rows for what is open and what was typed.
    fn relist(&mut self) {
        let jump = self.jumps();
        let mut lines = Vec::new();
        lines.extend(jump.clone().map(Line::Jump));
        let says = |text: String| Some(Line::Says(text.into()));
        match &self.listing {
            Some(listing) => {
                let entries = &listing.entries;
                let folders = paths::filtered(entries, &self.query, self.hidden);
                if folders.is_empty() {
                    lines.extend(match () {
                        () if !self.query.is_empty() && jump.is_none() => {
                            says("Nothing by that name.".into())
                        }
                        () if entries.is_empty() => says("No folders inside.".into()),
                        () if jump.is_none() => says("All of its folders are hidden.".into()),
                        () => None,
                    });
                }
                lines.extend(folders.into_iter().map(Line::Folder));
            }
            None if self.loading.is_some() => lines.push(Line::Loads),
            None if self.error.is_none() => {
                lines.extend(says("Choose a place, or paste a path.".into()));
            }
            None => {}
        }
        self.at = self.first(&lines).unwrap_or(0);
        self.rows.reset(lines.len());
        self.lines = lines;
    }

    /// Where the folders begin among `lines`.
    fn first(&self, lines: &[Line]) -> Option<usize> {
        lines
            .iter()
            .position(|line| matches!(line, Line::Folder(_)))
    }

    fn folder_at(&self, at: usize) -> Option<&Entry> {
        match self.lines.get(at)? {
            Line::Folder(place) => self.listing.as_ref()?.entries.get(*place),
            _ => None,
        }
    }

    fn choose_environment(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == self.environment {
            return;
        }
        self.environment = id;
        self.listing = None;
        self.query.clear();
        self.filter
            .update(cx, |filter, cx| filter.set_value("", window, cx));
        self.load(SharedString::default(), window, cx);
    }

    fn show_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        self.hidden = hidden;
        let kept = if hidden { "1" } else { "0" };
        let device = cx.model().device.clone();
        device.update(cx, |device, cx| device.set(HIDDEN, Some(kept.into()), cx));
        self.relist();
        cx.notify();
    }

    /// Puts the path of the folder that is open into the field, to be changed.
    fn edit_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let path = self.path.clone();
        self.filter.update(cx, |filter, cx| {
            filter.set_value(path, window, cx);
            filter.select_all(window, cx);
        });
        self.filter.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        let (Some(path), Some(place)) = (self.usable().cloned(), self.environment()) else {
            return;
        };
        let location = Location {
            computer_id: place.computer_id.clone(),
            environment_id: place.id.clone(),
            execution_environment_id: self.runs.clone().filter(|runs| *runs != place.id),
            path,
        };
        self.error = None;
        let taken = (self.ask.choose)(location, cx);
        self.saving = Some(cx.spawn(async move |this, cx| {
            let taken = taken.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = None;
                match taken {
                    Ok(()) => close(cx),
                    Err(error) => this.error = Some(error.into()),
                }
                this.relist();
                cx.notify();
            });
        }));
        cx.notify();
    }
}

/// The keyboard.
impl FolderDialog {
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "l" if (held.control || held.platform) && !held.shift => self.edit_path(window, cx),
            "up" if held.alt => match self.parent() {
                Some(parent) => self.load(parent, window, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
    }

    fn filter_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.first(&self.lines);
        match event.keystroke.key.as_str() {
            "enter" => {
                let typed = !self.query.trim().is_empty();
                let folder = first.filter(|_| typed).and_then(|at| self.folder_at(at));
                let folder = folder.map(|folder| folder.path.clone());
                if let Some(path) = self.jumps().or(folder) {
                    self.load(path, window, cx);
                }
            }
            "down" => {
                if let Some(first) = first {
                    self.at = first;
                    self.rows.scroll_to_reveal_item(first);
                    self.list.focus(window, cx);
                }
            }
            "backspace" if self.query.is_empty() => match self.parent() {
                Some(parent) => self.load(parent, window, cx),
                None => return,
            },
            "escape" if !self.query.is_empty() => {
                self.filter
                    .update(cx, |filter, cx| filter.set_value("", window, cx));
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn list_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        let Some(first) = self.first(&self.lines) else {
            return;
        };
        let last = self.lines.len() - 1;
        let page = self.rows.viewport_bounds().size.height * 0.875;
        match event.keystroke.key.as_str() {
            _ if held.alt || held.control || held.platform => return,
            "up" if self.at <= first => self.filter.focus_handle(cx).focus(window, cx),
            "up" => self.at -= 1,
            "down" => self.at = (self.at + 1).min(last),
            "home" => self.at = first,
            "end" => self.at = last,
            "pageup" | "pagedown" => {
                let down = event.keystroke.key == "pagedown";
                self.rows.scroll_by(if down { page } else { -page });
                cx.stop_propagation();
                return cx.notify();
            }
            "backspace" => {
                if let Some(parent) = self.parent() {
                    self.load(parent, window, cx);
                }
            }
            "enter" | "space" => {
                let folder = self.folder_at(self.at).map(|folder| folder.path.clone());
                if let Some(path) = folder.filter(|_| !self.busy()) {
                    self.load(path, window, cx);
                }
            }
            _ => return,
        }
        self.rows.scroll_to_reveal_item(self.at);
        cx.stop_propagation();
        cx.notify();
    }
}
