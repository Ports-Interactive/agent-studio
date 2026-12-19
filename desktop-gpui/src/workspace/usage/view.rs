use super::*;
use quota::{
    ContextReading, PaceGuide, PaceState, PaceTone, QuotaPace, compact_tokens, percentage,
};

const BAR_HEIGHT: f32 = 4.;

fn ink(tone: PaceTone) -> u32 {
    let p = palette();
    match tone {
        PaceTone::Good => p.green,
        PaceTone::Steady => p.accent,
        PaceTone::Watch => p.orange,
        PaceTone::Danger => p.alert,
        PaceTone::Muted => p.muted,
    }
}
fn fraction(value: f64) -> f32 {
    (value / 100.).clamp(0., 1.) as f32
}
fn track(value: Option<f64>, color: u32, guide: Option<PaceGuide>, height: f32) -> Div {
    let p = palette();
    let mut bar = div()
        .relative()
        .w_full()
        .h(zoom_px(height))
        .bg(rgb(p.line))
        .rounded_full()
        .overflow_hidden();
    if let Some(n) = value {
        bar = bar.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .rounded_full()
                .w(relative(fraction(n)))
                .bg(rgb(color)),
        );
    } else {
        // Unknown is deliberately distinct from a reported 0%.
        bar = bar.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let step = zoom_px(8.);
                    let mut x = bounds.left();
                    while x < bounds.right() {
                        w.paint_quad(fill(
                            Bounds::new(
                                point(x, bounds.top()),
                                size(zoom_px(3.), bounds.size.height),
                            ),
                            rgb(p.strong),
                        ));
                        x += step;
                    }
                },
            )
            .absolute()
            .inset_0(),
        );
    }
    if let Some(g) = guide {
        if g.daily {
            bar = bar.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(fraction(g.from)))
                    .w(relative(fraction(g.to - g.from)))
                    .bg(rgb(p.txt).alpha(0.28)),
            );
        }
        bar = bar.child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(fraction(g.to).min(0.993)))
                .w(zoom_px(1.5))
                .bg(rgb(p.txt)),
        );
    }
    bar
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Density {
    Strip,
    Stacked,
    Bars,
}
fn density(width: f32, count: usize, resting: bool) -> Density {
    if resting {
        Density::Bars
    } else if width < 164. * count as f32 {
        Density::Stacked
    } else {
        Density::Strip
    }
}
fn context_text(context: &ContextReading, layout: Density) -> String {
    match (context.reported, context.capacity) {
        (Some(n), Some(total)) if layout == Density::Stacked => {
            format!("{}/{}", compact_tokens(n), compact_tokens(total))
        }
        (Some(n), Some(total)) => format!("{} / {}", compact_tokens(n), compact_tokens(total)),
        (Some(n), _) => format!("{} tokens", compact_tokens(n)),
        _ => "Not measured yet".into(),
    }
}
struct Meter {
    name: String,
    value: String,
    amount: Option<f64>,
    color: u32,
    direction: Option<&'static str>,
    guide: Option<PaceGuide>,
}
impl Meter {
    fn context(reading: &ContextReading, tone: PaceTone, layout: Density) -> Self {
        Self {
            name: "Context".into(),
            value: context_text(reading, layout),
            amount: reading.percent,
            color: if matches!(tone, PaceTone::Danger | PaceTone::Watch) {
                ink(tone)
            } else {
                palette().accent
            },
            direction: None,
            guide: None,
        }
    }
    fn limit(window: &LimitWindow, pace: &QuotaPace, layout: Density) -> Self {
        let direction = match pace.state {
            PaceState::Ahead | PaceState::Exhausted => Some("↑"),
            PaceState::Below => Some("↓"),
            PaceState::OnTrack => Some("→"),
            PaceState::Unknown => None,
        };
        Self {
            name: window.label.clone(),
            value: match window.used_percent {
                Some(v) if layout == Density::Strip => format!("{} used", percentage(v)),
                Some(v) => percentage(v),
                None => "Checking…".into(),
            },
            amount: window.used_percent,
            color: ink(pace.tone),
            direction,
            guide: pace.guide,
        }
    }
    fn draw(self, layout: Density) -> Div {
        let p = palette();
        let mut group = col().flex_1().min_w_0().gap(zoom_px(4.));
        if layout != Density::Bars {
            let name = label(self.name, 11., p.muted).min_w_0().truncate();
            let mut value = row()
                .min_w_0()
                .gap(zoom_px(3.))
                .child(title(self.value, 11., p.sub).min_w_0().truncate());
            if let Some(mark) = self.direction {
                value = value.child(title(mark, 12., self.color));
            }
            let heading = if layout == Density::Stacked {
                col().w_full().min_w_0().child(name).child(value)
            } else {
                row()
                    .w_full()
                    .gap(zoom_px(4.))
                    .child(name)
                    .child(fill_space())
                    .child(value)
            };
            group = group.child(heading);
        }
        group.child(track(self.amount, self.color, self.guide, BAR_HEIGHT))
    }
}

impl Workspace {
    fn pace(
        &self,
        settings: &Settings,
        window: &LimitWindow,
        snap: Option<&UsageSnapshot>,
        now: u64,
    ) -> QuotaPace {
        quota::quota_pace(
            window,
            snap,
            now,
            self.usage_error(settings).is_some(),
            self.renewing(settings),
        )
    }
    pub(in crate::workspace) fn selected_context_window(&self) -> Option<u64> {
        self.context_reading(self.reading(self.settings()).as_ref())
            .capacity
    }
    fn context_reading(&self, snap: Option<&UsageSnapshot>) -> ContextReading {
        quota::measured_context(
            self.selected(),
            self.settings(),
            self.model().unwrap_or(&Value::Null),
            snap,
        )
    }
}

impl Studio {
    fn compact_usage_padding(w: &Window) -> (f32, f32) {
        if Self::low_window(w) {
            // At minimum window size and 300% this is still a 42px
            // button. Save the space for the last line of the answer.
            (4., 6.)
        } else {
            (6., 11.)
        }
    }
    pub(in crate::workspace) fn compact_usage_height(w: &Window) -> Pixels {
        let (above, below) = Self::compact_usage_padding(w);
        zoom_px(above + BAR_HEIGHT + below)
    }

    pub(in crate::workspace) fn usage_strip(
        &self,
        width: f32,
        w: &Window,
        resting: bool,
        keyboard: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let phone = Self::composer_phone(w);
        let ws = self.ws();
        let settings = ws.settings();
        let reading = ws.reading(settings);
        let snap = reading.as_ref();
        let context = ws.context_reading(snap);
        let health = quota::context_pace(ws.selected(), settings, &context);
        let limits = ws.limits_for(settings, snap);
        let layout = density(
            width / f32::from(ui_px(1.)),
            limits.len() + 1,
            resting || keyboard,
        );
        let mut items = vec![Meter::context(&context, health.tone, layout)];
        let now = millis();
        for window in limits {
            items.push(Meter::limit(
                &window,
                &ws.pace(settings, &window, snap, now),
                layout,
            ));
        }
        let name = items
            .iter()
            .map(|m| format!("{} {}", m.name, m.value))
            .collect::<Vec<_>>()
            .join(", ");
        self.action("usage-strip", name, cx, |s, w, cx| {
            s.show_panel(Panel::Usage, w, cx)
        })
        .w_full()
        .gap(zoom_px(if phone {
            8.
        } else if layout == Density::Strip {
            22.
        } else {
            10.
        }))
        .px(zoom_px(if !phone && layout == Density::Strip {
            8.
        } else {
            3.
        }))
        // The last ten pixels of the resting phone layout belong to the
        // meter's touch target. Safe-area padding is outside the editor.
        .when(keyboard, |d| {
            let (above, below) = Self::compact_usage_padding(w);
            d.pt(zoom_px(above)).pb(zoom_px(below))
        })
        .when(resting && !keyboard, |d| d.pt(zoom_px(8.)).pb(zoom_px(14.)))
        .when(!resting && !keyboard, |d| {
            // The composer stack already separates adjacent children by 6px.
            d.mt(zoom_px(2.))
                .min_h(zoom_px(34.))
                .py(zoom_px(4.))
                .when(phone, |d| d.mb(zoom_px(10.)))
        })
        .children(items.into_iter().map(|m| m.draw(layout)))
    }

    pub(in crate::workspace) fn usage_row(
        &self,
        id: &str,
        single: bool,
        unavailable: Option<&str>,
        cx: &Context<Self>,
    ) -> Div {
        let ws = self.ws();
        let settings = Settings {
            model: String::new(),
            ..ws.usage_settings(id)
        };
        let snapshot = ws.reading(&settings);
        let snap = snapshot.as_ref();
        let p = palette();
        let error = unavailable.or_else(|| ws.usage_error(&settings));
        let loading = ws.checking(&settings) && unavailable.is_none();
        let windows = quota::account_limits(
            snap,
            settings.provider,
            error.is_none() && (loading || snap.is_none()),
        );
        let now = millis();
        let stale = error.is_some()
            || snap.is_some_and(|s| s.kept)
            || windows
                .iter()
                .any(|win| quota::is_stale(snap, win, now, ws.renewing(&settings)));
        let state = if loading {
            if snap.is_some() {
                "Updating…"
            } else {
                "Checking usage…"
            }
            .to_owned()
        } else if let Some(snapshot) = snap {
            if stale {
                "Last reported".to_owned()
            } else {
                quota::checked_label(snapshot.checked_at, now)
            }
        } else {
            "No reading yet".to_owned()
        };
        let mut list = col().w_full().min_w_0().gap(zoom_px(10.)).child(
            row()
                .w_full()
                .flex_wrap()
                .gap(zoom_px(5.))
                .child(title("Usage", 12., p.sub))
                .child(fill_space())
                .when(loading, |d| {
                    d.child(spinning(self.motion, p.muted).size(control_px(12.)))
                })
                .child(
                    label(state, 11.5, p.muted)
                        .id(SharedString::from(format!("usage-state-{id}")))
                        .role(Role::Status),
                ),
        );
        let empty = windows.is_empty();
        let mut blocks = Vec::new();
        if unavailable.is_none() || snap.is_some() {
            for (index, win) in windows.into_iter().enumerate() {
                let pace =
                    quota::quota_pace(&win, snap, now, error.is_some(), ws.renewing(&settings));
                let meter = Meter::limit(&win, &pace, Density::Strip);
                let description = if win.used_percent.is_some() {
                    let rule = if pace.guide.is_some() {
                        format!(", {}", quota::recommendation(&pace, now))
                    } else {
                        String::new()
                    };
                    format!(
                        "{}{}{}",
                        meter.value,
                        rule,
                        if stale { ", last reported" } else { "" }
                    )
                } else {
                    "Checking usage".to_owned()
                };
                let bar = meter
                    .draw(Density::Strip)
                    .w_full()
                    .flex_none()
                    .id(SharedString::from(format!("usage-limit-{id}-{index}")))
                    .role(Role::ProgressIndicator)
                    .aria_min_numeric_value(0.)
                    .aria_max_numeric_value(100.)
                    .when_some(win.used_percent, |d, v| {
                        d.aria_numeric_value(v.clamp(0., 100.))
                    })
                    .aria_label(format!("{} limit used", win.label))
                    .aria_value(description)
                    .aria_description(format!("{} {}", pace.detail, pace.advice));
                let mut cell = col().min_w_0().gap(zoom_px(5.)).child(bar);
                if win.used_percent.is_some() {
                    let mut meta = row()
                        .w_full()
                        .flex_wrap()
                        .justify_between()
                        .gap(zoom_px(4.))
                        .child(label(quota::reset_label(&win.resets_at, now), 11., p.muted));
                    if let Some(amount) = pace.allowance
                        && pace.state != PaceState::Exhausted
                    {
                        meta = meta.child(label(
                            format!("Budget {}/{}", percentage(amount), pace.allowance_unit),
                            11.,
                            p.sub,
                        ));
                    }
                    cell = cell.child(meta);
                }
                if pace.state == PaceState::Exhausted {
                    cell = cell.child(label(pace.advice, 11.5, ink(pace.tone)));
                }
                blocks.push(cell);
            }
            if let Some(credits) = quota::credit_reading(settings.provider, snap) {
                let mut cell = col()
                    .min_w_0()
                    .gap(zoom_px(4.))
                    .child(
                        row()
                            .w_full()
                            .gap(zoom_px(4.))
                            .flex_wrap()
                            .child(label("Credits", 11.5, p.muted))
                            .when(stale && snap.is_some(), |d| {
                                d.child(label("Last reported", 11., p.muted))
                            }),
                    )
                    .child(title(
                        if loading && snap.is_none() {
                            "Checking…".to_owned()
                        } else {
                            credits.value
                        },
                        13.,
                        p.sub,
                    ));
                for line in credits.rows {
                    cell = cell.child(pair(line.label, line.value));
                }
                blocks.push(cell);
            }
        }
        let mut blocks = blocks.into_iter();
        while let Some(first) = blocks.next() {
            list = if single {
                list.child(first.w_full())
            } else {
                list.child(
                    row()
                        .items_start()
                        .w_full()
                        .gap(zoom_px(24.))
                        .child(first.flex_1())
                        .child(blocks.next().unwrap_or_else(div).flex_1()),
                )
            };
        }
        if let Some(controls) = self.account_controls(id, snap, false, cx) {
            list = list.child(controls);
        }
        if let Some(reason) = error {
            list = list.child(label(reason.to_owned(), 12., p.muted));
        } else if empty && !loading && snap.is_some_and(|s| !s.partial) {
            list = list.child(label("No limits reported.", 12., p.muted));
        }
        list
    }
    fn listed_limits(
        &self,
        settings: &Settings,
        reading: Option<&UsageSnapshot>,
    ) -> Vec<LimitWindow> {
        let ws = self.ws();
        let Some(id) = settings.connection_id.as_deref() else {
            return vec![];
        };
        let ready = ws.authenticated(id);
        let awaiting = !ready && ws.local(id) && ws.status(id).is_null();
        if reading.is_none() && !ready && !awaiting {
            return vec![];
        }
        let failed = ws.usage_error(settings).is_some() || (!ready && !awaiting);
        let pending = ws.checking(settings) || ((ready || awaiting) && reading.is_none());
        let expected = ws.usage.shown.expected(settings.provider, id);
        quota::visible_limits(reading, settings, pending && !failed, expected.as_deref())
    }
    pub(in crate::workspace) fn agent_columns<'a>(
        &self,
        accounts: impl Iterator<Item = &'a str>,
    ) -> Vec<LimitSlot> {
        let ws = self.ws();
        let mut slots = HashSet::new();
        for id in accounts {
            let settings = Settings {
                model: String::new(),
                ..ws.usage_settings(id)
            };
            let reading = ws.reading(&settings);
            slots.extend(
                self.listed_limits(&settings, reading.as_ref())
                    .iter()
                    .map(quota::limit_slot),
            );
        }
        LimitSlot::ALL
            .into_iter()
            .filter(|slot| slots.contains(slot))
            .collect()
    }
    pub(in crate::workspace) fn picker_quota(
        &self,
        id: &str,
        slots: Option<&[LimitSlot]>,
        compact: bool,
    ) -> Option<Div> {
        let ws = self.ws();
        let settings = Settings {
            model: String::new(),
            ..ws.usage_settings(id)
        };
        let reading = ws.reading(&settings);
        let snap = reading.as_ref();
        let visible = self.listed_limits(&settings, snap);
        if visible.is_empty() {
            return None;
        }
        let selected;
        let slots = match slots {
            Some(slots) => slots,
            None => {
                selected = visible.iter().map(quota::limit_slot).collect::<Vec<_>>();
                selected.as_slice()
            }
        };
        let now = millis();
        let mut group = row()
            .gap(zoom_px(if compact { 9. } else { 12. }))
            .min_w_0()
            .when(!compact, |d| d.w_full());
        let failed = ws.usage_error(&settings).is_some();
        let p = palette();
        for &slot in slots {
            let area = col()
                .min_w_0()
                .gap(zoom_px(if compact { 3. } else { 5. }))
                .map(|d| {
                    if compact {
                        d.w(ui_px(48.))
                    } else {
                        d.flex_1().max_w(ui_px(154.))
                    }
                });
            let Some(window) = visible.iter().find(|w| quota::limit_slot(w) == slot) else {
                group = group.child(area);
                continue;
            };
            let pace = quota::quota_pace(window, snap, now, failed, !failed);
            let color = ink(pace.tone);
            let value = match window.used_percent {
                Some(v) if compact => percentage(v),
                Some(v) => format!("{} used", percentage(v)),
                None if compact => "…".into(),
                None => "Checking…".into(),
            };
            let title_bar = if compact {
                col()
                    .gap(zoom_px(3.))
                    .child(label(window.label.clone(), 10., p.muted).truncate())
                    .child(title(value, 11., p.sub))
            } else {
                let arrow = match pace.state {
                    PaceState::Below => Some("trending-down"),
                    PaceState::OnTrack => Some("move-right"),
                    PaceState::Ahead | PaceState::Exhausted => Some("trending-up"),
                    PaceState::Unknown => None,
                };
                row()
                    .w_full()
                    .min_w_0()
                    .gap(zoom_px(5.))
                    .child(
                        label(window.label.clone(), 11., p.muted)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(title(value, 11., p.sub).min_w_0().truncate())
                    .when_some(arrow, |d, mark| d.child(icon(mark, 16., color)))
            };
            let note = window.used_percent.map(|_| {
                let stale =
                    if snap.is_some() && (failed || quota::is_stale(snap, window, now, !failed)) {
                        "Last reported. "
                    } else {
                        ""
                    };
                format!(
                    "{stale}{}. {}. {}",
                    quota::reset_label(&window.resets_at, now),
                    pace.label,
                    pace.advice
                )
                .trim()
                .to_string()
            });
            let graph = track(
                window.used_percent,
                color,
                None,
                if compact { 3. } else { 4. },
            )
            .when_some(pace.expected_percent, |d, guide| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .rounded_full()
                        .w(relative(fraction(guide)))
                        .bg(rgb(color).alpha(0.38)),
                )
            });
            let body = area
                .id(format!("{}-{}", id, slot.id()))
                .child(title_bar)
                .child(graph)
                .when_some(note, |d, n| {
                    d.tooltip(move |w, cx| Tooltip::new(n.clone()).build(w, cx))
                });
            group = group.child(body)
        }
        Some(group)
    }
    pub(in crate::workspace) fn usage_panel(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let settings = ws.settings();
        let now = millis();
        let reading = ws.reading(settings);
        let snap = reading.as_ref();
        let health = ws.context_reading(snap);
        let pace = quota::context_pace(ws.selected(), settings, &health);
        let mut summary = col()
            .w_full()
            .gap(zoom_px(8.))
            .child(
                row()
                    .w_full()
                    .child(title("Context", 13., p.txt))
                    .child(fill_space())
                    .child(label(context_text(&health, Density::Strip), 12., p.sub)),
            )
            .child(track(health.percent, ink(pace.tone), None, 6.));
        if health.reported.is_none() {
            summary = summary.child(label(health.unavailable_reason, 12., p.muted));
        } else {
            let mut status = pace.label.into();
            if let Some(n) = pace.remaining_tokens {
                status = format!(
                    "{} · {} tokens {}",
                    pace.label,
                    compact_tokens(n),
                    if health.compact_at.is_some() {
                        "until compaction"
                    } else {
                        "left"
                    }
                );
            }
            summary = summary.child(label(status, 12., ink(pace.tone)));
            if let Some(tokens) = pace.growth_per_reply {
                let mut text = format!(
                    "{} tokens per reply",
                    compact_tokens(tokens.round().max(0.) as u64)
                );
                if let Some(n) = pace.replies_to_warning {
                    text.push_str(&format!(" · ~{n} replies left"));
                }
                summary = summary.child(label(text, 12., p.muted));
            }
        }
        let mut panel = col()
            .w_full()
            .gap(zoom_px(14.))
            .child(summary)
            .children(self.compaction_controls(cx));
        let account = ws.store.meta.fleet.owner(ws.connection());
        let mut info = col().w_full().gap(zoom_px(10.));
        if let Some(account) = account {
            info = info.child(
                row()
                    .w_full()
                    .flex_wrap()
                    .gap(zoom_px(6.))
                    .child(title(account.name.clone(), 13., p.txt).min_w_0().truncate())
                    .child(fill_space())
                    .when_some(snap, |d, a| {
                        d.child(label(quota::checked_label(a.checked_at, now), 11., p.muted))
                    }),
            );
        }
        if let Some(e) = ws.usage_error(settings) {
            info = info.child(label(e.to_owned(), 12., p.orange));
        } else if ws.checking(settings) {
            info = info.child(label("Checking…", 12., p.muted));
        }
        for win in ws.limits_for(settings, snap) {
            let pace = ws.pace(settings, &win, snap, now);
            let share = ws.chat_share(&win);
            let mut description = win.used_percent.map_or_else(
                || "Checking usage".into(),
                |used| format!("{} used", percentage(used)),
            );
            if share > 0. {
                description.push_str(&format!(". This chat {}.", quota::share_label(share)));
            }
            let old = snap.is_some_and(|s| s.kept)
                || quota::is_stale(snap, &win, now, ws.renewing(settings));
            let mut card = col()
                .w_full()
                .gap(zoom_px(7.))
                .px(zoom_px(12.))
                .py(zoom_px(10.))
                .bg(rgb(p.layer))
                .rounded(radius(9.))
                .child(
                    Meter::limit(&win, &pace, Density::Strip)
                        .draw(Density::Strip)
                        .w_full()
                        .flex_none()
                        .relative()
                        .when(share > 0., |d| {
                            d.child(
                                spend::share_pattern()
                                    .absolute()
                                    .bottom_0()
                                    .left(relative(fraction(
                                        win.used_percent.unwrap_or_default() - share,
                                    )))
                                    .w(relative(fraction(share)))
                                    .min_w(zoom_px(2.))
                                    .h(zoom_px(4.))
                                    .rounded_full(),
                            )
                        })
                        .id(SharedString::from(format!("panel-limit-{}", win.id)))
                        .role(Role::ProgressIndicator)
                        .aria_label(format!("{} limit used", win.label))
                        .aria_min_numeric_value(0.)
                        .aria_max_numeric_value(100.)
                        .when_some(win.used_percent, |d, v| {
                            d.aria_numeric_value(v.clamp(0., 100.))
                        })
                        .aria_value(description)
                        .aria_description(format!("{} {}", pace.detail, pace.advice)),
                )
                .child(
                    row()
                        .flex_wrap()
                        .gap(zoom_px(6.))
                        .when(old, |d| d.child(label("Last reported", 11., p.orange)))
                        .child(label(quota::reset_label(&win.resets_at, now), 12., p.sub)),
                );
            if share > 0. {
                card = card.child(
                    row()
                        .gap(zoom_px(6.))
                        .child(
                            spend::share_pattern()
                                .w(zoom_px(14.))
                                .h(zoom_px(7.))
                                .bg(rgb(ink(pace.tone)))
                                .rounded_full(),
                        )
                        .child(label(
                            format!("This chat {}", quota::share_label(share)),
                            12.,
                            p.sub,
                        )),
                );
            }
            if pace.state != PaceState::Unknown {
                card = card.child(
                    row()
                        .gap(zoom_px(6.))
                        .flex_wrap()
                        .child(title(pace.label, 12., ink(pace.tone)))
                        .child(label(quota::recommendation(&pace, now), 12., p.muted)),
                );
                if let Some(allowance) = pace.allowance {
                    card = card.child(label(
                        format!("{} per {} left", percentage(allowance), pace.allowance_unit),
                        12.,
                        p.sub,
                    ));
                }
            }
            info = info.child(card);
        }
        info = info.children(ws.spend_card());
        if let Some(credits) = quota::credit_reading(settings.provider, snap) {
            info = info.child(pair("Credits", credits.value));
            for line in credits.rows {
                info = info.child(pair(line.label, line.value));
            }
        }
        if let Some(controls) = self.account_controls(ws.connection(), snap, true, cx) {
            info = info.child(controls);
        }
        panel = panel.child(info);
        panel.child(
            row()
                .w_full()
                .justify_between()
                .flex_wrap()
                .gap(zoom_px(4.))
                .child(
                    self.pill("cost-report", "Cost report", false, cx, |s, w, cx| {
                        s.visit(Page::Cost, w, cx)
                    }),
                )
                .child(self.pill("refresh-usage", "Refresh", false, cx, Self::refresh_usage)),
        )
    }
}
fn pair(key: &'static str, value: String) -> Div {
    let p = palette();
    row()
        .w_full()
        .gap(zoom_px(10.))
        .flex_wrap()
        .child(label(key, 12., p.muted))
        .child(fill_space())
        .child(title(value, 12., p.sub))
}
#[cfg(test)]
mod tests {
    use super::{Density, density};
    #[test]
    fn narrow_columns_stack_before_labels_can_collide() {
        assert!(density(340., 3, false) == Density::Stacked);
        assert!(density(365., 1, false) == Density::Strip);
        assert!(density(560., 3, false) == Density::Strip);
        assert!(density(320., 4, true) == Density::Bars);
    }
}
