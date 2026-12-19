//! Keep the list's native hit testing, selection, drag scrollbar and touchpad input.
//! Only line-based wheel input needs an easing curve.
use super::*;

mod bar;
mod place;
mod reader;
mod seen;
pub(crate) use bar::Bar;
pub(crate) use reader::Reader;
pub(crate) use seen::SeenEnd;

#[derive(Default)]
pub(super) struct Glide {
    left: f32,
    last: Option<Instant>,
}
impl Glide {
    pub(super) fn cancel(&mut self) {
        *self = Self::default();
    }

    fn push(&mut self, distance: f32, position: f32, limit: f32, now: Instant) {
        if self.left.signum() != distance.signum() {
            self.cancel();
        }
        self.left = (self.left + distance).clamp(-position, limit - position);
        self.last.get_or_insert(now);
    }

    fn step(&mut self, now: Instant) -> f32 {
        let Some(previous) = self.last.replace(now) else {
            self.cancel();
            return 0.;
        };
        let old = self.left;
        self.left *= (-now.saturating_duration_since(previous).as_secs_f32() / 0.046).exp();
        if self.left.abs() < 0.35 {
            self.cancel();
        }
        old - self.left
    }
}
pub(super) fn limits(list: &ListState) -> (f32, f32) {
    let max = f32::from(list.max_offset_for_scrollbar().y).max(0.);
    let pos = -f32::from(list.scroll_px_offset_for_scrollbar().y);
    (pos.clamp(0., max), max)
}
#[derive(Default)]
pub(super) struct PaneScroll {
    pub handle: ScrollHandle,
    wheel: Glide,
}
impl PaneScroll {
    pub fn cancel(&mut self) {
        self.wheel.cancel();
    }
    fn advance(&mut self, w: &Window) {
        if self.wheel.last.is_none() {
            return;
        }
        let delta = self.wheel.step(Instant::now());
        let mut offset = self.handle.offset();
        offset.y = (offset.y - px(delta)).clamp(-self.handle.max_offset().y, px(0.));
        self.handle.set_offset(offset);
        if self.wheel.last.is_some() {
            w.request_animation_frame();
        }
    }
}
impl Studio {
    // The chat sidebar, workflow sidebar and source viewer each keep their own
    // scroll position. Use their measured bounds instead of fixed coordinates.
    pub fn pane_wheel(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let panes = [
            !self.collapsed && !self.workflow,
            !self.collapsed && self.workflow,
            !self.workflow && self.chat().page.is_some() && self.chat().source,
        ];
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                w.on_mouse_event(move |e: &ScrollEvent, p, _, app| {
                    if p != DispatchPhase::Bubble || e.modifiers.control || e.modifiers.shift {
                        return;
                    }
                    let _ = view.update(app, |s, cx| {
                        if s.menu.is_some() {
                            return;
                        }
                        for (i, area) in s.panes.iter_mut().enumerate() {
                            if !panes[i] || !area.handle.bounds().contains(&e.position) {
                                continue;
                            }
                            if !s.motion || matches!(e.delta, ScrollDelta::Pixels(_)) {
                                area.cancel();
                                return;
                            }
                            let delta = f32::from(e.delta.pixel_delta(px(21.)).y);
                            let limit = f32::from(area.handle.max_offset().y);
                            if limit <= 0. || delta == 0. {
                                return;
                            }
                            let position = (-f32::from(area.handle.offset().y)).clamp(0., limit);
                            area.wheel.push(-delta, position, limit, Instant::now());
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }
    pub fn stop_scroll(&mut self) {
        self.glide.cancel();
        for area in &mut self.panes {
            area.cancel();
        }
    }
    pub fn advance_panes(&mut self, w: &Window) {
        for area in &mut self.panes {
            area.advance(w);
        }
    }

    pub(super) fn advance_scroll(&mut self, w: &mut Window) {
        if self.glide.last.is_none() {
            return;
        }
        if self.menu.is_some() || self.workflow || self.chat().scroll.is_scrollbar_dragging() {
            self.glide.cancel();
            return;
        }
        let (pos, max) = limits(&self.chat().scroll);
        let delta = self.glide.step(Instant::now());
        if delta != 0. && max > 0. {
            if self.workspace.is_some() {
                self.chat().reader.continues(delta > 0.);
            }
            self.chat()
                .scroll
                .set_offset_from_scrollbar(point(px(0.), px(-(pos + delta))));
        }
        if self.glide.last.is_some() {
            w.request_animation_frame();
        }
    }

    /// Embedded comparison, 3D and media surfaces return unconsumed motion
    /// in logical pixels. A touch gesture has its own cadence, like a trackpad.
    pub(crate) fn scroll_feed_pixels(
        &mut self,
        pixels: f32,
        wheel: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (top, max) = limits(&self.chat().scroll);
        if max <= 0. || !pixels.is_finite() || pixels == 0. {
            return;
        }
        self.chat().reader.interrupt();
        self.chat().reader.intent(pixels > 0., max);
        if wheel && self.motion {
            self.glide.push(pixels, top, max, Instant::now());
            w.request_animation_frame();
        } else {
            self.glide.cancel();
            self.chat()
                .scroll
                .set_offset_from_scrollbar(point(px(0.), px(-(top + pixels).clamp(0., max))));
        }
        cx.notify();
    }

    pub(crate) fn scroll_feed_key(&mut self, name: &str, shift: bool) -> bool {
        let chat = self.chat();
        let (top, max) = limits(&chat.scroll);
        let page = (f32::from(chat.scroll.viewport_bounds().size.height) * 0.9).max(1.);
        let step = f32::from(zoom_px(40.));
        let target = match name {
            "up" if !shift => top - step,
            "down" if !shift => top + step,
            "pageup" if !shift => top - page,
            "pagedown" if !shift => top + page,
            "space" => {
                if shift {
                    top - page
                } else {
                    top + page
                }
            }
            "home" if !shift => 0.,
            "end" if !shift => {
                chat.reader.latest();
                self.glide.cancel();
                return true;
            }
            _ => return false,
        };
        if max > 0. && (target > top || top > 0.) {
            chat.reader.intent(target >= top, max);
            chat.scroll
                .set_offset_from_scrollbar(point(px(0.), px(-target.clamp(0., max))));
        }
        self.glide.cancel();
        true
    }

    // Register before the transcript. Its child scroll regions get first
    // refusal on the bubble path, e.g. when reading inside a long result.
    pub(crate) fn reading_input(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let list = self.chat().scroll.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let press = view.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, app| {
                    if phase == DispatchPhase::Capture && bounds.contains(&event.position) {
                        let _ = press.update(app, |s, _| {
                            s.glide.cancel();
                            s.chat().reader.interrupt();
                        });
                    }
                });
                let mut before = None;
                window.on_mouse_event(move |event: &ScrollEvent, phase, w, app| {
                    if !bounds.contains(&event.position) || event.modifiers.shift {
                        return;
                    }
                    let dy = f32::from(event.delta.pixel_delta(px(21.)).y);
                    if dy == 0. {
                        return;
                    }
                    if phase == DispatchPhase::Capture {
                        if event.modifiers.control {
                            let _ = view.update(app, |s, cx| {
                                s.act(
                                    Act::Resize(if dy > 0. { 1 } else { -1 }),
                                    event.position,
                                    w,
                                    cx,
                                );
                                cx.stop_propagation();
                            });
                        } else {
                            before = Some((list.logical_scroll_top(), limits(&list)));
                        }
                        return;
                    }
                    let Some((at, (position, max))) = before.take() else {
                        return;
                    };
                    let _ = view.update(app, |s, cx| {
                        s.chat().reader.interrupt();
                        if max <= 0. {
                            s.glide.cancel();
                            return;
                        }
                        s.chat().reader.intent(dy < 0., max);
                        if !s.motion || matches!(event.delta, ScrollDelta::Pixels(_)) {
                            s.glide.cancel();
                        } else {
                            // Only the line-wheel path needs easing. The list
                            // has applied this notch synchronously. Restore the
                            // captured anchor, then animate the same distance.
                            list.scroll_to(at);
                            s.glide.push(-dy, position, max, Instant::now());
                        }
                        cx.notify();
                        cx.stop_propagation();
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn scroll_input(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let list = self.chat().scroll.clone();
        let active = self.menu.is_none() && !self.drawer;
        let inspect = std::env::var_os("STUDIO_QA_SCROLL").is_some();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                // The isolated UI test reads the actual offsets from the hidden
                // window's caption. No transcript, timestamps, or files are logged.
                if inspect {
                    let (y, limit) = limits(&list);
                    window.set_window_title(&format!(
                        "offset={y:.1} max={limit:.1} items={} tail={} scale={} width={} height={}",
                        list.item_count(),
                        list.is_following_tail(),
                        window.scale_factor(),
                        f32::from(window.viewport_size().width),
                        f32::from(window.viewport_size().height)
                    ));
                }
                if !active {
                    return;
                }
                // Registered after the list so bubble dispatch reaches this first.
                window.on_mouse_event(move |event: &ScrollEvent, phase, w, app| {
                    if phase != DispatchPhase::Bubble || !bounds.contains(&event.position) {
                        return;
                    }
                    let _ = view.update(app, |s, cx| {
                        if s.menu.is_some() || s.workflow || event.modifiers.shift {
                            return;
                        }
                        let dy = f32::from(event.delta.pixel_delta(px(21.)).y);
                        if dy == 0. {
                            return;
                        }
                        if event.modifiers.control {
                            s.act(
                                Act::Resize(if dy > 0. { 1 } else { -1 }),
                                event.position,
                                w,
                                cx,
                            );
                            cx.stop_propagation();
                            return;
                        }
                        if !s.motion || matches!(event.delta, ScrollDelta::Pixels(_)) {
                            s.glide.cancel();
                            return;
                        }
                        cx.stop_propagation();
                        let (pos, max) = limits(&s.chat().scroll);
                        if max <= 0. {
                            return;
                        }
                        if dy > 0. {
                            s.chat().scroll.pause_following_tail();
                        }
                        s.glide.push(-dy, pos, max, Instant::now());
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
#[cfg(test)]
mod tests {
    use super::{Duration, Glide, Instant};
    #[test]
    fn wheel_preserves_total_distance_and_reverses_immediately() {
        let start = Instant::now();
        let mut g = Glide::default();
        g.push(-180., 500., 1000., start);
        let d = g.step(start + Duration::from_millis(12));
        assert!(d < 0. && d > -180.);
        g.push(80., 500. + d, 1000., start + Duration::from_millis(12));
        let mut sum = 0.;
        for i in 2..100 {
            let n = g.step(start + Duration::from_millis(i * 12));
            assert!(n >= 0.);
            sum += n;
        }
        assert!((sum - 80.).abs() < 0.01);
        assert!(g.last.is_none());
    }
    #[test]
    fn repeated_notches_are_bounded_by_the_ends() {
        let t = Instant::now();
        let mut g = Glide::default();
        for _ in 0..10 {
            g.push(64., 100., 270., t);
        }
        assert_eq!(g.left, 170.);
        g.push(-400., 100., 270., t);
        assert_eq!(g.left, -100.);
    }
}
