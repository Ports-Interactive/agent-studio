use super::*;
use studio_usage as quota;

// The current conversation is a destination, not a selectable listbox
// option. Leave aria-selected for actual tabs and options.
fn destination(button: Stateful<Div>, current: bool, menu: bool) -> Stateful<Div> {
    button.a11y_synthetic_children(move |tree| {
        let node = tree.parent_node();
        if current {
            node.set_aria_current(gpui_kit::accesskit::AriaCurrent::Page);
        }
        if menu {
            node.set_has_popup(gpui_kit::accesskit::HasPopup::Menu);
        }
    })
}

pub(in crate::workspace) fn limit_mark(left: u8, size: f32) -> Div {
    let p = palette();
    let bg = div()
        .size(control_px(size * 12.4 / 14.))
        .rounded_full()
        .bg(rgb(p.orange));
    let mut container = center().size(control_px(size)).flex_none().relative();
    if left >= 100 {
        return container.child(bg);
    }
    container = container.child(bg.opacity(0.3));
    if left > 0 {
        let angle = std::f32::consts::TAU * left as f32 / 100.;
        let (x, y) = (7. + angle.sin() * 6.2, 7. - angle.cos() * 6.2);
        let path = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><path d="M 7 7 L 7 0.8 A 6.2 6.2 0 {} 1 {x} {y} Z" /></svg>"#,
            u8::from(left > 50)
        );
        container = container.child(
            svg()
                .absolute()
                .inset_0()
                .size_full()
                .data(path.as_bytes())
                .text_color(rgb(p.orange)),
        );
    }
    container
}
impl Workspace {
    pub(super) fn row_color(&self, id: &str) -> Option<&str> {
        let owner = self.store.meta.fleet.owner(id)?;
        self.store
            .meta
            .list("accountColors")
            .iter()
            .find(|v| v["accountId"] == owner.id)?
            .get("color")?
            .as_str()
    }
}

impl Studio {
    pub(in crate::workspace) fn tick_navigation(&self, due: u64, cx: &Context<Self>) {
        let ws = self.ws();
        if ws.nav.clock.get().is_some_and(|at| at <= due) {
            return;
        }
        ws.nav.clock.set(Some(due));
        let instance = ws.instance.clone();
        let task = cx.spawn(async move |weak, app| {
            app.background_executor()
                .timer(Duration::from_millis(due.saturating_sub(millis())))
                .await;
            let _ = weak.update(app, |s, cx| {
                if s.ws().instance == instance && s.ws().nav.clock.get() == Some(due) {
                    s.ws().nav.clock.set(None);
                    cx.notify()
                }
            });
        });
        // Replacing a distant alarm must retire it. Otherwise a live row
        // could leave a separate midnight wake-up behind on every tick.
        ws.nav.alarm.replace(Some(task));
    }

    fn reminder_row(
        &self,
        id: &str,
        reset: bool,
        index: usize,
        height: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let ws = self.ws();
        let Some(c) = ws.store.get(id) else {
            return div();
        };
        let Some(reply) = c.messages.last() else {
            return div();
        };
        let current = ws.active == id && ws.page == Page::Chats;
        let key = id.to_owned();
        let location = ws.chat_place(c);
        let open = key.clone();
        let reply_id = reply.id.clone();
        let again = key.clone();
        let dismiss = key.clone();
        let last = reply_id.clone();
        let side = control_px(if touch_controls() { 44. } else { 24. });
        let button = |b: Stateful<Div>| b.size(side).justify_center().rounded(radius(6.));
        let title = c.title.clone();
        let card = row()
            .size_full()
            .relative()
            .border_1()
            .border_color(rgb(if current { p.strong } else { p.line }))
            .rounded(radius(8.))
            .bg(rgb(p.sheet))
            .pl(zoom_px(9.))
            .pr(zoom_px(3.))
            .gap(zoom_px(2.))
            .when(current, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(radius(8.))
                        .bg(rgba(token_rgba("selected")))
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top((height - zoom_px(18.)) / 2.)
                                .w(zoom_px(3.))
                                .h(zoom_px(16.))
                                .bg(rgb(p.accent_strong))
                                .rounded_full(),
                        ),
                )
            })
            .child(
                self.action(
                    format!("reminder-{}-{id}", if reset { "limit" } else { "chat" }),
                    c.title.clone(),
                    cx,
                    move |s, w, cx| s.open_reminder(&open, w, cx),
                )
                .tab_stop(false)
                .flex_1()
                .min_w_0()
                .h_full()
                .gap(zoom_px(7.))
                .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                .child(ws.folder_icon(
                    location.as_ref(),
                    13.,
                    if current { p.sub } else { p.muted },
                ))
                .child(
                    label(c.title.clone(), 13., if current { p.txt } else { p.sub })
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .when(current, |d| d.font_weight(FontWeight::MEDIUM)),
                ),
            )
            .child(
                button(
                    ws.nav.row_focus.track(
                        self.action(
                            format!("reminder-open-{id}"),
                            "Open",
                            cx,
                            move |s, w, cx| s.open_reminder(&key, w, cx),
                        )
                        .when(current, |b| destination(b, true, false)),
                        id,
                        Some(reset),
                    ),
                )
                .tooltip(|w, cx| Tooltip::new("Open").build(w, cx))
                .child(icon(
                    "message-square",
                    14.,
                    if reset { p.muted } else { p.accent_text },
                )),
            );
        let card = if reset {
            card.child(
                button(self.action(
                    format!("reminder-resume-{id}"),
                    "Continue",
                    cx,
                    move |s, w, cx| s.continue_limited(&again, &reply_id, true, w, cx),
                ))
                .tooltip(|w, cx| Tooltip::new("Continue").build(w, cx))
                .child(icon("play", 14., p.accent_text)),
            )
        } else {
            card.child(button(self.symbol(
                format!("again-{id}"),
                "Snooze again",
                "alarm-clock",
                cx,
                move |s, w, cx| {
                    let restore = s.leaving_row(index, &again, cx);
                    s.archive_chat(&again, true, w, cx);
                    s.follow_row(restore, w, cx)
                },
            )))
        };
        card.child(button(self.symbol(
            format!("dismiss-{}-{id}", if reset { "limit" } else { "chat" }),
            if reset { "Dismiss" } else { "Close" },
            "x",
            cx,
            move |s, w, cx| {
                let restore = s.leaving_row(index, &dismiss, cx);
                let due = s
                    .ws()
                    .store
                    .snooze(&dismiss, domain::Timeline::new(&s.ws().store.meta).latest())
                    == Some(domain::Snooze::Due);
                if reset {
                    s.cancel_limited(&dismiss, &last, w, cx);
                    if s.ws()
                        .store
                        .get(&dismiss)
                        .and_then(quota::held_until)
                        .is_some()
                    {
                        return;
                    }
                }
                if due {
                    s.toggle_mark("snoozes", &dismiss, w, cx);
                }
                s.follow_row(restore, w, cx)
            },
        )))
    }

    pub(super) fn open_run_row(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = self.ws().workflow_view().cloned() {
            self.drawer = false;
            v.update(cx, |v, cx| v.open(id, w, cx));
        }
    }
    fn run_row(&self, id: &str, cx: &Context<Self>) -> Div {
        let p = palette();
        let Some(view) = self.ws().workflow_view().map(|v| v.read(cx)) else {
            return div();
        };
        let Some(summary) = view.summary(id) else {
            return div();
        };
        let waiting = summary.questions > 0;
        let paused = summary.status.as_deref() == Some("paused");
        let state = if waiting {
            "Waiting for you"
        } else if paused {
            "Paused"
        } else {
            if summary.detail.is_empty() {
                "Running"
            } else {
                &summary.detail
            }
        };
        let hint = format!("{} · {state}", summary.title);
        let key = id.to_owned();
        let mut button = self
            .action(
                format!("active-flow-{id}"),
                hint.clone(),
                cx,
                move |s, w, cx| s.open_run_row(&key, w, cx),
            )
            .size_full()
            .gap(zoom_px(7.))
            .px(zoom_px(8.))
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
            .child(icon(
                if summary.mode.as_deref() == Some("dynamic") {
                    "target"
                } else {
                    "workflow"
                },
                13.,
                p.dim,
            ))
            .child(
                label(summary.title.clone(), 13., p.sub)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            );
        if waiting {
            button = button.child(motion::Mark::Question.draw(self, id, cx));
        } else if paused {
            button = button.child(icon("pause", 14., p.muted));
        } else if let Some(start) = summary.created_at.as_deref().and_then(domain::timestamp) {
            button = button.relative().child(motion::clock(1000, cx));
            button = button.child(
                label(
                    crate::history::elapsed(millis().saturating_sub(start)),
                    11.,
                    p.accent_text,
                )
                .flex_none(),
            );
        } else {
            button = button.child(motion::Mark::Spinner.draw(self, id, cx));
        }
        row().size_full().child(button)
    }

    pub(super) fn row_entry(
        &self,
        entry: &Entry,
        index: usize,
        tight: bool,
        height: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let ws = self.ws();
        let mut base = div().w_full().h(height).relative();
        let nav = &ws.nav;
        if nav.keyboard && index == nav.index {
            base = base
                .rounded(radius(7.))
                .border_1()
                .border_color(rgb(p.accent));
        }
        let (id, pinned) = match entry {
            Entry::Heading(name) => {
                let glyph = match *name {
                    "Snoozed" => "alarm-clock",
                    "Limit reset" => "timer-reset",
                    _ => "workflow",
                };
                return base.child(
                    row()
                        .size_full()
                        .px(zoom_px(8.))
                        .gap(zoom_px(7.))
                        .child(icon(glyph, 13., p.dim))
                        .child(label(*name, 11., p.dim).font_weight(FontWeight::MEDIUM)),
                );
            }
            Entry::Workflow(id) => return base.child(self.run_row(id, cx)),
            Entry::Reminder { id, reset } => {
                let card = self.reminder_row(id, *reset, index, height, cx);
                return base.child(
                    card.id(format!("reminder-card-{id}"))
                        .role(Role::Group)
                        .when_some(ws.store.get(id), |d, c| d.aria_label(c.title.clone())),
                );
            }
            Entry::Group {
                kind,
                key,
                name,
                detail,
                machine,
                show_machine,
                place,
                ..
            } => {
                let folder = *kind == Header::Folder;
                let glyph = match kind {
                    Header::Pinned => "pin",
                    Header::Session => "rotate-ccw-clock",
                    Header::Day => "calendar-days",
                    Header::Computer => "laptop",
                    Header::Folder => "folder",
                };
                let group = key.clone();
                let options = key.clone();
                let closed = ws.closed_groups.contains(key) && ws.query.is_empty();
                let reveal = touch_controls() || closed || (nav.keyboard && nav.index == index);
                let mut bar = row()
                    .size_full()
                    .group("sidebar-heading")
                    .gap(zoom_px(2.))
                    .when(folder, |d| d.pl(zoom_px(if tight { 8. } else { 16. })));
                let tooltip = if folder {
                    let env = place
                        .as_ref()
                        .and_then(|l| {
                            ws.store
                                .meta
                                .fleet
                                .environment(&l.environment_id)
                                .filter(|e| e.computer_id == l.computer_id)
                        })
                        .map_or("Unavailable environment", |e| e.name.as_str());
                    let path = place
                        .as_ref()
                        .map(|l| l.path.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Standalone chats without a project folder");
                    format!("{env} · {path}")
                } else {
                    detail.as_deref().unwrap_or(name.as_str()).to_owned()
                };
                let mut heading = self
                    .action(format!("group-{key}"), name.clone(), cx, move |s, _, cx| {
                        s.toggle_section(&group, cx)
                    })
                    .aria_expanded(!closed)
                    .when(folder || detail.is_some(), |d| {
                        d.aria_description(tooltip.clone())
                    })
                    .when(nav.keyboard && nav.index == index, |b| {
                        b.aria_active_descendant()
                    })
                    .when(matches!(kind, Header::Computer | Header::Folder), |b| {
                        b.aria_keyshortcuts("Alt+ArrowUp Alt+ArrowDown Shift+F10")
                    })
                    .on_key_down(cx.listener(move |s, e, w, cx| s.row_key(index, e, w, cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            s.start_nav_press(index, e, cx)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                            if s.nav_moves(&options, cx).is_some() {
                                s.open_nav_menu(
                                    Panel::Order(options.clone()),
                                    index,
                                    Some(e.position),
                                    w,
                                    cx,
                                );
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .gap(zoom_px(if tight { 3. } else { 7. }))
                    .px(zoom_px(if tight { 3. } else { 8. }))
                    .rounded(radius(6.))
                    .child(if folder {
                        ws.folder_icon(place.as_deref(), 14., p.muted)
                    } else {
                        icon(glyph, 13., p.dim).into_any_element()
                    })
                    .child(
                        label(
                            name.clone(),
                            if folder { 13. } else { 11. },
                            if folder { p.sub } else { p.dim },
                        )
                        .font_weight(FontWeight::MEDIUM)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    );
                if *show_machine && let Some(host) = machine.as_deref() {
                    heading = heading.child(
                        label(host.to_owned(), 11., p.dim)
                            .max_w(relative(0.42))
                            .min_w_0()
                            .truncate(),
                    );
                }
                if *kind == Header::Computer
                    && let Some(location) = place
                {
                    let host = ws.store.meta.fleet.host_of(location.target());
                    if (cfg!(target_family = "wasm") || host != ws.environment)
                        && !ws.link.computers.get(host).is_some_and(|r| r.online)
                    {
                        heading = heading.child(
                            label("Offline", 10., p.orange)
                                .font_weight(FontWeight::MEDIUM)
                                .flex_none()
                                .line_height(ui_px(16.))
                                .px(zoom_px(6.))
                                .rounded_full()
                                .bg(rgba(token_rgba("warning-soft"))),
                        );
                    }
                }
                if *kind != Header::Pinned || closed {
                    heading = heading.child(
                        center()
                            .size(control_px(12.))
                            .flex_none()
                            .when(!reveal, |d| {
                                d.opacity(0.)
                                    .group_hover("sidebar-heading", |d| d.opacity(1.))
                            })
                            .child(icon(
                                if closed {
                                    "chevron-right"
                                } else {
                                    "chevron-down"
                                },
                                12.,
                                p.dim,
                            )),
                    );
                }
                bar = bar.child(heading);
                if matches!(kind, Header::Computer | Header::Folder) {
                    let location = place.as_deref().cloned();
                    let enabled = location.as_ref().is_some_and(|l| ws.can_start_in(l));
                    let standalone = location.as_ref().is_none_or(|l| l.path.is_empty());
                    let tooltip = if !folder {
                        format!("New conversation on {name}")
                    } else if standalone {
                        "New standalone conversation".into()
                    } else {
                        format!("New conversation in {name}")
                    };
                    let label = machine
                        .as_deref()
                        .map_or_else(|| tooltip.clone(), |host| format!("{tooltip} on {host}"));
                    bar = bar.child(
                        self.action_base(format!("add-{key}"), label, cx, move |s, w, cx| {
                            if let Some(l) = &location
                                && s.ws().can_start_in(l)
                            {
                                s.start_in_group(l.clone(), w, cx)
                            }
                        })
                        .aria_disabled(!enabled)
                        .tab_stop(enabled)
                        .when(!enabled, |d| d.cursor_default())
                        .size(control_px(if touch_controls() { 44. } else { 26. }))
                        .justify_center()
                        .rounded(radius(6.))
                        .hover(move |d| d.bg(rgba(p.active)))
                        .child(icon("plus", 14., p.dim))
                        .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                        .when(!reveal, |d| {
                            d.opacity(0.)
                                .focus_visible(|d| crate::controls::focus_ring(d.opacity(1.)))
                                .group_hover("sidebar-heading", |d| d.opacity(1.))
                        }),
                    );
                }
                return base.child(bar);
            }
            Entry::Conversation { id, pinned, .. } => (id, pinned.as_deref()),
            Entry::Scratch(id) => (id, None),
        };

        let chat = ws.store.get(id);
        let scratch = if chat.is_none() {
            ws.scratch_draft(&format!("scratch:{id}"))
        } else {
            None
        };
        let name = chat
            .map(|c| c.title.clone())
            .or_else(|| scratch.map(|draft| ws.scratch_title(draft)))
            .unwrap_or_default();
        let active = ws.repos.index.lead(&ws.active) == id && ws.page == Page::Chats;
        let comparison = ws.repos.index.of(id);
        let now = millis();
        let face = comparison
            .and_then(|cmp| cmp.face(|member| ws.store.get(member), |c| quota::at_limit(c, now)))
            .or(chat);
        let (mut full, mut aria) = if scratch.is_some() {
            (
                format!("Unsent draft · {name}"),
                format!("Unsent draft: {name}"),
            )
        } else {
            (name.clone(), name.clone())
        };
        let summary = face.map(|chat| nav.replies.read(ws.store.navigation_revision(), chat));
        let status = summary
            .as_ref()
            .map_or_else(activity::Activity::default, |c| {
                if let Some(cmp) = comparison {
                    let ids = cmp.ids().collect::<Vec<_>>();
                    full.push_str(&format!(" · {} runs", ids.len()));
                    aria.push_str(&format!(", comparison of {} runs", ids.len()));
                    activity::Activity::read(self, c, &ids, active, cx)
                } else {
                    activity::Activity::read(self, c, &[&c.chat.id], active, cx)
                }
            });

        for note in &status.notes {
            full.push_str(" · ");
            full.push_str(note);
            aria.push_str(", ");
            aria.push_str(&note.to_lowercase());
        }
        let uses = summary.as_ref().map(|c| {
            let usage = activity::Uses::of(c);
            let label = usage.describe(ws);
            (usage.draw(ws, label.clone()), label)
        });

        let open = id.clone();
        let menu = id.clone();
        let touch = touch_controls();
        let archive =
            scratch.is_some() || summary.is_some_and(|c| !c.chat.archived() && c.live.is_none());
        let actions = !touch;
        let width = if touch {
            control_px(44.)
        } else {
            control_px(24.)
        };
        // On touch the always-visible archive target includes its gutter.
        // Keep the desktop inset for the two hover and keyboard targets.
        let padding = width * (usize::from(archive) + usize::from(actions)) as f32
            + zoom_px(if touch { 0. } else { 8. });
        let focused = nav.keyboard && index == nav.index;
        let bg = rgba(token_rgba("selected"));
        let mut button = self
            .action_base(format!("open-{id}"), aria, cx, move |s, w, cx| {
                s.select_chat(&open, w, cx)
            })
            .map(|b| destination(b, active, true))
            .aria_keyshortcuts(if scratch.is_some() {
                "Shift+F10"
            } else {
                "Alt+ArrowUp Alt+ArrowDown Shift+F10"
            })
            .when(focused, |b| b.aria_active_descendant())
            .on_key_down(cx.listener(move |s, e, w, cx| s.row_key(index, e, w, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| s.start_nav_press(index, e, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    s.open_nav_menu(Panel::Chat(menu.clone()), index, Some(e.position), w, cx);
                    cx.stop_propagation()
                }),
            )
            .tooltip(move |w, cx| Tooltip::new(full.clone()).build(w, cx))
            .size_full()
            .min_w_0()
            .relative()
            .rounded(radius(6.))
            .gap(zoom_px(8.))
            .pl(zoom_px(15.) + control_px(14.))
            .pr(zoom_px(10.))
            .when(archive || actions, |b| {
                if touch || focused {
                    b.pr(padding)
                } else {
                    b.group_hover("sidebar-chat", move |b| b.pr(padding))
                }
            })
            .hover(move |d| d.bg(if active { bg } else { rgba(p.hover) }))
            .when(active, |b| {
                b.bg(bg).child(
                    div()
                        .absolute()
                        .left_0()
                        .w(zoom_px(3.))
                        .h(zoom_px(16.))
                        .rounded_full()
                        .bg(rgb(p.accent_strong)),
                )
            });
        if let Some((mark, label)) = uses {
            button = button.aria_description(label).child(mark);
            let tint = if active { p.sub } else { p.dim };
            if comparison.is_some() {
                button = button.child(
                    svg()
                        .size(control_px(13.))
                        .flex_none()
                        .data(include_bytes!("../../repositories/icons/columns-3.svg").as_slice())
                        .text_color(rgb(tint)),
                );
            } else if pinned.is_some() {
                let loc = chat.and_then(|c| ws.chat_place(c));
                button = button.child(ws.folder_icon(loc.as_ref(), 13., tint));
            }
        } else {
            button = button.child(div().absolute().left(zoom_px(10.)).child(icon(
                "pen-line",
                13.,
                if active { p.sub } else { p.dim },
            )));
        }
        let color = if active {
            p.txt
        } else if scratch.is_some() {
            p.muted
        } else {
            p.sub
        };
        button = button.child(
            label(name.clone(), 13., color)
                .min_w_0()
                .flex_1()
                .truncate()
                .when(active, |d| d.font_weight(FontWeight::MEDIUM))
                .group_hover("sidebar-chat", move |d| d.text_color(rgb(p.txt))),
        );
        let button = button.when_some(status.tick, |d, ms| d.child(motion::clock(ms, cx)));
        let button = nav.row_focus.track(status.attach(button), id, None);
        let mut line = row()
            .group("sidebar-chat")
            .relative()
            .size_full()
            .child(button);
        let reveal = |button: Stateful<Div>| {
            button
                .absolute()
                .size(width)
                .rounded(radius(6.))
                .when(!touch && !focused, |d| {
                    d.opacity(0.)
                        .group_hover("sidebar-chat", |d| d.opacity(1.))
                        .focus_visible(|d| crate::controls::focus_ring(d.opacity(1.)))
                })
        };
        let edge = if touch { px(0.) } else { zoom_px(3.) };
        if archive {
            let key = id.clone();
            let draft = scratch.map(|d| d.updated_at);
            let hint = if draft.is_some() {
                "Discard draft"
            } else {
                "Move to history"
            };
            let aria = if draft.is_some() {
                format!("Discard draft: {name}")
            } else {
                format!("Move {name} to history")
            };
            line = line.child(
                reveal(
                    self.action_base(format!("archive-{id}"), aria, cx, move |s, w, cx| {
                        let restore = s.leaving_row(index, &key, cx);
                        if let Some(stamp) = draft {
                            s.discard_draft(&key, stamp, w, cx)
                        } else {
                            s.archive_chat(&key, false, w, cx)
                        }
                        s.follow_row(restore, w, cx);
                    })
                    .justify_center()
                    .hover(move |d| d.bg(rgba(p.active)))
                    .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
                    .child(icon("archive", 14., p.dim)),
                )
                .right(edge),
            );
        }
        // Match sidebar keyboard order: chat, Archive, then optional actions.
        if actions {
            let key = id.clone();
            line = line.child(
                reveal(self.symbol(
                    format!("actions-{id}"),
                    "Conversation actions",
                    "ellipsis",
                    cx,
                    move |s, w, cx| s.open_nav_menu(Panel::Chat(key.clone()), index, None, w, cx),
                ))
                .right(edge + if archive { width } else { px(0.) }),
            );
        }
        base.when(pinned.is_none(), |d| {
            d.pl(zoom_px(if tight { 8. } else { 16. }))
        })
        .child(line)
    }
}
