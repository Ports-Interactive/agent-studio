//! The dialog itself: the way to the folder shown, what it holds, and the keyboard over both.
mod drawn;

use super::{Entry, FolderAsk, Listing, NAME, Place, paths};
use crate::{
    kit::Opens,
    latest::{Latest, Question, Reads},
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

/// What is asked for: an environment, and a path there.
type Asked = (SharedString, SharedString);

/// The folders as they were listed last in this window, by what was asked for: they show at once as one opens them again,
/// and are read anew meanwhile.
#[derive(Default)]
struct Listed(HashMap<Asked, Rc<Listing>>);

impl Global for Listed {}

/// What was pressed before the folder asked for was there, and is done once it is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Waits {
    /// To open the first of what is found in it.
    Enter,
    /// To use it.
    Use,
}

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
    listing: Latest<Rc<Listing>>,
    reading: Option<Task<()>>,
    waits: Option<Waits>,
    /// The one asked for was never listed before: until it is, that one shows that one went from.
    loading: bool,
    /// Where one goes to most, by environment.
    places: HashMap<SharedString, Vec<Place>>,
    saving: Option<Task<()>>,
    error: Option<SharedString>,
    hidden: bool,
    filter: Entity<InputState>,
    query: String,
    /// What was written of the folder one went from, which stands there again where one comes to none.
    wrote: SharedString,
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
            listing: Latest::default(),
            reading: None,
            waits: None,
            loading: false,
            places: HashMap::new(),
            saving: None,
            error: None,
            hidden,
            filter,
            query: String::new(),
            wrote: SharedString::default(),
            lines: Vec::new(),
            rows: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            list: cx.focus_handle(),
            at: 0,
            opens: Opens::new(cx, |own: &mut Self| &mut own.opens),
        };
        match this.environment.is_empty() {
            true => this.opens.came(),
            false => this.ask(start, window, cx),
        }
        this.relist();
        this
    }

    fn environment(&self) -> Option<&Environment> {
        let mut environments = self.ask.environments.iter();
        environments.find(|place| place.id == self.environment)
    }

    fn busy(&self) -> bool {
        self.loading || self.saving.is_some()
    }

    fn home(&self) -> Option<&SharedString> {
        let places = self.places.get(&self.environment)?;
        let home = places.iter().find(|place| place.kind == "home");
        home.map(|home| &home.path)
    }

    /// Whether the folder that shows can be chosen, be it once its computer says that it is there.
    fn can_use(&self) -> bool {
        let shows = self.listing.shown();
        let shows = shows.is_some_and(|listing| listing.path == self.path);
        let waits = self.waits == Some(Waits::Use);
        shows && !waits && !self.busy() && self.listing.reads() != Reads::Failed
    }

    fn parent(&self) -> Option<SharedString> {
        let parent = self.listing.shown()?.parent.clone();
        parent.filter(|parent| !parent.is_empty() && !self.busy())
    }

    /// Goes to the folder at `path` on the computer that has it: nothing for the home folder.
    fn load(&mut self, path: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        // What was written was written of the folder one goes from. From here on it is of this one.
        self.wrote = self.filter.read(cx).value();
        self.writes(SharedString::default(), window, cx);
        // Typing right after opening a folder filters it.
        self.filter.focus_handle(cx).focus(window, cx);
        self.ask(path, window, cx);
    }

    /// Has the field hold `text`.
    fn writes(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.query = text.to_string();
        self.filter
            .update(cx, |filter, cx| filter.set_value(text, window, cx));
    }

    /// Asks for the folder at `path`, and for nothing that was asked before.
    fn ask(&mut self, path: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let environment = self.environment.clone();
        let model = cx.model().clone();
        let host = model.workspace.read(cx).host_of_environment(&environment);
        let asked = model.client.at::<Listing>(
            &host,
            "list_folders",
            json!({ "environmentId": environment, "path": path }),
        );
        let of = (environment, path.clone());
        let question = self.listing.asks();
        (self.error, self.waits) = (None, None);
        let known = cx.try_global::<Listed>();
        let known = known.and_then(|listed| listed.0.get(&of).cloned());
        self.loading = known.is_none();
        match known {
            Some(known) => {
                self.arrives(&known);
                self.listing.shows(known);
            }
            None => self.go(path),
        }
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let found = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.take(question, of, found, window, cx);
            });
        }));
        self.relist();
        cx.notify();
    }

    /// Takes what the computer answered to `question`. What was typed since, and the folder the keyboard is at, stay.
    fn take(
        &mut self,
        question: Question,
        of: Asked,
        found: Result<Listing, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = found.map(Rc::new);
        if let Ok(found) = &found {
            let listed = &mut cx.default_global::<Listed>().0;
            listed.insert(of, found.clone());
        }
        if !self.listing.is_last(&question) {
            return;
        }
        self.reading = None;
        self.opens.came();
        let came = std::mem::take(&mut self.loading);
        let waits = self.waits.take();
        match found {
            Ok(found) if came => {
                self.arrives(&found);
                self.listing.answers(question, Some(found));
                self.relist();
            }
            Ok(found) => {
                let found = match self.listing.shown() {
                    Some(shown) => Rc::new(in_order(shown, Listing::clone(&found))),
                    None => found,
                };
                match self.listing.shown() == Some(&found) {
                    true => drop(self.listing.answers(question, Some(found))),
                    false => self.relist_in_place(|own| {
                        own.listing.answers(question, Some(found));
                    }),
                }
            }
            Err(error) => {
                // One that was known shows as it was.
                self.listing.answers(question, None);
                self.error = Some(error.into());
                self.relist_in_place(|own| {
                    if came {
                        own.listing.forgets();
                        let wrote = std::mem::take(&mut own.wrote);
                        if own.query.is_empty() {
                            own.writes(wrote, window, cx);
                        }
                    }
                });
                return cx.notify();
            }
        }
        match waits {
            Some(Waits::Enter) => self.enters(window, cx),
            Some(Waits::Use) => self.accept(cx),
            None => {}
        }
        cx.notify();
    }

    /// Tells the way to `path`, whose end is in sight.
    fn go(&mut self, path: SharedString) {
        self.path = path;
        self.way.1.set(true);
    }

    /// The folder of `listing` is the one that shows.
    fn arrives(&mut self, listing: &Listing) {
        self.opens.came();
        self.go(listing.path.clone());
        if !listing.places.is_empty() {
            let places = listing.places.clone();
            self.places.insert(self.environment.clone(), places);
        }
    }

    fn typed_on(&mut self, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).value().to_string();
        if query != self.query {
            self.query = query;
            // Enter was for what was written by then.
            self.waits = self.waits.filter(|waits| *waits != Waits::Enter);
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
        match self.listing.shown() {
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
            None if self.loading => lines.push(Line::Loads),
            None if self.error.is_none() => {
                lines.extend(says("Choose a place, or paste a path.".into()));
            }
            None => {}
        }
        self.at = self.first(&lines).unwrap_or(0);
        self.rows.reset(lines.len());
        self.lines = lines;
    }

    /// The same after `change` to what is known of the folder that shows: the keyboard stays at the folder it is at, and the
    /// list where it is scrolled to. Both go by their paths, which are taken before others stand in their places.
    fn relist_in_place(&mut self, change: impl FnOnce(&mut Self)) {
        let (at, mut top) = (self.at, self.rows.logical_scroll_top());
        let [path, first] = [at, top.item_ix].map(|at| {
            let folder = self.folder_at(at);
            folder.map(|folder| folder.path.clone())
        });
        change(self);
        self.relist();
        let stands = |path: Option<&SharedString>| {
            let (path, mut all) = (path?, 0..self.lines.len());
            all.find(|at| self.folder_at(*at).is_some_and(|own| own.path == *path))
        };
        let (found, first) = (stands(path.as_ref()), stands(first.as_ref()));
        if let Some(at) = found.or(path.is_some().then_some(at)) {
            self.at = at.min(self.lines.len().saturating_sub(1));
        }
        top.item_ix = first.unwrap_or(top.item_ix);
        self.rows.scroll_to(top);
    }

    /// Where the folders begin among `lines`.
    fn first(&self, lines: &[Line]) -> Option<usize> {
        lines
            .iter()
            .position(|line| matches!(line, Line::Folder(_)))
    }

    fn folder_at(&self, at: usize) -> Option<&Entry> {
        match self.lines.get(at)? {
            Line::Folder(place) => self.listing.shown()?.entries.get(*place),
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
        self.listing.forgets();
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

    /// Uses the folder that shows, once its computer says that it is there.
    fn accept(&mut self, cx: &mut Context<Self>) {
        let Some(place) = self.environment().filter(|_| self.can_use()) else {
            return;
        };
        let Some(path) = self.listing.now().map(|now| now.path.clone()) else {
            self.waits = Some(Waits::Use);
            return cx.notify();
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

/// `found`, with what was `shown` already in the order it has there and the others after it: nothing takes the place of
/// what one is about to press. The next time it opens in its own order.
fn in_order(shown: &Listing, mut found: Listing) -> Listing {
    let was = shown.entries.iter().enumerate();
    let was: HashMap<_, _> = was.map(|(at, entry)| (&entry.path, at)).collect();
    let place = |entry: &Entry| was.get(&entry.path).copied().unwrap_or(usize::MAX);
    found.entries.sort_by_key(place);
    found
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

    /// Opens the path that is written, or the first folder by what is, of the one that was asked for last: until that is
    /// there, what shows is the one before it.
    fn enters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = !self.query.trim().is_empty();
        let first = self.first(&self.lines).filter(|_| typed);
        let path = match self.jumps() {
            Some(path) => Some(path),
            None if self.loading => {
                self.waits = typed.then_some(Waits::Enter);
                None
            }
            None => first.and_then(|at| Some(self.folder_at(at)?.path.clone())),
        };
        if let Some(path) = path {
            self.load(path, window, cx);
        }
    }

    fn filter_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.first(&self.lines);
        match event.keystroke.key.as_str() {
            "enter" => self.enters(window, cx),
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
