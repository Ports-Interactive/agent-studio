//! Mouse and pen drag a screen or a group. A finger is always free to pan.
//! GPUI's touch recognizer uses the original 500 ms hold and eight-pixel slop.
use super::*;
use studio_screens::{Drag, Gesture, Pointer};

pub(super) struct Filing {
    pub origin: Row,
    gesture: Drag,
    active: bool,
    destination: Option<Key>,
    last: u64,
    offset: Point<Pixels>,
}

impl Library {
    pub(super) fn press(
        &mut self,
        r: &Row,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.consume_click = false;
        self.cancel_drag();
        if event.modifiers.modified()
            || event.click_count > 1
            || self.overlay_visible()
            || self.editor.is_some()
        {
            return;
        }
        let Some(item) = r.item() else { return };
        if !self.model.shelf(&r.computer).is_some_and(|s| s.available()) {
            return;
        }
        let at = event.position;
        let now = millis();
        let scroll = self.scroll.0.borrow().base_handle.clone();
        let top = scroll.bounds().origin + point(px(0.), scroll.offset().y);
        let position = top
            + point(
                px(0.),
                height() * self.index(&Key::row(r)).unwrap_or_default() as f32,
            );
        self.drag = Some(Filing {
            origin: r.clone(),
            active: false,
            destination: None,
            last: now,
            offset: at - position,
            gesture: Drag::begin(
                r.computer.clone(),
                item,
                Pointer::Mouse,
                [at.x.into(), at.y.into()],
                now,
            ),
        });
        if let Some(focus) = self.rows.get(&Key::row(r)) {
            focus.focus(w, cx);
        }
    }

    pub(super) fn cancel_drag(&mut self) {
        self.edge = None;
        self.drag = None;
    }

    pub(super) fn is_dragging(&self, row: &Row) -> bool {
        self.drag.as_ref().is_some_and(|d| {
            d.active
                && d.origin.kind == row.kind
                && d.origin.id == row.id
                && d.origin.computer == row.computer
        })
    }

    pub(super) fn is_destination(&self, row: &Row) -> bool {
        self.drag
            .as_ref()
            .and_then(|d| d.destination.as_ref())
            .is_some_and(|dest| dest == &Key::row(row))
    }

    fn at(&self, point: Point<Pixels>) -> Option<&Row> {
        let state = self.scroll.0.borrow();
        let bounds = state.base_handle.bounds();
        if !bounds.contains(&point) {
            return None;
        }
        let y = point.y - bounds.top() - state.base_handle.offset().y;
        let index = (f32::from(y) / f32::from(height())).floor() as usize;
        self.tree.get(index).and_then(Line::row)
    }

    fn target_group(&self, position: Point<Pixels>) -> Option<Option<String>> {
        let filing = self.drag.as_ref()?;
        let hover = self.at(position)?;
        let target = match hover.kind {
            Kind::Group => Some(hover.id.clone()),
            Kind::Computer => None,
            Kind::Screen => hover.parent.clone(),
        };
        self.model
            .accepts(
                &filing.origin.computer,
                &filing.gesture.item,
                &hover.computer,
                target.as_deref(),
            )
            .then_some(target)
    }

    fn moved(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(filing) = &mut self.drag else { return };
        if filing.gesture.moved([at.x.into(), at.y.into()]) != Gesture::Dragging {
            return;
        }
        filing.active = true;
        self.consume_click = true;
        let target = self.target_group(at);
        let filing = self.drag.as_mut().unwrap();
        filing.destination =
            target.map(|group| Key::item(&filing.origin.computer, group.map(Item::Group).as_ref()));
        let bounds = self.scroll.0.borrow().base_handle.bounds();
        let step = filing
            .gesture
            .scroll(bounds.top().into(), bounds.bottom().into(), 16);
        if step == 0. || at.x < bounds.left() || at.x > bounds.right() {
            self.edge = None;
        } else if self.edge.is_none() {
            self.edge = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let _ = weak.update(cx, |s, cx| s.scroll_edge(cx));
            }));
        }
        cx.notify();
    }

    fn scroll_edge(&mut self, cx: &mut Context<Self>) {
        self.edge = None;
        let Some(filing) = &mut self.drag else { return };
        let now = millis();
        let handle = self.scroll.0.borrow().base_handle.clone();
        let bounds = handle.bounds();
        let step = filing.gesture.scroll(
            bounds.top().into(),
            bounds.bottom().into(),
            now.saturating_sub(filing.last),
        );
        filing.last = now;
        let offset = handle.offset();
        let y = (offset.y - px(step)).clamp(-handle.max_offset().y, px(0.));
        if y != offset.y {
            handle.set_offset(point(offset.x, y));
            let [x, y] = filing.gesture.point;
            self.moved(point(px(x), px(y)), cx);
        }
    }

    fn released(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let group = self.target_group(at);
        self.edge = None;
        let Some(filing) = self.drag.take() else {
            return false;
        };
        if !filing.active {
            return false;
        }
        if let Some(parent) = group {
            self.change(
                &filing.origin.computer,
                Edit::Move {
                    item: filing.gesture.item,
                    parent,
                },
                cx,
            );
        }
        cx.notify();
        true
    }

    pub(super) fn gestures(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, w, _| {
                let movement = owner.clone();
                w.on_mouse_event(move |e: &MouseMoveEvent, phase, _, app| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = movement.update(app, |s, cx| {
                        if s.drag.is_none() {
                            return;
                        }
                        if e.dragging() {
                            s.moved(e.position, cx)
                        } else {
                            s.cancel_drag();
                            cx.notify();
                        }
                    });
                });
                let release = owner.clone();
                w.on_mouse_event(move |e: &MouseUpEvent, phase, w, app| {
                    if phase == DispatchPhase::Capture
                        && e.button == MouseButton::Left
                        && release
                            .update(app, |s, cx| s.released(e.position, cx))
                            .unwrap_or(false)
                    {
                        w.prevent_default();
                        app.stop_propagation();
                    }
                });
                w.on_mouse_event(move |e: &LongPressEvent, phase, w, app| {
                    if phase != DispatchPhase::Capture
                        || e.phase != TouchPhase::Started
                        || !hitbox.is_hovered_at(e.start_position, w)
                    {
                        return;
                    }
                    let _ = owner.update(app, |s, cx| {
                        if s.overlay_visible() {
                            return;
                        }
                        let Some(row) = s.at(e.start_position).cloned() else {
                            return;
                        };
                        s.show_menu(row, e.start_position, w, cx);
                        if s.menu.is_some() {
                            w.capture_long_press(&cx.entity());
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn render_drag(&self, w: &Window) -> Option<AnyElement> {
        let filing = self.drag.as_ref().filter(|d| d.active)?;
        let p = palette();
        let bounds = self.scroll.0.borrow().base_handle.bounds();
        let at = w.mouse_position() - filing.offset;
        let r = &filing.origin;
        let glyph = if r.kind == Kind::Group {
            "folder"
        } else {
            "layout-dashboard"
        };
        let ghost = row()
            .w(bounds.size.width)
            .h(height())
            .gap(zoom_px(6.))
            .px(zoom_px(10.))
            .bg(rgb(p.overlay))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .rounded(radius(7.))
            .shadow_md()
            .child(icon(glyph, 13., p.muted))
            .child(
                label(r.title.clone(), 13., p.txt)
                    .truncate()
                    .flex_1()
                    .min_w_0(),
            );
        Some(
            deferred(anchored().position(at).child(ghost))
                .with_priority(4)
                .into_any_element(),
        )
    }
}
