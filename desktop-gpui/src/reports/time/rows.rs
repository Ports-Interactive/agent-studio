use super::*;
use crate::history::tool_icon;
use body::Display;

struct Record<'a> {
    name: Div,
    hint: Option<String>,
    ms: Option<u64>,
    share: Option<f64>,
    makeup: &'a [FamilyTime],
    family: Option<TimeFamily>,
    reply: Option<&'a ReplyTime>,
}

fn plain(name: impl Into<SharedString>) -> Div {
    label(name, 12., palette().txt)
        .min_w_0()
        .truncate()
        .line_height(ui_px(17.))
}
fn name() -> Div {
    row().min_w_0().gap(zoom_px(6.)).overflow_hidden()
}
fn muted(value: impl Into<SharedString>) -> Div {
    label(value, 12., palette().muted)
        .line_height(ui_px(17.))
        .whitespace_nowrap()
        .flex_none()
}
fn calls(count: usize, failed: usize) -> String {
    let mut text = format!("· {count} {}", if count == 1 { "call" } else { "calls" });
    if failed > 0 {
        text.push_str(&format!(", {failed} failed"))
    }
    text
}
fn step_hint(item: &TimeStep) -> String {
    let mut hint = format!("{} · {}", item.title, format_reply_time(item.ms));
    if item.stretches > 1 {
        hint.push_str(&format!(" in {} stretches", item.stretches))
    }
    if !item.rest {
        hint.push_str(&format!(" · from {}", time_mark(item.start)))
    }
    hint
}

impl<'a> Record<'a> {
    fn reply(r: &TimeReport, i: usize, reply: &'a ReplyTime) -> Self {
        Self {
            name: name()
                .child(muted((i + 1).to_string()))
                .child(plain(reply.label.clone())),
            hint: None,
            ms: Some(reply.ms),
            share: Some(reply.ms as f64 / r.ms.max(1) as f64),
            makeup: &reply.makeup,
            family: None,
            reply: Some(reply),
        }
    }
    fn step(step: &'a TimeStep, many: bool) -> Self {
        let mut item = name().child(
            plain(step.title.clone()).when(step.rest, |d| d.text_color(rgb(palette().muted))),
        );
        if many {
            item = item.child(muted(format!("· response {}", step.reply)))
        }
        if step.stretches > 1 {
            item = item.child(muted(format!("· {} stretches", step.stretches)))
        }
        Self {
            name: item,
            hint: Some(step_hint(step)),
            ms: Some(step.ms),
            share: Some(step.share),
            makeup: &step.makeup,
            family: None,
            reply: None,
        }
    }
    fn agent(r: &TimeReport, a: &'a TimedAgent) -> Self {
        let p = palette();
        let outcome = agent_outcome(a);
        let failed = matches!(a.status.as_str(), "error" | "blocked");
        let item = name()
            .child(plain(a.name.clone()))
            .when(!outcome.is_empty(), |d| {
                d.child(
                    label(outcome, 10., if failed { token("danger") } else { p.muted })
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex_none()
                        .px(zoom_px(6.))
                        .line_height(ui_px(17.))
                        .rounded_full()
                        .bg(rgba(p.hover)),
                )
            })
            .child(muted(calls(a.calls, a.failed)));
        Self {
            name: item,
            hint: a.task.clone(),
            ms: a.ms,
            share: a.ms.filter(|_| r.ms > 0).map(|ms| ms as f64 / r.ms as f64),
            makeup: &a.makeup,
            family: None,
            reply: None,
        }
    }
    fn part(p: &TimePart) -> Self {
        Self {
            name: name()
                .child(dot(p.family))
                .child(plain(p.name.clone()))
                .child(muted(format!("· {}", p.family.name()))),
            hint: p.kind.hint().map(str::to_owned),
            ms: Some(p.ms),
            share: Some(p.share),
            makeup: &[],
            family: Some(p.family),
            reply: None,
        }
    }
    fn command(group: &CommandGroup) -> Self {
        Self {
            name: name()
                .child(tool_icon(&group.icon, 13., palette().muted))
                .child(plain(group.name.clone()))
                .child(muted(calls(group.count, 0))),
            hint: None,
            ms: Some(group.ms),
            share: None,
            makeup: &[],
            family: Some(TimeFamily::Work),
            reply: None,
        }
    }
}

struct Table {
    display: Display,
    id: &'static str,
    longest: u64,
    time: Pixels,
    share: Pixels,
}

impl Table {
    fn from(
        d: Display,
        id: &'static str,
        durations: impl Iterator<Item = Option<u64>>,
        w: &mut Window,
    ) -> Self {
        let mut longest = 1;
        let mut widest = text_px(12.);
        let mut seen = HashSet::new();
        for ms in durations.flatten() {
            longest = longest.max(ms);
            let label = format_reply_time(ms);
            if !seen.contains(&label) {
                widest = widest.max(ui::text_width(&label, 12., w));
                seen.insert(label);
            }
        }
        Self {
            display: d,
            id,
            longest,
            time: px(widest + 1.),
            share: ui_px(32.),
        }
    }
    fn line(&self, s: &Reports, i: usize, item: Record<'_>, cx: &Context<Reports>) -> AnyElement {
        let d = self.display;
        let id = self.id;
        let phone = d.phone;
        let ms = item.ms.unwrap_or_default();
        let amount = item.ms.map(format_reply_time).unwrap_or_else(|| "—".into());
        let share = item.share.map(time_share).unwrap_or_default();
        let single = item.family.map(|family| FamilyTime {
            family,
            name: family.name().into(),
            ms,
            share: 1.,
        });
        let makeup = if single.is_some() {
            single.as_slice()
        } else {
            item.makeup
        };
        let scale = ratio(ms, self.longest);
        let bar = d.makeup(id, i, makeup, scale, false);
        let mut line = row().gap(zoom_px(14.)).w_full().child(item.name.flex_1());
        let amount_label = plain(amount.clone()).w(self.time).text_right().flex_none();
        let share_label = muted(share.clone()).w(self.share).text_right();
        let body = if phone {
            col()
                .gap(zoom_px(5.))
                .w_full()
                .py(zoom_px(5.))
                .child(line.child(amount_label).child(share_label))
                .child(bar)
        } else {
            let space = (d.width - px_of(34. + 42.) - f32::from(self.time + self.share)).max(0.);
            let bar_width = (space * 0.375).max(px_of(60.));
            line = line.child(div().w(px(bar_width)).flex_none().child(bar));
            line.min_h(zoom_px(28.))
                .py(zoom_px(2.))
                .child(amount_label)
                .child(share_label)
        };
        if let Some(reply) = item.reply {
            let key = reply.id.clone();
            let spoken = format!("{} {}, {amount}, {share}", i + 1, reply.label);
            return command(("report-response", i), spoken, ButtonKind::Quiet)
                .relative()
                .mx(-zoom_px(8.))
                .px(zoom_px(8.))
                .child(body)
                .children(s.item("response", i))
                .on_click(cx.listener(move |s, _, _, cx| s.time_scope(Some(key.clone()), cx)))
                .into_any_element();
        }
        if let Some(hint) = item.hint {
            return ui::tip(("report-row", i), hint, body).into_any_element();
        }
        body.into_any_element()
    }
    fn draw<'a>(
        &self,
        s: &Reports,
        items: impl Iterator<Item = Record<'a>>,
        cx: &Context<Reports>,
    ) -> Div {
        col()
            .w_full()
            .gap(zoom_px(2.))
            .children(items.enumerate().map(|(i, item)| self.line(s, i, item, cx)))
    }
}

fn measurements(r: &TimeReport) -> Div {
    let p = palette();
    let title = title(measurements_text(&r.measurements), 11., p.muted);
    let heading = row()
        .gap(zoom_px(6.))
        .mb(zoom_px(2.))
        .child(icon("gauge", 12., p.muted))
        .child(title);
    col()
        .mt(zoom_px(14.))
        .gap(zoom_px(4.))
        .child(heading)
        .children(r.measurements.iter().map(|m| {
            let text = if m.clean {
                "Clean"
            } else {
                "Beside other heavy work"
            };
            row()
                .gap_x(zoom_px(10.))
                .gap_y(zoom_px(2.))
                .flex_wrap()
                .pl(zoom_px(10.))
                .border_l_2()
                .border_color(rgb(if m.clean { p.green } else { p.orange }))
                .child(label(text, 12., p.txt))
                .when(r.replies > 1, |d| {
                    d.child(muted(format!("· response {}", m.reply)))
                })
                .children(
                    m.beside
                        .as_ref()
                        .map(|a| label(a.replace('\n', "; "), 12., p.muted).min_w_0()),
                )
        }))
}

impl Reports {
    pub(super) fn shown(&self, key: &'static str, total: usize, first: usize) -> usize {
        if self.time.expanded.contains(&(self.time.scope.clone(), key)) {
            total
        } else {
            total.min(first)
        }
    }
    pub(super) fn more(
        &self,
        key: &'static str,
        count: usize,
        first: usize,
        cx: &Context<Self>,
    ) -> Option<Div> {
        (count > first).then(|| {
            let open = self.shown(key, count, first) == count;
            let mark = format!("more-{key}");
            row().child(
                ui::more(key, count, open)
                    .children(self.at(&mark))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let entry = (s.time.scope.clone(), key);
                        if !s.time.expanded.remove(&entry) {
                            s.time.expanded.insert(entry);
                        }
                        cx.notify()
                    })),
            )
        })
    }

    pub(super) fn time_rows(
        &self,
        r: &TimeReport,
        d: Display,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let whole = self.time.scope.is_none();
        let mut cards = Vec::new();
        if whole && r.list.len() > 1 {
            let t = Table::from(d, "response-bar", r.list.iter().map(|v| Some(v.ms)), w);
            let rows = t.draw(
                self,
                r.list
                    .iter()
                    .enumerate()
                    .map(|(i, v)| Record::reply(r, i, v)),
                cx,
            );
            cards.push(
                d.card("Responses", "messages-square")
                    .child(rows)
                    .into_any_element(),
            );
        }
        if !r.steps.is_empty() || !r.notes.is_empty() {
            let planned = !self.time.by_note && !r.steps.is_empty();
            let list = if planned { &r.steps } else { &r.notes };
            let first = if planned { list.len() } else { 8 };
            let key = if planned { "plan" } else { "notes" };
            let mut heading = row()
                .mb(zoom_px(10.))
                .justify_between()
                .child(ui::heading("list-checks", "Steps"));
            if !r.steps.is_empty() && !r.notes.is_empty() {
                heading = heading.child(
                    ui::toggles("Steps by").role(Role::TabList).children(
                        [("Plan", false), ("Notes", true)]
                            .into_iter()
                            .map(|(name, notes)| {
                                let on = notes == self.time.by_note;
                                ui::toggle(name, name, on, true)
                                    .role(Role::Tab)
                                    .aria_selected(on)
                                    .children(self.at(if notes { "notes" } else { "plan" }))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.time.by_note = notes;
                                        cx.notify()
                                    }))
                            }),
                    ),
                );
            }
            let count = self.shown(key, list.len(), first);
            let table = Table::from(d, "step-bar", list.iter().map(|v| Some(v.ms)), w);
            let rows = table.draw(
                self,
                list[..count]
                    .iter()
                    .map(|v| Record::step(v, whole && r.list.len() > 1)),
                cx,
            );
            cards.push(
                d.surface("Steps")
                    .child(heading)
                    .child(rows)
                    .children(self.more(key, list.len(), first, cx))
                    .into_any_element(),
            );
        }
        if !r.agents.is_empty() {
            let n = self.shown("agents", r.agents.len(), 8);
            let t = Table::from(d, "agent-bar", r.agents.iter().map(|v| v.ms), w);
            let rows = t.draw(self, r.agents[..n].iter().map(|v| Record::agent(r, v)), cx);
            cards.push(
                d.card("Sub-agents", "bot")
                    .child(rows)
                    .children(self.more("agents", r.agents.len(), 8, cx))
                    .into_any_element(),
            );
        }
        if !r.parts.is_empty() || !r.measurements.is_empty() {
            let t = Table::from(d, "kind-bar", r.parts.iter().map(|v| Some(v.ms)), w);
            let rows = t.draw(self, r.parts.iter().map(Record::part), cx);
            cards.push(
                d.card("What it waited on", "layers")
                    .child(rows)
                    .when(!r.measurements.is_empty(), |d| d.child(measurements(r)))
                    .into_any_element(),
            );
        }
        if !r.commands.is_empty() {
            let n = self.shown("commands", r.commands.len(), 6);
            let t = Table::from(d, "command-bar", r.commands.iter().map(|v| Some(v.ms)), w);
            let rows = t.draw(self, r.commands[..n].iter().map(Record::command), cx);
            cards.push(
                d.card("Commands", "square-terminal")
                    .child(rows)
                    .children(self.more("commands", r.commands.len(), 6, cx))
                    .into_any_element(),
            );
        }
        cards
    }
}
