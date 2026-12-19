use super::*;
use pc::{Beside, History, Machine, Record, Timed, Totals, bytes};
use studio_usage::format_reply_time as duration;

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
fn percent(value: f64) -> String {
    if value < 10. {
        format!("{:.1}%", (value * 10.).round() / 10.)
    } else {
        format!("{}%", value.round())
    }
}
fn peak(avg: f64, high: f64) -> String {
    format!("{} · {} at most", percent(avg), percent(high))
}
fn tile(name: &str, value: String, caption: Option<String>, color: u32) -> Div {
    let mut entry = col()
        .min_w_0()
        .flex_1()
        .min_w(ui_px(148.))
        .py(zoom_px(9.))
        .px(zoom_px(12.))
        .relative()
        .overflow_hidden()
        .rounded(radius(7.))
        .border_1()
        .border_color(rgba(token_rgba("border")))
        .bg(rgb(palette().sheet))
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(zoom_px(3.))
                .bg(rgb(color)),
        )
        .child(small(name.to_owned()))
        .child(title(value, 16., palette().txt));
    if let Some(caption) = caption {
        entry = entry.child(muted(caption))
    }
    entry
}
fn tiles(narrow: bool) -> Div {
    row()
        .gap(zoom_px(8.))
        .items_stretch()
        .w_full()
        .min_w_0()
        .flex_wrap()
        .when(narrow, |d| d.gap(zoom_px(6.)))
}
fn pair(name: String, value: String, narrow: bool) -> Div {
    let name = label(name, 12., palette().txt);
    let value = line(&value, false, palette().sub);
    if narrow {
        col()
            .gap(zoom_px(2.))
            .py(zoom_px(4.))
            .child(name)
            .child(value)
    } else {
        row()
            .w_full()
            .items_start()
            .min_w_0()
            .gap(zoom_px(12.))
            .py(zoom_px(3.))
            .child(name.w(relative(0.26)))
            .child(value.flex_1())
    }
}
fn unit_bar(parts: &[(u32, f64)]) -> Div {
    let mut band = row()
        .relative()
        .h(zoom_px(7.))
        .w_full()
        .rounded(radius(3.))
        .overflow_hidden()
        .bg(rgba(token_rgba("meter-track")));
    for (color, share) in parts {
        if *share > 0. {
            band = band.child(
                div()
                    .h_full()
                    .flex_none()
                    .w(relative(share.clamp(0., 1.) as f32))
                    .bg(rgb(*color)),
            )
        }
    }
    band
}
fn chart_row(name: Div, parts: &[(u32, f64)], value: String, extra: Div, narrow: bool) -> Div {
    let mut line = row()
        .w_full()
        .min_w_0()
        .min_h(zoom_px(26.))
        .gap(zoom_px(12.))
        .child(name.min_w_0().flex_1().truncate());
    if !narrow {
        line = line.child(div().w(relative(0.3)).child(unit_bar(parts)))
    }
    line = line
        .child(
            label(value, 12., palette().txt)
                .min_w(ui_px(55.))
                .text_right()
                .flex_none(),
        )
        .child(extra);
    col()
        .w_full()
        .min_w_0()
        .gap(zoom_px(2.))
        .child(line)
        .when(narrow, |d| d.child(unit_bar(parts)).pb(zoom_px(5.)))
}
fn processes(n: u64) -> String {
    if n > 1 {
        format!(" ×{n}")
    } else {
        String::new()
    }
}
fn programs(list: &[pc::StoppedProgram]) -> Vec<String> {
    list.iter()
        .map(|p| format!("{} {}", p.name, p.outcome()))
        .collect()
}

impl Capacity {
    pub(super) fn stepper(&self, cx: &Context<Self>) -> Option<Div> {
        let (index, _) = self.selected()?;
        let list = &self.state.history()?.reservations;
        let back = compact_button("pc-all", "All")
            .child(icon("chevron-left", 14., palette().sub))
            .child("All");
        let step = |key: &str, name: &str, glyph: &str, next: Option<usize>| {
            let button = glyph_button(key.to_string(), name.to_string(), glyph);
            let Some(record) = next.and_then(|i| list.get(i)) else {
                return unavailable(button);
            };
            let id = record.key();
            self.bind(button, key, cx, move |s, w, cx| s.select(id.clone(), w, cx))
        };
        Some(
            row()
                .w_full()
                .flex_none()
                .border_b_1()
                .border_color(rgba(token_rgba("border")))
                .gap(zoom_px(8.))
                .px(zoom_px(24.))
                .py(zoom_px(10.))
                .child(self.bind(back, "all", cx, Self::back))
                .child(fill_space())
                .child(step(
                    "previous",
                    "Earlier reservation",
                    "chevron-left",
                    Some(index + 1),
                ))
                .child(muted(format!("{} of {}", list.len() - index, list.len())))
                .child(step(
                    "next",
                    "Later reservation",
                    "chevron-right",
                    index.checked_sub(1),
                )),
        )
    }
    pub(super) fn totals(&self, t: &Totals, narrow: bool) -> Div {
        let work = token("time-work");
        let hold = token("time-hold");
        tiles(narrow)
            .child(tile(
                "Measurements",
                t.count.to_string(),
                Some(format!("{} measuring", duration(t.window_ms))),
                work,
            ))
            .child(tile(
                "Ran beside other work",
                t.contaminated.to_string(),
                Some(format!("of {}", t.count)),
                if t.contaminated > 0 {
                    palette().orange
                } else {
                    work
                },
            ))
            .child(tile("Waited to start", duration(t.waited_ms), None, hold))
            .child(tile(
                "Other chats waited",
                duration(t.held_ms),
                Some(plural(t.refused, "command", "commands")),
                hold,
            ))
    }
    pub(super) fn history(
        &self,
        history: &History,
        narrow: bool,
        now: u64,
        cx: &Context<Self>,
    ) -> Div {
        let rows = &history.reservations;
        let total = rows.len();
        let max = rows.iter().map(Record::spent).max().unwrap_or(0).max(1) as f64;
        let mut d = card().child(heading("pc-history", "History"));
        for (i, r) in rows
            .iter()
            .take(self.show_count("history", total, 20))
            .enumerate()
        {
            let mut extra = row()
                .gap(zoom_px(3.))
                .justify_end()
                .w(ui_px(62.))
                .flex_none();
            if r.contaminated == Some(true) {
                extra = extra.child(icon("triangle-alert", 11., palette().orange))
            }
            if let Some(m) = r.machine.as_ref().filter(|m| m.samples > 0) {
                extra = extra
                    .child(icon("cpu", 11., palette().muted))
                    .child(small(percent(m.others_average)))
            }
            let name = row()
                .min_w_0()
                .gap(zoom_px(4.))
                .child(
                    label(r.purpose.clone(), 12., palette().txt)
                        .min_w_0()
                        .truncate(),
                )
                .child(
                    muted(format!(
                        "· {} · {}",
                        self.names.title(&r.conversation_id),
                        self.when(r.asked_at, now)
                    ))
                    .min_w_0()
                    .truncate(),
                );
            let chart = chart_row(
                name,
                &[
                    (token("time-hold"), r.waited() as f64 / max),
                    (
                        token("time-work"),
                        r.window_ms.unwrap_or_default() as f64 / max,
                    ),
                ],
                duration(r.spent()),
                extra,
                narrow,
            );
            let key = r.key();
            let button = command(
                format!("pc-record-{key}"),
                r.purpose.clone(),
                ButtonKind::Quiet,
            )
            .w_full()
            .min_h(zoom_px(28.))
            .px(zoom_px(6.))
            .child(chart);
            d = d.child(
                self.bind(button, &format!("record-{i}"), cx, move |s, w, cx| {
                    s.select(key.clone(), w, cx)
                }),
            )
        }
        d.children(self.more("history", total, 20, cx))
    }
    pub(super) fn turns(
        &self,
        history: &History,
        narrow: bool,
        now: u64,
        cx: &Context<Self>,
    ) -> Div {
        let n = history.turns.len();
        let mut d = card().child(heading("git-merge", "Turns"));
        for t in history.turns.iter().take(self.show_count("turns", n, 10)) {
            let mut pieces = vec![
                self.names.title(&t.conversation_id),
                t.purpose.clone(),
                self.when(t.asked_at, now),
            ];
            if let Some(ms) = t.held_ms {
                pieces.push(format!("held {}", duration(ms)))
            }
            if t.waited_ms >= 1000 {
                pieces.push(format!("waited {}", duration(t.waited_ms)))
            }
            if let Some(reason) = t.ended() {
                pieces.push(reason.into())
            }
            d = d.child(pair(
                pc::turn_name(t.landing, &t.name),
                pieces.join(" · "),
                narrow,
            ));
        }
        d.children(self.more("turns", n, 10, cx))
    }
    pub(super) fn record(&self, r: &Record, narrow: bool, now: u64, cx: &Context<Self>) -> Div {
        let machine = r.machine.as_ref().filter(|m| m.samples > 0);
        let work = token("time-work");
        let hold = token("time-hold");
        let header = row()
            .gap(zoom_px(10.))
            .flex_wrap()
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(zoom_px(3.))
                    .child(title(r.purpose.clone(), 15., palette().txt))
                    .child(muted(format!(
                        "{} · {} · {}",
                        self.names.title(&r.conversation_id),
                        self.when(r.asked_at, now),
                        r.ended()
                    ))),
            )
            .child(self.open_chat("record-owner", &r.conversation_id, true, cx));
        let mut metrics = tiles(narrow)
            .child(tile("Waited to start", duration(r.waited()), None, hold))
            .child(tile(
                "Measuring",
                r.window_ms
                    .map(duration)
                    .unwrap_or_else(|| "Never opened".into()),
                None,
                work,
            ))
            .child(tile(
                "Other chats waited",
                duration(r.held.ms),
                Some(format!(
                    "{} · {}",
                    plural(r.held.chats, "chat", "chats"),
                    plural(r.held.refused, "command", "commands")
                )),
                hold,
            ));
        if let Some(m) = machine {
            metrics = metrics.child(tile(
                "Other programs' CPU",
                percent(m.others_average),
                Some(format!("{} at most", percent(m.others_peak))),
                token("time-overhead"),
            ));
        }
        if let Some(bad) = r.contaminated {
            let (v, icon_name, color) = if bad {
                ("Ran beside other work", "triangle-alert", palette().orange)
            } else {
                ("Clean", "circle-check", palette().green)
            };
            metrics = metrics.child(
                tile("Measurement", v.into(), None, color).child(icon(icon_name, 15., color)),
            )
        }
        let mut body = col()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(zoom_px(14.))
            .child(header)
            .child(metrics);
        if !r.ran_beside.is_empty() {
            let max = r
                .ran_beside
                .iter()
                .map(Beside::ms)
                .max()
                .unwrap_or_default()
                .max(1) as f64;
            let mut d = card().child(heading("triangle-alert", "Ran beside it"));
            for b in &r.ran_beside {
                let share = match b {
                    Beside::Program { cpu_average, .. } => percent(*cpu_average),
                    _ => String::new(),
                };
                d = d.child(chart_row(
                    line(&b.title(&self.names), false, palette().txt),
                    &[(token("time-overhead"), b.ms() as f64 / max)],
                    duration(b.ms()),
                    muted(share).text_right().w(ui_px(48.)),
                    narrow,
                ));
            }
            body = body.child(d)
        }
        if !r.blockers.is_empty() {
            body = body.child(self.timings("hourglass", "Before it opened", &r.blockers, narrow))
        }
        if !r.asks.is_empty() {
            let mut d = card().child(heading("pc-handshake", "Hand-overs"));
            for a in &r.asks {
                let time = duration(a.ended_ms.unwrap_or_default());
                let mut text = match a.ended.as_deref() {
                    Some("handed over") => format!("Handed over after {time}"),
                    Some("reply ended") => format!("Its reply ended after {time}"),
                    _ => "Not handed over".into(),
                };
                if let Some(ms) = a.read_ms {
                    text.push_str(&format!(" · read after {}", duration(ms)))
                }
                if !a.programs.is_empty() {
                    text.push_str(&format!(" · {}", programs(&a.programs).join(", ")))
                }
                d = d.child(pair(self.names.title(&a.conversation_id), text, narrow));
            }
            body = body.child(d)
        }
        if !r.stopped.is_empty() {
            let mut d = card().child(heading("circle-stop", "Stopped"));
            for stop in &r.stopped {
                let mut values = programs(&stop.programs);
                if stop.background {
                    values.push("background work stopped".into())
                }
                if values.is_empty() {
                    values.push("Nothing".into())
                }
                let mut who = self.names.title(&stop.conversation_id);
                if stop.by != r.conversation_id {
                    who.push_str(&format!(" · by {}", self.names.title(&stop.by)))
                }
                d = d.child(pair(who, values.join(", "), narrow));
            }
            body = body.child(d)
        }
        if !r.frozen.is_empty() {
            let mut d = card().child(heading("pc-snowflake", "Held until it ended"));
            for frozen in &r.frozen {
                d = d.child(pair(
                    self.names.title(&frozen.conversation_id),
                    format!("{}{}", frozen.name, processes(frozen.processes)),
                    narrow,
                ))
            }
            body = body.child(d)
        }
        if let Some(machine) = machine {
            body = body.child(self.machine(machine, r, narrow))
        }
        if !r.held.causes.is_empty() {
            body =
                body.child(self.timings("users", "Why other chats waited", &r.held.causes, narrow))
        }
        body
    }
    fn timings(&self, glyph: &str, name: &str, items: &[Timed], narrow: bool) -> Div {
        let max = items.iter().map(|r| r.ms).max().unwrap_or_default().max(1) as f64;
        card()
            .child(heading(glyph, name.to_owned()))
            .children(items.iter().map(|entry| {
                let title = format!(
                    "{} · {}",
                    self.names.title(&entry.conversation_id),
                    entry.label
                );
                chart_row(
                    line(&title, false, palette().txt),
                    &[(token("time-hold"), entry.ms as f64 / max)],
                    duration(entry.ms),
                    div(),
                    narrow,
                )
            }))
    }
    fn machine(&self, m: &Machine, r: &Record, narrow: bool) -> Div {
        let values = [
            ("CPU", peak(m.cpu_average, m.cpu_peak)),
            (
                "This chat",
                format!(
                    "{}{}",
                    percent(m.holder_average),
                    if m.inside_wsl { " · with WSL" } else { "" }
                ),
            ),
            ("Everything else", peak(m.others_average, m.others_peak)),
            (
                "Memory",
                format!("{} of {}", bytes(m.memory_used_peak), bytes(m.memory_total)),
            ),
        ];
        let mut d = card().child(heading("cpu", "While it was open")).child(
            row()
                .w_full()
                .flex_wrap()
                .gap(zoom_px(10.))
                .mb(zoom_px(8.))
                .children(values.into_iter().map(|(name, value)| {
                    col()
                        .flex_1()
                        .min_w(ui_px(150.))
                        .child(small(name))
                        .child(tone(value))
                })),
        );
        let busiest = m.programs.iter().map(|p| p.cpu_average).fold(0.1, f64::max);
        for p in &m.programs {
            d = d.child(chart_row(
                label(
                    format!(
                        "{}{} · {}",
                        p.name,
                        processes(p.processes),
                        p.owner.title(&self.names)
                    ),
                    12.,
                    palette().txt,
                ),
                &[(token("time-overhead"), p.cpu_average / busiest)],
                format!("{} · {}", percent(p.cpu_average), percent(p.cpu_peak)),
                muted(bytes(p.memory_peak)).min_w(ui_px(60.)).text_right(),
                narrow,
            ));
        }
        for (heading, list) in [
            ("Other chats' work", &r.others),
            ("Other chats' idle work", &r.idle),
        ] {
            if list.is_empty() {
                continue;
            }
            d = d.child(
                small(heading)
                    .font_weight(FontWeight::SEMIBOLD)
                    .mt(zoom_px(14.))
                    .mb(zoom_px(6.)),
            );
            for t in list {
                d = d.child(pair(
                    self.names.title(&t.conversation_id),
                    format!("{} · {}", t.label, duration(t.ms)),
                    narrow,
                ))
            }
        }
        d
    }
}
