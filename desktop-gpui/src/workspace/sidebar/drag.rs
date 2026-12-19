use super::{
    geometry::Layout,
    lift::{Lift, Pose},
    *,
};
use domain::OrderSpace;
use std::{
    ops::Range,
    rc::{Rc, Weak},
};

pub(super) struct Drag {
    key: String,
    space: OrderSpace,
    scope: String,
    start: Point<Pixels>,
    history: bool,
    from: usize,
    last: Instant,
    lift: Option<Lift>,
    edge_pending: bool,
}
pub(super) struct Landing {
    basis: Weak<Layout>,
    pose: Pose,
}
impl Navigator {
    pub(super) fn pose(&self, layout: &Rc<Layout>) -> Option<&Pose> {
        if let Some(lift) = self.drag.as_ref().and_then(|d| d.lift.as_ref())
            && Rc::ptr_eq(&lift.layout, layout)
        {
            return Some(&lift.pose);
        }
        self.landing
            .as_ref()
            .filter(|l| l.basis.as_ptr() == Rc::as_ptr(layout) && l.pose.moving(Instant::now()))
            .map(|l| &l.pose)
    }
    pub(super) fn landing(&self) -> bool {
        self.landing
            .as_ref()
            .is_some_and(|l| l.basis.strong_count() > 0 && l.pose.moving(Instant::now()))
    }
}

fn peers(list: &groups::Navigation, space: OrderSpace, scope: &str) -> impl Iterator<Item = usize> {
    list.rows.iter().enumerate().filter_map(move |(i, r)| {
        let (kind, group, _) = r.movement()?;
        (kind == space && group == scope).then_some(i)
    })
}
// Headers carry their descendants. There can be thousands of rows in
// one collapsed or expanded section. Measure this partition only on lift.
fn block(rows: &[Entry], start: usize, space: OrderSpace) -> Range<usize> {
    let mut end = start + 1;
    if matches!(space, OrderSpace::Folders | OrderSpace::Computers) {
        while let Some(row) = rows.get(end) {
            match row {
                Entry::Group {
                    kind: Header::Folder,
                    ..
                } if space == OrderSpace::Computers => {}
                Entry::Group { .. } | Entry::Heading(_) => break,
                _ => {}
            }
            end += 1;
        }
    }
    start..end
}
impl Studio {
    pub(super) fn start_nav_press(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.nav_cursor(index, false);
        let ws = self.ws_mut();
        ws.nav.drag = None;
        ws.nav.eat_release = false;
        let mods = &event.modifiers;
        if mods.control
            || mods.platform
            || mods.shift
            || mods.alt
            || !ws.query.is_empty()
            || ws.nav.landing()
        {
            return;
        }
        let list = self.ws().navigation_rows(self.history, cx);
        let Some(row) = list.rows.get(index) else {
            return;
        };
        let Some((space, scope, _)) = row.movement() else {
            return;
        };
        if peers(&list, space, scope).nth(1).is_none() {
            return;
        }
        let history = self.history;
        self.ws_mut().nav.drag = Some(Drag {
            key: row.id().to_string(),
            space,
            scope: scope.into(),
            start: event.position,
            history,
            from: index,
            last: Instant::now(),
            lift: None,
            edge_pending: false,
        });
    }
    pub(in crate::workspace) fn cancel_nav_press(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.ws_mut().nav.drag.take() else {
            return false;
        };
        self.ws_mut().nav.eat_release = true;
        if let Some(lift) = drag.lift {
            let layout = lift.layout.clone();
            self.finish_nav(lift, &layout, false, cx);
        } else {
            cx.notify()
        }
        true
    }
    fn finish_nav(
        &mut self,
        lift: Lift,
        layout: &Rc<Layout>,
        committed: bool,
        cx: &mut Context<Self>,
    ) {
        // The order is applied immediately. Only the trailing 120ms of
        // feedback is optional, and never delays saving or a command.
        self.ws_mut().nav.landing = if cx.reduce_motion() {
            None
        } else {
            lift.release(layout, committed, Instant::now())
                .map(|pose| Landing {
                    basis: Rc::downgrade(layout),
                    pose,
                })
        };
        cx.notify();
    }
    fn follow_nav(&mut self, pos: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut d) = self.ws_mut().nav.drag.take() else {
            return;
        };
        if self.history != d.history || self.ws().panel.is_some() || !self.ws().query.is_empty() {
            self.ws_mut().nav.eat_release = d.lift.is_some();
            cx.notify();
            return;
        }
        let delta = pos - d.start;
        if d.lift.is_none() && (delta.y.abs() < zoom_px(5.) || delta.y.abs() < delta.x.abs()) {
            self.ws_mut().nav.drag = Some(d);
            return;
        }
        let list = self.ws().navigation_rows(self.history, cx);
        let scroll = &self.ws().nav.scroll[self.history as usize];
        let bounds = scroll.bounds();
        let layout = list.layout(w);
        if list.rows.get(d.from).is_none_or(|e| e.id() != d.key)
            || d.lift
                .as_ref()
                .is_some_and(|l| !Rc::ptr_eq(&layout, &l.layout))
        {
            self.ws_mut().nav.eat_release = true;
            cx.notify();
            return;
        }
        if d.lift.is_none() {
            let groups = peers(&list, d.space, &d.scope).map(|i| block(&list.rows, i, d.space));
            let origin = d.start.y - bounds.top() - scroll.offset().y;
            d.lift = Lift::new(layout, groups, d.from, origin, Instant::now());
        }
        let Some(lift) = d.lift.as_mut() else { return };
        let edge = zoom_px(40.).min(bounds.size.height / 3.);
        let t = Instant::now();
        let dt = t.duration_since(d.last).as_secs_f32().min(0.05);
        d.last = t;
        let depth = if pos.y < bounds.top() + edge {
            bounds.top() + edge - pos.y
        } else if pos.y > bounds.bottom() - edge {
            bounds.bottom() - edge - pos.y
        } else {
            px(0.)
        };
        if depth != px(0.) && edge > px(0.) {
            let old = scroll.offset();
            let max = scroll.max_offset().y.max(px(0.));
            let new =
                (old.y + zoom_px(900. * dt) * (depth / edge).clamp(-1., 1.)).clamp(-max, px(0.));
            if new != old.y {
                scroll.set_offset(point(old.x, new));
                // Mouse movement can arrive many times per frame.
                // A single edge continuation owns the next sample.
                if !d.edge_pending {
                    d.edge_pending = true;
                    let owner = cx.weak_entity();
                    w.on_next_frame(move |w, app| {
                        let _ = owner.update(app, |s, cx| {
                            if let Some(d) = s.ws_mut().nav.drag.as_mut()
                                && std::mem::take(&mut d.edge_pending)
                            {
                                s.follow_nav(w.mouse_position(), w, cx)
                            }
                        });
                    });
                }
            }
        }
        lift.follow(
            pos.y - bounds.top() - scroll.offset().y,
            t,
            !cx.reduce_motion(),
        );
        self.ws_mut().nav.drag = Some(d);
        cx.notify();
    }
    fn release_nav(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if std::mem::take(&mut self.ws_mut().nav.eat_release) {
            return true;
        }
        let Some(d) = self.ws_mut().nav.drag.take() else {
            return false;
        };
        let Some(lift) = d.lift else { return false };
        cx.notify();
        let list = self.ws().navigation_rows(self.history, cx);
        if d.history != self.history
            || !Rc::ptr_eq(&list.layout(w), &lift.layout)
            || list.rows.get(d.from).is_none_or(|e| e.id() != d.key)
        {
            return true;
        }
        if lift.step() != 0 {
            self.move_row(d.from, lift.step(), false, w, cx);
        }
        let next = self.ws().navigation_rows(self.history, cx);
        let commit = next
            .rows
            .get(lift.destination())
            .is_some_and(|row| row.id() == d.key);
        if commit || Rc::ptr_eq(&list, &next) {
            self.finish_nav(lift, &next.layout(w), commit, cx);
        }
        true
    }
    pub(super) fn nav_gestures(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, area, w, _| {
                let target = owner.clone();
                w.on_mouse_event(move |e: &MouseExitEvent, phase, _, app| {
                    if phase == DispatchPhase::Capture && e.pressed_button.is_none() {
                        let _ = target.update(app, |s, cx| {
                            s.cancel_nav_press(cx);
                            s.ws_mut().nav.eat_release = false;
                        });
                    }
                });
                let target = owner.clone();
                w.on_mouse_event(move |e: &MouseDownEvent, phase, _, app| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        let _ = target.update(app, |s, _| s.ws_mut().nav.eat_release = false);
                    }
                });
                let target = owner.clone();
                w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, app| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = target.update(app, |s, cx| {
                        if s.ws().nav.drag.is_some() {
                            if e.dragging() {
                                s.follow_nav(e.position, w, cx)
                            } else {
                                s.cancel_nav_press(cx);
                            }
                        }
                    });
                });
                let target = owner.clone();
                w.on_mouse_event(move |e: &MouseUpEvent, phase, w, app| {
                    if phase == DispatchPhase::Capture
                        && e.button == MouseButton::Left
                        && target
                            .update(app, |s, cx| s.release_nav(w, cx))
                            .unwrap_or(false)
                    {
                        w.prevent_default();
                        app.stop_propagation()
                    }
                });
                w.on_mouse_event(move |e: &LongPressEvent, phase, w, app| {
                    if phase != DispatchPhase::Capture
                        || e.phase != TouchPhase::Started
                        || !area.is_hovered_at(e.start_position, w)
                    {
                        return;
                    }
                    let _ = owner.update(app, |s, cx| {
                        let ws = s.ws();
                        if ws.panel.is_some() || ws.workflow_mode() {
                            return;
                        }
                        let scroll = &ws.nav.scroll[s.history as usize];
                        let bounds = scroll.bounds();
                        if !bounds.contains(&e.start_position) {
                            return;
                        }
                        let list = ws.navigation_rows(s.history, cx);
                        let Some(index) = list
                            .layout(w)
                            .row_at(e.start_position.y - bounds.top() - scroll.offset().y)
                        else {
                            return;
                        };
                        let Some(row) = list.rows.get(index) else {
                            return;
                        };
                        let panel = match row {
                            Entry::Conversation { id, .. } | Entry::Scratch(id) => {
                                Panel::Chat(id.clone())
                            }
                            Entry::Group { key, .. } if s.nav_moves(key, cx).is_some() => {
                                Panel::Order(key.clone())
                            }
                            _ => return,
                        };
                        s.open_nav_menu(panel, index, Some(e.start_position), w, cx);
                        w.capture_long_press(&cx.entity());
                        w.prevent_default();
                        cx.stop_propagation();
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }
    pub(in crate::workspace) fn nav_moves(&self, id: &str, cx: &App) -> Option<(usize, usize)> {
        let ws = self.ws();
        if !ws.query.is_empty() {
            return None;
        }
        let list = ws.navigation_rows(self.history, cx);
        let index = list
            .rows
            .iter()
            .position(|e| e.id() == id && e.movement().is_some())?;
        let (space, scope, _) = list.rows[index].movement()?;
        let items = peers(&list, space, scope).collect::<Vec<_>>();
        if items.len() < 2 {
            return None;
        }
        Some((items.iter().position(|&i| i == index)?, items.len()))
    }
    pub(in crate::workspace) fn nav_shift(
        &mut self,
        id: &str,
        step: isize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.ws().navigation_rows(self.history, cx);
        self.dismiss_panel(w, cx);
        if let Some(index) = list
            .rows
            .iter()
            .position(|e| e.id() == id && e.movement().is_some())
        {
            self.move_row(index, step, true, w, cx);
        }
    }
}
