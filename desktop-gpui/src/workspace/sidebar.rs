use super::*;
use studio_domain::Block;

mod movement;

mod drag;
mod groups;
mod input;
mod rows;
pub(super) use groups::Index;
use groups::{Entry, Header};
pub(super) use input::Navigator;
pub(super) use rows::limit_mark;

impl Studio {
    pub(super) fn pc_mail_rows(
        &self,
        keys: &HashSet<&str>,
        cx: &App,
    ) -> Option<crate::capacity::MailLane> {
        let ws = self.ws();
        if ws.workflow_mode() || ws.shelf_tab().is_some() {
            return None;
        }
        let entries = ws.navigation_rows(self.history, cx);
        let rows = entries
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| match row {
                Entry::Conversation { id, pinned, .. } if keys.contains(id.as_str()) => {
                    Some((i, id.as_str(), pinned.is_some()))
                }
                _ => None,
            });
        Some(crate::capacity::MailLane::new(
            &ws.nav.scroll[self.history as usize],
            rows::row_height(),
            &ws.active,
            rows,
        ))
    }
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
        ws.nav_index.clear();
        ws.query = q.clone();
        ws.search_results.clear();
        if !q.is_empty() {
            let items = ws
                .store
                .order()
                .iter()
                .filter_map(|id| ws.store.snapshot(id))
                .collect::<Vec<_>>();
            let meta = ws.store.meta.clone();
            cx.spawn(async move|weak,app|{
                let query=q.clone();
                let results=app.background_executor().spawn(async move{
                    let mut out=items.into_iter().filter(|c|{
                        let location=c.location.as_ref();
                        let computer=location.and_then(|l|meta.fleet.computers.iter().find(|v|v.id==l.computer_id));
                        let environment=location.and_then(|l|meta.fleet.environment(l.target()));
                        [c.title.as_str(),c.settings.provider.name(),location.map_or("",|l|l.path.as_str()),c.get("worktree")["folder"].as_str().unwrap_or_default(),computer.map_or("",|c|&c.name),environment.map_or("",|e|&e.name)].iter().any(|s|s.to_lowercase().contains(&query))||
                        c.messages.iter().any(|m|m.blocks.iter().any(|b|matches!(b.as_ref(),Block::Markdown{text,..} if text.to_lowercase().contains(&query))))
                    }).collect::<Vec<_>>();
                    out.sort_by(|a,b|b.updated_at.cmp(&a.updated_at));
                    out.into_iter().map(|c|c.id.clone()).collect()
                }).await;
                let _=weak.update(app,|s,cx|if s.ws().query==q{
                    s.ws_mut().search_results=results;
                    s.ws().nav_index.clear();
                    cx.notify();
                });
            }).detach();
        }
        cx.notify();
    }
    pub(super) fn navigation(&self, side: f32, _w: &Window, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let entries = ws.navigation_rows(self.history, cx);
        let [active, archived] = entries.count;
        let mut header = row().h(zoom_px(54.)).flex_none().pl(zoom_px(8.)).child(
            self.action("home", "Agent Studio", cx, |s, w, cx| {
                s.visit(Page::Chats, w, cx)
            })
            .window_control_area(WindowControlArea::Drag)
            .h_full()
            .flex_1()
            .child(mark(16., self.accent))
            .child(title("agent", 15., p.txt).ml(zoom_px(10.)))
            .child(label("studio", 15., p.muted))
            .when(cfg!(target_family = "wasm"), |v| {
                v.child(
                    label("Viewer", 10., p.muted)
                        .ml(zoom_px(9.))
                        .rounded_full()
                        .px(zoom_px(6.))
                        .border_1()
                        .border_color(rgb(p.line)),
                )
            }),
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
            .relative()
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
            let library = ws.shelf_tab();
            let search = library
                .map(|v| v.read(cx).search_input())
                .unwrap_or(&self.search);
            sidebox = sidebox.child(
                row()
                    .flex_none()
                    .h(control_px(if touch_controls() { 44. } else { 32. }))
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
                            Input::new(search)
                                .appearance(false)
                                .with_size(ControlSize::Size(ui_px(13.)))
                                .aria_label(if library.is_some() {
                                    "Search screens"
                                } else {
                                    "Search conversations"
                                }),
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
                .h(control_px(if touch_controls() { 44. } else { 32. }))
                .p(zoom_px(2.));
            for (mode, name, count) in [(false, "Active", active), (true, "History", archived)] {
                let current = library.is_none() && self.history == mode;
                tabs = tabs.child(
                    self.action(name, name, cx, move |s, w, cx| {
                        s.leave_shelf(cx);
                        s.history = mode;
                        s.nav_cursor(0, false);
                        s.ws().nav.focus.focus(w, cx);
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
            if let Some(view) = ws.shelf_view() {
                let current = library.is_some();
                let count = view.read(cx).count();
                let wide = side >= f32::from(ui_px(303.));
                tabs = tabs.child(
                    self.action("Screens", "Screens", cx, Self::open_shelf)
                        .h_full()
                        .w(if wide {
                            ui_px(89.)
                        } else if count.is_some() {
                            ui_px(42.)
                        } else {
                            ui_px(32.)
                        })
                        .min_w_0()
                        .justify_center()
                        .gap(zoom_px(5.))
                        .rounded(radius(6.))
                        .when(current, |d| {
                            d.bg(rgb(p.fill)).border_1().border_color(rgb(p.strong))
                        })
                        .child(icon(
                            "layout-dashboard",
                            14.,
                            if current { p.txt } else { p.muted },
                        ))
                        .when(wide, |d| {
                            d.child(title("Screens", 12., if current { p.txt } else { p.muted }))
                        })
                        .when_some(count, |d, n| {
                            d.child(label(n.to_string(), 11., p.dim).truncate())
                        }),
                );
            }
            sidebox = sidebox.child(tabs);
            if let Some(view) = library {
                sidebox = sidebox.child(
                    col()
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .mt(zoom_px(7.))
                        .child(view.clone()),
                );
            } else {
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
                if entries.rows.is_empty() && active_runs {
                    sidebox = sidebox.child(div().flex_1())
                } else if entries.rows.is_empty() {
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
                            entries.rows.len(),
                            move |indices, _, app| {
                                entity.update(app, |s, cx| {
                                    indices
                                        .filter_map(|index| {
                                            entries
                                                .rows
                                                .get(index)
                                                .map(|entry| s.row_entry(entry, index, cx))
                                        })
                                        .collect::<Vec<_>>()
                                })
                            },
                        )
                        .track_scroll(&ws.nav.scroll[self.history as usize])
                        .track_focus(&ws.nav.focus)
                        .tab_index(0)
                        .on_key_down(
                            cx.listener(|s, e: &KeyDownEvent, w, cx| s.navigation_key(e, w, cx)),
                        )
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .mt(zoom_px(7.)),
                    );
                }
            }
        }
        let foot = row()
            .h(control_px(52.))
            .w_full()
            .border_t_1()
            .border_color(rgb(p.line))
            .gap(zoom_px(3.))
            .flex_none()
            .children(crate::capacity::footer(&ws.capacity.view, _w, cx))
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
        let foot = foot.children(crate::capacity::shutdown(&ws.capacity.view, cx));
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
        sidebox
            .children(crate::capacity::meters(&ws.capacity.view, _w, cx))
            .child(foot)
            .children(crate::capacity::mail_overlay(&ws.capacity.view, cx))
            .when(!ws.workflow_mode(), |d| {
                d.child(self.nav_gestures(cx)).children(self.nav_preview())
            })
    }
}
