//! The model's normal reasoning scale and the distinct, deliberate stop
//! beyond it. A drag follows the pointer between choices and overshooting
//! does not turn on Persistent.
use super::*;
use domain::replies::reasoning_name;
use std::{cell::Cell, rc::Rc};

const ORDER: [&str; 8] = [
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];
fn scale(supported: &[String], current: &str, persistent: bool) -> Vec<&'static str> {
    std::iter::once("")
        .chain(
            ORDER
                .into_iter()
                .filter(|&level| level == current || supported.iter().any(|s| s == level)),
        )
        .chain(persistent.then_some("persistent"))
        .collect()
}
fn step(levels: &[&str], index: usize, key: &str) -> Option<usize> {
    let end = levels.len().saturating_sub(1);
    let top = end.saturating_sub(usize::from(levels.last() == Some(&"persistent")));
    Some(match key {
        "home" => 0,
        "end" if index < top => top,
        "end" => end,
        "left" | "down" => index.saturating_sub(1),
        "right" | "up" => (index + 1).min(end),
        "pageup" => (index + 1).min(top.max(index)),
        "pagedown" => index.saturating_sub(1),
        _ => return None,
    })
}
impl Workspace {
    pub(super) fn reasoning_stops(&self, cx: &App) -> Vec<&'static str> {
        scale(
            &self.effort_list(),
            &self.settings().reasoning,
            self.offers_persistence(cx),
        )
    }
    pub(super) fn reasoning_choice(&self, cx: &App) -> &str {
        if self.settings().flag("persistent") && self.offers_persistence(cx) {
            "persistent"
        } else {
            &self.settings().reasoning
        }
    }
}
#[derive(Clone, Default)]
struct Layout {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    start: f32,
    gap: f32,
    track: f32,
    text: f32,
    caption: f32,
    line: f32,
    rows: usize,
    size: Vec<f32>,
    centers: Vec<f32>,
}
fn place(width: f32, pad: f32, gap: f32, labels: &[f32], space: f32) -> (Vec<f32>, usize) {
    let centers = labels
        .iter()
        .enumerate()
        .map(|(i, &size)| {
            let radius = (size * 0.5 + space).min(width * 0.5);
            (pad + i as f32 * gap).clamp(radius, width - radius)
        })
        .collect::<Vec<_>>();
    let mut rows = 1;
    while rows < labels.len()
        && (rows..labels.len())
            .any(|i| centers[i] - centers[i - rows] < (labels[i] + labels[i - rows]) * 0.5 + space)
    {
        rows += 1;
    }
    (centers, rows)
}
impl Layout {
    fn new(anchor: Bounds<Pixels>, levels: &[&str], w: &Window) -> Self {
        let viewport = w.fully_visible_bounds().size;
        let z = zoom();
        let ui = f32::from(ui_px(1.));
        let last = levels.len().saturating_sub(1) as f32;
        let width = (288. * z)
            .max(74. * z + last * 48. * ui)
            .min((f32::from(viewport.width) - 16. * z).max(1.));
        let pad = (37. * z).min(width / 3.);
        let gap = (width - 2. * pad) / last.max(1.);
        let left = (f32::from(anchor.right()) - width).clamp(
            8. * z,
            (f32::from(viewport.width) - width - 8. * z).max(8. * z),
        );
        let small = f32::from(viewport.width) <= 650. * z;
        let text = if small { 12. } else { 11. };
        let size = levels
            .iter()
            .map(|level| toolbar::measure(&reasoning_name(level), text, w) + 4. * ui)
            .collect::<Vec<_>>();
        let (centers, rows) = place(width, pad, gap, &size, 3. * ui);
        let line = (if small { 20. } else { 18. }) * ui;
        let track_area = if small { 40. * z } else { 28. * z };
        let track = 24. * z + 16. * ui + track_area * 0.5;
        let caption = track + track_area * 0.5 + 2. * z;
        let height = caption + line * rows as f32 + 17. * z;
        let top = (f32::from(anchor.top()) - height - 6. * z)
            .max(6. * z)
            .min((f32::from(viewport.height) - height - 6. * z).max(6. * z));
        Self {
            left,
            top,
            width,
            height,
            start: pad,
            gap,
            track,
            text,
            caption,
            line,
            rows,
            size,
            centers,
        }
    }
    fn position(&self, x: f32) -> f32 {
        ((x - self.left - self.start) / self.gap.max(0.1))
            .clamp(0., self.size.len().saturating_sub(1) as f32)
    }
}
#[derive(Default)]
pub(super) struct Slider {
    pub trigger: Option<FocusHandle>,
    pub anchor: Rc<Cell<Bounds<Pixels>>>,
    focus: Option<FocusHandle>,
    blur: Option<Subscription>,
    pressing: Option<f32>,
    dragging: Option<f32>,
    near: Option<String>,
    layout: Layout,
    from: Option<(Instant, f32)>,
}
impl Slider {
    fn release(&mut self) {
        self.pressing = None;
        self.near = None;
        if let Some(start) = self.dragging.take() {
            self.from = Some((Instant::now(), start));
        }
    }
    fn sample(&self, index: usize, motion: bool) -> f32 {
        if let Some(x) = self.dragging {
            return x;
        }
        let to = index as f32;
        if motion && let Some((began, from)) = self.from {
            let t = (began.elapsed().as_secs_f32() / 0.15).min(1.);
            return to + (from - to) * (1. - t).powi(3);
        }
        to
    }
}
impl Studio {
    pub(super) fn setup_levels(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().writing.slider.trigger.is_none() {
            let focus = cx.focus_handle();
            let blur = cx.on_blur(&focus, w, |s, _, cx| {
                if s.ws().panel == Some(Panel::Effort) {
                    let ws = s.ws_mut();
                    ws.panel = None;
                    ws.writing.slider.release();
                    cx.notify();
                }
            });
            let slider = &mut self.ws_mut().writing.slider;
            slider.trigger = Some(cx.focus_handle());
            slider.focus = Some(focus);
            slider.blur = Some(blur);
        }
        if self.ws().panel == Some(Panel::Effort) {
            let ws = self.ws();
            let levels = ws.reasoning_stops(cx);
            let anchor = ws.writing.slider.anchor.get();
            self.ws_mut().writing.slider.layout = Layout::new(anchor, &levels, w);
        }
    }
    pub(in crate::workspace) fn open_reasoning(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.setup_levels(w, cx);
        self.ws_mut().resting = false;
        let slider = &mut self.ws_mut().writing.slider;
        slider.release();
        slider.from = None;
        if let Some(focus) = &slider.focus {
            focus.focus(w, cx);
        }
        cx.notify();
    }
    pub(in crate::workspace) fn close_reasoning(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.panel = None;
        let slider = &mut ws.writing.slider;
        slider.release();
        if let Some(focus) = &slider.trigger {
            focus.focus(w, cx);
        }
        cx.notify();
    }
    pub(super) fn reasoning_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if k.modifiers.control {
            return false;
        }
        let ws = self.ws();
        let levels = ws.reasoning_stops(cx);
        let index = levels
            .iter()
            .position(|&id| id == ws.reasoning_choice(cx))
            .unwrap_or(0);
        if let Some(at) = step(&levels, index, &k.key) {
            self.select_effort(at, w, cx);
        } else if matches!(k.key.as_str(), "escape" | "enter") {
            self.close_reasoning(w, cx);
        } else {
            return false;
        }
        w.prevent_default();
        cx.stop_propagation();
        true
    }
    fn select_effort(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if ws.panel != Some(Panel::Effort) {
            return;
        }
        let levels = ws.reasoning_stops(cx);
        let Some(&value) = levels.get(index) else {
            return;
        };
        let old = ws.reasoning_choice(cx);
        if value == old {
            return;
        }
        let previous = levels.iter().position(|&id| id == old).unwrap_or(0);
        let mut next = ws.settings().clone();
        if value == "persistent" {
            next.extra.insert("persistent".into(), Value::Bool(true));
        } else {
            if next.extra.contains_key("persistent") {
                next.extra.insert("persistent".into(), Value::Bool(false));
            }
            next.reasoning = value.to_string();
        }
        let from = ws.writing.slider.sample(previous, self.motion);
        self.ws_mut().writing.slider.from = Some((Instant::now(), from));
        self.update_settings(next, false, w, cx);
        cx.notify();
    }
    fn move_effort(&mut self, x: f32, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let levels = ws.reasoning_stops(cx);
        let slider = &ws.writing.slider;
        let Some(start) = slider.pressing else {
            return;
        };
        if slider.dragging.is_none() && (x - start).abs() < 3. * zoom() {
            return;
        }
        let pos = slider.layout.position(x);
        let at = pos.round() as usize;
        let wait = levels.get(at) == Some(&"persistent") && ws.reasoning_choice(cx) != "persistent";
        let slider = &mut self.ws_mut().writing.slider;
        slider.dragging = Some(pos);
        if !wait {
            slider.near = None;
        } else if slider.near.is_none() {
            let id = new_id();
            slider.near = Some(id.clone());
            cx.spawn_in(w, async move |weak, app| {
                app.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let _ = weak.update_in(app, |s, w, cx| {
                    if s.ws().panel == Some(Panel::Effort)
                        && s.ws().writing.slider.near.as_ref() == Some(&id)
                        && s.ws().reasoning_stops(cx).get(at) == Some(&"persistent")
                    {
                        s.ws_mut().writing.slider.near = None;
                        s.select_effort(at, w, cx);
                    }
                });
            })
            .detach();
        }
        self.select_effort(if wait { at.saturating_sub(1) } else { at }, w, cx);
        cx.notify();
    }
    pub(in crate::workspace) fn reasoning_popover(&self, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let slider = &ws.writing.slider;
        let loc = &slider.layout;
        let p = palette();
        let z = zoom();
        let levels = ws.reasoning_stops(cx);
        let chosen = levels
            .iter()
            .position(|&level| level == ws.reasoning_choice(cx))
            .unwrap_or(0);
        let count = levels.len().saturating_sub(1);
        let thumb = slider.sample(chosen, self.motion);
        let animate = slider.dragging.is_none() && (thumb - chosen as f32).abs() > 0.0001;
        let filled = thumb.min(count as f32) * loc.gap;
        let track = loc.track;
        let reached = token("accent-strong");
        let mut body = div()
            .id("reasoning-scale")
            .relative()
            .occlude()
            .cursor_pointer()
            // Rapid close/reopen can also run setup outside paint. GPUI's
            // animation request needs a current view, only present in paint.
            .when(animate, |d| {
                d.child(canvas(|_, _, _| (), |_, _, w, _| w.request_animation_frame()).absolute())
            })
            .role(Role::Slider)
            .tab_index(0)
            .aria_label("Reasoning")
            .aria_value(reasoning_name(levels[chosen]))
            .aria_numeric_value(chosen as f64)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(count as f64)
            .aria_numeric_value_step(1.)
            .when_some(slider.focus.as_ref(), |d, f| d.track_focus(f))
            .w(px(loc.width))
            .h(px(loc.height))
            .rounded(radius(12.))
            .shadow_lg()
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .bg(rgb(p.overlay))
            .child(
                label("Choose reasoning", 11., p.muted)
                    .absolute()
                    .left(zoom_px(14.))
                    .top(zoom_px(11.))
                    .line_height(ui_px(16.)),
            )
            .when_some(ws.inspect.as_ref(), |d, probe| {
                d.child(probe.bounds("effort-track".into()))
            })
            .on_mouse_down_out(cx.listener(|s, event: &MouseDownEvent, _, cx| {
                if !s.ws().writing.slider.anchor.get().contains(&event.position) {
                    let ws = s.ws_mut();
                    ws.panel = None;
                    ws.writing.slider.release();
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    let x = f32::from(e.position.x);
                    let slider = &mut s.ws_mut().writing.slider;
                    if f32::from(e.position.y)
                        < slider.layout.top + slider.layout.track - 20. * zoom()
                    {
                        return;
                    }
                    if let Some(f) = &slider.focus {
                        f.focus(w, cx);
                    }
                    slider.pressing = Some(x);
                    let at = slider.layout.position(x).round() as usize;
                    s.select_effort(at, w, cx);
                    w.prevent_default();
                    cx.stop_propagation();
                }),
            );
        for (length, color) in [(loc.gap * count as f32, p.strong), (filled, reached)] {
            body = body.child(
                div()
                    .absolute()
                    .left(px(loc.start - 1.))
                    .top(px(track - 3. * z - 1.))
                    .w(px(length))
                    .h(zoom_px(6.))
                    .rounded_full()
                    .bg(rgb(color)),
            );
        }
        for (i, &value) in levels.iter().enumerate() {
            let Some(&center) = loc.centers.get(i) else {
                continue;
            };
            let x = loc.start + i as f32 * loc.gap;
            let text = reasoning_name(value);
            let color = if i == chosen {
                p.txt
            } else if slider.near.is_some() && value == "persistent" {
                p.accent
            } else {
                p.muted
            };
            body = body.child(
                div()
                    .absolute()
                    .left(px(x - 5. * z - 1.))
                    .top(px(track - 5. * z - 1.))
                    .size(zoom_px(10.))
                    .rounded_full()
                    .bg(rgb(if i <= chosen { reached } else { p.dim })),
            );
            let name = label(text, loc.text, color)
                .id(("level", i))
                .absolute()
                .left(px(center - loc.size[i] * 0.5 - 1.))
                .top(px(loc.caption + loc.line * (i % loc.rows) as f32 - 1.))
                .w(px(loc.size[i]))
                .h(px(loc.line))
                .text_center()
                .whitespace_nowrap()
                .font_weight(FontWeight::MEDIUM)
                .when_some(ws.inspect.as_ref(), |d, probe| {
                    d.child(probe.bounds(format!("level-{i}").into()))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                        let slider = &mut s.ws_mut().writing.slider;
                        slider.pressing = Some(f32::from(e.position.x));
                        if let Some(f) = &slider.focus {
                            f.focus(w, cx);
                        }
                        s.select_effort(i, w, cx);
                        w.prevent_default();
                        cx.stop_propagation();
                    }),
                );
            body = body.child(name);
        }
        let dragging = slider.dragging.is_some();
        let radius = if dragging { 12. } else { 10. };
        let at = loc.start + filled;
        let disc = |r: f32| {
            div()
                .absolute()
                .left(px(at - r * z - 1.))
                .top(px(track - r * z - 1.))
                .size(zoom_px(r * 2.))
                .rounded_full()
        };
        if dragging {
            body = body.child(disc(radius + 7.).bg(rgba(token_rgba("focus-glow"))));
        }
        body = body
            .child(disc(radius + 3.).bg(rgb(p.overlay)))
            .child(disc(radius).bg(rgb(reached)));
        let view = cx.weak_entity();
        let release = view.clone();
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .left(px(loc.left))
                    .top(px(loc.top))
                    .w(px(loc.width))
                    .child(appear(body, "reasoning-open", self.motion)),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
                            if phase == DispatchPhase::Capture
                                && event.pressed_button == Some(MouseButton::Left)
                            {
                                let _ = view.update(cx, |s, cx| {
                                    s.move_effort(f32::from(event.position.x), w, cx)
                                });
                            }
                        });
                        w.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture && event.button == MouseButton::Left
                            {
                                let _ = release.update(cx, |s, cx| {
                                    s.ws_mut().writing.slider.release();
                                    cx.notify();
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{place, scale, step};
    #[test]
    fn stable_level_order_and_deliberate_end() {
        let levels = scale(
            &[
                "max".into(),
                "medium".into(),
                "turbo".into(),
                "medium".into(),
                "low".into(),
            ],
            "high",
            true,
        );
        assert_eq!(levels, ["", "low", "medium", "high", "max", "persistent"]);
        assert_eq!(step(&levels, 0, "end"), Some(4));
        assert_eq!(step(&levels, 4, "right"), Some(5));
        assert_eq!(step(&levels, 5, "home"), Some(0));
        assert_eq!(scale(&[], "", false), [""]);
    }
    #[test]
    fn narrow_slider_staggers_colliding_names() {
        let widths = [42., 44., 47., 36., 46., 52., 49., 38., 70.];
        let (centers, rows) = place(288., 37., 26.75, &widths, 3.);
        assert!(rows > 1);
        for (i, &x) in centers.iter().enumerate() {
            assert!(x - widths[i] * 0.5 >= 2.);
            assert!(x + widths[i] * 0.5 <= 286.);
            if i >= rows {
                assert!(x - centers[i - rows] >= (widths[i] + widths[i - rows]) * 0.5 + 3.);
            }
        }
    }
}
