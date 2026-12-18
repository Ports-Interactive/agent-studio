use super::*;

struct Line {
    name: String,
    color: u32,
    value: String,
}

pub(super) struct Reading {
    title: String,
    known: bool,
    value: String,
    note: Option<String>,
    lines: Vec<Line>,
}

impl Reading {
    pub(super) fn for_value(r: &CostReport, kind: Plot, index: usize, labels: &Labels) -> Self {
        let mut lines = Vec::new();
        let mut append = |key: &str, amount: f64| {
            if let Some(by) = r.split {
                lines.push(Line {
                    name: cost::name(r, by, key).to_owned(),
                    color: cost::color(r, by, key),
                    value: cost_text(Some(amount), r.measure),
                });
            }
        };
        let (title, value, note) = match kind {
            Plot::Period => {
                let col = &r.columns[index];
                let mut parts = r
                    .series
                    .iter()
                    .zip(&col.parts)
                    .filter(|(_, n)| **n > 0.)
                    .collect::<Vec<_>>();
                parts
                    .sort_by(|(a, x), (b, y)| a.is_empty().cmp(&b.is_empty()).then(y.total_cmp(x)));
                for (key, amount) in parts {
                    append(key, *amount)
                }
                (col.title.clone(), col.total, col.note.clone())
            }
            Plot::Hour | Plot::Grid => {
                let h = index % 24;
                let d = index / 24;
                let span = &labels.span[h];
                let (title, hour) = if kind == Plot::Hour {
                    (span.clone(), &r.hours.hours[h])
                } else {
                    (
                        format!("{}, {span}", labels.weekday[d]),
                        &r.hours.cells[d][h],
                    )
                };
                if hour.value.unwrap_or_default() != 0. {
                    for (key, amount) in &hour.parts {
                        append(key, *amount)
                    }
                }
                (title, hour.value, hour.note.clone())
            }
        };
        Self {
            title,
            value: kind.text(r, value),
            known: value.is_some(),
            note,
            lines,
        }
    }
    pub(super) fn spoken(&self) -> String {
        let mut words = vec![format!(
            "{}: {}",
            self.title,
            if self.known { &self.value } else { "not known" }
        )];
        words.extend(self.note.iter().cloned());
        words.extend(
            self.lines
                .iter()
                .map(|item| format!("{} {}", item.name, item.value)),
        );
        words.join(", ")
    }
    pub(super) fn render(self, g: Geometry, i: usize) -> Div {
        let p = palette();
        let gap = px_of(24.);
        let count = self.lines.len();
        let width = (if self.note.is_some() {
            text_px(244.)
        } else if count > 0 || g.plot == Plot::Grid {
            text_px(196.)
        } else {
            text_px(148.)
        })
        .min(g.width)
        .max(1.);
        let estimate = px_of(19.)
            + text_px(37.)
            + if count > 0 {
                px_of(8.) + count as f32 * text_px(18.)
            } else {
                0.
            };
        let (margin, room, y) = if g.plot == Plot::Grid {
            (
                0.,
                g.width,
                ((i / 24) as f32 * (g.height + px_of(2.)) / 7.).min(g.height - estimate),
            )
        } else {
            (g.gutter, g.width - g.gutter - g.end, 0.)
        };
        let x = g.center(i) - margin;
        let left = margin
            + if x + gap + width <= room {
                x + gap
            } else if x >= width + gap {
                x - gap - width
            } else {
                (x - width / 2.).clamp(0., (room - width).max(0.))
            };
        let amount = row()
            .w_full()
            .items_baseline()
            .gap(zoom_px(8.))
            .child(
                title(self.value, 16., p.txt)
                    .line_height(ui_px(20.))
                    .flex_none(),
            )
            .children(self.note.map(ui::small));
        let mut tip = col()
            .absolute()
            .top(px(y))
            .left(px(left.min(g.width - width)))
            .w(px(width))
            .bg(rgb(p.overlay))
            .rounded(radius(8.))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .shadow_lg()
            .px(zoom_px(11.))
            .pt(zoom_px(8.))
            .pb(zoom_px(9.))
            .gap(zoom_px(2.))
            .child(ui::small(self.title))
            .child(amount);
        if count > 0 {
            tip = tip.child(col().mt(zoom_px(6.)).gap(zoom_px(3.)).children(
                self.lines.into_iter().map(|item| {
                    row()
                        .w_full()
                        .gap(zoom_px(7.))
                        .child(ui::dot(item.color).size(zoom_px(8.)).rounded(zoom_px(2.)))
                        .child(
                            label(item.name, 11., p.sub)
                                .line_height(ui_px(15.))
                                .truncate()
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(
                            label(item.value, 11., p.txt)
                                .line_height(ui_px(15.))
                                .flex_none(),
                        )
                }),
            ));
        }
        tip
    }
}
