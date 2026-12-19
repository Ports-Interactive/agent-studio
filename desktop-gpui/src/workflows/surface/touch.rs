//! A mouse drag and an owned touch drag share graph-space transforms.
//! Unclaimed background gestures retain the platform pan and pinch recognizers.
use super::*;

impl Surface {
    pub(super) fn gestures(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hit, w, _| {
                w.on_mouse_event(move |e: &TouchDragEvent, phase, w, app| {
                    if phase != DispatchPhase::Bubble
                        || e.phase == TouchPhase::Started
                            && (w.default_prevented() || !hit.is_hovered_at(e.start_position, w))
                    {
                        return;
                    }
                    let _ = owner.update(app, |s, cx| s.touch(e, w, cx));
                });
            },
        )
        .absolute()
        .inset_0()
    }
    fn touch(&mut self, e: &TouchDragEvent, w: &mut Window, cx: &mut Context<Self>) {
        if e.phase == TouchPhase::Started {
            if self.menu.is_some() {
                return;
            }
            if self.drag.is_some() {
                self.abort_drag(cx);
            }
            let start = self.point(e.start_position);
            let p = self.view.to_graph(start);
            if !self.map(w).is_some_and(|(_, rect)| rect.covers(start))
                && self.port(p, true).is_none()
                && self.scene.hit_card(p).is_none()
            {
                return;
            }
            // GPUI offers the gesture on pointer-down. Claiming it replaces
            // both the tap and long-press recognizers, even with no movement.
            // A tap must keep a previously selected port until the next card.
            let pressed = Instant::now();
            let position = e.start_position;
            self.tween = None;
            self.drag = Some(Drag {
                start,
                motion: Motion::PendingTouch(pressed),
                moved: false,
                multi: false,
                touch: Some((position, self.view, self.panned)),
            });
            cx.spawn_in(w, async move |weak, app| {
                app.background_executor().timer(std::time::Duration::from_millis(500)).await;
                let _=weak.update_in(app,|s,w,cx| {
                    if matches!(s.drag.as_ref().map(|d| &d.motion),Some(Motion::PendingTouch(at)) if *at==pressed) {
                        s.drag=None;
                        s.link=None;
                        s.context(position,w,cx);
                    }
                });
            }).detach();
        }
        if self
            .drag
            .as_ref()
            .and_then(|d| d.touch)
            .is_none_or(|(at, _, _)| at != e.start_position)
        {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
        if e.phase == TouchPhase::Cancelled {
            self.abort_drag(cx);
            return;
        }
        if let Some(drag) = &self.drag
            && matches!(drag.motion, Motion::PendingTouch(_))
        {
            let start = drag.start;
            if (self.point(e.position) - start).len() < 8. {
                if e.phase == TouchPhase::Ended {
                    self.drag = None;
                    self.tapped(e.start_position, w, cx);
                }
                return;
            }
            let p = self.view.to_graph(start);
            let motion = if let Some((map, rect)) = self.map(w)
                && rect.covers(start)
            {
                Motion::Map(map)
            } else if let Some(port) = self.port(p, true) {
                self.link = Some(port.clone());
                Motion::Link(port)
            } else if let Some(card) = self.scene.hit_card(p) {
                self.link = None;
                self.card_motion(card.id.clone(), false)
            } else {
                self.abort_drag(cx);
                return;
            };
            self.focus.focus(w, cx);
            self.drag.as_mut().unwrap().motion = motion;
        }
        self.drag_to(e.position, cx);
        if e.phase == TouchPhase::Ended {
            self.release_at(e.position, false, w, cx);
        }
    }
}
