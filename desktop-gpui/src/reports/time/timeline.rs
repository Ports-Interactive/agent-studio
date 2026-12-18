use super::*;
use body::Display;

struct Hover<'a> {
    at: u64,
    slice: &'a TimeSlice,
    step: Option<&'a str>,
}

impl<'a> Hover<'a> {
    fn at(r: &'a TimeReport, at: u64) -> Option<Self> {
        let slices = r.timeline.as_ref()?;
        let i = slices.partition_point(|s| s.start <= at).saturating_sub(1);
        let slice = slices.get(i)?;
        let step = r.step_spans.as_ref().and_then(|spans| {
            let i = spans.partition_point(|s| s.start <= at).checked_sub(1)?;
            let s = &spans[i];
            (at < s.start.saturating_add(s.ms)).then_some(s.title.as_str())
        });
        Some(Self { at, slice, step })
    }
    fn describe(&self) -> String {
        let mut words = format!(
            "{} {} for {}",
            time_mark(self.at),
            self.slice.kind.name(),
            format_reply_time(self.slice.ms)
        );
        if let Some(step) = self.step {
            words.push_str(" · ");
            words.push_str(step)
        }
        words
    }
}

impl TimePane {
    pub fn reading(&self) -> Option<String> {
        Hover::at(self.active()?, self.pointer?).map(|h| h.describe())
    }

    fn point(&mut self, b: Bounds<Pixels>, pos: Point<Pixels>, cx: &mut Context<Reports>) {
        let l = f32::from(b.size.width);
        if l <= 0. {
            return;
        }
        let Some(r) = self.active() else { return };
        let fraction = f64::from(f32::from(pos.x - b.origin.x) / l).clamp(0., 1.);
        let next = Some((r.ms as f64 * fraction).round() as u64);
        if next != self.pointer {
            self.pointer = next;
            cx.notify()
        }
    }

    fn seek(&mut self, key: &str) -> bool {
        let Some(slices) = self
            .active()
            .and_then(|r| r.timeline.as_deref())
            .filter(|s| !s.is_empty())
        else {
            return false;
        };
        let next = slices.partition_point(|s| s.start <= self.pointer.unwrap_or_default());
        let i = match key {
            "left" => next.saturating_sub(2),
            "right" => {
                if self.pointer.is_none() {
                    0
                } else {
                    next.min(slices.len() - 1)
                }
            }
            "home" => 0,
            "end" => slices.len() - 1,
            _ => return false,
        };
        self.pointer = Some(slices[i].start);
        true
    }
}

fn lane(r: &TimeReport, spans: &[TimeSpan], agents: bool) -> Stateful<Div> {
    let name = if agents { "Sub-agents" } else { "Plan steps" };
    let id = if agents { "agents-lane" } else { "steps-lane" };
    let p = palette();
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(name)
        .relative()
        .w_full()
        .h(ui_px(20.))
        .flex_none()
        .overflow_hidden()
        .children(spans.iter().enumerate().map(|(i, s)| {
            let hint = format!("{} · {}", s.title, format_reply_time(s.ms));
            let tile = row()
                .absolute()
                .left(relative(ratio(s.start, r.ms)))
                .w(relative(ratio(s.ms, r.ms)))
                .min_w(zoom_px(3.))
                .h_full()
                .rounded(radius(4.))
                .border_1()
                .border_color(rgba(token_rgba("border-strong")))
                .bg(rgb(if agents { p.layer } else { p.fill }))
                .overflow_hidden()
                .child(
                    row()
                        .w_full()
                        .min_w_0()
                        .px(zoom_px(5.))
                        .gap(zoom_px(4.))
                        .when(agents, |d| d.child(icon("bot", 11., p.sub)))
                        .child(label(s.title.clone(), 11., p.sub).min_w_0().truncate()),
                );
            ui::tip(("span", i), hint, tile)
        }))
}

impl Reports {
    pub(super) fn timeline(
        &self,
        r: &TimeReport,
        slices: &[TimeSlice],
        d: Display,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        // The timeline can contain many consecutive stretches from one family. Merge
        // only their paint, preserving each original interval for hit testing.
        let mut bands = Vec::<(u64, u64, TimeFamily)>::new();
        for slice in slices {
            let end = slice.start.saturating_add(slice.ms);
            if let Some((_, last, family)) = bands.last_mut()
                && *family == slice.family
                && *last == slice.start
            {
                *last = end;
            } else {
                bands.push((slice.start, end, slice.family));
            }
        }
        let total = r.ms;
        let over = self.time.pointer.and_then(|at| Hover::at(r, at));
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let save = bounds.clone();
        let press = bounds.clone();
        let value = over
            .as_ref()
            .map(Hover::describe)
            .unwrap_or_else(|| makeup_text(&r.families));
        let track = div()
            .id("time-ribbon")
            .role(Role::Slider)
            .aria_label("What the reply waited on, in order")
            .aria_value(value)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(r.ms as f64)
            .aria_numeric_value(self.time.pointer.unwrap_or(0) as f64)
            .tab_index(0)
            .relative()
            .h(zoom_px(30.))
            .w_full()
            .rounded(radius(6.))
            .overflow_hidden()
            .bg(rgba(token_rgba("meter-track")))
            .child(
                canvas(
                    move |b, _, _| save.set(b),
                    move |b, _, w, _| {
                        for (i, &(from, to, family)) in bands.iter().enumerate() {
                            let x = b.size.width * ratio(from, total);
                            let width = b.size.width * ratio(to, total) - x;
                            let left = if i == 0 { radius(6.) } else { px(0.) };
                            let right = if i + 1 == bands.len() {
                                radius(6.)
                            } else {
                                px(0.)
                            };
                            let corners = Corners {
                                top_left: left,
                                bottom_left: left,
                                top_right: right,
                                bottom_right: right,
                            };
                            let region = Bounds::new(
                                b.origin + point(x, px(0.)),
                                size(width, b.size.height),
                            );
                            w.paint_quad(fill(region, rgb(color(family))).corner_radii(corners));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(self.at("timeline"))
            .children(over.as_ref().map(|h| {
                div()
                    .absolute()
                    .left(relative(ratio(h.at, r.ms)))
                    .ml(-zoom_px(1.))
                    .w(zoom_px(2.))
                    .h_full()
                    .bg(rgb(p.txt))
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    s.time.point(press.get(), e.position, cx)
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                s.time.point(bounds.get(), e.position, cx)
            }))
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                if s.time.hide() {
                    cx.notify()
                }
            }))
            .on_hover(cx.listener(|s, over: &bool, w, cx| {
                if !over
                    && !w.last_input_was_keyboard()
                    && !w.last_input_was_touch()
                    && s.time.hide()
                {
                    cx.notify()
                }
            }))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.time.seek(e.keystroke.key.as_str()) {
                    cx.stop_propagation();
                    w.prevent_default();
                    cx.notify();
                }
            }));
        let mut lines = col().gap(zoom_px(6.)).w_full().child(track);
        for (rows, agent) in [(&r.step_spans, false), (&r.agent_spans, true)] {
            if let Some(spans) = rows.as_ref().filter(|spans| !spans.is_empty()) {
                lines = lines.child(lane(r, spans, agent))
            }
        }
        let axis = div()
            .relative()
            .w_full()
            .h(ui_px(16.))
            .border_t_1()
            .border_color(rgba(token_rgba("border")))
            .children(time_ticks(r.ms, 6).into_iter().map(|at| {
                label(time_mark(at), 10., p.muted)
                    .absolute()
                    .left(relative(ratio(at, r.ms)))
                    .whitespace_nowrap()
                    .line_height(ui_px(13.))
                    .pl(zoom_px(4.))
                    .pt(zoom_px(3.))
                    .border_l_1()
                    .border_color(rgba(token_rgba("border-strong")))
            }));
        let mut legend = row()
            .w_full()
            .min_h(ui_px(20.))
            .flex_wrap()
            .gap_x(zoom_px(8.))
            .gap_y(zoom_px(4.));
        legend = if let Some(h) = over {
            legend
                .child(dot(h.slice.family))
                .child(title(time_mark(h.at), 11., p.txt))
                .child(label(h.slice.kind.name(), 11., p.sub))
                .child(ui::small(format!("for {}", format_reply_time(h.slice.ms))))
                .children(h.step.map(|step| ui::small(format!("· {step}"))))
        } else {
            legend.children(r.families.iter().map(|f| {
                row()
                    .gap(zoom_px(5.))
                    .mr(zoom_px(6.))
                    .child(dot(f.family))
                    .child(ui::small(f.name.clone()))
            }))
        };
        d.card("Timeline", "chart-no-axes-gantt")
            .child(lines.child(axis).child(legend))
    }
}
