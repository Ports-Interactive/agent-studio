use super::*;

const FIRST: usize = 8;

struct Row<'a> {
    row: &'a CostRow,
    name: &'a str,
    visible: String,
    amount: String,
    aside: String,
}

impl<'a> Row<'a> {
    fn new(r: &'a CostReport, by: CostSplit, row: &'a CostRow) -> Self {
        let key = &row.key;
        let text = name(r, by, key);
        let visible = r
            .legends
            .get(by, key)
            .and_then(|l| l.provider)
            .filter(|_| by == CostSplit::Account)
            .and_then(|p| text.strip_suffix(&format!(" ({})", p.name())))
            .unwrap_or(text);
        Self {
            row,
            name: text,
            visible: visible.to_owned(),
            amount: cost_text(row.value, r.measure),
            aside: row.aside(r.measure, r.choices.rate),
        }
    }
    fn spoken(&self, aside: &str) -> String {
        let mut words = vec![format!(
            "{}: {}",
            self.name,
            if self.row.value.is_some() {
                &self.amount
            } else {
                "not known"
            }
        )];
        if !self.aside.is_empty() {
            words.push(format!("{} {}", aside.to_lowercase(), self.aside))
        }
        if !self.row.change.is_empty() {
            words.push(format!("change {}", self.row.change))
        }
        words.join(", ")
    }
}

struct Columns {
    amount: &'static str,
    aside: &'static str,
    widths: [Pixels; 3],
    compact: bool,
    fragments: bool,
}
impl Columns {
    fn new(
        r: &CostReport,
        compared: bool,
        items: &[Row<'_>],
        width: f32,
        phone: bool,
        w: &mut Window,
    ) -> Self {
        let costs = r.measure == CostMeasure::Cost;
        let rate = r.choices.rate;
        let amount = match (rate, costs) {
            (false, true) => "Cost",
            (false, false) => "Used",
            (true, true) => "Per hour",
            (true, false) => "Per $100",
        };
        let aside = if !rate {
            "Share"
        } else if costs {
            "Hours"
        } else {
            "Full limit"
        };
        let mut widths = [
            ui::text_width(amount, 11., w),
            ui::text_width(aside, 11., w),
            if compared { text_px(44.) } else { 0. },
        ];
        for item in items {
            for (i, text) in [&item.amount, &item.aside, &item.row.change]
                .into_iter()
                .enumerate()
            {
                widths[i] = widths[i].max(ui::text_width(text, 12., w));
            }
        }
        let need = widths.iter().sum::<f32>() + px_of(if compared { 36. } else { 24. });
        let room = width - 2. * px_of(if phone { 12. } else { 16. }) - need;
        Self {
            amount,
            aside,
            widths: widths.map(px),
            compact: phone || room < text_px(180.),
            fragments: room < text_px(100.),
        }
    }
    fn head(&self, side: &str, glyph: &str, r: &CostReport, by: CostSplit) -> Div {
        let [value, aside, change] = self.widths;
        let mut cols = row()
            .gap(zoom_px(12.))
            .flex_none()
            .child(ui::small(self.amount).w(value).text_right());
        let note = ui::small(self.aside).w(aside).text_right();
        if self.aside == "Full limit" {
            cols = cols.child(ui::tip(
                ("limit-value", by as usize),
                format!("Cost of 100% of the {}", r.measure_name),
                note,
            ));
        } else {
            cols = cols.child(note)
        }
        if change > px(0.) {
            cols = cols.child(ui::tip(
                ("compared", by as usize),
                format!("Compared with {}", r.choices.range.previous()),
                ui::small("Change").w(change).text_right(),
            ));
        }
        let heading = ui::heading(glyph, format!("By {side}"));
        if self.fragments {
            col()
                .gap(zoom_px(3.))
                .child(heading)
                .child(cols.justify_end().w_full())
        } else {
            row()
                .min_h(ui_px(26.))
                .mb(zoom_px(4.))
                .justify_between()
                .child(heading)
                .child(cols)
        }
    }
    fn values(&self, item: &Row<'_>, none: bool) -> Div {
        let p = palette();
        let [amount, aside, change] = self.widths;
        let number = |text: &str, width: Pixels, color: u32| {
            label(text.to_owned(), 12., color)
                .w(width)
                .text_right()
                .line_height(ui_px(16.))
                .whitespace_nowrap()
        };
        let cols = row()
            .gap(zoom_px(12.))
            .flex_none()
            .child(number(
                &item.amount,
                amount,
                if none { p.muted } else { p.txt },
            ))
            .child(number(&item.aside, aside, p.muted))
            .when(change > px(0.), |d| {
                d.child(number(&item.row.change, change, p.muted))
            });
        if self.fragments {
            cols.justify_end().w_full()
        } else {
            cols
        }
    }
}

impl Reports {
    pub(super) fn ranking(
        &self,
        r: &CostReport,
        by: CostSplit,
        width: f32,
        phone: bool,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        let index = by as usize;
        let (rows, glyph) = if by == CostSplit::Account {
            (&r.accounts, "circle-user-round")
        } else {
            (&r.models, "cpu")
        };
        let side = slug(by);
        let chosen = selected(&r.choices, by);
        let expanded = self.cost.expanded[index];
        let shown = if expanded {
            &rows[..]
        } else {
            &rows[..FIRST.min(rows.len())]
        };
        let rows_shown = shown
            .iter()
            .map(|row| Row::new(r, by, row))
            .collect::<Vec<_>>();
        let compared = rows.iter().any(|row| !row.change.is_empty());
        let sizes = Columns::new(r, compared, &rows_shown, width, phone, w);
        let max = rows.iter().filter_map(|row| row.value).fold(0., f64::max);
        let mut card = ui::card(phone)
            .id(("ranking", index))
            .role(Role::Group)
            .aria_label(format!("By {side}"))
            .w(px(width))
            .gap(zoom_px(1.))
            .child(sizes.head(side, glyph, r, by));
        if rows.is_empty() {
            return card.child(label("None.", 12., p.muted));
        }
        for (i, item) in rows_shown.into_iter().enumerate() {
            let key = item.row.key.clone();
            let amount = item.row.value.unwrap_or_default();
            let none = amount == 0.;
            let on = chosen == key;
            let other = !chosen.is_empty() && !on;
            let track = ui::bar(
                if max > 0. { amount / max } else { 0. },
                color(r, by, &key),
                if sizes.compact { 6. } else { 8. },
            );
            let left = row()
                .flex_1()
                .min_w_0()
                .gap(zoom_px(9.))
                .child(mark(r, by, &key))
                .child(
                    label(
                        item.visible.clone(),
                        12.,
                        if none { p.muted } else { p.txt },
                    )
                    .line_height(ui_px(16.))
                    .min_w_0()
                    .truncate(),
                );
            let mut inner = row().w_full().gap(zoom_px(12.)).child(left);
            if !sizes.compact {
                inner = inner.child(fill_space().min_w(zoom_px(40.)).child(track));
            }
            let values = sizes.values(&item, none);
            let mut content = col().w_full().min_w_0().gap(zoom_px(5.));
            content = if sizes.fragments {
                content.child(inner).child(values)
            } else {
                content.child(inner.child(values))
            };
            if sizes.compact {
                content = content.child(ui::bar(
                    if max > 0. { amount / max } else { 0. },
                    color(r, by, &key),
                    6.,
                ))
            }
            let hint = item.name.to_owned();
            let target = command((side, i), item.spoken(sizes.aside), ButtonKind::Quiet)
                .relative()
                .flex_none()
                .mx(-zoom_px(8.))
                .px(zoom_px(8.))
                .min_h(ui_px(34.))
                .py(zoom_px(if sizes.compact { 6. } else { 3. }))
                .rounded(radius(6.))
                .aria_toggled(ui::toggled(on))
                .when(on, |d| d.bg(rgba(token_rgba("selected"))))
                .group("cost-rank")
                .child(content.when(other, |d| {
                    d.opacity(0.5).group_hover("cost-rank", |d| d.opacity(0.85))
                }))
                .children(self.item(side, i))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .on_click(
                    cx.listener(move |s, _, _, cx| s.choose(Choice::Filter(by, key.clone()), cx)),
                );
            card = card.child(target);
        }
        if rows.len() > FIRST {
            card = card.child(
                row().child(
                    ui::more(("cost-more", index), rows.len(), expanded)
                        .children(self.item("rank-more", index))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.cost.expanded[index] = !s.cost.expanded[index];
                            cx.notify();
                        })),
                ),
            );
        }
        card
    }
}
