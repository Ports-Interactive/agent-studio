use super::*;
impl Workspace {
    fn folder_environment(&self) -> &str {
        self.store
            .meta
            .fleet
            .connection(self.connection())
            .map(|c| c.environment_id.as_str())
            .unwrap_or(&self.environment)
    }
    fn folder_entries(&self, cx: &App) -> Vec<&Value> {
        let query = self.field.read(cx).value().trim().to_lowercase();
        let mut entries = self.folder["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["hidden"] != true || self.expanded.contains("hidden-folders"))
            .filter(|v| {
                v["name"]
                    .as_str()
                    .is_some_and(|n| n.to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        entries.sort_by_key(|v| {
            !v["name"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase()
                .starts_with(&query)
        });
        entries
    }
}
impl Studio {
    pub(super) fn browse(&mut self, path: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().selected().is_some() {
            return;
        }
        let env = self.ws().folder_environment().to_owned();
        let previous = self.ws().folder["places"].clone();
        let serial = new_id();
        self.ws_mut().folder =
            json!({"loading":true,"serial":serial,"path":path,"places":previous});
        self.ws().field.update(cx, |e, cx| e.set_value("", w, cx));
        self.query(
            "list_folders",
            json!({"environmentId":env,"path":path}),
            w,
            cx,
            move |s, result, _, _| {
                if s.ws().panel != Some(Panel::Folder) || s.ws().folder["serial"] != serial {
                    return;
                }
                match result {
                    Ok(data) => s.ws_mut().folder = data,
                    Err(e) => {
                        s.ws_mut().folder["error"] = json!(e);
                        s.ws_mut().folder["loading"] = json!(false);
                    }
                }
            },
        );
    }
    pub(super) fn open_folder_value(
        &mut self,
        value: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = value.trim();
        if path.starts_with(['~', '/', '\\']) || path.as_bytes().get(1) == Some(&b':') {
            self.browse(path.into(), w, cx);
        } else if let Some(row) = self.ws().folder_entries(cx).first()
            && let Some(path) = row["path"].as_str()
        {
            self.browse(path.to_owned(), w, cx);
        }
    }
    fn use_path(&mut self, path: String, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if ws.selected().is_some() {
            return;
        }
        let Some(env) = ws.store.meta.fleet.environment(ws.folder_environment()) else {
            return;
        };
        let location = domain::Location {
            computer_id: env.computer_id.clone(),
            environment_id: env.id.clone(),
            path,
            ..Default::default()
        };
        self.ws_mut().fresh.location = Some(location);
        self.capture_draft(cx);
        self.dismiss_panel(w, cx);
        self.flush(w, cx);
    }
    pub(super) fn folder_view(&self, width: f32, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        if ws.selected().is_some() {
            let path = ws
                .location()
                .filter(|v| !v.path.is_empty())
                .map_or("Standalone", |l| l.path.as_str())
                .to_owned();
            return col()
                .gap(zoom_px(10.))
                .child(label(path, 13., p.sub))
                .child(self.pill(
                    "new-folder-chat",
                    "New conversation",
                    false,
                    cx,
                    |s, w, cx| {
                        let account = s.ws().connection().to_owned();
                        s.new_chat(Some(&account), w, cx);
                        s.show_panel(Panel::Folder, w, cx);
                    },
                ));
        }
        let listing = &ws.folder;
        let narrow = width < f32::from(ui_px(610.));
        let mut tools = row().w_full().flex_none().gap(zoom_px(5.));
        if let Some(parent) = listing["parent"].as_str().map(str::to_owned) {
            tools = tools.child(self.symbol(
                "parent-dir",
                "Parent folder",
                "arrow-up",
                cx,
                move |s, w, cx| s.browse(parent.clone(), w, cx),
            ));
        }
        let current = listing["path"].as_str().unwrap_or_default().to_owned();
        let edit = current.clone();
        tools = tools
            .child(
                self.action("folder-path", "Edit path", cx, move |s, w, cx| {
                    s.ws().field.update(cx, |f, cx| {
                        f.set_value(edit.clone(), w, cx);
                        f.focus(w, cx);
                    });
                })
                .min_w_0()
                .flex_1()
                .h(control_px(36.))
                .px(zoom_px(7.))
                .child(label(current.clone(), 13., p.txt).truncate()),
            )
            .child(
                self.symbol("hidden", "Show hidden", "eye", cx, |s, _, _| {
                    if !s.ws_mut().expanded.remove("hidden-folders") {
                        s.ws_mut().expanded.insert("hidden-folders".into());
                    }
                })
                .when(ws.expanded.contains("hidden-folders"), |d| {
                    d.bg(rgba(p.active))
                }),
            );
        let mut places = if narrow {
            row()
                .id("quick-access")
                .w_full()
                .flex_none()
                .overflow_x_scroll()
        } else {
            col()
                .id("quick-access")
                .h_full()
                .w(ui_px(190.))
                .flex_none()
                .overflow_y_scroll()
        };
        let mut paths = HashSet::new();
        for (i, (name, path)) in listing["places"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| Some((item["name"].as_str()?, item["path"].as_str()?)))
            .chain(
                ws.store
                    .chats()
                    .filter_map(|c| c.location.as_ref())
                    .filter(|l| !l.path.is_empty() && l.environment_id == ws.folder_environment())
                    .map(|l| {
                        (
                            l.path.rsplit(['\\', '/']).next().unwrap_or_default(),
                            l.path.as_str(),
                        )
                    }),
            )
            .enumerate()
        {
            if !paths.insert(path) {
                continue;
            }
            let path = path.to_owned();
            places = places.child(
                self.line_button(
                    format!("place-{i}"),
                    name.to_owned(),
                    "folder",
                    path == current,
                    cx,
                    move |s, w, cx| s.browse(path.clone(), w, cx),
                )
                .when(narrow, |d| d.w_auto()),
            );
        }
        let mut rows = col()
            .id("folder-items")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll();
        let entries = ws.folder_entries(cx);
        let error = listing["error"].as_str();
        let loading = listing["loading"] == true;
        if entries.is_empty() {
            rows = rows.child(
                label(
                    error
                        .unwrap_or(if loading { "Loading…" } else { "No folders." })
                        .to_owned(),
                    13.,
                    if error.is_some() { p.orange } else { p.muted },
                )
                .p(zoom_px(8.)),
            );
        }
        for (i, item) in entries.into_iter().enumerate() {
            let path = item["path"].as_str().unwrap_or_default().to_owned();
            let name = item["name"].as_str().unwrap_or_default().to_owned();
            rows = rows.child(self.line_button(
                format!("dir-{i}"),
                name,
                if item["repository"] == true {
                    "git-branch"
                } else {
                    "folder"
                },
                false,
                cx,
                move |s, w, cx| s.browse(path.clone(), w, cx),
            ));
        }
        let mut footer = row()
            .w_full()
            .flex_none()
            .justify_between()
            .gap(zoom_px(4.))
            .child(
                self.pill("standalone", "Standalone", false, cx, |s, w, cx| {
                    s.use_path(String::new(), w, cx)
                }),
            );
        if !loading && error.is_none() && !current.is_empty() {
            footer = footer.child(self.pill(
                "use-folder",
                "Use this folder",
                true,
                cx,
                move |s, w, cx| s.use_path(current.clone(), w, cx),
            ));
        }
        col()
            .size_full()
            .gap(zoom_px(9.))
            .child(tools)
            .child(
                self.input_box(&ws.field, "Filter folders or enter path")
                    .flex_none(),
            )
            .child(
                div()
                    .flex()
                    .when(narrow, |d| d.flex_col())
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .gap(zoom_px(11.))
                    .child(places)
                    .child(rows),
            )
            .child(footer)
    }
}
