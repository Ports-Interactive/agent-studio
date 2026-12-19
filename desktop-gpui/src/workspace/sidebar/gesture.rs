//! Phone drawer. Offer the touch to inner controls first, then lock a
//! deliberate horizontal pan in capture, before the list or code panel can
//! consume it. Taps, mouse wheels and the ordinary scrolling path stay in GPUI.
use super::{
    swipe::{self, Position, Swipe},
    *,
};
use crate::controls::pan::catches_fling;
use gpui_kit::base::FocusTrapElement as _;

#[cfg(target_family = "wasm")]
#[path = "pointer.rs"]
mod pointer;

struct Release {
    start: Instant,
    from: f32,
    open: bool,
}

pub(super) struct Drawer {
    pub(super) close: FocusHandle,
    toggle: FocusHandle,
    trap: FocusHandle,
    pub(super) short_scroll: ScrollHandle,
    swipe: Option<Swipe>,
    release: Option<Release>,
    painted: f32,
    covered: bool,
    drain: bool,
    #[cfg(target_family = "wasm")]
    pointer: Option<pointer::Pointer>,
}

fn width(w: &Window) -> f32 {
    let width = f32::from(w.fully_visible_bounds().size.width);
    let scale = zoom();
    let gutter = if cfg!(target_family = "wasm") {
        44.
    } else {
        // Keep all native footer controls reachable on a zoomed minimum window.
        (width - 264. * scale).clamp(0., 44. * scale)
    };
    (width - gutter).clamp(0., 320. * scale)
}

impl Drawer {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            close: cx.focus_handle().tab_stop(true),
            toggle: cx.focus_handle().tab_stop(true),
            trap: cx.focus_handle(),
            short_scroll: ScrollHandle::new(),
            swipe: None,
            release: None,
            covered: false,
            painted: 0.,
            drain: false,
            #[cfg(target_family = "wasm")]
            pointer: None,
        }
    }
    fn motion(&self) -> Option<Swipe> {
        self.swipe.filter(|s| s.moving)
    }
    fn sample(&self, _w: &Window) -> Option<Position> {
        #[cfg(target_family = "wasm")]
        {
            // Pointer coordinates are relative to the entire canvas. The
            // interactive edge starts after any safe-area or zoom offset.
            let mut point = self.pointer.as_ref()?.sample()?;
            point.x -= f32::from(_w.fully_visible_bounds().left());
            Some(point)
        }
        #[cfg(not(target_family = "wasm"))]
        {
            None
        }
    }
    fn released(&self) -> bool {
        #[cfg(target_family = "wasm")]
        {
            self.pointer
                .as_ref()
                .is_some_and(pointer::Pointer::released)
        }
        #[cfg(not(target_family = "wasm"))]
        {
            false
        }
    }
    fn settle(&mut self, open: bool, motion: bool) {
        let Some(swipe) = self.swipe.take().filter(|s| s.moving) else {
            return;
        };
        let from = swipe.progress();
        self.release = (motion && from != u8::from(open) as f32).then(|| Release {
            start: Instant::now(),
            from,
            open,
        });
    }
    fn progress(&mut self, open: bool, motion: bool, w: &mut Window) -> f32 {
        if let Some(swipe) = self.motion() {
            return swipe.progress();
        }
        let end = u8::from(open) as f32;
        if let Some(release) = self.release.as_ref().filter(|r| r.open == open && motion) {
            let t = release.start.elapsed().as_secs_f32() / 0.180;
            if t < 1. {
                w.request_animation_frame();
                return release.from + (end - release.from) * swipe::ease(t);
            }
        }
        self.release = None;
        end
    }

    pub(super) fn report(&self, w: &Window) -> Value {
        let phase = if self.motion().is_some() {
            "tracking"
        } else if self.release.is_some() {
            "settling"
        } else {
            "rest"
        };
        let focus = if self.toggle.is_focused(w) {
            "toggle"
        } else if self.close.is_focused(w) {
            "close"
        } else {
            "other"
        };
        json!({"phase":phase,"progress":self.painted,"focus":focus,"compact":Studio::drawer_layout(w)})
    }
}

impl Studio {
    pub(in crate::workspace) fn nav_toggle_focus(&self) -> &FocusHandle {
        &self.ws().nav.drawer.toggle
    }
    pub(in crate::workspace) fn set_drawer(
        &mut self,
        open: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drawer = &mut self.ws_mut().nav.drawer;
        drawer.swipe = None;
        drawer.release = None;
        let focus = if open {
            drawer.close.clone()
        } else {
            drawer.toggle.clone()
        };
        if open {
            drawer.short_scroll.set_offset(Point::default());
        }
        self.drawer = open;
        // The newly visible close button may not be in the last frame's
        // dispatch tree yet. Set its handle before render, just as for an
        // editor gaining focus. A queued callback can miss the first frame
        // on a quick keyboard reopen or steal focus from a later selection.
        focus.focus(w, cx);
    }

    fn allow_swipe(&self, cx: &App) -> bool {
        let ws = self.ws();
        #[cfg(target_family = "wasm")]
        if self.install_open() {
            return false;
        }
        ws.ready
            && ws.error.is_none()
            && !ws.nav.drawer.covered
            && ws.panel.is_none()
            && ws.media.preview.is_none()
            && ws.nav.drag.is_none()
            && self.drag == 0
            && !ws.library_overlay()
            && !ws.agent_open(cx)
            && !ws.time_overlay()
            && !ws.inspecting_context(cx)
            && !ws.repos.view.read(cx).overlay_visible()
            && !ws.revisions.view.read(cx).visible()
            && self.transcript_layer().is_none()
            && !self.capacity_open(cx)
            && !ws
                .workflow_view()
                .filter(|_| ws.workflow_mode())
                .is_some_and(|v| v.read(cx).dialog_visible())
    }

    fn offer_swipe(&mut self, phase: DispatchPhase, w: &Window, cx: &App) {
        if phase == DispatchPhase::Capture {
            let drawer = &mut self.ws_mut().nav.drawer;
            drawer.drain = false;
            drawer.swipe = None;
            return;
        }
        let Some(point) = self.ws().nav.drawer.sample(w) else {
            return;
        };
        if let Some(swipe) = Swipe::begin(self.drawer, width(w), point)
            && self.allow_swipe(cx)
        {
            self.ws_mut().nav.drawer.swipe = Some(swipe);
        }
    }

    fn cancel_swipe(&mut self, cx: &mut Context<Self>) {
        let (open, motion) = (self.drawer, self.motion);
        let drawer = &mut self.ws_mut().nav.drawer;
        let claimed = drawer.motion().is_some();
        drawer.settle(open, motion);
        if claimed {
            drawer.drain = true;
            cx.notify();
        }
    }

    fn pan_swipe(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let end = matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
        let drawer = &mut self.ws_mut().nav.drawer;
        if drawer.drain {
            if e.touch_phase != TouchPhase::Started {
                drawer.drain = !end;
                return true;
            }
            drawer.drain = false;
        }
        let Some(mut swipe) = drawer.swipe else {
            return false;
        };
        let at = drawer.sample(w);
        // We cancel GPUI's fling on a navigation release. System pointer
        // cancellations and additional fingers still roll back the gesture.
        let cancelled = e.touch_phase == TouchPhase::Cancelled && !drawer.released();
        if at.is_none()
            || swipe.open != self.drawer
            || swipe.width != width(w)
            || !Self::drawer_layout(w)
            || !self.allow_swipe(cx)
            || cancelled
        {
            self.cancel_swipe(cx);
            return swipe.moving;
        }
        let Some(at) = at else {
            return false;
        };
        if !end {
            let claim = swipe.travel(at);
            let drawer = &mut self.ws_mut().nav.drawer;
            drawer.swipe = (claim != Some(false)).then_some(swipe);
            if claim == Some(true) {
                #[cfg(target_family = "wasm")]
                if let Some(pointer) = &drawer.pointer {
                    pointer.claim();
                }
                drawer.release = None;
                cx.notify();
                return true;
            }
            return false;
        }

        if !swipe.moving {
            self.ws_mut().nav.drawer.swipe = None;
            return false;
        }
        let open = swipe.settles_open(at.time);
        if open != self.drawer {
            self.set_drawer(open, w, cx);
        }
        let motion = self.motion;
        let drawer = &mut self.ws_mut().nav.drawer;
        drawer.swipe = Some(swipe);
        drawer.settle(open, motion);
        // GPUI can continue a fling after emitting the finger-up. Ignore
        // that tail until its final End or the next distinct touch.
        drawer.drain = true;
        cx.notify();
        true
    }

    pub(in crate::workspace) fn drawer_input(
        &mut self,
        pinned: f32,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let compact = Self::drawer_layout(w);
        let pinned = if cfg!(target_family = "wasm")
            && !compact
            && pinned > 0.
            && touch_controls()
            && !self.ws().workflow_mode()
            && self.ws().shelf_tab().is_none()
        {
            pinned
        } else {
            0.
        };
        let drawer = &mut self.ws_mut().nav.drawer;
        if !compact {
            drawer.covered = false;
            drawer.swipe = None;
            drawer.release = None;
            drawer.painted = 0.;
            drawer.drain = false;
            if pinned <= 0. {
                #[cfg(target_family = "wasm")]
                {
                    drawer.pointer = None;
                }
                return None;
            }
        }
        #[cfg(target_family = "wasm")]
        if drawer.pointer.is_none() {
            drawer.pointer = pointer::Pointer::new(cx);
        }

        let owner = cx.weak_entity();
        Some(
            canvas(
                |_, _, _| (),
                move |_, _, w, _| {
                    // A pinned conversation list scrolls only vertically. A
                    // sideways fling there should never suppress the next
                    // tap (even on the editor, after rotating the device).
                    // Observe unhandled horizontal pans after child controls
                    // without changing their scroll or reorder behavior.
                    #[cfg(target_family = "wasm")]
                    if pinned > 0. {
                        w.on_mouse_event(move |e: &ScrollEvent, p, w, app| {
                            if p == DispatchPhase::Bubble
                                && !w.default_prevented()
                                && e.source == ScrollSource::Touch
                                && f32::from(e.position.x - w.fully_visible_bounds().left())
                                    < pinned
                                && matches!(e.touch_phase, TouchPhase::Started | TouchPhase::Moved)
                                && e.delta.pixel_delta(px(1.)).x != px(0.)
                            {
                                let _ = owner.update(app, |s, cx| {
                                    if s.allow_swipe(cx)
                                        && let Some(pointer) = &s.ws().nav.drawer.pointer
                                    {
                                        pointer.claim();
                                    }
                                });
                            }
                        });
                        return;
                    }
                    let target = owner.clone();
                    w.on_mouse_event(move |e: &TouchDragEvent, p, w, app| {
                        if e.phase == TouchPhase::Started
                            && (p == DispatchPhase::Capture || !w.default_prevented())
                        {
                            let _ = target.update(app, |s, cx| s.offer_swipe(p, w, cx));
                        }
                    });
                    w.on_mouse_event(move |e: &ScrollEvent, p, w, app| {
                        if e.source != ScrollSource::Touch {
                            return;
                        }
                        if catches_fling(e) {
                            let _ = owner.update(app, |s, cx| s.offer_swipe(p, w, cx));
                            return;
                        }
                        if p == DispatchPhase::Capture
                            && owner
                                .update(app, |s, cx| s.pan_swipe(e, w, cx))
                                .unwrap_or(false)
                        {
                            app.stop_propagation();
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    pub(in crate::workspace) fn drawer_layer(
        &mut self,
        covered: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !Self::drawer_layout(w) {
            return None;
        }
        let (open, motion) = (self.drawer, self.motion);
        let drawer = &mut self.ws_mut().nav.drawer;
        drawer.covered = covered;
        if drawer
            .swipe
            .is_some_and(|s| s.width != width(w) || open != s.open)
            || covered
        {
            drawer.swipe = None;
        }
        let amount = drawer.progress(open, motion, w);
        drawer.painted = amount;
        if !open && amount <= 0. && drawer.motion().is_none() {
            return None;
        }
        let trap = drawer.trap.clone();
        let side = width(w);
        let dim = div()
            .id("dismiss-drawer")
            .absolute()
            .inset_0()
            .occlude()
            .role(Role::Button)
            .aria_label("Close conversation menu")
            .bg(rgba(token_rgba("backdrop")))
            .opacity(amount)
            .when_some(self.ws().inspect.as_ref(), |d, p| {
                d.child(p.bounds("drawer-backdrop".into()))
            })
            .on_click(cx.listener(|s, _, w, cx| {
                s.set_drawer(false, w, cx);
                cx.stop_propagation();
                cx.notify();
            }));
        let content = self.navigation(side, w, cx);
        let frame = div()
            .id("phone-nav")
            .absolute()
            .left(px((amount - 1.) * side))
            .top_0()
            .h_full()
            .w(px(side))
            .occlude()
            .bg(rgb(palette().nav))
            .shadow_xl()
            .role(Role::Dialog)
            .aria_label("Conversations")
            .tab_group()
            .when_some(self.ws().inspect.as_ref(), |d, p| {
                d.child(p.bounds("phone-nav".into()))
                    .when(trap.contains_focused(w, cx), |d| {
                        d.child(p.bounds("nav-trapped".into()))
                    })
            })
            .child(content)
            .child(
                div()
                    .absolute()
                    .right_0()
                    .top_0()
                    .bottom_0()
                    .w(px(1.))
                    .bg(rgb(palette().line)),
            );
        let layer = div().absolute().inset_0().child(dim);
        Some(if open && self.allow_swipe(cx) {
            layer.child(frame.focus_trap("phone-nav", &trap))
        } else {
            layer.child(frame)
        })
    }
}
