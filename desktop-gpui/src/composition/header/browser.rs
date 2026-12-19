//! Project browser. Listings belong to a scratch, environment and request.
//! Only the most recent response may change the dialog or enable selection.
use super::*;

#[path = "browser_view.rs"]
mod view;
use paths::{Listing, Place};
type QueryTask = gpui_kit::Task<()>;

pub(super) struct Browser {
    chat: String,
    computer: String,
    name: String,
    environment: String,
    environments: Entity<Picker>,
    path: String,
    filter: Entity<InputState>,
    editor: Entity<InputState>,
    editing: bool,
    pending: Option<String>,
    error: String,
    places: HashMap<String, Vec<Place>>,
    recent: Vec<Location>,
    listing: Option<Arc<Listing>>,
    visible: Vec<usize>,
    query: String,
    filter_task: Option<QueryTask>,
    choose_first: bool,
    cursor: Option<usize>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    _keys: Subscription,
}
impl Browser {
    pub(super) fn open(&self, cx: &App) -> bool {
        self.environments.read(cx).is_open()
    }
    fn valid(&self, ws: &Workspace) -> bool {
        ws.page == Page::Chats
            && ws.panel == Some(Panel::Folder)
            && ws.active == self.chat
            && ws.location_enabled()
            && ws
                .store
                .meta
                .fleet
                .environment(&self.environment)
                .is_some_and(|env| env.computer_id == self.computer)
    }
    fn places(&self) -> &[Place] {
        self.places
            .get(&self.environment)
            .map_or(&[], Vec::as_slice)
    }
    fn home(&self) -> Option<&str> {
        self.places()
            .iter()
            .find(|p| p.kind == "home")
            .map(|p| p.path.as_str())
    }
    fn jump(&self) -> Option<String> {
        let path = paths::expanded(&self.query, self.home());
        paths::absolute(&path).then_some(path)
    }
    fn parent(&self) -> Option<String> {
        self.listing.as_ref()?.parent.clone()
    }
    fn entry(&self, index: usize) -> Option<&paths::Entry> {
        self.listing
            .as_ref()?
            .entries
            .get(*self.visible.get(index)?)
    }
    fn selected(&self) -> Option<Location> {
        let dir = self.listing.as_ref()?;
        if self.pending.is_some() || self.path != dir.path {
            return None;
        }
        Some(Location {
            computer_id: self.computer.clone(),
            environment_id: self.environment.clone(),
            path: dir.path.clone(),
            ..Default::default()
        })
    }
    fn reset_filter(&mut self) {
        self.cursor = None;
        self.filter_task = None;
        self.choose_first = false;
        self.visible.clear();
        self.scroll = UniformListScrollHandle::new();
    }
    fn step(&mut self, index: usize, w: &mut Window, cx: &mut Context<Studio>) {
        if self.visible.is_empty() {
            return;
        }
        let index = index.min(self.visible.len() - 1);
        self.cursor = Some(index);
        self.focus.focus(w, cx);
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }
}
impl Studio {
    pub(in crate::workspace::composition) fn folder_probe(&self) -> Value {
        self.browser().map_or(Value::Null, |d| {
            json!({
                "loading":d.pending.is_some(),"count":d.visible.len(),
                "canUse":d.selected().is_some(),"error":!d.error.is_empty(),
                "filtering":d.filter_task.is_some(),"editing":d.editing,
                "cursor":d.cursor,"hasParent":d.parent().is_some(),
                "hidden":self.ws().writing.header.prefs.hidden
            })
        })
    }
    fn browser(&self) -> Option<&Browser> {
        self.ws()
            .writing
            .header
            .dialog
            .as_ref()
            .filter(|d| d.valid(self.ws()))
    }
    fn browser_mut(&mut self) -> Option<&mut Browser> {
        self.browser()?;
        self.ws_mut().writing.header.dialog.as_mut()
    }
    pub(in crate::workspace) fn open_browser(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let fleet = &ws.store.meta.fleet;
        let Some(computer) = location::computers(fleet)
            .into_iter()
            .find(|row| row.id == ws.computer_id())
            .filter(|_| ws.location_enabled())
        else {
            self.dismiss_panel(w, cx);
            self.warn("Select a computer.", cx);
            return;
        };
        let available = computer.folders(fleet);
        let initial = ws.location();
        let Some(env) = available
            .iter()
            .find(|e| initial.is_some_and(|p| p.environment_id == e.id))
            .or_else(|| available.first())
        else {
            self.dismiss_panel(w, cx);
            self.warn("No folder environment.", cx);
            return;
        };
        let choices = available
            .iter()
            .map(|e| Choice::new(e.id.clone(), e.name.clone()).icon("hard-drive"))
            .collect();
        let path = initial
            .filter(|p| p.computer_id == computer.computer_id && p.environment_id == env.id)
            .map(|p| p.path.clone())
            .unwrap_or_default();
        let environments = cx.new(|cx| {
            let mut menu = Picker::new("Folder environment", w, cx)
                .width(280.)
                .render_leading(|_| icons::draw(glyphs::glyph("hard-drive"), 14., palette().muted));
            menu.set_options(choices, &env.id, cx);
            menu
        });
        let filter = cx.new(|cx| InputState::new(w, cx).placeholder("Filter or paste a path"));
        let editor = cx.new(|cx| InputState::new(w, cx).placeholder("Enter an absolute path"));
        cx.subscribe_in(&filter, w, |s, source, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change)
                && s.browser().is_some_and(|d| &d.filter == source)
            {
                s.filter_folders(w, cx);
            }
        })
        .detach();
        cx.subscribe_in(&environments, w, |s, source, e: &Picked, w, cx| {
            if s.browser()
                .is_some_and(|d| &d.environments == source && d.environment != e.id.as_ref())
                && let Some(env) = s.ws().store.meta.fleet.environment(&e.id)
            {
                let environment = env.id.clone();
                if let Some(d) = s.browser_mut() {
                    d.environment = environment;
                    d.editing = false;
                    d.listing = None;
                    d.environments
                        .update(cx, |p, cx| p.set_selected(&d.environment, cx));
                    d.filter.update(cx, |f, cx| f.set_value("", w, cx));
                }
                s.load_folder(String::new(), w, cx);
            }
        })
        .detach();
        // The workspace interceptor intentionally leaves these keys to text
        // fields. The browser needs them only while its own modal is alive.
        let owner = cx.weak_entity();
        let window = w.window_handle().window_id();
        let shortcuts = cx.intercept_keystrokes(move |event, w, app| {
            let key = &event.keystroke;
            if w.window_handle().window_id() != window {
                return;
            }
            if (key.modifiers.alt && key.key == "up")
                || (key.modifiers.platform && key.key.eq_ignore_ascii_case("l"))
                || (!key.modifiers.control
                    && !key.modifiers.platform
                    && matches!(key.key.as_str(), "space" | "backspace"))
            {
                let _ = owner.update(app, |s, cx| {
                    if s.browser().is_some_and(|d| !d.open(cx)) {
                        s.browser_key(key, w, cx);
                    }
                });
            }
        });
        let dialog = Browser {
            _keys: shortcuts,
            chat: ws.active.clone(),
            computer: computer.computer_id.to_owned(),
            name: computer.name.to_owned(),
            environment: env.id.clone(),
            environments,
            path: String::new(),
            filter,
            editor,
            editing: false,
            pending: None,
            error: String::new(),
            places: HashMap::new(),
            recent: ws.known_projects(),
            listing: None,
            visible: vec![],
            query: String::new(),
            filter_task: None,
            choose_first: false,
            cursor: None,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
        };
        self.ws_mut().writing.header.dialog = Some(dialog);
        self.load_folder(path, w, cx);
    }
    fn load_folder(&mut self, path: String, w: &mut Window, cx: &mut Context<Self>) {
        let session = self.session;
        let serial = new_id();
        let Some(browser) = self.browser_mut() else {
            return;
        };
        browser.pending = Some(serial.clone());
        browser.path = path;
        browser.error.clear();
        browser.reset_filter();
        browser.listing = None;
        let args = json!({"environmentId":browser.environment,"path":browser.path});
        self.request("list_folders", args, w, cx, move |s, result, w, cx| {
            if s.session != session
                || !s
                    .browser()
                    .is_some_and(|d| d.pending.as_ref() == Some(&serial))
            {
                return;
            }
            let parse = cx.background_executor().spawn(async move {
                let mut listing = Listing::parse(result?)?;
                let places = listing.places.take();
                Ok::<_, String>((Arc::new(listing), places))
            });
            cx.spawn_in(w, async move |weak, app| {
                let result = parse.await;
                let _ = weak.update_in(app, |s, w, cx| {
                    if s.session != session {
                        return;
                    }
                    let Some(d) = s
                        .browser_mut()
                        .filter(|d| d.pending.as_ref() == Some(&serial))
                    else {
                        return;
                    };
                    d.pending = None;
                    match result {
                        Ok((listing, places)) => {
                            if let Some(items) = places {
                                d.places.insert(d.environment.clone(), items);
                            }
                            d.path.clone_from(&listing.path);
                            d.listing = Some(listing);
                            d.editing = false;
                            d.filter.update(cx, |f, cx| f.set_value("", w, cx));
                            if !touch_controls() {
                                d.filter.focus_handle(cx).focus(w, cx);
                            } else {
                                s.overlay_focus.focus(w, cx);
                            }
                            s.filter_folders(w, cx);
                        }
                        Err(message) => {
                            d.error = message;
                            if d.editing {
                                d.editor.focus_handle(cx).focus(w, cx);
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        });
        cx.notify();
    }
    pub(super) fn filter_folders(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let hidden = self.ws().writing.header.prefs.hidden;
        let Some(d) = self.browser_mut() else { return };
        let value = d.filter.read(cx).value().to_string();
        d.reset_filter();
        d.query = value.clone();
        cx.notify();
        let Some(listing) = d.listing.clone() else {
            return;
        };
        let compute = cx.background_executor().spawn(async move {
            let visible = listing.filter(&value, hidden);
            (listing, visible)
        });
        d.filter_task = Some(cx.spawn_in(w, async move |weak, app| {
            let (listing, visible) = compute.await;
            let _ = weak.update_in(app, |s, w, cx| {
                let Some(d) = s.browser_mut().filter(|d| {
                    d.listing
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &listing))
                }) else {
                    return;
                };
                d.visible = visible;
                let open = d
                    .choose_first
                    .then(|| d.entry(0).map(|v| v.path.clone()))
                    .flatten();
                d.choose_first = false;
                d.filter_task = None;
                if let Some(path) = open {
                    s.load_folder(path, w, cx);
                }
                cx.notify();
            });
        }));
    }
    fn jump_or_open(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.browser_mut() else { return };
        let path = if d.editing {
            Some(paths::expanded(&d.editor.read(cx).value(), d.home())).filter(|s| !s.is_empty())
        } else if let Some(path) = d.jump() {
            Some(path)
        } else if d.query.trim().is_empty() {
            None
        } else if d.filter_task.is_some() {
            d.choose_first = true;
            None
        } else {
            d.entry(0).map(|item| item.path.clone())
        };
        if let Some(path) = path {
            self.load_folder(path, w, cx);
        }
    }
    fn edit_path(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.browser_mut().filter(|d| d.pending.is_none()) else {
            return;
        };
        d.editing = true;
        d.editor.focus_handle(cx).focus(w, cx);
        d.editor.update(cx, |input, cx| {
            input.set_value(d.path.clone(), w, cx);
            input.select_all(w, cx);
        });
        cx.notify();
    }
    fn stop_editing(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.browser_mut() {
            d.editing = false;
            if !touch_controls() {
                d.filter.focus_handle(cx).focus(w, cx);
            } else {
                self.overlay_focus.focus(w, cx);
            }
            cx.notify();
        }
    }
    fn accept_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(location) = self.browser().and_then(Browser::selected) else {
            return;
        };
        self.dismiss_panel(w, cx);
        self.choose_project(location, true, w, cx);
    }
    fn clear_filter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.browser_mut() {
            d.filter.update(cx, |f, cx| f.set_value("", w, cx));
            d.filter.focus_handle(cx).focus(w, cx);
            // InputState::set_value suppresses InputEvent::Change.
            self.filter_folders(w, cx);
        }
    }
    pub(super) fn browser_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(d) = self.browser_mut() else {
            return false;
        };
        let editing = d.editor.focus_handle(cx).is_focused(w) && d.editing;
        let search = d.filter.focus_handle(cx).is_focused(w);
        let list = d.focus.is_focused(w);
        if (search && d.filter.read(cx).is_composing())
            || (editing && d.editor.read(cx).is_composing())
        {
            return true;
        }
        let key = k.key.as_str();
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let n = d.cursor.unwrap_or_default();
        if ctrl && !k.modifiers.shift && key.eq_ignore_ascii_case("l") {
            self.edit_path(w, cx);
        } else if key == "escape" {
            if editing {
                self.stop_editing(w, cx);
            } else if search && !d.query.is_empty() {
                self.clear_filter(w, cx);
            } else {
                self.dismiss_panel(w, cx);
            }
        } else if k.modifiers.alt && key == "up"
            || list && key == "backspace" && !ctrl && !k.modifiers.alt
        {
            if let Some(path) = d.parent() {
                self.load_folder(path, w, cx);
            }
        } else if search && key == "down" {
            d.step(0, w, cx);
        } else if (search || editing) && key == "enter" {
            self.jump_or_open(w, cx);
        } else if list {
            match key {
                "down" => d.step(n + 1, w, cx),
                "up" if n == 0 => {
                    d.cursor = None;
                    d.filter.focus_handle(cx).focus(w, cx);
                    cx.notify();
                }
                "up" => d.step(n - 1, w, cx),
                "home" => d.step(0, w, cx),
                "end" => d.step(usize::MAX, w, cx),
                "enter" | "space" => {
                    if let Some(path) = d.entry(n).map(|i| i.path.clone()) {
                        self.load_folder(path, w, cx);
                    }
                }
                _ => return true,
            }
        } else {
            return true;
        }
        cx.stop_propagation();
        w.prevent_default();
        true
    }
}
