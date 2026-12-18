use super::*;
use studio_domain::Block;

mod movement;

#[derive(Clone)]
enum Entry {
    Group(String, String),
    Conversation(String),
    Scratch(String),
}
impl Workspace {
    fn navigation_rows(&self, history: bool, cx: &App) -> Vec<Entry> {
        let mut out = Vec::new();
        let search = !self.query.is_empty();
        let mut found = Vec::new();
        if !history || search {
            let mut scratches = self
                .drafts
                .scratches()
                .filter(|d| {
                    d.scratch
                        .as_ref()
                        .is_none_or(|s| !s.extra.contains_key("workflow"))
                })
                .filter(|d| !search || d.text.to_lowercase().contains(&self.query))
                .collect::<Vec<_>>();
            scratches.sort_by_key(|v| std::cmp::Reverse(v.updated_at));
            out.extend(
                scratches
                    .into_iter()
                    .map(|d| Entry::Scratch(d.id().to_owned())),
            );
        }
        if search {
            found.extend(
                self.search_results
                    .iter()
                    .filter_map(|id| self.store.get(id)),
            );
        } else {
            found.extend(self.store.chats().filter(|c| c.archived() == history));
        }
        found.retain(|chat| !self.owned_by_flow(&chat.id, cx));
        let pins = self
            .store
            .meta
            .list("pins")
            .iter()
            .filter_map(|item| Some((item["conversationId"].as_str()?, item["at"].as_str()?)))
            .collect::<HashMap<_, _>>();
        found.sort_by(|a, b| {
            pins.get(b.id.as_str())
                .cmp(&pins.get(a.id.as_str()))
                .then(b.updated_at.cmp(&a.updated_at))
                .then(a.id.cmp(&b.id))
        });
        let mut buckets = Vec::<(String, String, Vec<String>)>::new();
        let mut indices = HashMap::new();
        for chat in found {
            let (group, label) = if pins.contains_key(chat.id.as_str()) {
                ("pinned".into(), "Pinned".into())
            } else if let Some(l) = &chat.location
                && !l.path.is_empty()
            {
                let machine = self.store.meta.fleet.environment(&l.environment_id);
                let name = l
                    .path
                    .trim_end_matches(['\\', '/'])
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or_default();
                (
                    format!("{}-{}", l.environment_id, l.path),
                    if let Some(env) = machine {
                        format!("{} · {name}", env.name)
                    } else {
                        name.to_owned()
                    },
                )
            } else {
                ("standalone".into(), "Standalone".into())
            };
            let at = *indices.entry(group.clone()).or_insert_with(|| {
                let i = buckets.len();
                buckets.push((group, label, Vec::new()));
                i
            });
            buckets[at].2.push(chat.id.clone());
        }
        for (group, label, ids) in buckets {
            out.push(Entry::Group(group.clone(), label));
            if search || !self.closed_groups.contains(&group) {
                out.extend(ids.into_iter().map(Entry::Conversation));
            }
        }
        out
    }
}

impl Studio {
    pub(crate) fn search_workspace(
        &mut self,
        event: &InputEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ws().ready {
            return;
        }
        if matches!(event, InputEvent::PressEnter { .. }) {
            if let Some(id) = self.ws().search_results.first().cloned() {
                self.select_chat(&id, w, cx);
            }
            return;
        }
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let q = self.search.read(cx).value().trim().to_lowercase();
        let ws = self.ws_mut();
        ws.query = q.clone();
        ws.search_results.clear();
        if !q.is_empty() {
            let items = ws
                .store
                .order()
                .iter()
                .filter_map(|id| ws.store.snapshot(id))
                .collect::<Vec<_>>();
            cx.spawn(async move|weak,app|{
                let query=q.clone();
                let results=app.background_executor().spawn(async move{
                    items.into_iter().filter(|c|c.title.to_lowercase().contains(&query)||
                        c.messages.iter().any(|m|m.blocks.iter().any(|b|matches!(b.as_ref(),Block::Markdown{text,..} if text.to_lowercase().contains(&query)))))
                        .map(|c|c.id.clone()).collect()
                }).await;
                let _=weak.update(app,|s,cx|if s.ws().query==q{s.ws_mut().search_results=results;cx.notify();});
            }).detach();
        }
        cx.notify();
    }
    fn row_entry(&self, entry: &Entry, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let base = div().w_full().h(control_px(35.)).py(zoom_px(1.));
        let id = match entry {
            Entry::Group(id, name) => {
                let glyph = if id == "pinned" {
                    "pin"
                } else if id == "standalone" {
                    "message-square"
                } else {
                    "folder"
                };
                let key = id.clone();
                return base.child(
                    self.action(format!("group-{id}"), name.clone(), cx, move |s, _, _| {
                        let groups = &mut s.ws_mut().closed_groups;
                        if !groups.remove(&key) {
                            groups.insert(key.clone());
                        }
                    })
                    .size_full()
                    .gap(zoom_px(6.))
                    .px(zoom_px(7.))
                    .child(icon(
                        if ws.closed_groups.contains(id) {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        },
                        12.,
                        p.dim,
                    ))
                    .child(icon(glyph, 13., p.dim))
                    .child(
                        label(name.clone(), 11.5, p.muted)
                            .truncate()
                            .flex_1()
                            .min_w_0(),
                    ),
                );
            }
            Entry::Conversation(id) | Entry::Scratch(id) => id,
        };
        let chat = ws.store.get(id);
        let scratch = ws.drafts.get(&format!("scratch:{id}"));
        let name = chat
            .map(|c| c.title.clone())
            .or_else(|| scratch.map(domain::Draft::title))
            .unwrap_or_default();
        let active = ws.active == *id && ws.page == Page::Chats;
        let open = id.clone();
        let menu = id.clone();
        let more = id.clone();
        let mut button = self
            .action(format!("open-{id}"), name.clone(), cx, move |s, w, cx| {
                s.select_chat(&open, w, cx)
            })
            .size_full()
            .gap(zoom_px(7.))
            .px(zoom_px(8.))
            .when(active, |d| d.bg(rgba(p.active)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, _, w, cx| {
                    s.show_panel(Panel::Chat(menu.clone()), w, cx);
                    cx.stop_propagation();
                }),
            );
        let running = chat.and_then(Conversation::running);
        if running.is_some_and(studio_alerts::requests_attention) {
            button = button.child(icon("circle-question-mark", 14., p.orange));
        } else if ws.alerts.tracker.unseen(id) {
            button = button.child(
                center()
                    .size(control_px(14.))
                    .child(div().size(control_px(7.)).rounded_full().bg(rgb(p.accent))),
            );
        } else if running.is_some() {
            button = button.child(spinning(self.motion, p.accent));
        } else {
            let glyph = if scratch.is_some() || ws.drafts.get(&format!("chat:{id}")).is_some() {
                "pencil"
            } else if chat
                .is_some_and(|c| c.messages.last().is_some_and(|m| m.status == Status::Error))
            {
                "circle-alert"
            } else {
                "message-square"
            };
            button = button.child(icon(glyph, 14., if active { p.accent } else { p.dim }));
        }
        button = button.child(
            label(
                name,
                12.5,
                if active {
                    p.txt
                } else if scratch.is_some() {
                    p.muted
                } else {
                    p.sub
                },
            )
            .min_w_0()
            .flex_1()
            .truncate(),
        );
        if active || scratch.is_some() {
            button = button.child(
                self.symbol(
                    format!("actions-{id}"),
                    "Conversation actions",
                    "ellipsis",
                    cx,
                    move |s, w, cx| s.show_panel(Panel::Chat(more.clone()), w, cx),
                )
                .size(control_px(22.)),
            );
        } else if let Some(c) = chat {
            let settings = &c.settings;
            let account = settings
                .connection_id
                .as_deref()
                .and_then(|id| ws.store.meta.fleet.owner(id));
            let color = account
                .and_then(|a| {
                    ws.store
                        .meta
                        .list("accountColors")
                        .iter()
                        .find(|v| v["accountId"] == a.id)
                })
                .and_then(|v| v["color"].as_str());
            button = button.child(model_mark(
                &settings.model,
                settings.provider.id(),
                color,
                MarkShape::Sidebar,
            ));
        }
        base.child(button)
    }
    pub(super) fn navigation(&self, side: f32, _w: &Window, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let (total, active) = ws
            .store
            .chats()
            .filter(|c| !ws.owned_by_flow(&c.id, cx))
            .fold((0usize, 0usize), |(n, a), c| {
                (n + 1, a + usize::from(!c.archived()))
            });
        let mut header = row().h(zoom_px(54.)).flex_none().pl(zoom_px(8.)).child(
            self.action("home", "Agent Studio", cx, |s, w, cx| {
                s.visit(Page::Chats, w, cx)
            })
            .window_control_area(WindowControlArea::Drag)
            .h_full()
            .flex_1()
            .child(mark(16., self.accent))
            .child(title("agent", 15., p.txt).ml(zoom_px(10.)))
            .child(label("studio", 15., p.muted)),
        );
        if self.drawer {
            header = header.child(self.symbol(
                "close-nav",
                "Close conversations",
                "x",
                cx,
                Self::toggle_nav,
            ));
        }
        let mut sidebox = col()
            .h_full()
            .w(px(side))
            .flex_none()
            .bg(rgb(p.nav))
            .px(zoom_px(10.))
            .child(header)
            .child(self.flow_tabs(cx));
        if let Some(view) = ws.workflow_view().filter(|_| ws.workflow_mode()) {
            sidebox = sidebox.child(crate::workflows::sidebar(view, cx));
        } else {
            sidebox = sidebox.child(
                row()
                    .flex_none()
                    .h(control_px(32.))
                    .mt(zoom_px(12.))
                    .mb(zoom_px(10.))
                    .gap(zoom_px(7.))
                    .px(zoom_px(9.))
                    .rounded(radius(8.))
                    .bg(rgb(p.sheet))
                    .border_1()
                    .border_color(rgb(p.line))
                    .child(icon("search", 14., p.dim))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.search)
                                .appearance(false)
                                .with_size(ControlSize::Size(ui_px(13.)))
                                .aria_label("Search conversations"),
                        ),
                    ),
            );
            let mut tabs = row()
                .w_full()
                .flex_none()
                .rounded(radius(8.))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.sheet))
                .h(control_px(32.))
                .p(zoom_px(2.));
            for (mode, name, count) in
                [(false, "Active", active), (true, "History", total - active)]
            {
                let current = self.history == mode;
                tabs = tabs.child(
                    self.action(name, name, cx, move |s, w, cx| {
                        s.history = mode;
                        s.search.update(cx, |e, cx| e.set_value("", w, cx));
                    })
                    .h_full()
                    .min_w_0()
                    .flex_1()
                    .justify_center()
                    .gap(zoom_px(7.))
                    .rounded(radius(6.))
                    .when(current, |d| {
                        d.bg(rgb(p.fill)).border_1().border_color(rgb(p.strong))
                    })
                    .child(title(name, 12., if current { p.txt } else { p.muted }))
                    .child(label(count.to_string(), 11., p.dim)),
                );
            }
            sidebox = sidebox.child(tabs);
            let entries = ws.navigation_rows(self.history, cx);
            let mut active_runs = false;
            if let Some(view) = ws.workflow_view()
                && !self.history
                && ws.query.is_empty()
            {
                for summary in view.read(cx).active_runs() {
                    let id = summary.id.clone();
                    let name = summary.title.clone();
                    active_runs = true;
                    sidebox = sidebox.child(
                        self.action(
                            format!("active-flow-{id}"),
                            name.clone(),
                            cx,
                            move |s, w, cx| {
                                if let Some(v) = s.ws().workflow_view() {
                                    v.update(cx, |v, cx| v.open(&id, w, cx))
                                }
                            },
                        )
                        .w_full()
                        .h(control_px(35.))
                        .px(zoom_px(7.))
                        .gap(zoom_px(8.))
                        .child(icon("workflow", 15., p.sub))
                        .child(label(name, 13., p.txt).truncate().flex_1().min_w_0())
                        .child(crate::workflows::run_mark(summary, millis())),
                    );
                }
            }
            if entries.is_empty() && active_runs {
                sidebox = sidebox.child(div().flex_1())
            } else if entries.is_empty() {
                let line = if !ws.query.is_empty() {
                    "No matches"
                } else if self.history {
                    "No history"
                } else {
                    "No active conversations"
                };
                sidebox = sidebox.child(
                    col()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .items_center()
                        .pt(zoom_px(44.))
                        .gap(zoom_px(10.))
                        .child(
                            center()
                                .size(control_px(36.))
                                .rounded(radius(10.))
                                .bg(rgb(p.sheet))
                                .border_1()
                                .border_color(rgb(p.line))
                                .child(icon("message-square", 16., p.muted)),
                        )
                        .child(label(line, 12., p.sub)),
                );
            } else {
                let entity = cx.entity();
                sidebox = sidebox.child(
                    uniform_list(
                        "conversation-rows",
                        entries.len(),
                        move |indices, _, app| {
                            entity.update(app, |s, cx| {
                                indices
                                    .filter_map(|index| {
                                        entries.get(index).map(|entry| s.row_entry(entry, cx))
                                    })
                                    .collect::<Vec<_>>()
                            })
                        },
                    )
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .mt(zoom_px(7.)),
                );
            }
        }
        let foot = row()
            .h(control_px(52.))
            .w_full()
            .border_t_1()
            .border_color(rgb(p.line))
            .gap(zoom_px(3.))
            .flex_none()
            .when(!cfg!(target_family = "wasm"), |d| {
                d.child(
                    self.symbol("resources", "Resources", "gauge", cx, |s, w, cx| {
                        s.show_panel(Panel::Resources, w, cx)
                    }),
                )
            })
            .child(self.symbol(
                "account-usage",
                "Usage",
                "chart-no-axes-column",
                cx,
                |s, w, cx| s.show_panel(Panel::Usage, w, cx),
            ))
            .child(
                self.symbol("connections", "Connections", "plug", cx, |s, w, cx| {
                    s.visit(
                        if s.ws().page == Page::Connections {
                            Page::Chats
                        } else {
                            Page::Connections
                        },
                        w,
                        cx,
                    )
                }),
            )
            .child(
                self.symbol("settings", "Settings", "settings", cx, |s, w, cx| {
                    s.visit(
                        if s.ws().page == Page::Settings {
                            Page::Chats
                        } else {
                            Page::Settings
                        },
                        w,
                        cx,
                    )
                }),
            );
        #[cfg(target_family = "wasm")]
        let foot = foot.when(!browser::standalone(), |d| {
            d.child(fill_space()).child(self.symbol(
                "install",
                "Install app",
                "download",
                cx,
                Self::show_install,
            ))
        });
        sidebox.child(foot)
    }
}
