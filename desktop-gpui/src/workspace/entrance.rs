//! Fade a chosen page or list once. A row can move to a different slot,
//! finish streaming or change status without restarting an entrance.
use super::*;
use crate::appearance::css_ease as ease;

#[derive(Default)]
pub(super) struct Entrances {
    pub(super) page: Fade<(Page, bool, bool)>,
    pub(super) sidebar: Fade<(bool, bool, bool)>,
    pub(super) dock: Fade<bool>,
    pub(super) welcome: Fade<usize>,
}

pub(super) struct Fade<K> {
    key: Option<K>,
    start: Option<Instant>,
    pub(super) alpha: f32,
}

impl<K> Default for Fade<K> {
    fn default() -> Self {
        Self {
            key: None,
            start: None,
            alpha: 1.,
        }
    }
}

impl<K: Eq> Fade<K> {
    fn update(
        &mut self,
        key: Option<K>,
        enabled: bool,
        duration_ms: f32,
        easing: fn(f32) -> f32,
        clock: impl FnOnce() -> Instant,
    ) {
        if !enabled || key.is_none() {
            self.start = None;
            self.alpha = 1.;
        } else if key != self.key {
            self.start = Some(clock());
            self.alpha = 0.;
        } else if let Some(start) = self.start {
            let t = clock().duration_since(start).as_secs_f32() * 1000. / duration_ms;
            if t >= 1. {
                self.start = None;
                self.alpha = 1.;
            } else {
                self.alpha = easing(t);
            }
        }
        self.key = key;
    }
}

impl Studio {
    pub(super) fn advance_entrances(
        &mut self,
        side: bool,
        dock: bool,
        agents: bool,
        window: &Window,
    ) {
        let ws = self.ws();
        let workflow = ws.workflow_mode();
        let screen = ws.screen_open();
        let list = (workflow, ws.shelf_tab().is_some(), self.history);
        let page = (ws.page, workflow, screen);
        let welcome = (ws.page == Page::Chats
            && !screen
            && (!workflow || ws.fresh.extra.contains_key("workflow"))
            && ws.selected().is_none())
        .then_some(self.session);
        let enabled = self.motion;
        let intro = &mut self.ws_mut().entrances;
        // The first page and sidebar are ready immediately. Keep a sliding
        // drawer at full opacity while its edge follows the finger.
        let change = enabled && intro.page.key.is_some();
        intro
            .page
            .update(Some(page), change, 180., ease, Instant::now);
        let visible = enabled && side && intro.sidebar.key.is_some();
        intro
            .sidebar
            .update(Some(list), visible, 120., ease, Instant::now);
        intro
            .dock
            .update(dock.then_some(agents), enabled, 180., ease, Instant::now);
        intro
            .welcome
            .update(welcome, enabled, 260., rise_curve, Instant::now);
        if intro.page.start.is_some()
            || intro.sidebar.start.is_some()
            || intro.dock.start.is_some()
            || intro.welcome.start.is_some()
        {
            window.request_animation_frame();
        }
    }
}

impl Entrances {
    pub(super) fn report(&self) -> Value {
        json!({"page":self.page.alpha, "sidebar":self.sidebar.alpha,
            "dock":self.dock.alpha,"welcome":self.welcome.alpha})
    }
}

// --ease-out from theme.css. Invert x(t) before sampling y(t).
fn rise_curve(x: f32) -> f32 {
    let mut t = x.clamp(0., 1.);
    for _ in 0..5 {
        let delta = ((0.58 * t - 0.24) * t + 0.66) * t - x;
        t = (t - delta / ((1.74 * t - 0.48) * t + 0.66)).clamp(0., 1.);
    }
    1. - (1. - t).powi(3)
}

pub(super) fn rise(el: Div, progress: f32) -> AnyElement {
    let body = div()
        .w_full()
        .opacity(progress)
        .child(el)
        .into_any_element();
    if progress == 1. {
        return body;
    }
    Offset {
        body,
        y: zoom_px(6. * (1. - progress)),
    }
    .into_any_element()
}

// A translation on an unmeasured welcome leaves the layout slot, editor and
// all siblings untouched. No transformed wrapper remains once settled.
struct Offset {
    body: AnyElement,
    y: Pixels,
}
impl Element for Offset {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.body.request_layout(w, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        w.with_element_offset(point(px(0.), self.y), |w| {
            let _ = self.body.prepaint(w, cx);
        });
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        self.body.paint(w, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{Fade, Instant, ease, rise_curve};
    use std::time::Duration;
    #[test]
    fn a_change_animates_once_and_never_reads_the_clock_after_it_settles() {
        let mut fade = Fade::default();
        let base = Instant::now();
        let tick = |t| base + Duration::from_millis(t);
        fade.update(Some(3), true, 180., ease, || tick(0));
        assert_eq!(fade.alpha, 0.);
        fade.update(Some(3), true, 180., ease, || tick(90));
        assert!((fade.alpha - 0.8024).abs() < 0.001);
        fade.update(Some(3), true, 180., ease, || tick(181));
        assert_eq!(fade.alpha, 1.);
        fade.update(Some(3), true, 180., ease, || panic!("idle"));
        fade.update(Some(4), true, 180., ease, || tick(182));
        assert_eq!(fade.alpha, 0.);
        fade.update(Some(4), false, 180., ease, || panic!("reduced"));
        fade.update(Some(4), true, 180., ease, || panic!("resumed"));
        assert_eq!(fade.alpha, 1.);
        fade.update(None, true, 180., ease, || panic!("hidden"));
        assert!(fade.start.is_none());
    }

    #[test]
    fn welcome_rises_six_pixels_without_overshoot() {
        let y = |i| 6. * (1. - rise_curve(i as f32 / 260.));
        assert_eq!(y(0), 6.);
        assert_eq!(y(260), 0.);
        assert!((0..260).all(|i| y(i) >= y(i + 1)));
        assert!(y(130) < 0.3);
    }
}
