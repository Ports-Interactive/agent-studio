use super::*;
use studio_domain::Block;

mod activity;
mod menu;
mod motion;
mod movement;
mod reveal;
mod search;

mod drag;
mod follow;
mod geometry;
mod gesture;
mod groups;
mod input;
mod layer;
mod lift;
mod rows;
mod swipe;
pub(super) use groups::Index;
use groups::{Entry, Header};
pub(super) use input::Navigator;
pub(super) use motion::clock;
pub(super) use rows::limit_mark;

impl Studio {
    pub(super) fn pc_mail_rows(
        &self,
        keys: &HashSet<&str>,
        w: &Window,
        cx: &App,
    ) -> Option<crate::capacity::MailLane> {
        let ws = self.ws();
        if ws.workflow_mode() || ws.shelf_tab().is_some() {
            return None;
        }
        let entries = ws.navigation_rows(self.history, cx);
        // One visual row can be the endpoint for several comparison runs.
        // Preserve the sender/recipient identity for delivery and read events.
        let mut participants: HashMap<&str, Vec<&str>> = HashMap::new();
        for &id in keys {
            participants
                .entry(ws.repos.index.lead(id))
                .or_default()
                .push(id);
        }
        let active = (ws.page == Page::Chats).then(|| ws.repos.index.lead(&ws.active));
        let geometry = entries.layout(w);
        let pose = ws.nav.pose(&geometry);
        let now = Instant::now();
        let rows = entries
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let Entry::Conversation { id, pinned, .. } = row else {
                    return None;
                };
                Some((
                    {
                        let mut slot = geometry.slots[i];
                        if let Some(pose) = pose {
                            slot.top += pose.offset(i, now);
                        }
                        slot
                    },
                    participants.get(id.as_str())?,
                    pinned.is_some(),
                    active == Some(id.as_str()),
                ))
            })
            .flat_map(|(slot, members, pinned, current)| {
                members
                    .iter()
                    .map(move |&id| (slot.top, slot.height, id, pinned, current))
            });
        Some(crate::capacity::MailLane::new(
            ws.nav.scroll[self.history as usize].base_handle(),
            rows,
        ))
    }

    pub(super) fn navigation(&mut self, side: f32, w: &mut Window, cx: &mut Context<Self>) -> Div {
        self.refresh_search(w, cx);
        if self.ws().nav.landing.is_some() && (!self.ws().nav.landing() || cx.reduce_motion()) {
            self.ws_mut().nav.landing = None;
        }
        let p = palette();
        let ws = self.ws();
        let entries = ws.navigation_rows(self.history, cx);
        let alpha = ws.entrances.sidebar.alpha;
        let [active, archived] = entries.count;
        let compact = Self::drawer_layout(w);
        let small = Self::short_desktop(w);
        let padding = zoom_px(if small {
            8.
        } else if compact {
            12.
        } else {
            10.
        });
        let available = px(side) - padding * 2.;
        let tight = available < ui_px(174.);
        // A short landscape phone leaves its metered sidebar pinned. Keep
        // the surrounding chrome small, reserving 44px rows for the list.
        let short = !compact && Self::composer_phone(w);
        let mut header = row()
            .h(zoom_px(if small {
                38.
            } else if short {
                42.
            } else {
                52.
            }))
            .mb(zoom_px(2.))
            .flex_none()
            .pl(zoom_px(if compact {
                6.
            } else if tight {
                4.
            } else {
                8.
            }))
            .when(cfg!(target_family = "wasm") && tight, |d| {
                d.mr(zoom_px(-6.))
            })
            .child(
                self.action_base("home", "Agent Studio", cx, |s, w, cx| {
                    s.visit(Page::Chats, w, cx)
                })
                .window_control_area(WindowControlArea::Drag)
                .h_full()
                .flex_1()
                .font_family(SANS)
                .child(mark(18., p.accent_strong))
                .child(
                    tight_label("agent", 15., p.txt)
                        .font_weight(FontWeight(650.))
                        .ml(zoom_px(if tight { 7. } else { 10. })),
                )
                .child(tight_label("studio", 15., p.muted))
                .when(cfg!(target_family = "wasm"), |v| {
                    v.child(
                        label("Viewer", 10., p.muted)
                            .ml(zoom_px(if tight { 6. } else { 10. }))
                            .font_weight(FontWeight::MEDIUM)
                            .rounded_full()
                            .px(zoom_px(if tight { 4. } else { 6. }))
                            .py(zoom_px(1.))
                            .border_1()
                            .border_color(rgba(token_rgba("border-strong"))),
                    )
                }),
            );
        if compact {
            header = header.child(
                self.action("close-nav", "Close conversations", cx, Self::toggle_nav)
                    .size(zoom_px(if small { 32. } else { 44. }))
                    .justify_center()
                    .mr(zoom_px(-5.))
                    .track_focus(&ws.nav.drawer.close)
                    .child(crate::controls::press_icon("x", 20., p.muted)),
            );
        }
        let mut sidebox = col()
            .relative()
            .h_full()
            .w(px(side))
            .flex_none()
            .bg(rgb(p.nav))
            .px(padding)
            .child(header)
            .child(self.flow_tabs(available, cx));
        if let Some(view) = ws.workflow_view().filter(|_| ws.workflow_mode()) {
            sidebox = sidebox.child(
                col()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .opacity(alpha)
                    .child(crate::workflows::sidebar(view, cx)),
            );
        } else {
            let library = ws.shelf_tab();
            let panel_name = if self.history {
                "Conversation history"
            } else {
                "Active conversations"
            };
            let search = library
                .map(|v| v.read(cx).search_input().clone())
                .unwrap_or_else(|| self.search.clone());
            let search_label = if library.is_some() {
                "Search screens"
            } else {
                "Search conversations"
            };
            // Leave room for both borders, the padding, icon and gap. The
            // full name stays available to assistive technology at any width.
            let empty = search.read(cx).text().len() == 0;
            if empty {
                let room = f32::from(available - zoom_px(40.)) - 2.;
                let hint = if crate::controls::text_width(search_label, 13., w) > room {
                    "Search"
                } else {
                    search_label
                };
                if search.read(cx).presentation().placeholder().as_ref() != hint {
                    search.update(cx, |v, cx| v.set_placeholder(hint, w, cx));
                }
            }
            sidebox = sidebox.child(
                row()
                    .flex_none()
                    .h(control_px(if small {
                        30.
                    } else if short {
                        34.
                    } else if touch_controls() {
                        44.
                    } else {
                        32.
                    }))
                    .mt(zoom_px(if small {
                        4.
                    } else if short {
                        6.
                    } else {
                        12.
                    }))
                    .mb(zoom_px(if small {
                        4.
                    } else if short {
                        6.
                    } else {
                        10.
                    }))
                    .gap(zoom_px(8.))
                    .pl(zoom_px(10.))
                    .pr(zoom_px(4.))
                    .rounded(radius(8.))
                    .bg(rgba(p.hover))
                    .border_1()
                    .border_color(rgba(token_rgba("border")))
                    .when_some(ws.inspect.as_ref(), |d, probe| {
                        d.relative().child(probe.bounds("nav-search".into()))
                    })
                    .child(icon("search", 14., p.dim))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&search)
                                .appearance(false)
                                .bordered(false)
                                .with_size(ControlSize::Size(ui_px(12.)))
                                .p_0()
                                .text_size(ui_px(12.))
                                .aria_label(search_label),
                        ),
                    )
                    .when(library.is_none() && !empty, |d| {
                        d.child(
                            self.action("clear-search", "Clear search", cx, Self::clear_search)
                                .size(control_px(if touch_controls() { 32. } else { 20. }))
                                .justify_center()
                                .child(icon("x", 13., p.sub)),
                        )
                    }),
            );
            let mut tabs = row()
                .id("nav-tabs")
                .gap(zoom_px(2.))
                .role(Role::TabList)
                .aria_label("Conversations and screens")
                .on_key_down(cx.listener(Self::navigation_tab))
                .w_full()
                .flex_none()
                .rounded(radius(8.))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgba(p.hover))
                .h(control_px(if small {
                    30.
                } else if short {
                    36.
                } else if touch_controls() {
                    46.
                } else {
                    32.
                }))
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
                    .role(Role::Tab)
                    .aria_selected(current)
                    .aria_description(match count {
                        1 => "1 conversation".to_owned(),
                        _ => format!("{count} conversations"),
                    })
                    .when(current, |b| b.track_focus(&ws.nav.tab))
                    .tab_stop(current)
                    .h_full()
                    .min_w_0()
                    .flex_1()
                    .justify_center()
                    .gap(zoom_px(if tight { 3. } else { 6. }))
                    .rounded(radius(6.))
                    .when(current, |d| {
                        d.bg(rgb(p.fill))
                            .border_1()
                            .border_color(rgba(token_rgba("border")))
                            .shadow_sm()
                    })
                    .child(
                        label(name, 12., if current { p.txt } else { p.muted })
                            .font_weight(FontWeight::MEDIUM)
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        label(
                            count.to_string(),
                            11.,
                            if current { p.muted } else { p.dim },
                        )
                        .font_weight(FontWeight::MEDIUM)
                        .flex_none(),
                    ),
                );
            }
            if let Some(view) = ws.shelf_view() {
                let current = library.is_some();
                let count = view.read(cx).count();
                let wide = available > ui_px(340.2);
                tabs = tabs.child(
                    self.action("Screens", "Screens", cx, Self::open_shelf)
                        .role(Role::Tab)
                        .aria_selected(current)
                        .when_some(count, |b, n| {
                            b.aria_description(if n == 1 {
                                "1 screen".to_owned()
                            } else {
                                format!("{n} screens")
                            })
                            .when_some(
                                ws.inspect.as_ref(),
                                |b, probe| {
                                    b.relative()
                                        .child(probe.bounds(format!("screen-count-{n}").into()))
                                },
                            )
                        })
                        .when(current, |b| b.track_focus(&ws.nav.tab))
                        .tab_stop(current)
                        .h_full()
                        .min_w_0()
                        .when(wide, |d| d.flex_1())
                        .when(!wide, |d| {
                            d.px(zoom_px(if tight { 5. } else { 8. })).flex_none()
                        })
                        .justify_center()
                        .gap(zoom_px(6.))
                        .rounded(radius(6.))
                        .when(current, |d| {
                            d.bg(rgb(p.fill))
                                .border_1()
                                .border_color(rgba(token_rgba("border")))
                                .shadow_sm()
                        })
                        .when(!wide, |d| {
                            d.child(icon(
                                "layout-dashboard",
                                14.,
                                if current { p.txt } else { p.muted },
                            ))
                        })
                        .when(wide, |d| {
                            d.child(
                                label("Screens", 12., if current { p.txt } else { p.muted })
                                    .font_weight(FontWeight::MEDIUM)
                                    .min_w_0()
                                    .truncate(),
                            )
                        })
                        .when_some(count, |d, n| {
                            d.child(
                                label(n.to_string(), 11., if current { p.muted } else { p.dim })
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate(),
                            )
                        }),
                );
            }
            sidebox = sidebox.child(tabs);
            if let Some(view) = library {
                sidebox = sidebox.child(
                    col()
                        .id("screens-panel")
                        .role(Role::TabPanel)
                        .aria_label("Screens")
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .mt(zoom_px(7.))
                        .opacity(alpha)
                        .child(view.clone()),
                );
            } else {
                if entries.rows.is_empty() {
                    let (glyph, line) = if ws.nav.search.first_scan() {
                        ("search", "Searching…")
                    } else if !ws.query.is_empty() {
                        ("search-x", "No matches")
                    } else if self.history {
                        ("clock", "No conversations in History")
                    } else {
                        ("message-square", "No active conversations")
                    };
                    sidebox = sidebox.child(
                        col()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .items_center()
                            .opacity(alpha)
                            .id("empty-navigation")
                            .role(Role::TabPanel)
                            .aria_label(panel_name)
                            .track_focus(&ws.nav.focus)
                            .tab_index(0)
                            .focus_visible(crate::controls::focus_ring)
                            .overflow_y_scroll()
                            .pt(zoom_px(44.))
                            .px(zoom_px(12.))
                            .pb(zoom_px(16.))
                            .gap(zoom_px(10.))
                            .child(
                                center()
                                    .size(control_px(36.))
                                    .rounded(radius(10.))
                                    .bg(rgb(p.sheet))
                                    .border_1()
                                    .border_color(rgb(p.line))
                                    .relative()
                                    .flex_none()
                                    .when_some(ws.inspect.as_ref(), |d, p| {
                                        d.child(p.bounds("nav-empty".into()))
                                    })
                                    .child(icon(glyph, 17., p.muted)),
                            )
                            .child(
                                label(line, 12., p.sub)
                                    .id("empty-navigation-message")
                                    .role(Role::Status)
                                    .aria_label(line)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_center()
                                    .flex_none(),
                            ),
                    );
                } else {
                    // Session titles advance at local midnight even if the
                    // user leaves History open with no active work.
                    if self.history && entries.expires != u64::MAX {
                        sidebox = sidebox.child(motion::when_painted(Some(entries.expires), cx));
                    }
                    let layout = entries.layout(w);
                    let scroll = &ws.nav.scroll[self.history as usize];
                    let list = base::v_virtual_list(
                        cx.entity(),
                        "conversation-rows",
                        layout.sizes.clone(),
                        move |s, indices, w, cx| {
                            s.visible_navigation(&entries, indices, tight, w, cx)
                        },
                    )
                    .track_scroll(scroll);
                    let bar = base::Scrollbar::vertical(scroll);
                    let phone = touch_controls();
                    let bar = if phone {
                        bar
                    } else {
                        bar.mode(base::ScrollbarMode::Always).viewport_from_layout()
                    };
                    sidebox =
                        sidebox.child(
                            div()
                                .id("conversation-list")
                                .role(Role::TabPanel)
                                .aria_label(panel_name)
                                .when(!ws.nav.keyboard, |list| {
                                    list.focus_visible(crate::controls::focus_ring)
                                })
                                .opacity(alpha)
                                .relative()
                                .track_focus(&ws.nav.focus)
                                .tab_index(0)
                                .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                                    s.navigation_key(e, w, cx)
                                }))
                                .flex_1()
                                .min_h_0()
                                .mt(zoom_px(if short || small { 5. } else { 12. }))
                                .when(!phone, |d| d.mr(zoom_px(-4.)).pr(zoom_px(11.)))
                                .child(list)
                                // An absolute element without an inset keeps
                                // its static origin below the preceding list.
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .when_some(ws.inspect.as_ref(), |d, p| {
                                            d.child(p.bounds("nav-rail".into()))
                                        })
                                        .child(bar),
                                ),
                        );
                }
            }
        }
        let gap = zoom_px(if compact { 2. } else { 3. });
        let hit = if compact && cfg!(target_family = "wasm") {
            ((available - gap * 3.) / 4.).clamp(px(1.), zoom_px(44.))
        } else {
            control_px(32.)
        };
        // Compact resource meters, reservations and power share the row
        // with three desktop shortcuts. Keep their full-height hit areas
        // and focus rings even at minimum width with larger interface text.
        let slot = if cfg!(target_family = "wasm") {
            control_px(34.).max(hit)
        } else {
            let count = 3. + ws.capacity.view.read(cx).sidebar_tool_count() as f32;
            ((available - zoom_px(3.) * (count - 1.)) / count).max(px(1.))
        };
        let foot = row()
            .h(control_px(if small {
                40.
            } else if short {
                47.
            } else if touch_controls() {
                63.
            } else {
                53.
            }))
            .w_full()
            .border_t_1()
            .border_color(rgb(p.line))
            .gap(gap)
            .flex_none()
            .children(crate::capacity::footer(&ws.capacity.view, slot, w, cx))
            .child(
                self.symbol(
                    "account-usage",
                    "Usage",
                    "chart-no-axes-column",
                    cx,
                    |s, w, cx| s.show_panel(Panel::Usage, w, cx),
                )
                .size(hit)
                .max_w(slot),
            )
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
                })
                .size(hit)
                .max_w(slot),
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
                })
                .size(hit)
                .max_w(slot),
            );
        let foot = foot.children(crate::capacity::shutdown(&ws.capacity.view, slot, cx));
        #[cfg(target_family = "wasm")]
        let foot = foot.when(!browser::standalone(), |d| {
            d.child(
                self.symbol("install", "Install app", "download", cx, Self::show_install)
                    .size(hit)
                    .max_w(slot),
            )
        });
        #[cfg(not(target_family = "wasm"))]
        let updates = self.update_in_sidebar(cx);
        #[cfg(target_family = "wasm")]
        let updates = None::<Div>;
        let meters = crate::capacity::meters(&ws.capacity.view, w, cx);
        let sidebox = if small {
            // Keep the footer pinned. At the minimum height, the remaining
            // space can be shorter than the brand, search, tabs and a single
            // list item. Scroll that stack, leaving the virtual list's own
            // wheel, scrollbar and keyboard selection inside it intact.
            let scroll = &ws.nav.drawer.short_scroll;
            let scroller = div()
                .id("short-navigation")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(scroll)
                // After the stacked controls, leave room for a computer,
                // a project and its first chat without a second scroll.
                .child(sidebox.min_h(control_px(252.)))
                .child(col().px(padding).children(updates).children(meters));
            col()
                .relative()
                .h_full()
                .w(px(side))
                .flex_none()
                .bg(rgb(p.nav))
                .child(
                    div().relative().min_h_0().flex_1().child(scroller).child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(base::Scrollbar::vertical(scroll)),
                    ),
                )
                .child(div().flex_none().px(padding).child(foot))
        } else {
            sidebox.children(updates).children(meters).child(foot)
        };
        sidebox
            .children(crate::capacity::mail_overlay(&ws.capacity.view, cx))
            .when(!ws.workflow_mode(), |d| d.child(self.nav_gestures(cx)))
    }
}
