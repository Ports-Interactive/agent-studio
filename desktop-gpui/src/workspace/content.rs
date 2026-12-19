//! The window owns presentation and each out-of-process browser owns its
//! sandbox. Authenticate reads against the original record even after a switch.
use super::*;
use domain::{
    Message,
    content::{self as parts, Page as Artifact, Part},
};
use std::cell::RefCell;
use std::rc::Rc;
use studio_surfaces::{Action, Content, Event, Key, Operation, Request, Surfaces};

mod actions;
mod artifacts;
mod cards;
mod files;
mod grid;
mod panels;
mod receipt;
mod revisions;
mod shelf;
mod source;
mod viewer;
pub(super) use revisions::HiddenArtifact;

#[derive(PartialEq)]
struct Document {
    key: Key,
    title: String,
    connection: String,
    data: Content,
    page: Option<Artifact>,
    edition: Option<artifacts::Edition>,
    media: Option<files::Media>,
    location: Option<domain::Location>,
}
impl Document {
    fn page(chat: &str, name: impl Into<String>, page: Artifact) -> Rc<Self> {
        Rc::new(Self {
            key: Key::new(chat, name),
            title: page.title.clone(),
            connection: String::new(),
            data: Content::artifact(page.source.clone()),
            page: Some(page),
            edition: None,
            media: None,
            location: None,
        })
    }
}

#[derive(Clone)]
struct Pane {
    doc: Rc<Document>,
    source: bool,
    automatic: bool,
    cover_now: bool,
    behind: Option<Box<Pane>>,
    files: Option<files::Cursor>,
    code: source::Source,
}
impl Pane {
    fn new(doc: Rc<Document>, automatic: bool) -> Self {
        Self {
            doc,
            source: false,
            automatic,
            cover_now: false,
            behind: None,
            files: None,
            code: source::Source::default(),
        }
    }
}

#[derive(Default)]
pub(super) struct Viewers {
    shelf: shelf::Shelf,
    copy: Option<receipt::Receipt>,
    download: Option<viewer::Download>,
    navigation: Option<viewer::Navigation>,
    reader: source::Reader,
    viewport: f32,
    docked_width: f32,
    engine: Option<Rc<Surfaces>>,
    #[cfg(not(target_family = "wasm"))]
    renders: HashMap<Key, async_channel::Sender<Reply>>,
    grid: Rc<RefCell<grid::Grid>>,
    previews: Rc<RefCell<files::Previews>>,
    panes: HashMap<String, Pane>,
    modal: Option<Pane>,
    pending: HashMap<String, String>,
    opens: artifacts::Opens,
    launched: HashSet<String>,
    external_intents: usize,
    cover: bool,
    width: Option<f32>,
    before: Option<f32>,
    touched: bool,
    agent_width: Option<f32>,
    agent_touched: bool,
    lighting_touched: bool,
    resizing_agent: bool,
    resizing: Option<FocusHandle>,
    max_width: f32,
    resize_start: f32,
    resize_origin: f32,
}

impl Viewers {
    pub(super) fn holds_chat(&self, id: &str) -> bool {
        self.panes.contains_key(id)
            || self.pending.contains_key(id)
            || self.modal.as_ref().is_some_and(|p| p.doc.key.chat == id)
    }

    /// A dismissed visual keeps only scroll/size information. A removed
    /// conversation loses all documents, including deferred route targets.
    pub(super) fn release_chat(&mut self, id: &str, removed: bool) {
        self.previews.borrow_mut().forget(id);
        if removed {
            self.panes.remove(id);
            self.opens.forget(id);
            self.pending.remove(id);
            if self.modal.as_ref().is_some_and(|p| p.doc.key.chat == id) {
                self.modal = None;
            }
        }
        let mut grid = self.grid.borrow_mut();
        grid.visible.retain(|key| key.chat != id);
        if grid.playing.as_ref().is_some_and(|key| key.chat == id) {
            grid.playing = None;
        }
        if grid.focus.as_ref().is_some_and(|key| key.chat == id) {
            grid.focus = None;
        }
        grid.slots.retain(|key, slot| {
            if key.chat != id {
                return true;
            }
            if removed {
                return false;
            }
            if !slot
                .doc
                .as_ref()
                .is_some_and(|d| matches!(d.data, Content::Screen { .. }))
            {
                if let Some(engine) = &self.engine {
                    engine.close(key);
                }
                slot.doc = None;
                slot.error = None;
                slot.loaded = false;
                slot.bounds = None;
            }
            true
        });
        if removed && let Some(engine) = &self.engine {
            engine.remove_chat(id);
        }
    }
}

impl Studio {
    fn viewer_action(
        &mut self,
        engine: Rc<Surfaces>,
        key: Key,
        id: u64,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(doc) = ws.content.document(&key).filter(|_| {
            (ws.active == key.chat
                || ws.content.modal.as_ref().is_some_and(|pane| {
                    pane.doc.key == key && matches!(pane.doc.data, Content::Screen { .. })
                }))
                && ws.page == Page::Chats
                && ws.panel.is_none()
                && !self.drawer
                && ws.media.preview.is_none()
                && !ws.time_overlay()
                && !ws.inspecting_context(cx)
                && !ws.repos.view.read(cx).overlay_visible()
                && !ws.revisions.view.read(cx).visible()
                && self.transcript_layer().is_none()
                && !self.capacity_open(cx)
                && !ws.library_overlay()
                && ws.content.grid.borrow().visible.contains(&key)
        }) else {
            engine.complete(id, Err("The viewer is closed.".into()));
            return;
        };
        match action {
            Action::Copy { text } => {
                let owner = Rc::downgrade(&engine);
                crate::clipboard::write(&text, cx, move |_, copied, _| {
                    if let Some(engine) = owner.upgrade() {
                        let result = if copied {
                            Ok(Value::Null)
                        } else {
                            Err("Could not copy.".into())
                        };
                        engine.complete(id, result);
                    }
                });
                return;
            }
            Action::Open { url } => cx.open_url(&url),
            Action::Run { shell, text } => {
                let Some(chat) = ws.selected().filter(|_| ws.local(&doc.connection)) else {
                    engine.complete(id, Err("Open the file on its computer.".into()));
                    return;
                };
                let Some(account) = ws.store.meta.fleet.owner(&doc.connection) else {
                    engine.complete(id, Err("The connection is unavailable.".into()));
                    return;
                };
                let args = json!({"connectionId":doc.connection,"provider":account.provider,
                    "location":chat.location,"conversationId":chat.id,"shell":shell,"code":text});
                let owner = Rc::downgrade(&engine);
                self.request("run_in_console", args, w, cx, move |_, result, _, _| {
                    if let Some(engine) = owner.upgrade() {
                        engine.complete(id, result);
                    }
                });
                return;
            }
            Action::Chat { text, send } => {
                let Some(place) = doc.location.as_ref().filter(|place| {
                    matches!(doc.data, Content::Screen { .. })
                        && ws
                            .store
                            .meta
                            .fleet
                            .environment(place.target())
                            .is_some_and(|env| env.computer_id == place.computer_id)
                }) else {
                    engine.complete(
                        id,
                        Err("This screen’s computer is no longer in Connections.".into()),
                    );
                    return;
                };
                let Some(connection) = ws
                    .store
                    .meta
                    .fleet
                    .connection(&doc.connection)
                    .filter(|c| c.environment_id == place.target())
                else {
                    engine.complete(id, Err("Choose a connection on this computer.".into()));
                    return;
                };
                let connection = connection.id.clone();
                self.new_chat(Some(&connection), w, cx);
                self.ws_mut().fresh.location = Some(place.clone());
                self.set_composer(text, w, cx);
                self.capture_draft(cx);
                self.flush(w, cx);
                if send {
                    self.send_message(false, w, cx);
                }
            }
        }
        engine.complete(id, Ok(Value::Null));
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn release_window(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        #[cfg(target_os = "linux")]
        if let Some(engine) = self.ws_mut().content.engine.take() {
            self.ws_mut().sync.closing = true;
            let closed = engine.release_x11();
            _cx.spawn_in(_window, async move |weak, app| {
                let _ = closed.recv().await;
                let _ = weak.update_in(app, |_, window, _| window.remove_window());
            })
            .detach();
            return false;
        }
        true
    }

    pub(super) fn start_viewers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().content.engine.is_some() {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if native::installed_verification().is_some() {
            return;
        }
        self.ws_mut().content.navigation = Some(viewer::Navigation::new(cx));
        #[cfg(windows)]
        let engine = self
            .ws()
            .native
            .as_ref()
            .and_then(|n| n.window.hwnd)
            .zip(crate::profile_dir())
            .ok_or_else(|| "Window unavailable.".to_owned())
            .and_then(|(handle, root)| Surfaces::windows(handle, root));
        #[cfg(target_family = "wasm")]
        let engine = Surfaces::browser();
        #[cfg(target_os = "linux")]
        let engine = {
            use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let parent =
                HasWindowHandle::window_handle(&*w)
                    .ok()
                    .and_then(|handle| match handle.as_raw() {
                        RawWindowHandle::Xcb(h) => Some(h.window.get()),
                        RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok(),
                        _ => None,
                    });
            parent
                .zip(crate::profile_dir())
                .ok_or_else(|| "Embedded pages require an X11 window.".to_owned())
                .and_then(|(window, root)| Surfaces::x11(window, w.scale_factor(), root))
        };
        #[cfg(not(any(windows, target_os = "linux", target_family = "wasm")))]
        let engine: Result<Surfaces, String> = Err("No web renderer on this platform.".to_owned());
        let engine = match engine {
            Ok(engine) => Rc::new(engine),
            Err(error) => return self.warn(error, cx),
        };
        #[cfg(windows)]
        engine.set_local_environment(Some(self.ws().environment.clone()));
        self.ws_mut().content.resizing = Some(cx.focus_handle().tab_stop(true));
        self.load_document_width(cx);
        let light = device_prefs::Store::device().read(device_prefs::MODEL_LIGHTING);
        let same = Rc::downgrade(&engine);
        cx.spawn(async move |weak, app| {
            if let Ok(Some(value)) = light.await
                && let Ok(mode) = serde_json::from_value(value)
            {
                let _ = weak.update(app, |s, _| {
                    let views = &s.ws().content;
                    if !views.lighting_touched
                        && let Some(active) = &views.engine
                        && same.ptr_eq(&Rc::downgrade(active))
                    {
                        let _ = active.set_lighting(mode);
                    }
                });
            }
        })
        .detach();
        let events = engine.events();
        let owner = Rc::downgrade(&engine);
        self.ws_mut().content.engine = Some(engine);
        cx.spawn_in(w, async move |weak, app| {
            while let Ok(event) = events.recv().await {
                if weak
                    .update_in(app, |s, w, cx| {
                        let Some(engine) = owner.upgrade().filter(|engine| {
                            s.ws()
                                .content
                                .engine
                                .as_ref()
                                .is_some_and(|live| Rc::ptr_eq(live, engine))
                        }) else {
                            return false;
                        };
                        s.viewer_event(engine, event, w, cx);
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    return;
                }
            }
        })
        .detach();
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn render_views(&mut self, args: Value, respond: async_channel::Sender<Reply>) {
        #[cfg(not(windows))]
        let _ = args;
        #[cfg(windows)]
        if let Some(engine) = &self.ws().content.engine {
            let key = Key::new("model-views", new_id());
            match engine.model_views(key.clone(), self.ws().environment.clone(), args) {
                Ok(()) => {
                    self.ws_mut().content.renders.insert(key, respond);
                }
                Err(e) => {
                    let _ = respond.try_send(Err(e));
                }
            }
            return;
        }
        let _ = respond.try_send(Err("The model renderer is unavailable.".into()));
    }
    fn active_card(&self, key: &Key) -> Option<files::Media> {
        let ws = self.ws();
        let views = &ws.content;
        if ws.page != Page::Chats
            || ws.active != key.chat
            || views.modal.is_some()
            || views.cover
            || self.drawer
            || ws.panel.is_some()
            || !views.grid.borrow().visible.contains(key)
        {
            return None;
        }
        let doc = views.document(key)?;
        doc.data.inline().then(|| doc.media.clone()).flatten()
    }

    fn viewer_event(
        &mut self,
        engine: Rc<Surfaces>,
        event: Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::Views { key, result } => {
                #[cfg(not(target_family = "wasm"))]
                if let Some(owner) = self.ws_mut().content.renders.remove(&key) {
                    let _ = owner.try_send(result);
                }
                #[cfg(target_family = "wasm")]
                let _ = (key, result);
            }
            Event::Request(request) => self.viewer_read(engine, request, w, cx),
            Event::Failure { key: None, message } => self.warn(message, cx),
            Event::Action { key, id, action } => self.viewer_action(engine, key, id, action, w, cx),
            Event::AdjacentGroup { key, forward } => self.adjacent_group(&key, forward, w, cx),
            Event::Lighting { mode } => {
                self.ws_mut().content.lighting_touched = true;
                let write =
                    device_prefs::Store::device().write(device_prefs::MODEL_LIGHTING, json!(mode));
                cx.spawn(async move |weak, app| {
                    if let Err(message) = write.await {
                        let _ = weak.update(app, |s, cx| s.warn(message, cx));
                    }
                })
                .detach();
            }
            Event::Playback { key, playing } => {
                if self.ws().active == key.chat {
                    self.ws().content.grid.borrow_mut().playback(key, playing);
                    cx.notify();
                }
            }
            Event::Duration { key, seconds } => {
                if let Some(slot) = self.ws().content.grid.borrow_mut().slots.get_mut(&key)
                    && slot.duration != Some(seconds as u64)
                {
                    slot.duration = Some(seconds as u64);
                    cx.notify();
                }
            }
            Event::Expand { key } => {
                if let Some(card) = self.active_card(&key) {
                    card.expand(self, w, cx);
                }
            }
            Event::ReadPast { key, pixels, wheel } => {
                if self.active_card(&key).is_some() {
                    self.scroll_feed_pixels(pixels, wheel, w, cx);
                }
            }
            Event::Close { key } => self.close_document(&key, true, w, cx),
            Event::External { key, url } => self.activated_page_link(&key, &url, cx),
            Event::Failure {
                key: Some(key),
                message,
            } => {
                if let Some(slot) = self.ws().content.grid.borrow_mut().slots.get_mut(&key) {
                    slot.error = Some(message);
                }
                cx.notify();
            }
            Event::Ready { key } => {
                if let Some(slot) = self.ws().content.grid.borrow_mut().slots.get_mut(&key) {
                    slot.loaded = true;
                    slot.error = None;
                }
                cx.notify();
            }
            Event::Focus { key, focused } => {
                let mut grid = self.ws().content.grid.borrow_mut();
                if focused && grid.focus.as_ref() != Some(&key) && grid.visible.contains(&key) {
                    grid.focus = Some(key);
                    cx.notify();
                } else if !focused && grid.focus.as_ref() == Some(&key) {
                    grid.focus = None;
                    cx.notify();
                }
            }
            Event::Height { key, height } => {
                let height = height.ceil() as f32;
                if height.is_finite()
                    && height > 0.
                    && let Some(slot) = self.ws().content.grid.borrow_mut().slots.get_mut(&key)
                    && slot.height != Some(height)
                {
                    slot.height = Some(height);
                    cx.notify();
                }
            }
            Event::Scroll { key, places } => {
                if let Some(slot) = self.ws().content.grid.borrow_mut().slots.get_mut(&key) {
                    slot.places = places;
                }
            }
            Event::Selected { key, index } => {
                if let Some(slot) = self.ws().content.grid.borrow_mut().slots.get_mut(&key) {
                    slot.selected = Some(index);
                }
                cx.notify();
            }
        }
    }
    fn viewer_read(
        &mut self,
        engine: Rc<Surfaces>,
        request: Request,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = request.id;
        let method = request.command();
        let mut args;
        if request.operation == Operation::Screen {
            let env = request.environment.clone();
            args = request.into_args();
            args["environmentId"] = json!(env);
        } else {
            let environment = request.environment.clone();
            let doc = self.ws().content.document(&request.key);
            let link = doc.as_ref().map(|d| d.connection.as_str());
            #[cfg(not(target_family = "wasm"))]
            let render = self.ws().content.renders.contains_key(&request.key)
                && environment == self.ws().environment;
            #[cfg(target_family = "wasm")]
            let render = false;
            let conn = link
                .and_then(|id| self.ws().store.meta.fleet.connection(id))
                .filter(|c| c.environment_id == environment);
            if !render && conn.is_none() {
                engine.complete(id, Err("The original connection is unavailable.".into()));
                return;
            }
            args = request.into_args();
            if let Some(c) = conn
                && !self.ws().local(&c.id)
            {
                args["connectionId"] = json!(c.id);
            }
        }
        let owner = Rc::downgrade(&engine);
        self.request(method, args, w, cx, move |_, result, _, _| {
            if let Some(owner) = owner.upgrade() {
                owner.complete(id, result)
            }
        });
    }
}
