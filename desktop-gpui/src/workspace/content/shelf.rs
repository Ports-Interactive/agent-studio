//! Saved Screens are keyed by execution environment and page. A conversation
//! only supplies a starting connection. Its removal must not remove the page.
use super::*;
use crate::library::{Library, LibraryEvent};
use studio_screens::Computer;

const FOLDS: &str = "screen-groups";

#[derive(Default)]
pub(super) struct Shelf {
    binding: Option<studio_bridge::Binding>,
    pub(super) view: Option<Entity<Library>>,
    active: bool,
    pub(super) overlay: bool,
    edits: bool,
    layer: bool,
    source: Option<String>,
}

fn roster(fleet: &domain::Fleet, online: impl Fn(&str) -> bool) -> Vec<Computer> {
    let mut hosts = Vec::new();
    for computer in &fleet.computers {
        let belongs = |e: &domain::Environment| e.computer_id == computer.id;
        let Some(primary) = fleet
            .environments
            .iter()
            .find(|e| belongs(e) && fleet.host_of(&e.id) == e.id)
        else {
            continue;
        };
        let mut item = Computer::new(&computer.id, &computer.name, &primary.id);
        item.online = online(&primary.id);
        item.places = fleet
            .environments
            .iter()
            .filter(|e| belongs(e) && e.id != primary.id && fleet.host_of(&e.id) == primary.id)
            .map(|e| e.id.clone())
            .collect();
        hosts.push(item);
    }
    hosts
}

impl Workspace {
    pub(in crate::workspace) fn shelf_view(&self) -> Option<&Entity<Library>> {
        let shelf = &self.content.shelf;
        shelf
            .view
            .as_ref()
            .filter(|_| shelf.binding == self.link.binding)
    }
    pub(in crate::workspace) fn shelf_tab(&self) -> Option<&Entity<Library>> {
        self.shelf_view()
            .filter(|_| self.content.shelf.active && !self.workflow_mode())
    }
    pub(in crate::workspace) fn library_overlay(&self) -> bool {
        self.content.shelf.overlay
    }
    pub(in crate::workspace) fn screen_open(&self) -> bool {
        self.content
            .modal
            .as_ref()
            .is_some_and(|p| matches!(p.doc.data, Content::Screen { .. }))
    }
    pub(in crate::workspace) fn screen_hosts(&self, cx: &mut Context<Studio>) {
        if let Some(v) = self.shelf_view() {
            let hosts = roster(&self.store.meta.fleet, |id| {
                (!cfg!(target_family = "wasm") && self.environment == id)
                    || self.link.computers.get(id).is_some_and(|peer| peer.online)
            });
            v.update(cx, |v, cx| v.set_computers(hosts, cx))
        }
    }
}

impl Studio {
    /// A desktop keeps its Studio and local data while changing workspaces.
    /// A new entity id invalidates outstanding tickets, even for a computer
    /// with the same id in the next workspace. The Viewer replaces Studio's
    /// entire workspace on sign-out and creates its shelf on the first sync.
    #[cfg(not(target_family = "wasm"))]
    pub(in crate::workspace) fn rebind_screens(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.ready || ws.content.shelf.binding == ws.link.binding {
            return;
        }
        let active = ws.content.shelf.active;
        let local = ws.environment.clone();
        let hosts = ws.store.meta.clone();
        self.retire_screens(
            |doc| {
                !doc.location
                    .as_ref()
                    .is_some_and(|l| hosts.fleet.host_of(&l.environment_id) == local)
            },
            w,
            cx,
        );
        self.ws_mut().content.shelf = Shelf::default();
        if let Some(v) = self.ws().workflow_view() {
            v.update(cx, |v, cx| v.set_screen_choices(Default::default(), cx));
        }
        self.start_screens(w, cx);
        if active {
            self.open_shelf(w, cx)
        }
        cx.notify();
    }
    pub(in crate::workspace) fn start_screens(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let probe = self.ws().inspect.clone();
        let view = cx.new(|cx| {
            let view = Library::with_query(self.search.clone(), w, cx).in_sidebar();
            if let Some(mark) = probe {
                view.inspect(move |id| mark.bounds(id.into()).into_any_element())
            } else {
                view
            }
        });
        let instance = view.entity_id();
        cx.subscribe_in(&view, w, move |s, _, event: &LibraryEvent, w, cx| {
            if s.ws()
                .shelf_view()
                .is_some_and(|v| v.entity_id() == instance)
            {
                s.shelf_event(event, w, cx);
            }
        })
        .detach();
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        let binding = self.ws().link.binding.clone();
        let shelf = &mut self.ws_mut().content.shelf;
        shelf.binding = binding;
        shelf.view = Some(view);
        self.ws().screen_hosts(cx);
        // As in the desktop sidebar, initialize the count from this
        // installation alone. Other hosts are read when the shelf opens.
        #[cfg(not(target_family = "wasm"))]
        if let Some(view) = self.ws().shelf_view() {
            view.update(cx, |v, cx| v.request_choices(&self.ws().environment, cx));
        }
        let read = device_prefs::Store::device().read(FOLDS);
        cx.spawn(async move |weak, app| {
            let result = read.await;
            let _ = weak.update(app, |s, cx| {
                let ws = s.ws();
                if ws.content.shelf.edits {
                    return;
                }
                let Some(view) = ws.shelf_view().filter(|v| v.entity_id() == instance) else {
                    return;
                };
                match result {
                    Ok(Some(Value::Array(keys))) => view.update(cx, |v, cx| {
                        v.set_folded(
                            keys.iter().filter_map(|key| key.as_str().map(String::from)),
                            cx,
                        )
                    }),
                    Err(e) => s.warn(e, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }
    pub(in crate::workspace) fn open_shelf(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().content.shelf.active = true;
        if let Some(view) = self.ws().shelf_view() {
            view.update(cx, |v, cx| v.show(w, cx));
        }
        cx.notify();
    }
    pub(in crate::workspace) fn leave_shelf(&mut self, cx: &mut Context<Self>) {
        let shelf = &mut self.ws_mut().content.shelf;
        if !shelf.active {
            return;
        }
        shelf.active = false;
        shelf.overlay = false;
        shelf.layer = false;
        if let Some(view) = &shelf.view {
            view.update(cx, |v, cx| {
                v.dialog_only(false, cx);
                v.hide(cx)
            })
        }
        cx.notify();
    }
    /// A page's Jobs dialog can outlive the drawer beneath it on small screens.
    pub(in crate::workspace) fn shelf_layer(
        &mut self,
        visible: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let view = self.ws().shelf_tab()?.clone();
        let dialog = !visible && view.read(cx).needs_layer();
        let layer = &mut self.ws_mut().content.shelf.layer;
        if *layer != dialog {
            *layer = dialog;
            view.update(cx, |v, cx| v.dialog_only(dialog, cx));
        }
        view.update(cx, |v, cx| v.suspend(!visible && !dialog, cx));
        dialog.then(|| div().absolute().inset_0().child(view))
    }
    fn shelf_event(&mut self, event: &LibraryEvent, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            LibraryEvent::Catalog => {
                let ws = self.ws();
                if let (Some(shelf), Some(workflows)) = (ws.shelf_view(), ws.workflow_view()) {
                    let choices = shelf.read(cx).workflow_choices();
                    workflows.update(cx, |v, cx| v.set_screen_choices(choices, cx));
                }
            }
            LibraryEvent::Request {
                ticket,
                environment,
                request,
            } => {
                let ticket = *ticket;
                let instance = self.ws().shelf_view().unwrap().entity_id();
                let args = json!({"environmentId":environment,"request":request});
                self.request("manage_screen", args, w, cx, move |s, answer, w, cx| {
                    if let Some(view) = s.ws().shelf_view().filter(|v| v.entity_id() == instance) {
                        view.update(cx, |v, cx| {
                            v.complete(ticket, answer, cx);
                            v.resume_dialog(w, cx)
                        });
                    }
                });
            }
            LibraryEvent::Open {
                computer,
                environment,
                id,
                detail,
                values,
            } => {
                if !self
                    .ws()
                    .store
                    .meta
                    .fleet
                    .environment(environment)
                    .is_some_and(|e| e.computer_id == *computer)
                    || detail["id"] != *id
                {
                    return self.warn("Screen unavailable.", cx);
                }
                self.visit(Page::Chats, w, cx);
                self.present_screen(environment, detail.clone(), values.clone(), None, w, cx);
            }
            LibraryEvent::OpenChat(id) => {
                if self.ws().store.get(id).is_some() {
                    self.select_chat(id, w, cx)
                } else {
                    self.warn("Conversation unavailable.", cx)
                }
            }
            LibraryEvent::Deleted { computer, screen } => {
                self.remove_screen(computer, screen, w, cx)
            }
            LibraryEvent::Close => self.leave_shelf(cx),
            LibraryEvent::Flash(note) => self.warn(note.clone(), cx),
            LibraryEvent::Copied(ok) => self.flash(
                if *ok {
                    "Copied"
                } else {
                    "Could not copy output."
                },
                cx,
            ),
            LibraryEvent::Overlay(show) => self.ws_mut().content.shelf.overlay = *show,
            LibraryEvent::Folded(keys) => {
                self.ws_mut().content.shelf.edits = true;
                let write = device_prefs::Store::device().write(FOLDS, json!(keys));
                let session = self.session;
                cx.spawn(async move |weak, app| {
                    if let Err(error) = write.await {
                        let _ = weak.update(app, |s, cx| {
                            if s.session == session {
                                s.warn(error, cx)
                            }
                        });
                    }
                })
                .detach();
            }
        }
        cx.notify();
    }
    fn remove_screen(
        &mut self,
        computer: &str,
        screen: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let matches = |doc: &Document| {
            doc.location
                .as_ref()
                .is_some_and(|l| l.computer_id == computer)
                && matches!(&doc.data, Content::Screen{detail,..} if detail.id==screen)
        };
        self.retire_screens(matches, w, cx);
    }
    fn retire_screens(
        &mut self,
        predicate: impl Fn(&Document) -> bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let matches = |doc: &Document| matches!(doc.data, Content::Screen { .. }) && predicate(doc);
        if let Some(pane) = self.ws().content.modal.as_ref().filter(|p| matches(&p.doc)) {
            let key = pane.doc.key.clone();
            self.close_document(&key, false, w, cx);
        }
        let views = &self.ws().content;
        views.grid.borrow_mut().slots.retain(|key, slot| {
            if slot.doc.as_ref().is_some_and(|d| matches(d)) {
                if let Some(engine) = &views.engine {
                    engine.close(key)
                }
                false
            } else {
                true
            }
        });
    }

    pub(super) fn present_screen(
        &mut self,
        environment: &str,
        detail: Value,
        values: Value,
        connection: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let fleet = &ws.store.meta.fleet;
        let Some(env) = fleet.environment(environment) else {
            return self.warn("Computer unavailable.", cx);
        };
        let name = detail["title"].as_str().unwrap_or("Screen").to_owned();
        let id = detail["id"].as_str().unwrap_or_default().to_string();
        let source = detail["conversationId"]
            .as_str()
            .and_then(|id| ws.store.get(id));
        let owner =
            connection.or_else(|| source.and_then(|chat| chat.settings.connection_id.as_deref()));
        let connection = [owner, Some(ws.connection())]
            .into_iter()
            .flatten()
            .filter_map(|c| fleet.connection(c))
            .find(|c| c.environment_id == environment)
            .or_else(|| {
                fleet
                    .connections
                    .iter()
                    .filter(|c| c.environment_id == environment)
                    .max_by_key(|c| ws.authenticated(&c.id))
            })
            .map(|c| c.id.clone())
            .unwrap_or_default();
        let location = domain::Location {
            computer_id: env.computer_id.clone(),
            environment_id: env.id.clone(),
            path: detail["project"].as_str().unwrap_or_default().to_owned(),
            ..Default::default()
        };
        let shell = if env.platform == "windows" && env.get("distribution").as_str().is_none() {
            "powershell"
        } else {
            "bash"
        };
        let data = match Content::screen(environment.to_owned(), detail, values, shell) {
            Ok(data) => data,
            Err(e) => return self.warn(e, cx),
        };
        let current = (env.computer_id.clone(), id.clone());
        self.ws_mut().content.shelf.source = source.map(|chat| chat.id.clone());
        self.show_document(
            Rc::new(Document {
                key: Key::new(format!("screen:{environment}"), id),
                title: name,
                connection,
                data,
                page: None,
                edition: None,
                location: Some(location),
                media: None,
            }),
            true,
            w,
            cx,
        );
        if let Some(view) = self.ws().shelf_view() {
            view.update(cx, |v, cx| v.set_current(Some(current), cx));
        }
    }
    pub(super) fn screen_bar(&self, mut bar: Div, doc: &Document, cx: &Context<Self>) -> Div {
        let (Some(location), Content::Screen { detail, .. }) = (&doc.location, &doc.data) else {
            return bar;
        };
        let computer = location.computer_id.clone();
        let screen = detail.id.clone();
        if let Some(chat) = self
            .ws()
            .shelf_view()
            .and_then(|v| v.read(cx).source(&computer, &screen))
            .or(self.ws().content.shelf.source.as_deref())
            .filter(|id| self.ws().store.get(id).is_some())
            .map(str::to_string)
        {
            bar = bar.child(self.symbol(
                "screen-chat",
                "Open conversation",
                "messages-square",
                cx,
                move |s, w, cx| s.select_chat(&chat, w, cx),
            ));
        }
        for (remove, id, label, glyph) in [
            (false, "screen-jobs", "Jobs", "list-checks"),
            (true, "remove-screen", "Delete screen", "trash"),
        ] {
            let (computer, screen) = (computer.clone(), screen.clone());
            let owner = self.ws().shelf_view().map(|v| v.entity_id());
            bar = bar.child(self.symbol(id, label, glyph, cx, move |s, w, cx| {
                if owner.is_none() || s.ws().shelf_view().map(|v| v.entity_id()) != owner {
                    return;
                }
                s.open_shelf(w, cx);
                if let Some(view) = s.ws().shelf_view() {
                    view.update(cx, |v, cx| {
                        v.suspend(false, cx);
                        v.when_listed(&computer, &screen, remove, w, cx);
                    });
                }
            }));
        }
        bar
    }
}
