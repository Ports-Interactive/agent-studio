//! Overall account usage for a provider on one computer. PoolHold retains
//! the last complete reading while the same group is being refreshed.
use super::*;

fn tone(tone: PaceTone) -> &'static str {
    match tone {
        PaceTone::Good => "pace-good",
        PaceTone::Steady => "pace-steady",
        PaceTone::Watch => "pace-watch",
        PaceTone::Danger => "pace-danger",
        PaceTone::Muted => "pace-muted",
    }
}

fn progress(limit: &PoolLimit, key: &str, accounts: &str) -> Stateful<Div> {
    let used = limit.used_percent;
    let expected = limit.expected_percent;
    let over = used.zip(expected).is_some_and(|(u, e)| u > e);
    let description = if let (Some(used), Some(expected)) = (used, expected) {
        format!(
            "{} used, recommended {}, average of {accounts}",
            quota::percentage(used),
            quota::percentage(expected)
        )
    } else {
        "Checking usage".into()
    };
    let track = div()
        .id(format!("{key}-meter"))
        .role(Role::ProgressIndicator)
        .aria_label(format!("{} limit used", limit.label))
        .aria_value(description)
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .when_some(used, |d, value| d.aria_numeric_value(value.clamp(0., 100.)))
        .relative()
        .w_full()
        .h(zoom_px(4.))
        .rounded_full()
        .overflow_hidden();
    let fill = |value: f64, color: &str| {
        div()
            .absolute()
            .left_0()
            .top_0()
            .h_full()
            .w(relative((value.clamp(0., 100.) / 100.) as f32))
            .rounded_full()
            .bg(rgb(token(color)))
    };
    let Some(used) = used else {
        return track.child(
            canvas(
                |_, _, _| {},
                |bounds, _, w, _| {
                    let mut x = bounds.left();
                    let ink = rgba(token_rgba("meter-unmeasured"));
                    while x < bounds.right() {
                        let mut path = PathBuilder::fill();
                        path.move_to(point(x, bounds.bottom()));
                        path.line_to(point(x + zoom_px(1.5), bounds.top()));
                        path.line_to(point(x + zoom_px(5.5), bounds.top()));
                        path.line_to(point(x + zoom_px(4.), bounds.bottom()));
                        path.close();
                        if let Ok(line) = path.build() {
                            w.paint_path(line, ink)
                        }
                        x += zoom_px(8.);
                    }
                },
            )
            .absolute()
            .inset_0(),
        );
    };
    let track = track.bg(rgba(token_rgba("meter-track")));
    if over {
        track
            .child(fill(used, "quota-excess"))
            .children(expected.map(|e| fill(e, "quota-guide-over")))
    } else {
        track
            .children(expected.map(|e| fill(e, "quota-guide")))
            .child(fill(used, tone(limit.pace.tone)))
    }
}

fn quota_bar(limit: &PoolLimit, key: &str, columns: bool) -> Stateful<Div> {
    let p = palette();
    let count = limit.counted;
    let accounts = if limit.unread > 0 {
        format!("{count} of {} accounts", count + limit.unread)
    } else if count == 1 {
        "1 account".into()
    } else {
        format!("{count} accounts")
    };
    let amount = limit.used_percent.map_or_else(
        || "Checking…".into(),
        |v| format!("{} used", quota::percentage(v)),
    );
    let mut heading = row()
        .w_full()
        .min_w_0()
        .gap(zoom_px(4.))
        .child(
            label(limit.label, 11., if columns { p.sub } else { p.muted })
                .flex_1()
                .min_w_0()
                .truncate()
                .when(columns, |d| d.font_weight(FontWeight::MEDIUM)),
        )
        .child(
            label(
                amount,
                if columns { 12. } else { 11. },
                if matches!(limit.pace.tone, PaceTone::Danger | PaceTone::Watch) {
                    p.orange
                } else if columns {
                    p.txt
                } else {
                    p.sub
                },
            )
            .font_weight(FontWeight::MEDIUM)
            .flex_none(),
        );
    let glyph = match limit.pace.state {
        PaceState::Below => Some("trending-down"),
        PaceState::OnTrack => Some("move-right"),
        PaceState::Ahead | PaceState::Exhausted => Some("trending-up"),
        PaceState::Unknown => None,
    };
    if let Some(glyph) = glyph {
        let hint = format!(
            "{}. {} {}",
            limit.pace.label, limit.pace.detail, limit.pace.advice
        );
        heading = heading.child(
            center()
                .id(format!("{key}-pace"))
                .role(Role::Image)
                .aria_label(limit.pace.label)
                .aria_description(hint.clone())
                .flex_none()
                .size(control_px(18.))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .child(icon(glyph, 16., token(tone(limit.pace.tone)))),
        );
    }
    let mut bar = col()
        .id(key.to_owned())
        .gap(zoom_px(if columns { 8. } else { 5. }))
        .flex_1()
        .min_w_0()
        .child(heading)
        .child(progress(limit, key, &accounts));
    if let (Some(used), Some(expected)) = (limit.used_percent, limit.expected_percent) {
        let hint = format!(
            "Average of {accounts}: {} used, recommended {}. {}.",
            quota::percentage(used),
            quota::percentage(expected),
            limit.pace.label
        );
        bar = bar.tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx));
    }
    bar
}

fn bars(limits: &[PoolLimit], key: &str, columns: bool, two: bool) -> Div {
    let mut result = col().min_w_0().gap(zoom_px(if columns {
        if two { 18. } else { 16. }
    } else {
        10.
    }));
    for (i, pair) in limits.chunks(if two { 2 } else { 1 }).enumerate() {
        let mut line = row().w_full().items_start().gap(zoom_px(28.));
        for (j, limit) in pair.iter().enumerate() {
            line = line.child(quota_bar(limit, &format!("{key}-{i}-{j}"), columns));
        }
        if two && pair.len() == 1 {
            line = line.child(fill_space())
        }
        result = result.child(line);
    }
    result
}

impl Workspace {
    pub(super) fn pool_bars(
        &self,
        provider: Provider,
        key: &str,
        readings: &[PoolReading],
        wide: Option<(bool, bool)>,
    ) -> Option<Div> {
        let mut holds = self.balance.pools.borrow_mut();
        let limits = holds
            .entry(key.to_owned())
            .or_default()
            .update(provider, readings, millis());
        if limits.is_empty() {
            return None;
        }
        let Some((inline, two)) = wide else {
            return Some(
                bars(limits, key, false, false)
                    .w_full()
                    .pb(zoom_px(11.))
                    .border_b_1()
                    .border_color(rgba(token_rgba("border"))),
            );
        };
        let heading = title("Overall usage", 13., palette().sub);
        let bars = bars(limits, key, true, two);
        let content = if inline {
            row()
                .items_start()
                .gap(zoom_px(24.))
                .child(heading.min_w(ui_px(160.)).flex_1())
                .child(bars.flex_1().flex_grow(2.86))
        } else {
            col().gap(zoom_px(12.)).child(heading).child(bars.w_full())
        };
        Some(
            col()
                .w_full()
                .min_w_0()
                .flex_none()
                .pt(zoom_px(14.))
                .pb(zoom_px(4.))
                .border_t_1()
                .border_color(rgba(token_rgba("border")))
                .child(
                    content
                        .id(key.to_owned())
                        .role(Role::Region)
                        .aria_label("Overall usage")
                        .w_full()
                        .min_w_0(),
                ),
        )
    }
}

impl Studio {
    /// One entry per provider in a Connections computer card. Unlike Settings
    /// these totals stay visible even when automatic balancing is turned off.
    pub(in crate::workspace) fn overall_usage(
        &self,
        provider: Provider,
        environments: &[&str],
        width: f32,
    ) -> Option<Div> {
        let ws = self.ws();
        let fleet = &ws.store.meta.fleet;
        let group = fleet
            .connections
            .iter()
            .filter(|c| {
                environments.contains(&c.environment_id.as_str())
                    && ws.provider(&c.id) == Some(provider)
            })
            .collect::<Vec<_>>();
        if group.len() < 2 {
            return None;
        }
        let excluded = ws.balance_excluded();
        let readings = group
            .into_iter()
            .filter(|c| ws.balance_included(c, &excluded))
            .map(|c| ws.account_reading(provider, c))
            .collect::<Vec<_>>();
        let inline = ws.balance.inline && width > f32::from(ui_px(480.));
        let body = px(width).min(ui_px(936.))
            - zoom_px(if width < f32::from(ui_px(744.)) {
                64.
            } else {
                88.
            });
        let aside = if inline {
            (body - zoom_px(24.)).max(px(0.))
        } else {
            body
        };
        let bars_width = if inline {
            aside - (aside * (0.7 / 2.7)).max(ui_px(160.))
        } else {
            aside
        };
        let two = bars_width > ui_px(40.98 * 11.);
        let key = format!("overall-{}-{}", provider.id(), environments.join("/"));
        ws.pool_bars(provider, &key, &readings, Some((inline, two)))
    }
}
