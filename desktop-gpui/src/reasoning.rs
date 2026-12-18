use super::*;
use std::{cell::Cell, rc::Rc};

pub(super) fn levels(model: usize) -> &'static [&'static str] {
    match model {
        0 => &[
            "Default",
            "Low",
            "Medium",
            "High",
            "Extra high",
            "Persistent",
        ],
        1 => &["Default", "Low", "Medium", "High", "Max"],
        _ => &["Default", "Low", "Medium", "High"],
    }
}
fn step(key: &str, current: usize, model: usize) -> Option<usize> {
    let last = levels(model).len() - 1;
    Some(match key {
        "left" | "down" => current.saturating_sub(1),
        "right" | "up" => (current + 1).min(last),
        "home" => 0,
        "end" => last - usize::from(model == 0),
        _ => return None,
    })
}

#[derive(Default)]
pub(super) struct Slider {
    pub anchor: Rc<Cell<Bounds<Pixels>>>,
    press: Option<f32>,
    dragging: Option<f32>,
    animation: Option<(f32, Instant)>,
    wait: Option<Instant>,
}
impl Slider {
    pub fn reset(&mut self) {
        self.dragging = None;
        self.press = None;
        self.animation = None;
        self.wait = None;
    }
    fn sample(&self, index: usize, motion: bool) -> f32 {
        if let Some(x) = self.dragging {
            return x;
        }
        if let Some((from, start)) = self.animation.filter(|_| motion) {
            let t = (start.elapsed().as_secs_f32() / 0.175).min(1.);
            return index as f32 + (from - index as f32) * (1. - t).powi(3);
        }
        index as f32
    }
}
const PADDING: f32 = 40.;
fn track_index(x: f32, start: f32, gap: f32, count: usize) -> f32 {
    ((x - start) / gap).clamp(0., (count - 1) as f32)
}
impl Studio {
    pub(super) fn slider_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.menu.as_ref().is_some_and(|m| m.which == Popup::Effort) {
            return false;
        }
        if let Some(n) = step(key, self.chat().effort, self.chat().model) {
            self.slider.press = None;
            self.slider.dragging = None;
            self.slider.wait = None;
            self.choose_level(n, cx);
        } else if matches!(key, "enter" | "escape" | "tab") {
            self.act(Act::Dismiss, point(px(0.), px(0.)), w, cx);
        } else {
            return false;
        }
        true
    }
    fn choose_level(&mut self, index: usize, cx: &mut Context<Self>) {
        let old = self.chat().effort;
        if index != old {
            let from = self.slider.sample(old, self.motion);
            self.slider.animation = Some((from, Instant::now()));
            self.current().effort = index;
            cx.notify();
        }
    }
    pub(super) fn finish_level_drag(&mut self, cx: &mut Context<Self>) {
        self.slider.wait = None;
        self.slider.press = None;
        if let Some(from) = self.slider.dragging.take() {
            self.slider.animation = Some((from, Instant::now()));
            cx.notify();
        }
    }
    pub(super) fn drag_level(&mut self, x: f32, start: f32, gap: f32, cx: &mut Context<Self>) {
        let Some(pressed) = self.slider.press else {
            return;
        };
        if (x - pressed).abs() < 3. && self.slider.dragging.is_none() {
            return;
        }
        let model = self.chat().model;
        let count = levels(model).len();
        let pos = track_index(x, start, gap, count);
        self.slider.dragging = Some(pos);
        let idx = pos.round() as usize;
        if model == 0 && idx == count - 1 && self.chat().effort != idx {
            // Avoid selecting Persistent by overshooting the normal levels.
            self.choose_level(idx - 1, cx);
            if self.slider.wait.is_none() {
                let token = Instant::now();
                self.slider.wait = Some(token);
                cx.spawn(async move |view, app| {
                    app.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                    let _ = view.update(app, |s, cx| {
                        if s.slider.wait == Some(token)
                            && s.menu.as_ref().is_some_and(|m| m.which == Popup::Effort)
                        {
                            s.choose_level(idx, cx);
                        }
                    });
                })
                .detach();
            }
        } else {
            self.slider.wait = None;
            self.choose_level(idx, cx);
        }
        cx.notify();
    }
    pub(super) fn reasoning(&self, width: f32, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let labels = levels(self.chat().model);
        let chosen = self.chat().effort;
        let last = labels.len() - 1;
        let anchor = self.slider.anchor.get();
        let panel = (PADDING * 2. + last as f32 * 69.).min((width - 16.).max(1.));
        let left = (f32::from(anchor.right()) - panel).clamp(8., (width - panel - 8.).max(8.));
        let y = (f32::from(anchor.top()) - 85.).max(8.);
        let start = left + PADDING;
        let gap = (panel - PADDING * 2.) / last as f32;
        let x = self.slider.sample(chosen, self.motion);
        if self.slider.dragging.is_none() && (chosen as f32 - x).abs() > 0.0001 {
            w.request_animation_frame();
        }
        let fill = x * gap;
        let mut slider = div()
            .id("effort-track")
            .relative()
            .w(px(panel))
            .h(zoom_px(78.))
            .rounded(radius(13.))
            .border_1()
            .border_color(rgb(palette().strong))
            .bg(rgb(palette().overlay))
            .shadow_lg()
            .occlude()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    let x = f32::from(e.position.x);
                    s.slider.press = Some(x);
                    s.choose_level(track_index(x, start, gap, last + 1).round() as usize, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(PADDING - 1.))
                    .top(px(24.))
                    .w(px(gap * last as f32))
                    .h(zoom_px(4.))
                    .bg(rgb(palette().strong))
                    .rounded_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(PADDING - 1.))
                    .top(px(24.))
                    .w(px(fill))
                    .h(zoom_px(4.))
                    .bg(rgb(self.accent))
                    .rounded_full(),
            );
        for (i, &name) in labels.iter().enumerate() {
            let at = PADDING - 1. + i as f32 * gap;
            let active = i == chosen;
            slider = slider
                .child(
                    div()
                        .absolute()
                        .left(px(at - 4.))
                        .top(px(22.))
                        .size(zoom_px(8.))
                        .rounded_full()
                        .bg(rgb(if i as f32 <= x {
                            self.accent
                        } else {
                            palette().dim
                        })),
                )
                .child(
                    if gap < 60. && name == "Persistent" {
                        center().h(zoom_px(17.)).child(icon(
                            "infinity",
                            16.,
                            if active {
                                palette().txt
                            } else {
                                palette().muted
                            },
                        ))
                    } else {
                        label(
                            if gap < 60. && name == "Extra high" {
                                "XHigh"
                            } else {
                                name
                            },
                            if gap < 52. { 10. } else { 11.5 },
                            if active {
                                palette().txt
                            } else {
                                palette().muted
                            },
                        )
                    }
                    .absolute()
                    .left(px(at - 36.))
                    .top(px(44.))
                    .w(px(72.))
                    .text_center()
                    .when(active, |d| d.font_weight(FontWeight::SEMIBOLD)),
                );
        }
        slider = slider.child(
            center()
                .absolute()
                .left(px(PADDING - 11. + fill))
                .top(px(16.))
                .size(control_px(20.))
                .rounded_full()
                .bg(rgb(self.accent))
                .border_2()
                .border_color(rgb(palette().overlay))
                .shadow_md(),
        );
        let control = cx.weak_entity();
        let release = control.clone();
        div()
            .absolute()
            .inset_0()
            .child(self.shade(cx))
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(y))
                    .w(px(panel))
                    .child(appear(slider, "show-effort", self.motion)),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, app| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            let _ = control.update(app, |s, cx| {
                                if e.pressed_button == Some(MouseButton::Left) {
                                    s.drag_level(f32::from(e.position.x), start, gap, cx);
                                } else {
                                    s.finish_level_drag(cx);
                                }
                            });
                        });
                        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, app| {
                            if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                                let _ = release.update(app, |s, cx| s.finish_level_drag(cx));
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
    use super::{step, track_index};
    #[test]
    fn persistent_requires_a_deliberate_step() {
        assert_eq!(step("end", 2, 0), Some(4));
        assert_eq!(step("right", 4, 0), Some(5));
        assert_eq!(step("right", 4, 1), Some(4));
        assert_eq!(step("left", 0, 1), Some(0));
        assert_eq!(step("home", 3, 2), Some(0));
    }
    #[test]
    fn drag_along_track() {
        assert_eq!(track_index(0., 80., 40., 6), 0.);
        assert_eq!(track_index(170., 80., 40., 6), 2.25);
        assert_eq!(track_index(390., 80., 40., 6), 5.);
    }
}
