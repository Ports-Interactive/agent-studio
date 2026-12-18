use super::*;

struct Scale {
    least: f64,
    most: f64,
    holds: bool,
    normal: bool,
}
impl Scale {
    fn new(r: &CostReport) -> Self {
        let values = r
            .hours
            .cells
            .iter()
            .flatten()
            .map(|h| h.value)
            .collect::<Vec<_>>();
        let most = if r.normal {
            normal_ticks(&values).last().copied().unwrap_or(20.)
        } else {
            values.iter().flatten().copied().fold(0., f64::max)
        };
        let least = if r.normal {
            -most
        } else if r.choices.rate {
            values
                .iter()
                .flatten()
                .copied()
                .reduce(f64::min)
                .unwrap_or(0.)
        } else {
            0.
        };
        let holds = values.into_iter().flatten().any(|n| r.normal || n > 0.);
        Self {
            least,
            most,
            holds,
            normal: r.normal,
        }
    }
    fn shade(&self, v: f64) -> u32 {
        if self.normal {
            let weight = (100. * v.abs() / self.most).round();
            return mix_oklab(
                token("chart-even"),
                token(if v < 0. { "chart-less" } else { "chart-more" }),
                weight as f32 / 100.,
            );
        }
        let depth = if self.most > self.least {
            (v - self.least) / (self.most - self.least)
        } else {
            1.
        };
        mix_oklab(
            palette().sheet,
            token("chart-one"),
            (14. + 86. * depth).round() as f32 / 100.,
        )
    }
    fn legend(&self, r: &CostReport, g: Geometry) -> Div {
        row()
            .mt(zoom_px(10.))
            .mr(px(g.end))
            .gap(zoom_px(2.))
            .justify_end()
            .child(ui::small(g.plot.text(r, Some(self.least))).mr(zoom_px(6.)))
            .children((0..5).map(|step| {
                let v = self.least + (self.most - self.least) * step as f64 / 4.;
                div()
                    .w(zoom_px(18.))
                    .h(zoom_px(10.))
                    .rounded(zoom_px(2.))
                    .bg(rgb(self.shade(v)))
            }))
            .child(ui::small(g.plot.text(r, Some(self.most))).ml(zoom_px(6.)))
    }
}

impl Reports {
    pub(in crate::reports) fn heatmap(
        &self,
        r: &CostReport,
        phone: bool,
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let plot = Plot::Grid;
        let h = ui_px(22.);
        let g = Geometry::new(plot, r, width, f32::from(h) * 7. + px_of(12.), phone);
        let selected = self.charts.selected(g);
        let labels = self.charts.labels();
        let p = palette();
        let scale = Scale::new(r);
        let mut grid = self
            .plot(r, g, cx)
            .flex()
            .flex_col()
            .gap(zoom_px(2.))
            .h(px(g.height));
        for (day, data) in r.hours.cells.iter().enumerate() {
            let sum = r.hours.weekdays[day].value;
            let weekday = &labels.weekday[day];
            let mut line = row()
                .id(("report-day", day))
                .role(Role::Row)
                .h(h)
                .flex_none()
                .w_full()
                .child(
                    ui::small(labels.day[day].clone())
                        .id(("weekday", day))
                        .role(Role::RowHeader)
                        .aria_label(format!("{weekday} {}", plot.text(r, sum)))
                        .w(px(g.gutter))
                        .flex_none()
                        .truncate(),
                );
            for (hour, item) in data.iter().enumerate() {
                let i = day * 24 + hour;
                let color = item
                    .value
                    .filter(|v| r.normal || *v > 0.)
                    .map_or(p.layer, |v| scale.shade(v));
                let amount = if item.value.is_none() {
                    "not known".to_owned()
                } else {
                    plot.text(r, item.value)
                };
                let cell = div()
                    .id(("report-hour", i))
                    .role(Role::GridCell)
                    .aria_label(format!("{weekday}, {}: {amount}", labels.span[hour]))
                    .aria_selected(selected == Some(i))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .mx(zoom_px(1.))
                    .rounded(zoom_px(3.))
                    .bg(rgb(color))
                    .when(selected == Some(i), |d| {
                        d.aria_active_descendant()
                            .border_2()
                            .border_color(rgb(p.txt))
                    });
                line = line.child(cell);
            }
            if !phone {
                line = line.child(
                    label(plot.short(r, sum), 11., p.sub)
                        .w(px(g.end))
                        .flex_none()
                        .text_right()
                        .truncate(),
                );
            }
            grid = grid.child(line);
        }
        if let Some(i) = selected {
            grid = grid.child(Reading::for_value(r, plot, i, labels).render(g, i))
        }
        col()
            .mt(zoom_px(4.))
            .flex_none()
            .w_full()
            .child(grid)
            .when(scale.holds, |d| d.child(scale.legend(r, g)))
    }
}
