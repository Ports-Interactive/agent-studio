//! A project is part of the scratch draft. Never move an existing chat or
//! apply a delayed directory result to a different draft or session.
use super::*;

impl Workspace {
    pub(in crate::workspace) fn offline_computer(&self) -> Option<&str> {
        location::offline_name(&self.store.meta.fleet, self.computer_id(), |id| {
            self.environment_online(id)
        })
    }
    pub(super) fn location_enabled(&self) -> bool {
        self.ready
            && self.selected().is_none()
            && !self.starting()
            && self.writing.header.pending.is_none()
    }
    pub(super) fn project(&self) -> Option<std::borrow::Cow<'_, Location>> {
        match self.selected() {
            Some(chat) => self.repos.index.row_location(chat),
            None => self.location().map(std::borrow::Cow::Borrowed),
        }
    }
    pub(super) fn known_projects(&self) -> Vec<Location> {
        location::known(
            &self.store.meta.fleet,
            self.computer_id(),
            &self.writing.header.prefs.recent,
            self.store
                .chats()
                .filter_map(|c| self.repos.index.row_location(c).map(|l| l.into_owned())),
        )
    }
    pub(super) fn computer_options(&self) -> (Vec<Choice>, bool) {
        let mut here = false;
        let mut offline = false;
        let current = self.computer_id();
        let mut choices = Vec::new();
        for row in location::computers(&self.store.meta.fleet) {
            let online = row
                .environments
                .iter()
                .any(|e| self.environment_online(&e.id));
            if current == row.id {
                here = true;
                offline = !online;
            }
            let item = Choice::new(row.id.to_owned(), row.name.to_owned());
            let item = match (online, row.host_name) {
                (true, None) => item,
                (true, Some(host)) => item.detail(format!("On {host}")),
                (false, None) => item.detail("Offline"),
                (false, Some(host)) => item.detail(format!("Offline · On {host}")),
            };
            choices.push(item);
        }
        if !here && !current.is_empty() {
            choices.push(Choice::new(current.to_string(), "Unavailable computer").disabled(true))
        }
        (choices, offline)
    }
    pub(super) fn current_project(&self) -> String {
        match self.project() {
            None => "browse".into(),
            Some(l) if l.path.is_empty() => "standalone".into(),
            Some(l) => location::key(&l),
        }
    }
    pub(super) fn project_options(&self, full: bool) -> Vec<Project> {
        let fleet = &self.store.meta.fleet;
        let mut choices = Vec::new();
        if let Some(place) = location::computers(fleet)
            .into_iter()
            .find(|c| c.id == self.computer_id())
            .and_then(|c| c.standalone())
        {
            choices.push(Project {
                choice: Choice::new("standalone", "Standalone")
                    .title("Standalone chat without a project folder"),
                location: Some(place),
            });
        }
        let mut add = |loc: Location| {
            let name = paths::name(&loc.path);
            let detail = fleet
                .environment(&loc.environment_id)
                .map_or("Environment", |e| &e.name);
            let choice = Choice::new(location::key(&loc), name.to_owned())
                .detail(detail.to_owned())
                .title(loc.path.clone());
            Project {
                choice,
                location: Some(loc),
            }
        };
        if full {
            choices.extend(
                self.known_projects()
                    .into_iter()
                    .filter(|loc| !loc.path.is_empty())
                    .map(&mut add),
            );
        }
        if let Some(selected) = self.project().filter(|l| !l.path.is_empty()) {
            let key = location::key(&selected);
            if !choices.iter().any(|p| p.choice.id == key) {
                choices.push(add(selected.into_owned()));
            }
        }
        choices.push(Project {
            choice: Choice::new("browse", "Browse folders…"),
            location: None,
        });
        choices
    }
}
pub(super) struct Project {
    pub choice: Choice,
    pub location: Option<Location>,
}
impl Studio {
    pub(super) fn choose_computer(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.location_enabled() || id == ws.computer_id() {
            return;
        }
        let Some(computer) = location::computers(&ws.store.meta.fleet)
            .into_iter()
            .find(|c| c.id == id)
        else {
            return;
        };
        if let Some(place) = computer.standalone() {
            return self.choose_project(place, true, w, cx);
        }
        let mut settings = ws.settings().clone();
        settings.connection_id = None;
        let scratch = &mut self.ws_mut().fresh;
        scratch.computer_id = id.to_owned();
        scratch.location = None;
        scratch.extra.remove("branch");
        scratch.extra.remove("worktree");
        self.update_settings(settings, false, w, cx);
        cx.notify();
    }
    pub(super) fn pick_project(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.location_enabled() {
            return;
        }
        if id == "browse" {
            self.show_panel(Panel::Folder, w, cx);
        } else if let Some(project) = ws
            .project_options(true)
            .into_iter()
            .find(|p| p.choice.id == id)
            .and_then(|p| p.location)
        {
            self.choose_project(project, id == "standalone", w, cx);
        }
    }
    pub(super) fn choose_project(
        &mut self,
        project: Location,
        verified: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if !ws.location_enabled() {
            return;
        }
        let mut project = location::inside(&ws.store.meta.fleet, project);
        if ws
            .location()
            .is_some_and(|p| location::key(p) == location::key(&project))
        {
            return;
        }
        if location::target(&ws.store.meta.fleet, &project).is_none() {
            self.warn(
                format!("Folder unavailable · {}", paths::compact(&project.path)),
                cx,
            );
            return;
        }
        if verified || project.path.is_empty() {
            return self.use_project(project, w, cx);
        }
        let chat = ws.active.clone();
        let session = self.session;
        let expected = ws.location().cloned();
        let stamp = new_id();
        self.ws_mut().writing.header.pending = Some(stamp.clone());
        self.request(
            "list_folders",
            json!({"environmentId":project.environment_id,"path":project.path}),
            w,
            cx,
            move |s, result, w, cx| {
                if session != s.session || s.ws().writing.header.pending.as_ref() != Some(&stamp) {
                    return;
                }
                s.ws_mut().writing.header.pending = None;
                cx.notify();
                let ws = s.ws();
                if ws.page != Page::Chats
                    || ws.active != chat
                    || ws.location() != expected.as_ref()
                    || !ws.location_enabled()
                {
                    return;
                }
                match result {
                    Ok(data) => {
                        if let Some(path) = data["path"].as_str().filter(|p| paths::absolute(p)) {
                            project.path = path.to_string();
                            s.use_project(project, w, cx)
                        } else {
                            s.warn("Invalid folder path.", cx)
                        }
                    }
                    Err(error) => s.warn(error, cx),
                }
            },
        );
        cx.notify();
    }
    fn use_project(&mut self, project: Location, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.location_enabled() {
            return;
        }
        let fleet = &ws.store.meta.fleet;
        if location::target(fleet, &project).is_none() {
            self.warn(
                format!("Folder unavailable · {}", paths::compact(&project.path)),
                cx,
            );
            return;
        }
        let selected = location::computer_id(fleet, &project);
        let same = selected == ws.computer_id()
            && ws
                .location()
                .is_some_and(|l| l.target() == project.target());
        let settings = if same {
            ws.settings().clone()
        } else {
            ws.settings_at_location(&project)
        };
        let checks = fleet
            .connections
            .iter()
            .filter(|c| {
                c.environment_id == project.target()
                    && ws.local(&c.id)
                    && ws.status(&c.id).is_null()
            })
            .map(|c| c.id.clone())
            .collect::<Vec<_>>();
        let selected = selected.to_owned();
        let scratch = &mut self.ws_mut().fresh;
        scratch.computer_id = selected;
        scratch.location = Some(project.clone());
        scratch.extra.remove("branch");
        scratch.extra.remove("worktree");
        self.remember_project(&project, cx);
        self.update_settings(settings, false, w, cx);
        for id in checks {
            self.check_account(id, w, cx);
        }
        cx.notify();
    }
}
