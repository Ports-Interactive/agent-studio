use super::*;
use std::cell::OnceCell;
use ui::{px_of, text_px};

mod bars;
mod grid;
mod tip;
use tip::Reading;

struct Labels {
    hour: [String; 24],
    span: [String; 24],
    day: [String; 7],
    weekday: [String; 7],
}
impl Labels {
    fn device() -> Self {
        let locale = DateLabels::default();
        Self {
            hour: std::array::from_fn(|h| locale.hour_label(h as u8)),
            span: std::array::from_fn(|h| locale.hour_span(h as u8)),
            day: std::array::from_fn(|d| locale.weekday_label(d as u8, false)),
            weekday: std::array::from_fn(|d| locale.weekday_label(d as u8, true)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Plot {
    Period,
    Hour,
    Grid,
}

impl Plot {
    fn id(self) -> &'static str {
        match self {
            Self::Period => "bars",
            Self::Hour => "hourly",
            Self::Grid => "grid",
        }
    }
    fn count(self, r: &CostReport) -> usize {
        match self {
            Self::Period => r.columns.len(),
            Self::Hour => 24,
            Self::Grid => 168,
        }
    }
    fn normal(self, r: &CostReport) -> bool {
        self != Self::Period && r.normal
    }
    fn title(self, r: &CostReport) -> String {
        if self == Self::Period {
            return format!("{} by {}", r.shown_name, cost::unit(r.unit));
        }
        let note = if r.normal {
            ", compared with normal,"
        } else {
            ""
        };
        let unit = if self == Self::Grid {
            "day of the week and hour"
        } else {
            "hour of the day"
        };
        format!("{}{note} by {unit}", r.shown_name)
    }
    fn short(self, r: &CostReport, value: Option<f64>) -> String {
        if self.normal(r) {
            normal_mark(value)
        } else {
            cost_mark(value, r.measure)
        }
    }
    fn text(self, r: &CostReport, value: Option<f64>) -> String {
        if self.normal(r) {
            normal_text(value)
        } else {
            cost_text(value, r.measure)
        }
    }
    fn step(self, selected: Option<usize>, count: usize, key: &str) -> Option<usize> {
        if count == 0 {
            return None;
        }
        if self == Self::Grid {
            let at = selected.unwrap_or_default();
            let (row, col) = (at / 24, at % 24);
            let next = match key {
                "left" => row * 24 + col.saturating_sub(1),
                "right" => row * 24 + (col + 1).min(23),
                "up" => row.saturating_sub(1) * 24 + col,
                "down" => (row + 1).min(6) * 24 + col,
                "home" => row * 24,
                "end" => row * 24 + 23,
                _ => return None,
            };
            Some(if selected.is_some() { next } else { 0 })
        } else {
            let from = selected.unwrap_or(count);
            match key {
                "left" | "down" => Some(from.saturating_sub(1)),
                "right" | "up" => Some((from + 1).min(count - 1)),
                "home" => Some(0),
                "end" => Some(count - 1),
                _ => None,
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Geometry {
    plot: Plot,
    count: usize,
    width: f32,
    height: f32,
    gutter: f32,
    end: f32,
    slot: f32,
}

impl Geometry {
    fn new(plot: Plot, r: &CostReport, width: f32, height: f32, phone: bool) -> Self {
        let count = plot.count(r);
        let gutter = text_px(46.);
        let end = if phone || plot == Plot::Period {
            0.
        } else {
            text_px(58.)
        };
        let slot = (width - gutter - end).max(1.)
            / if plot == Plot::Grid {
                24.
            } else {
                count.max(1) as f32
            };
        Self {
            plot,
            count,
            width,
            height,
            gutter,
            end,
            slot,
        }
    }
    fn center(self, i: usize) -> f32 {
        self.gutter + ((if self.plot == Plot::Grid { i % 24 } else { i }) as f32 + 0.5) * self.slot
    }
    fn coordinate(self, px: f32, y: f32) -> Option<usize> {
        if self.count == 0 {
            return None;
        }
        let x = px - self.gutter;
        let col = (x / self.slot).floor() as usize;
        if self.plot != Plot::Grid {
            return Some(col.min(self.count - 1));
        }
        if x < 0. || col >= 24 || y < 0. || y >= self.height {
            return None;
        }
        let h = (self.height + px_of(2.)) / 7.;
        let day = (y / h).floor() as usize;
        (day < 7 && y - h * (day as f32) < h - px_of(2.)).then_some(day * 24 + col)
    }
}

pub(super) struct Charts {
    active: Option<(Plot, usize)>,
    focus: [FocusHandle; 3],
    labels: OnceCell<Labels>,
    start: Instant,
}

impl Charts {
    pub fn new(w: &mut Window, cx: &mut Context<Reports>) -> Self {
        let focus = [Plot::Period, Plot::Hour, Plot::Grid].map(|plot| {
            let h = cx.focus_handle();
            cx.on_blur(&h, w, move |s, _, cx| s.charts.dismiss(plot, cx))
                .detach();
            h
        });
        Self {
            active: None,
            focus,
            labels: OnceCell::new(),
            start: Instant::now(),
        }
    }
    pub fn restart(&mut self) {
        self.active = None;
        self.start = Instant::now()
    }
    pub fn hide(&mut self) -> bool {
        self.active.take().is_some()
    }
    pub fn clear(&mut self) {
        self.restart();
        self.labels.take();
    }
    fn dismiss(&mut self, plot: Plot, cx: &mut Context<Reports>) {
        if self.active.is_some_and(|(p, _)| p == plot) {
            self.hide();
            cx.notify()
        }
    }
    fn selected(&self, g: Geometry) -> Option<usize> {
        self.active
            .and_then(|(plot, i)| (plot == g.plot && i < g.count).then_some(i))
    }
    fn point(
        &mut self,
        g: Geometry,
        b: Bounds<Pixels>,
        p: Point<Pixels>,
        cx: &mut Context<Reports>,
    ) {
        let at = g.coordinate(f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y));
        if let Some(i) = at
            && self.active != Some((g.plot, i))
        {
            self.active = Some((g.plot, i));
            cx.notify();
        }
    }
    fn labels(&self) -> &Labels {
        self.labels.get_or_init(Labels::device)
    }
    pub fn reading(&self, r: &CostReport) -> Option<String> {
        let (kind, i) = self.active?;
        (i < kind.count(r)).then(|| Reading::for_value(r, kind, i, self.labels()).spoken())
    }
}

impl Reports {
    fn plot(&self, r: &CostReport, g: Geometry, cx: &Context<Self>) -> Stateful<Div> {
        let kind = g.plot;
        let id = kind.id();
        let focus = &self.charts.focus[kind as usize];
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let write = bounds.clone();
        let over = bounds.clone();
        let chart = div()
            .id(id)
            .relative()
            .w_full()
            .flex_none()
            .track_focus(focus)
            .tab_index(0)
            .aria_label(kind.title(r))
            .focus_visible(|d| {
                d.shadow(vec![BoxShadow {
                    color: rgba(token_rgba("focus-ring")).into(),
                    offset: Point::default(),
                    blur_radius: px(0.),
                    spread_radius: zoom_px(2.),
                    inset: false,
                }])
            })
            .child(
                canvas(move |b, _, _| write.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .children(self.at(id))
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if let Some(next) =
                    kind.step(s.charts.selected(g), g.count, e.keystroke.key.as_str())
                {
                    s.charts.active = Some((kind, next));
                    cx.notify();
                    cx.stop_propagation();
                    w.prevent_default();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    s.charts.focus[kind as usize].focus(w, cx);
                    s.charts.point(g, bounds.get(), e.position, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                s.charts.point(g, over.get(), e.position, cx)
            }))
            .on_mouse_down_out(cx.listener(move |s, _, _, cx| s.charts.dismiss(kind, cx)))
            .on_hover(cx.listener(move |s, over: &bool, w, cx| {
                if !over && !w.last_input_was_keyboard() && !w.last_input_was_touch() {
                    s.charts.dismiss(kind, cx)
                }
            }));
        if kind == Plot::Grid {
            return chart.role(Role::Grid);
        }
        let selected = self
            .charts
            .selected(g)
            .unwrap_or_else(|| g.count.saturating_sub(1));
        let text = if g.count > 0 {
            Reading::for_value(r, kind, selected, self.charts.labels()).spoken()
        } else {
            String::new()
        };
        chart
            .role(Role::Slider)
            .aria_value(text)
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(g.count.max(1) as f64)
            .aria_numeric_value((selected + 1) as f64)
            .aria_numeric_value_step(1.)
    }
}

#[cfg(test)]
mod tests {
    use super::Plot;
    #[test]
    fn chart_navigation_is_clamped_and_starts_where_v1_does() {
        let g = Plot::Grid;
        assert_eq!(g.step(None, 168, "down"), Some(0));
        assert_eq!(g.step(Some(23), 168, "right"), Some(23));
        assert_eq!(g.step(Some(42), 168, "home"), Some(24));
        assert_eq!(g.step(Some(42), 168, "end"), Some(47));
        assert_eq!(g.step(Some(167), 168, "down"), Some(167));
        let p = Plot::Period;
        assert_eq!(p.step(None, 7, "left"), Some(6));
        assert_eq!(p.step(Some(2), 7, "down"), Some(1));
        assert_eq!(p.step(Some(6), 7, "right"), Some(6));
        assert_eq!(p.step(None, 0, "left"), None);
    }
}
