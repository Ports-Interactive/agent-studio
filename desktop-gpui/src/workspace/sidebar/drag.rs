use super::*;
use domain::OrderSpace;

pub(super) struct Drag {
    key: String,
    space: OrderSpace,
    scope: String,
    start: Point<Pixels>,
    y: Pixels,
    history: bool,
    from: usize,
    to: usize,
    active: bool,
    target: usize,
    last: Instant,
}
fn peers(list: &groups::Navigation, space: OrderSpace, scope: &str) -> impl Iterator<Item = usize> {
    list.rows.iter().enumerate().filter_map(move |(i, r)| {
        let (kind, group, _) = r.movement()?;
        (kind == space && group == scope).then_some(i)
    })
}
impl Studio {
    pub(super) fn start_nav_press(
        &mut self,
        index: usize,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.nav_cursor(index, false);
        let ws = self.ws_mut();
        ws.nav.drag = None;
        if !ws.query.is_empty() {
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
            start: pos,
            y: pos.y,
            history,
            from: index,
            to: index,
            active: false,
            target: index,
            last: Instant::now(),
        });
    }
    pub(in crate::workspace) fn cancel_nav_press(&mut self, cx: &mut Context<Self>) -> bool {
        let active = self.ws_mut().nav.drag.take().is_some_and(|d| d.active);
        if active {
            cx.notify()
        }
        active
    }
    pub(super) fn placement(&self, index: usize) -> (bool, Option<bool>) {
        let Some(d) = self.ws().nav.drag.as_ref().filter(|d| d.active) else {
            return (false, None);
        };
        (
            d.from == index,
            (d.target == index && d.from != d.to).then_some(d.from < d.to),
        )
    }
    fn follow_nav(&mut self, pos: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(mut d) = self.ws_mut().nav.drag.take() else {
            return;
        };
        if self.history != d.history || self.ws().panel.is_some() || !self.ws().query.is_empty() {
            cx.notify();
            return;
        }
        let delta = pos - d.start;
        if !d.active && (delta.y.abs() < zoom_px(5.) || delta.y.abs() < delta.x.abs()) {
            self.ws_mut().nav.drag = Some(d);
            return;
        }
        let list = self.ws().navigation_rows(self.history, cx);
        if list.rows.get(d.from).is_none_or(|e| e.id() != d.key) {
            cx.notify();
            return;
        }
        d.active = true;
        d.y = pos.y;
        let scroll = self.ws().nav.scroll[self.history as usize]
            .0
            .borrow()
            .base_handle
            .clone();
        let bounds = scroll.bounds();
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
                let owner = cx.weak_entity();
                w.on_next_frame(move |w, app| {
                    let _ = owner.update(app, |s, cx| {
                        if s.ws().nav.drag.as_ref().is_some_and(|d| d.active) {
                            s.follow_nav(w.mouse_position(), w, cx)
                        }
                    });
                });
            }
        }
        let landing = (pos.y - bounds.top() - scroll.offset().y) / rows::row_height();
        let indices = peers(&list, d.space, &d.scope).collect::<Vec<_>>();
        if indices.is_empty() {
            cx.notify();
            return;
        }
        let next = indices.partition_point(|&idx| idx as f32 + 0.5 < landing);
        let slot = if landing > d.from as f32 + 0.5 {
            next.saturating_sub(1)
        } else {
            next
        };
        d.to = indices[slot.min(indices.len() - 1)];
        // When dropping a whole folder or computer its descendants travel
        // with it. A chat drop stays inside the row's own group.
        d.target = d.to;
        if d.to > d.from && matches!(d.space, OrderSpace::Folders | OrderSpace::Computers) {
            for e in &list.rows[d.to + 1..] {
                match e {
                    Entry::Group {
                        kind: Header::Folder,
                        ..
                    } if d.space == OrderSpace::Computers => {}
                    Entry::Group { .. } => break,
                    _ => {}
                }
                d.target += 1;
            }
        }
        self.ws_mut().nav.drag = Some(d);
        cx.notify();
    }
    fn release_nav(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.ws_mut().nav.drag.take().filter(|d| d.active) else {
            return false;
        };
        cx.notify();
        let list = self.ws().navigation_rows(self.history, cx);
        if d.history != self.history
            || d.from == d.to
            || list.rows.get(d.from).is_none_or(|e| e.id() != d.key)
        {
            return true;
        }
        let indices = peers(&list, d.space, &d.scope).collect::<Vec<_>>();
        if let (Some(from), Some(to)) = (
            indices.iter().position(|&i| i == d.from),
            indices.iter().position(|&i| i == d.to),
        ) {
            self.move_row(d.from, to as isize - from as isize, false, w, cx)
        }
        true
    }
    pub(super) fn nav_gestures(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, area, w, _| {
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
                        let scroll = ws.nav.scroll[s.history as usize]
                            .0
                            .borrow()
                            .base_handle
                            .clone();
                        let bounds = scroll.bounds();
                        if !bounds.contains(&e.start_position) {
                            return;
                        }
                        let index = ((e.start_position.y - bounds.top() - scroll.offset().y)
                            / rows::row_height())
                        .floor() as usize;
                        let list = ws.navigation_rows(s.history, cx);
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
                        s.nav_cursor(index, false);
                        s.show_panel(panel, w, cx);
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
    pub(super) fn nav_preview(&self) -> Option<Div> {
        let ws = self.ws();
        let d = ws.nav.drag.as_ref().filter(|d| d.active)?;
        let p = palette();
        let scroll = ws.nav.scroll[d.history as usize]
            .0
            .borrow()
            .base_handle
            .clone();
        let bounds = scroll.bounds();
        let label_text = ws
            .store
            .get(&d.key)
            .map(|c| c.title.clone())
            .or_else(|| ws.nav_index.current_label(d.from))?;
        Some(
            row()
                .absolute()
                .left(bounds.left())
                .top(d.y - rows::row_height() / 2.)
                .w(bounds.size.width)
                .h(rows::row_height())
                .rounded(radius(7.))
                .border_1()
                .border_color(rgb(p.strong))
                .bg(rgb(p.sheet))
                .shadow_md()
                .px(zoom_px(7.))
                .gap(zoom_px(6.))
                .child(icon("grip-vertical", 14., p.dim))
                .child(label(label_text, 12.5, p.txt).flex_1().truncate()),
        )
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
