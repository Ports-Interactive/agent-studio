use super::*;

pub(super) fn folder_id(location: Option<&domain::Location>) -> String {
    location
        .map(|l| {
            format!(
                "{}/{}/{}/{}",
                l.computer_id,
                l.target(),
                l.environment_id,
                l.path
            )
        })
        .unwrap_or_else(|| "unassigned".into())
}
impl Workspace {
    pub(super) fn chat_place(&self, chat: &Conversation) -> Option<domain::Location> {
        if let Some(loc) = self.repos.index.row_location(chat) {
            return Some(loc.into_owned());
        }
        let fleet = &self.store.meta.fleet;
        let env = match chat.settings.connection_id.as_deref() {
            Some(id) => &fleet.connection(id)?.environment_id,
            None => &self.environment,
        };
        let e = fleet.environment(env)?;
        Some(domain::Location {
            computer_id: e.computer_id.clone(),
            environment_id: e.id.clone(),
            ..Default::default()
        })
    }

    pub(in crate::workspace) fn next_in_folder(
        &self,
        id: &str,
        location: Option<&domain::Location>,
        cx: &App,
    ) -> Option<String> {
        let folder = folder_id(location);
        let pins = self
            .store
            .meta
            .list("pins")
            .iter()
            .filter_map(|v| Some((v["conversationId"].as_str()?, v["at"].as_str()?)))
            .collect::<HashMap<_, _>>();
        let mut chats = self
            .store
            .chats()
            .filter(|chat| {
                !chat.archived()
                    && self.repos.index.listed(&chat.id)
                    && !self.owned_by_flow(&chat.id, cx)
                    && folder_id(self.chat_place(chat).as_ref()) == folder
            })
            .collect::<Vec<_>>();
        chats.sort_by(|a, b| {
            pins.get(b.id.as_str())
                .cmp(&pins.get(a.id.as_str()))
                .then(b.updated_at.cmp(&a.updated_at))
                .then(a.id.cmp(&b.id))
        });
        let split = chats.partition_point(|chat| pins.contains_key(chat.id.as_str()));
        domain::OrderIndex::new(&self.store.meta, domain::OrderSpace::Pinned).arrange(
            &mut chats[..split],
            |c| &c.id,
            |_| false,
        );
        domain::OrderIndex::new(&self.store.meta, domain::OrderSpace::Chats).arrange(
            &mut chats[split..],
            |c| &c.id,
            |_| false,
        );
        let find = |matched: Option<&HashSet<&str>>| {
            let mut previous = None;
            let mut seen = false;
            for c in &chats {
                if matched.is_some_and(|shown| !shown.contains(c.id.as_str())) {
                    continue;
                }
                if seen {
                    return Some(c.id.clone());
                }
                if c.id == id {
                    seen = true;
                } else {
                    previous = Some(c.id.as_str());
                }
            }
            if seen {
                previous.map(String::from)
            } else {
                None
            }
        };
        if self.query.is_empty() {
            return find(None);
        }
        let matched = self
            .search_results
            .iter()
            .map(|id| self.repos.index.lead(id))
            .collect::<HashSet<_>>();
        find(Some(&matched)).or_else(|| find(None))
    }
}
impl Studio {
    pub(in crate::workspace) fn new_at(
        &mut self,
        location: domain::Location,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let meta = &ws.store.meta;
        let settings = meta.at_location(&meta.settings(), &location, |id| {
            ws.status(id)["installed"] == true
        });
        let fresh = Scratch {
            computer_id: location.computer_id.clone(),
            location: Some(location),
            settings: Some(settings),
            created_at: millis(),
            ..Default::default()
        };
        self.leave_flows(cx);
        self.history = false;
        self.activate_selection(new_id(), Some(fresh), w, cx);
    }
    pub(in crate::workspace) fn toggle_mark(
        &mut self,
        key: &str,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws_mut();
        if ws.store.get(id).is_none() {
            return;
        }
        if key == "snoozes" {
            if ws.store.snooze(id, 0).is_none() {
                return self.archive_chat(id, true, w, cx);
            }
            ws.store.set_snooze(id, None);
        } else {
            let mut items = ws.store.meta.list("pins").to_vec();
            if items.iter().any(|v| v["conversationId"] == id) {
                items.retain(|v| v["conversationId"] != id)
            } else {
                items.push(json!({"conversationId":id,"at":domain::iso(millis())}));
            }
            items.sort_by(|a, b| {
                a["conversationId"]
                    .as_str()
                    .cmp(&b["conversationId"].as_str())
            });
            let meta = ws.store.meta_mut();
            meta.remove_rank(domain::OrderSpace::Pinned, id);
            meta.extra.insert("pins".into(), Value::Array(items));
        }
        let follow = key == "pins" && ws.nav.keyboard;
        self.dismiss_panel(w, cx);
        if follow {
            let rows = self.ws().navigation_rows(self.history, cx);
            if let Some(index) = rows
                .rows
                .iter()
                .position(|e| matches!(e,Entry::Conversation{id:stored,..} if stored==id))
            {
                self.nav_cursor(index, true);
                self.ws().nav.focus.focus(w, cx);
            }
        }
        self.flush(w, cx);
    }
    pub(in crate::workspace) fn archive_chat(
        &mut self,
        id: &str,
        snooze: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.archive_comparison(id, snooze, w, cx) {
            return;
        }
        let ws = self.ws();
        let Some(chat) = ws.store.get(id) else { return };
        if chat.running().is_some() || ws.owned_by_flow(id, cx) {
            return;
        }
        let moved = !chat.archived();
        let selected = moved && ws.active == id;
        let location = ws.chat_place(chat);
        let next = selected
            .then(|| ws.next_in_folder(id, location.as_ref(), cx))
            .flatten();
        let now = millis();
        if let Some(c) = self.ws_mut().store.edit(id) {
            if moved {
                c.extra.insert("archived".into(), json!(true));
                c.updated_at = domain::iso(now);
            }
            studio_usage::hold_continue(c);
        }
        if snooze {
            self.ws_mut().store.set_snooze(id, Some(now));
        }
        if moved {
            self.release_parked(id, true, w, cx);
        }
        self.dismiss_panel(w, cx);
        if selected {
            let drawer = self.drawer;
            let view = self.ws().page;
            if let Some(id) = next {
                self.select_chat(&id, w, cx)
            } else if let Some(location) = location {
                self.new_at(location, w, cx)
            } else {
                self.new_chat(None, w, cx)
            }
            self.drawer = drawer;
            self.ws_mut().page = view;
        }
        self.observe_alerts(w, cx);
        self.check_limits(w, cx);
        self.flush(w, cx);
        cx.notify();
    }
}
