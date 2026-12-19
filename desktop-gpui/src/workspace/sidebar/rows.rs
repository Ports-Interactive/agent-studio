use super::*;
use studio_usage as quota;

pub(super) fn row_height() -> Pixels {
    control_px(if touch_controls() { 45. } else { 32. })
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
fn timer(s: u64) -> String {
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m {}s", s / 60, s % 60),
        _ => format!("{}h {}m", s / 3600, s / 60 % 60),
    }
}
impl Workspace {
    pub(super) fn mark_color(&self, settings: &Settings) -> Option<&str> {
        let owner = self
            .store
            .meta
            .fleet
            .owner(settings.connection_id.as_deref()?)?;
        self.store
            .meta
            .list("accountColors")
            .iter()
            .find(|v| v["accountId"] == owner.id)?
            .get("color")?
            .as_str()
    }
    fn nav_status(&self, c: &Conversation, now: u64) -> Option<(Div, String)> {
        let p = palette();
        let live = c.running();
        let glyph = |key: &str, color, text: &str| {
            Some((
                center().size(control_px(15.)).child(icon(key, 14., color)),
                text.to_string(),
            ))
        };
        if live.is_some_and(studio_alerts::requests_attention) {
            return glyph(
                "message-circle-question-mark",
                p.orange,
                "Waiting for an answer",
            );
        }
        if live.is_some_and(|m| m.flag("compact") || m.get("compaction")["status"] == "running") {
            return glyph("fold-vertical", p.accent, "Compacting context");
        }
        if live.is_none() && self.store.snooze(&c.id, 0).is_some() {
            return glyph("alarm-clock", p.muted, "Snoozed");
        }
        if live.is_none() && quota::at_limit(c, now) {
            let wait = c
                .messages
                .last()
                .and_then(|m| quota::limit_wait(m, Some(c.settings.provider)));
            let left = wait.as_ref().map_or(100, |w| quota::limit_left(w, now));
            return Some((
                limit_mark(left, 14.),
                quota::limit_notes(c, now).join(" · "),
            ));
        }
        if self.work.monitored.contains(&c.id) || self.alerts.reports.keeper(&c.id, now).is_some() {
            return glyph("radar", p.accent, "Monitoring");
        }
        let message = live?;
        if message.get("resting")["until"].is_number() {
            return glyph("moon", p.sub, "Resting");
        }
        let mut right = row().gap(zoom_px(5.));
        if let Some(steps) = message.get("plan")["steps"]
            .as_array()
            .filter(|s| !s.is_empty())
        {
            let done = steps.iter().filter(|s| s["status"] == "completed").count();
            right = right.child(label(format!("{done}/{}", steps.len()), 11., p.muted))
        }
        if let Some(t) = domain::timestamp(&message.created_at) {
            let time = timer(now.saturating_sub(t) / 1000);
            return Some((
                right.child(label(time.clone(), 11., p.sub)),
                format!("Running · {time}"),
            ));
        }
        glyph("activity", p.accent, "Running")
    }
}

impl Studio {
    fn tick_navigation(&self, ms: u64, cx: &Context<Self>) {
        let now = millis();
        let due = now + ms - now % ms;
        let ws = self.ws();
        if ws.nav.clock.get().is_some_and(|at| at <= due) {
            return;
        }
        ws.nav.clock.set(Some(due));
        let instance = ws.instance.clone();
        cx.spawn(async move |weak, app| {
            app.background_executor()
                .timer(Duration::from_millis(due.saturating_sub(millis())))
                .await;
            let _ = weak.update(app, |s, cx| {
                if s.ws().instance == instance && s.ws().nav.clock.get() == Some(due) {
                    s.ws().nav.clock.set(None);
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn reminder_row(&self, id: &str, reset: bool, actions: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let Some(c) = self.ws().store.get(id) else {
            return div();
        };
        let Some(reply) = c.messages.last() else {
            return div();
        };
        let key = id.to_owned();
        let title = if reset { "Limit reset" } else { "Snoozed" };
        let mut root = row()
            .size_full()
            .px(zoom_px(6.))
            .gap(zoom_px(6.))
            .bg(rgb(p.sheet));
        if !actions {
            return root
                .rounded_t(radius(8.))
                .child(icon(
                    if reset { "clock" } else { "alarm-clock" },
                    13.,
                    p.accent,
                ))
                .child(label(title, 11., p.muted))
                .child(
                    self.action(
                        format!("reminder-{}-{id}", if reset { "limit" } else { "chat" }),
                        c.title.clone(),
                        cx,
                        move |s, w, cx| s.select_chat(&key, w, cx),
                    )
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(zoom_px(3.))
                    .when(self.ws().active == id, |el| el.bg(rgba(p.active)))
                    .child(label(c.title.clone(), 12., p.txt).truncate().min_w_0()),
                );
        }
        let name = if reset { "Continue" } else { "Open" };
        let reply_id = reply.id.clone();
        let last = reply_id.clone();
        root = root.rounded_b(radius(8.)).justify_end().child(
            self.action(
                format!("reminder-{}-{}", if reset { "resume" } else { "open" }, id),
                name,
                cx,
                move |s, w, cx| {
                    if reset {
                        s.continue_limited(&key, &last, true, w, cx)
                    } else {
                        s.select_chat(&key, w, cx)
                    }
                },
            )
            .h_full()
            .px(zoom_px(5.))
            .child(label(name, 12., p.accent)),
        );
        if !reset {
            let key = id.to_owned();
            root = root.child(
                self.symbol(
                    format!("again-{id}"),
                    "Snooze again",
                    "alarm-clock",
                    cx,
                    move |s, w, cx| s.archive_chat(&key, true, w, cx),
                )
                .h_full(),
            );
        }
        let key = id.to_owned();
        root.child(
            self.symbol(
                format!("dismiss-{}-{id}", if reset { "limit" } else { "chat" }),
                "Dismiss",
                "x",
                cx,
                move |s, w, cx| {
                    if reset {
                        s.cancel_limited(&key, &reply_id, w, cx)
                    } else if s
                        .ws()
                        .store
                        .snooze(&key, domain::Timeline::new(&s.ws().store.meta).latest())
                        == Some(domain::Snooze::Due)
                    {
                        s.toggle_mark("snoozes", &key, w, cx)
                    }
                },
            )
            .h_full(),
        )
    }
    pub(super) fn row_entry(&self, entry: &Entry, index: usize, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let mut base = div().w_full().h(row_height()).relative();
        let nav = &ws.nav;
        if nav.keyboard && index == nav.index {
            base = base
                .rounded(radius(7.))
                .border_1()
                .border_color(rgb(p.accent));
        }
        let (dragged, drop) = self.placement(index);
        if dragged {
            base = base.opacity(0.4)
        }
        if let Some(below) = drop {
            base = base.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .h(zoom_px(2.))
                    .when(below, |d| d.bottom_0())
                    .when(!below, |d| d.top_0())
                    .bg(rgb(p.accent)),
            )
        }
        let (id, pinned) = match entry {
            Entry::Reminder { id, reset, actions } => {
                return base.child(self.reminder_row(id, *reset, *actions, cx));
            }
            Entry::Group {
                kind,
                key,
                name,
                place,
                ..
            } => {
                let folder = *kind == Header::Folder;
                let first = matches!(kind, Header::Session | Header::Computer);
                let glyph = match kind {
                    Header::Pinned => "pin",
                    Header::Session => "calendar-days",
                    Header::Computer => "laptop",
                    Header::Folder if place.as_ref().is_none_or(|l| l.path.is_empty()) => {
                        "message-circle"
                    }
                    Header::Folder => "folder",
                };
                let group = key.clone();
                let options = key.clone();
                let closed = ws.closed_groups.contains(key) && ws.query.is_empty();
                let mut bar = row()
                    .size_full()
                    .gap(zoom_px(2.))
                    .when(folder, |r| r.pl(zoom_px(15.)));
                let mut heading = self
                    .action(format!("group-{key}"), name.clone(), cx, move |s, _, cx| {
                        s.toggle_section(&group, cx)
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            s.start_nav_press(index, e.position, cx)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, _, w, cx| {
                            if s.nav_moves(&options, cx).is_some() {
                                s.show_panel(Panel::Order(options.clone()), w, cx);
                                cx.stop_propagation()
                            }
                        }),
                    )
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .gap(zoom_px(7.))
                    .pl(zoom_px(8.))
                    .pr(zoom_px(4.))
                    .child(icon(
                        glyph,
                        if first { 12. } else { 14. },
                        if first { p.dim } else { p.muted },
                    ))
                    .child(
                        label(
                            name.clone(),
                            if first { 11. } else { 12.5 },
                            if first { p.muted } else { p.txt },
                        )
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                    );
                if *kind == Header::Computer
                    && let Some(l) = place
                {
                    let host = ws.store.meta.fleet.host_of(l.target());
                    if (cfg!(target_family = "wasm") || host != ws.environment)
                        && !ws.link.computers.get(host).is_some_and(|r| r.online)
                    {
                        heading = heading.child(
                            label("Offline", 10., p.orange)
                                .px(zoom_px(5.))
                                .rounded_full()
                                .bg(rgb(p.fill)),
                        );
                    }
                }
                if *kind != Header::Session {
                    heading = heading.child(icon(
                        if closed {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        },
                        11.,
                        p.dim,
                    ));
                }
                bar = bar.child(heading);
                if !self.history
                    && let Some(l) = place.as_deref()
                    && ws
                        .store
                        .meta
                        .fleet
                        .environment(l.target())
                        .is_some_and(|e| e.computer_id == l.computer_id)
                {
                    let loc = l.clone();
                    bar = bar.child(
                        self.symbol(
                            format!("add-{key}"),
                            "New conversation",
                            "plus",
                            cx,
                            move |s, w, cx| s.new_at(loc.clone(), w, cx),
                        )
                        .h_full(),
                    );
                }
                return base.py(zoom_px(1.)).child(bar);
            }
            Entry::Conversation { id, pinned, .. } => (id, pinned.as_deref()),
            Entry::Scratch(id) => (id, None),
        };
        let chat = ws.store.get(id);
        let scratch = ws.scratch_draft(&format!("scratch:{id}"));
        let name = chat
            .map(|c| c.title.clone())
            .or_else(|| scratch.map(|draft| ws.scratch_title(draft)))
            .unwrap_or_default();
        let active = ws.repos.index.lead(&ws.active) == id && ws.page == Page::Chats;
        let comparison = ws.repos.index.of(id);
        let face = comparison
            .and_then(|cmp| {
                cmp.face(
                    |member| ws.store.get(member),
                    |c| quota::at_limit(c, millis()),
                )
            })
            .or(chat);
        let open = id.clone();
        let menu = id.clone();
        let more = id.clone();
        if let Some(c) = face {
            if c.running().is_some() {
                self.tick_navigation(1_000, cx)
            } else if quota::at_limit(c, millis()) {
                self.tick_navigation(60_000, cx)
            }
        }
        let status = face.and_then(|c| {
            let ordinary = ws.nav_status(c, millis());
            if let Some(cmp) = comparison {
                let ids = cmp.ids().collect::<Vec<_>>();
                self.capacity_status(c, &ids, ordinary, cx)
            } else {
                self.capacity_status(c, &[&c.id], ordinary, cx)
            }
        });
        let full = status
            .as_ref()
            .map_or_else(|| name.clone(), |(_, note)| format!("{name} · {note}"));
        let tooltip = full.clone();
        let mut button = self
            .action(format!("open-{id}"), full, cx, move |s, w, cx| {
                s.select_chat(&open, w, cx)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    s.start_nav_press(index, e.position, cx)
                }),
            )
            .h_full()
            .flex_1()
            .min_w_0()
            .relative()
            .gap(zoom_px(6.))
            .px(zoom_px(6.))
            .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, _, w, cx| {
                    s.show_panel(Panel::Chat(menu.clone()), w, cx);
                    cx.stop_propagation()
                }),
            );
        if active {
            button = button.bg(rgba(p.active)).child(
                div()
                    .absolute()
                    .left_0()
                    .w(zoom_px(3.))
                    .h(control_px(16.))
                    .rounded_full()
                    .bg(rgb(p.accent)),
            );
        }
        if let Some(c) = chat {
            let settings = c
                .running()
                .and_then(|r| r.settings.as_ref())
                .unwrap_or(&c.settings);
            button = button.child(model_mark(
                &settings.model,
                settings.provider.id(),
                ws.mark_color(settings),
                MarkShape::Sidebar,
            ));
            if let Some(folder) = pinned {
                button = button.child(icon(
                    if folder == "Standalone" {
                        "message-circle"
                    } else {
                        "folder"
                    },
                    13.,
                    p.muted,
                ));
            }
        } else {
            button = button.child(icon("pencil", 14., p.dim))
        }
        button = button.child(
            label(
                name,
                if touch_controls() { 13.5 } else { 12.5 },
                if scratch.is_some() { p.muted } else { p.txt },
            )
            .min_w_0()
            .flex_1()
            .truncate()
            .when(active, |d| d.font_weight(FontWeight::SEMIBOLD)),
        );
        if let Some((mark, _)) = status {
            button = button.child(mark)
        }
        let unseen = comparison.map_or_else(
            || ws.alerts.tracker.unseen(id),
            |cmp| cmp.ids().any(|member| ws.alerts.tracker.unseen(member)),
        );
        if unseen && !face.is_some_and(|c| quota::at_limit(c, millis())) {
            button = button.child(div().size(control_px(6.)).rounded_full().bg(rgb(p.accent)))
        }
        let mut line = row()
            .size_full()
            .pl(zoom_px(if pinned.is_some() { 0. } else { 15. }))
            .child(button);
        if active || scratch.is_some() {
            line = line.child(
                self.symbol(
                    format!("actions-{id}"),
                    "Conversation actions",
                    "ellipsis",
                    cx,
                    move |s, w, cx| s.show_panel(Panel::Chat(more.clone()), w, cx),
                )
                .w(control_px(if touch_controls() { 36. } else { 24. }))
                .h_full(),
            );
        }
        if face.is_some_and(|c| !c.archived() && c.running().is_none()) {
            let close = id.clone();
            let tool = self
                .symbol(
                    format!("archive-{id}"),
                    "Move to history",
                    "archive",
                    cx,
                    move |s, w, cx| s.archive_chat(&close, false, w, cx),
                )
                .h_full()
                .w(control_px(if touch_controls() { 42. } else { 25. }));
            line = line
                .group("sidebar-chat")
                .child(tool.when(!touch_controls(), |b| {
                    b.opacity(0.).group_hover("sidebar-chat", |v| v.opacity(1.))
                }));
        }
        base.py(zoom_px(1.)).child(line)
    }
}
