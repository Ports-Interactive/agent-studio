use super::*;
use ui::{px_of, text_px};
mod ranks;

#[derive(Default)]
pub(super) struct CostPane {
    choices: CostChoices,
    pub data: Option<Arc<CostReport>>,
    pub pending: Option<u64>,
    dirty: bool,
    plot_width: usize,
    expanded: [bool; 2],
}

enum Choice {
    Range(CostRange),
    Rate(bool),
    Split(CostSplit),
    Measure(String),
    Filter(CostSplit, String),
}
impl CostPane {
    pub fn clear(&mut self) {
        *self = Self {
            choices: std::mem::take(&mut self.choices),
            plot_width: self.plot_width,
            ..Default::default()
        };
    }
    fn choose(&mut self, change: Choice) -> bool {
        let current = &mut self.choices;
        let prev = current.clone();
        match change {
            Choice::Range(v) => current.range = v,
            Choice::Rate(v) => current.rate = v,
            Choice::Split(v) => current.split = v,
            Choice::Measure(v) => current.measure = v,
            Choice::Filter(by, key) => {
                let selected = match by {
                    CostSplit::Account => &mut current.account,
                    CostSplit::Model => &mut current.model,
                };
                if selected == &key {
                    selected.clear()
                } else {
                    *selected = key
                }
            }
        }
        *current != prev
    }
    pub fn refresh(&mut self, cx: &mut Context<Reports>) {
        if self.pending.is_some() {
            self.dirty = true;
            return;
        }
        let id = ticket();
        self.pending = Some(id);
        cx.emit(Event::Cost {
            id,
            choices: self.choices.clone(),
            plot_width: self.plot_width,
        });
    }
    pub fn resize(&mut self, width: usize, cx: &mut Context<Reports>) {
        if self.plot_width != width {
            let changed = self.plot_width / 10 != width / 10;
            self.plot_width = width;
            if changed {
                self.refresh(cx)
            }
        }
    }
    pub fn finished(&mut self, id: u64, cx: &mut Context<Reports>) {
        if self.pending == Some(id) {
            self.pending = None;
            if std::mem::take(&mut self.dirty) {
                self.refresh(cx)
            }
        }
    }
    pub fn loaded(
        &mut self,
        report: Box<CostReport>,
        charts: &mut Charts,
        cx: &mut Context<Reports>,
    ) {
        // A response overtaken by a filter change must never display under the new chips.
        if report.choices == self.choices {
            if self
                .data
                .as_ref()
                .is_none_or(|old| old.choices != report.choices)
            {
                charts.restart()
            }
            self.data = Some(Arc::from(report));
        }
        if let Some(id) = self.pending {
            self.finished(id, cx)
        }
    }
}

fn slug(by: CostSplit) -> &'static str {
    match by {
        CostSplit::Account => "account",
        CostSplit::Model => "model",
    }
}

pub(super) fn unit(by: CostUnit) -> &'static str {
    match by {
        CostUnit::Hour => "hour",
        CostUnit::Day => "day",
        CostUnit::Week => "week",
        CostUnit::Month => "month",
    }
}

pub(super) fn color(r: &CostReport, by: CostSplit, key: &str) -> u32 {
    let Some(legend) = r.legends.get(by, key) else {
        return token("chart-rest");
    };
    mix_oklab(
        palette().sheet,
        token(&legend.token),
        legend.tint as f32 / 100.,
    )
}

pub(super) fn name<'a>(r: &'a CostReport, by: CostSplit, key: &'a str) -> &'a str {
    if key.is_empty() {
        return "Other";
    }
    r.legends.get(by, key).map_or(key, |l| l.name.as_str())
}

fn mark(r: &CostReport, by: CostSplit, key: &str) -> Div {
    let item = r.legends.get(by, key);
    let provider = item.and_then(|l| l.provider).map_or("claude", |p| p.id());
    match by {
        CostSplit::Account => provider_mark(provider, Some("gray"), 20.).bg(rgb(color(r, by, key))),
        CostSplit::Model => model_mark(name(r, by, key), provider, None, MarkShape::Chip),
    }
}
fn selected(c: &CostChoices, by: CostSplit) -> &str {
    match by {
        CostSplit::Account => &c.account,
        CostSplit::Model => &c.model,
    }
}

fn missing(r: &CostReport) -> Option<Div> {
    if r.measure != CostMeasure::Cost {
        return None;
    }
    let replies = |n: usize| format!("{n} {}", if n == 1 { "reply" } else { "replies" });
    let mut items = Vec::new();
    if r.missing.running > 0 {
        items.push(format!("{} still running", replies(r.missing.running)))
    }
    if r.missing.unpriced > 0 {
        items.push(format!("{} without a cost", replies(r.missing.unpriced)))
    }
    (!items.is_empty()).then(|| ui::small(items.join(" · ")))
}

impl Reports {
    fn choose(&mut self, change: Choice, cx: &mut Context<Self>) {
        if self.cost.choose(change) {
            self.error = None;
            self.charts.hide();
            self.cost.refresh(cx);
            cx.notify();
        }
    }

    fn filters(&self, r: &CostReport, phone: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let c = &self.cost.choices;
        let periods =
            ui::toggles("Period").children(CostRange::ALL.into_iter().enumerate().map(|(i, v)| {
                ui::toggle(("period", i), v.name(), c.range == v, false)
                    .children(self.item("period", i))
                    .on_click(cx.listener(move |s, _, _, cx| s.choose(Choice::Range(v), cx)))
            }));
        let mut controls = row()
            .w_full()
            .flex_none()
            .flex_wrap()
            .gap(zoom_px(8.))
            .bg(rgb(p.bg))
            .pt(zoom_px(if phone { 16. } else { 24. }))
            .pb(zoom_px(2.))
            .child(periods);
        for by in [CostSplit::Account, CostSplit::Model] {
            let key = selected(c, by);
            if key.is_empty() {
                continue;
            }
            let text = name(r, by, key);
            let id = format!("clear-{}", slug(by));
            let chip = command(
                SharedString::from(id.clone()),
                format!("Show every {}, not only {text}", slug(by)),
                ButtonKind::Secondary,
            )
            .relative()
            .h(ui_px(30.))
            .max_w(ui_px(240.))
            .pl(zoom_px(5.))
            .pr(zoom_px(9.))
            .gap(zoom_px(7.))
            .child(mark(r, by, key))
            .child(label(text.to_owned(), 12., p.txt).min_w_0().truncate())
            .child(icon("x", 13., p.muted))
            .children(self.at(&id))
            .on_click(
                cx.listener(move |s, _, _, cx| s.choose(Choice::Filter(by, String::new()), cx)),
            );
            controls = controls.child(chip);
        }
        let amounts =
            ui::toggles("Amounts")
                .when(!phone, |d| d.ml_auto())
                .children(["Total", r.rate_name.as_str()].into_iter().enumerate().map(
                    |(i, label)| {
                        ui::toggle(("amount", i), label.to_owned(), c.rate == (i == 1), false)
                            .children(self.item("amount", i))
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.choose(Choice::Rate(i == 1), cx)),
                            )
                    },
                ));
        controls.child(amounts)
    }

    fn tiles(&self, r: &CostReport, width: f32, phone: bool, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let gap = px_of(10.);
        let possible = if phone {
            2
        } else {
            ((width + gap) / (text_px(150.) + gap)).floor() as usize
        };
        let n = possible
            .max(1)
            .min(if phone { 2 } else { r.tiles.len().max(1) });
        let size = ((width + gap) / n as f32 - gap - 0.1).max(1.);
        row()
            .id("cost-measure")
            .aria_label("Measure")
            .role(Role::Group)
            .items_stretch()
            .w_full()
            .flex_none()
            .flex_wrap()
            .gap(px(gap))
            .children(r.tiles.iter().enumerate().map(|(i, t)| {
                let value = cost_text(t.value, t.measure);
                let name = [&t.name, &value, &t.unit, &t.change]
                    .into_iter()
                    .map(String::as_str)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                let key = t.key.clone();
                let on = t.measure == r.measure;
                let mut amount = row()
                    .min_w_0()
                    .w_full()
                    .items_baseline()
                    .flex_wrap()
                    .gap_x(zoom_px(9.))
                    .gap_y(zoom_px(2.))
                    .child(title(value, 22., p.txt).line_height(ui_px(27.)));
                for item in [&t.unit, &t.change].into_iter().filter(|s| !s.is_empty()) {
                    amount =
                        amount.child(label(item.clone(), 12., p.muted).line_height(ui_px(16.)));
                }
                crate::controls::button_base(("measure", i), name)
                    .relative()
                    .aria_toggled(ui::toggled(on))
                    .w(px(size))
                    .flex_none()
                    .flex_col()
                    .justify_start()
                    .items_start()
                    .px(zoom_px(16.))
                    .pt(zoom_px(12.))
                    .pb(zoom_px(13.))
                    .gap(zoom_px(3.))
                    .border_1()
                    .border_color(rgba(token_rgba(if on {
                        "accent-border"
                    } else {
                        "border"
                    })))
                    .bg(rgb(if on { p.layer } else { p.sheet }))
                    .rounded(radius(10.))
                    .hover(|d| {
                        d.bg(rgba(palette().hover))
                            .text_color(rgb(palette().txt))
                            .border_color(rgba(token_rgba("border-hover")))
                    })
                    .active(|d| d.bg(rgba(palette().active)))
                    .child(
                        label(t.name.clone(), 12., if on { p.sub } else { p.muted })
                            .line_height(ui_px(17.)),
                    )
                    .child(amount)
                    .children(self.item("tile", i))
                    .when_some(t.title.clone(), |d, msg| {
                        d.tooltip(move |w, cx| Tooltip::new(msg.clone()).build(w, cx))
                    })
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.choose(Choice::Measure(key.clone()), cx)),
                    )
            }))
    }

    fn period_card(
        &self,
        r: &CostReport,
        phone: bool,
        chart: AnyElement,
        cx: &Context<Self>,
    ) -> Div {
        let mut header = ui::header("chart-column-stacked", format!("By {}", unit(r.unit)));
        let c = &r.choices;
        if c.account.is_empty() && c.model.is_empty() && !c.rate {
            let toggle = ui::toggles("Parts").children(
                [
                    ("Accounts", CostSplit::Account),
                    ("Models", CostSplit::Model),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (label, v))| {
                    ui::toggle(("parts", i), label, self.cost.choices.split == v, true)
                        .children(self.item("parts", i))
                        .on_click(cx.listener(move |s, _, _, cx| s.choose(Choice::Split(v), cx)))
                }),
            );
            header = header.child(toggle);
        }
        let mut card = ui::card(phone).child(header).child(chart);
        if let Some(by) = r.split
            && !r.series.is_empty()
        {
            let legend = row()
                .mt(zoom_px(8.))
                .ml(ui_px(46.))
                .flex_wrap()
                .gap_x(zoom_px(16.))
                .gap_y(zoom_px(5.))
                .children(r.series.iter().map(|key| {
                    row()
                        .min_w_0()
                        .gap(zoom_px(7.))
                        .child(ui::dot(color(r, by, key)))
                        .child(
                            label(name(r, by, key).to_owned(), 12., palette().sub)
                                .min_w_0()
                                .truncate()
                                .line_height(ui_px(16.)),
                        )
                }));
            card = card.child(legend);
        } else if c.rate && r.measure == CostMeasure::Cost {
            let known = r
                .timed_since
                .and_then(|ms| DateLabels::default().local(ms, DateStyle::MonthDay));
            let since = known
                .map(|day| format!("Hours worked known since {day}"))
                .or_else(|| r.hours_unknown.then(|| "Hours worked not known".into()));
            if let Some(since) = since {
                card = card.child(ui::small(since).mt(zoom_px(8.)).ml(ui_px(46.)))
            }
        }
        card
    }

    pub(super) fn cost_page(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = palette();
        let view = f32::from(w.fully_visible_bounds().size.width) / zoom();
        let phone = view <= 650.;
        let inset = px_of(if phone {
            14.
        } else if view <= 1190. {
            28.
        } else {
            40.
        });
        let width = (self.width.min(text_px(1120.).max(px_of(1120.))) - 2. * inset).max(1.);
        let mut page = col()
            .id("cost-page")
            .role(Role::Group)
            .aria_label("Cost report")
            .relative()
            .items_center()
            .size_full()
            .min_h_0()
            .min_w_0()
            .bg(rgb(p.bg))
            .children(self.at("cost"))
            .children(self.problem(cx));
        let Some(r) = self.cost.data.clone() else {
            return page
                .when(self.error.is_none(), |d| d.child(ui::busy(cx)))
                .into_any_element();
        };
        if !r.has_facts {
            return page
                .child(
                    label("No costs yet.", 13., p.muted)
                        .w(px(width))
                        .pt(zoom_px(40.)),
                )
                .into_any_element();
        }
        let filters = self.filters(&r, phone, cx);
        let mut body = col()
            .w(px(width))
            .min_w_0()
            .flex_none()
            .mx_auto()
            .gap(zoom_px(14.))
            .pb(zoom_px(40.));
        if phone {
            body = body.child(filters)
        } else {
            page = page.child(div().w(px(width)).flex_none().child(filters));
            body = body.pt(zoom_px(14.));
        }
        let inner = (width - 2. * px_of(if phone { 12. } else { 16. }) - 2.).max(1.);
        let side_by_side = width >= text_px(800.) + px_of(14.);
        let rank_width = if side_by_side {
            (width - px_of(14.)) / 2.
        } else {
            width
        };
        let pair = div()
            .flex()
            .items_start()
            .w_full()
            .gap(zoom_px(14.))
            .when(!side_by_side, |d| d.flex_col())
            .children(
                [CostSplit::Account, CostSplit::Model]
                    .into_iter()
                    .map(|by| self.ranking(&r, by, rank_width, phone, w, cx)),
            );
        let bars = self.columns(&r, false, phone, inner, w, cx);
        body = body
            .child(self.tiles(&r, width, phone, cx))
            .child(self.period_card(&r, phone, bars, cx))
            .child(pair);
        if r.choices.range != CostRange::Today {
            let header = ui::header("clock", "By hour of the day").when(r.normal, |d| {
                d.child(ui::small(
                    "Compared with what each account and model normally takes",
                ))
            });
            body = body.child(
                ui::card(phone)
                    .child(header)
                    .child(self.columns(&r, true, phone, inner, w, cx))
                    .child(self.heatmap(&r, phone, inner, cx)),
            );
        }
        page.child(ui::scrolling(
            "cost-scroll",
            &self.scroll,
            body.children(missing(&r)),
        ))
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, CostPane, CostRange, CostSplit};
    #[test]
    fn preserve_filters_but_release_state_when_leaving_the_page() {
        let mut s = CostPane::default();
        assert!(s.choose(Choice::Range(CostRange::All)));
        assert!(!s.choose(Choice::Range(CostRange::All)));
        assert!(s.choose(Choice::Filter(CostSplit::Account, "one".into())));
        assert_eq!(s.choices.effective_split(), Some(CostSplit::Model));
        assert!(s.choose(Choice::Filter(CostSplit::Model, "two".into())));
        assert_eq!(s.choices.effective_split(), None);
        s.pending = Some(7);
        s.expanded = [true, true];
        s.dirty = true;
        s.clear();
        assert_eq!(s.choices.range, CostRange::All);
        assert_eq!(s.choices.model, "two");
        assert!(!s.dirty && s.pending.is_none() && !s.expanded[0]);
        assert!(s.choose(Choice::Filter(CostSplit::Account, "one".into())));
        assert_eq!(s.choices.effective_split(), Some(CostSplit::Account));
    }
}
