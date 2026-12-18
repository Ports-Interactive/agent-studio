use super::*;

struct Bars<'a> {
    report: &'a CostReport,
    labels: &'a Labels,
    shape: Geometry,
    highest: f64,
    peak: Option<usize>,
    ticks: Vec<f64>,
    normal: bool,
    every: usize,
    animation: f32,
}

impl<'a> Bars<'a> {
    fn new(r: &'a CostReport, labels: &'a Labels, g: Geometry, animation: f32) -> Self {
        let normal = g.plot.normal(r);
        let mut values = Vec::with_capacity(g.count);
        let mut length = 0;
        let mut highest = 0.;
        let mut peak = None;
        for i in 0..g.count {
            let (value, mark) = if g.plot == Plot::Period {
                let c = &r.columns[i];
                (c.total, &c.mark)
            } else {
                (r.hours.hours[i].value, &labels.hour[i])
            };
            length = length.max(mark.encode_utf16().count());
            if let Some(v) = value
                && v > highest
            {
                highest = v;
                peak = Some(i)
            }
            values.push(value);
        }
        let ticks = if normal {
            normal_ticks(&values)
        } else {
            axis_ticks(highest, 4)
        };
        let highest = ticks.last().copied().filter(|v| *v > 0.).unwrap_or(1.);
        let every = ((text_px(6.) * length as f32 + px_of(12.)) / g.slot)
            .ceil()
            .max(1.) as usize;
        Self {
            report: r,
            labels,
            shape: g,
            highest,
            peak,
            ticks,
            normal,
            every,
            animation,
        }
    }
    fn base(&self) -> f32 {
        if self.normal {
            self.shape.height / 2.
        } else {
            0.
        }
    }
    fn height(&self, value: f64) -> f32 {
        (value / self.highest) as f32 * (self.shape.height - self.base())
    }
    fn y(&self, value: f64) -> f32 {
        text_px(20.) + self.shape.height - self.base() - self.height(value)
    }
    fn axis(&self, tick: f64) -> Div {
        let g = self.shape;
        let label_text = if self.normal && tick == 0. {
            "Normal".into()
        } else {
            g.plot.short(self.report, Some(tick))
        };
        div()
            .absolute()
            .top(px(self.y(tick)))
            .left_0()
            .right(px(g.end))
            .h(px(1.))
            .child(
                div()
                    .absolute()
                    .left(px(g.gutter))
                    .right_0()
                    .h(px(1.))
                    .bg(rgba(token_rgba(if tick == 0. {
                        "border-hover"
                    } else {
                        "border"
                    }))),
            )
            .child(
                ui::small(label_text)
                    .absolute()
                    .top(-ui_px(8.))
                    .left(-ui_px(6.))
                    .w(px(g.gutter) + ui_px(6.) - zoom_px(10.))
                    .whitespace_nowrap()
                    .text_right(),
            )
    }
    fn stack(&self, i: usize, value: f64) -> Div {
        let g = self.shape;
        let w = (g.slot * 0.72).clamp(px_of(2.), px_of(24.));
        let height = self.height(value).abs().max(px_of(1.5)) * self.animation;
        let below = self.normal && value < 0.;
        let top = self.y(0.) - if below { 0. } else { height };
        let radius = px(px_of(4.).min(w / 4.));
        let stack = div()
            .absolute()
            .top(px(top))
            .left(px(g.center(i) - w / 2.))
            .w(px(w))
            .h(px(height))
            .overflow_hidden()
            .when(below, |d| d.rounded_b(radius))
            .when(!below, |d| d.rounded_t(radius));
        if self.normal {
            return stack.bg(rgb(token(if below { "chart-less" } else { "chart-more" })));
        }
        let r = self.report;
        let Some(by) = r
            .split
            .filter(|_| g.plot == Plot::Period && !r.series.is_empty())
        else {
            return stack.bg(rgb(token("chart-one")));
        };
        let parts = &r.columns[i].parts;
        let mut offset = 0.;
        let mut remaining = parts.iter().filter(|v| **v > 0.).count();
        stack.children(r.series.iter().zip(parts).filter_map(|(key, n)| {
            if *n <= 0. {
                return None;
            }
            remaining -= 1;
            let high = self.height(*n);
            let gap = if remaining > 0 && high > px_of(5.) && high < self.height(value) - px_of(0.5)
            {
                px_of(2.)
            } else {
                0.
            };
            let part = div()
                .absolute()
                .w_full()
                .bottom(px(offset * self.animation))
                .h(px((high - gap) * self.animation))
                .when(remaining == 0, |d| d.rounded_t(radius))
                .bg(rgb(cost::color(r, by, key)));
            offset += high;
            Some(part)
        }))
    }
    fn draw(&self, mut root: Stateful<Div>, selected: Option<usize>) -> Stateful<Div> {
        let g = self.shape;
        let r = self.report;
        let p = palette();
        root = root
            .h(px(g.height + text_px(42.)))
            .children(self.ticks.iter().map(|t| self.axis(*t)));
        if let Some(i) = selected {
            root = root.child(
                div()
                    .absolute()
                    .top(ui_px(20.))
                    .left(px(g.center(i) - g.slot / 2.))
                    .w(px(g.slot))
                    .h(px(g.height))
                    .rounded_t(radius(4.))
                    .bg(rgba(p.hover)),
            );
        }
        let period = g.plot == Plot::Period;
        let from_end = period && r.unit != CostUnit::Hour;
        for i in 0..g.count {
            let (value, mark) = if period {
                let col = &r.columns[i];
                (col.total, &col.mark)
            } else {
                (r.hours.hours[i].value, &self.labels.hour[i])
            };
            let x = g.center(i);
            if let Some(v) = value
                && v != 0.
            {
                root = root.child(self.stack(i, v));
                if period && (g.slot >= text_px(52.) || self.peak == Some(i)) {
                    let sz = text_px(100.);
                    root = root.child(
                        label(g.plot.short(r, value), 11., p.sub)
                            .line_height(ui_px(14.))
                            .absolute()
                            .top(px(self.y(v) - text_px(18.)))
                            .left(px(x - sz / 2.))
                            .w(px(sz))
                            .text_center(),
                    );
                }
            }
            if (if from_end { g.count - 1 - i } else { i }).is_multiple_of(self.every) {
                let width = (g.slot * self.every as f32).max(text_px(52.));
                root = root.child(
                    label(
                        mark.clone(),
                        11.,
                        if selected == Some(i) { p.txt } else { p.muted },
                    )
                    .line_height(ui_px(15.))
                    .absolute()
                    .top(px(self.y(0.) + self.base() + text_px(26.) - text_px(20.)))
                    .left(px(x - width / 2.))
                    .w(px(width))
                    .text_center()
                    .whitespace_nowrap(),
                );
            }
        }
        if let Some(i) = selected {
            root = root.child(Reading::for_value(r, g.plot, i, self.labels).render(g, i))
        }
        root
    }
}

impl Reports {
    pub(in crate::reports) fn columns(
        &mut self,
        r: &CostReport,
        hourly: bool,
        phone: bool,
        width: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let plot = if hourly { Plot::Hour } else { Plot::Period };
        let g = Geometry::new(
            plot,
            r,
            width,
            px_of(if hourly { 110. } else { 190. }),
            phone,
        );
        if !hourly {
            self.cost
                .resize((g.width - g.gutter).round().max(1.) as usize, cx)
        }
        let animation = ui::fade(self.charts.start, 260., w, cx);
        let bars = Bars::new(r, self.charts.labels(), g, animation);
        bars.draw(self.plot(r, g, cx), self.charts.selected(g))
            .into_any_element()
    }
}
