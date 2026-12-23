//! PanelResize.svelte: the divider between a panel and what it sits beside. It is the gap between the
//! two itself, invisible but for its cursor, and the panel keeps on this device the width it is
//! given there.
use super::{Held, Hinted, measure, name_of, shows_focus};
use crate::{look::HasLook, model::HasModel};
use gpui_kit::{
    App, AppContext as _, Context, CursorStyle, DispatchPhase, ElementId, Entity,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, accesskit::Orientation, canvas, div, prelude::*,
    px,
};

/// The edge of its panel a divider lies on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelEdge {
    /// Of a panel at the right.
    #[default]
    Left,
    /// Of one at the left.
    Right,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    x: Pixels,
    width: f64,
    before: Option<f64>,
}

/// How wide a panel is, until the user says otherwise and from then on.
#[derive(Debug)]
pub struct PanelWidth {
    /// The device's own name for it (model/device.rs).
    key: &'static str,
    least: f64,
    /// The room it always leaves for what it sits beside.
    reserve: f64,
    /// Its width until the user resizes it, up to 620 pixels and 42% of the room unless told.
    usual: Option<f64>,
    /// A share of the room rather than a width, this one until the user resizes it, for the panel and
    /// what it sits beside to grow and shrink together with the window.
    share: Option<f64>,
    /// The user's width, or their share of the room.
    chosen: Option<f64>,
    drag: Option<Drag>,
}

impl PanelWidth {
    /// One of up to 620 pixels, 42% of the room where that is less.
    pub fn new(key: &'static str, cx: &mut App) -> Entity<Self> {
        Self::read(key, None, [360., 420.], cx)
    }

    /// One that keeps `share` of the room.
    pub fn share(key: &'static str, share: f64, cx: &mut App) -> Entity<Self> {
        Self::read(key, Some(share), [360., 420.], cx)
    }

    /// One no narrower than `least`, which leaves `reserve` for what it sits beside.
    pub fn sized(key: &'static str, least: f64, reserve: f64, cx: &mut App) -> Entity<Self> {
        Self::read(key, None, [least, reserve], cx)
    }

    /// How wide it is until the user says otherwise.
    pub fn is_usually(&mut self, usual: f64) {
        self.usual = Some(usual);
    }

    fn read(
        key: &'static str,
        share: Option<f64>,
        [least, reserve]: [f64; 2],
        cx: &mut App,
    ) -> Entity<Self> {
        let kept = cx.model().device.read(cx).get(key);
        let kept = kept.and_then(|kept| kept.trim().parse::<f64>().ok());
        cx.new(|_| {
            let mut own = Self {
                key,
                least,
                reserve,
                usual: None,
                share,
                chosen: None,
                drag: None,
            };
            own.chosen = kept.filter(|kept| match share {
                Some(_) => *kept > 0. && *kept < 1.,
                None => kept.is_finite() && *kept >= own.least,
            });
            own
        })
    }

    /// The widest it can be in a room of `room` pixels, the divider's own aside.
    pub fn most(&self, room: f64) -> f64 {
        (room - self.reserve).floor().max(self.least)
    }

    pub fn within(&self, room: f64) -> f64 {
        let wanted = match self.share {
            Some(share) => (self.chosen.unwrap_or(share) * room).round(),
            None => self
                .chosen
                .or(self.usual)
                .unwrap_or_else(|| (room * 0.42).round().min(620.)),
        };
        wanted.min(self.most(room)).max(self.least)
    }

    pub fn is_dragged(&self) -> bool {
        self.drag.is_some()
    }

    /// Takes a width the user chose.
    fn choose(&mut self, next: f64, room: f64) {
        let width = next.min(self.most(room)).max(self.least).round();
        self.chosen = Some(match self.share {
            Some(_) if room > 0. => width / room,
            _ => width,
        });
    }

    fn keep(&self, cx: &mut Context<Self>) {
        let kept = self.chosen.map(|chosen| chosen.to_string());
        let device = cx.model().device.clone();
        device.update(cx, |device, cx| device.set(self.key, kept, cx));
    }

    fn start(&mut self, x: Pixels, room: f64) {
        self.drag = Some(Drag {
            x,
            width: self.within(room),
            before: self.chosen,
        });
    }

    /// The drag is over, `kept` as it is or as if it had not been.
    fn finish(&mut self, kept: bool, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if kept {
            self.keep(cx);
        } else {
            self.chosen = drag.before;
        }
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.finish(false, cx);
        self.chosen = None;
        self.keep(cx);
        cx.notify();
    }

    /// Answers whether a key is the divider's.
    fn key(
        &mut self,
        event: &KeyDownEvent,
        edge: PanelEdge,
        room: f64,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        if self.drag.is_some() {
            let cancels = key == "escape";
            if cancels {
                self.finish(false, cx);
            }
            return cancels;
        }
        let step = if event.keystroke.modifiers.shift {
            50.
        } else {
            10.
        };
        // Moving toward the panel's middle narrows it.
        let outward = match edge {
            PanelEdge::Left => -step,
            PanelEdge::Right => step,
        };
        let width = self.within(room);
        match key {
            "left" => self.choose(width - outward, room),
            "right" => self.choose(width + outward, room),
            "home" => self.choose(self.least, room),
            "end" => self.choose(self.most(room), room),
            "enter" => {
                self.reset(cx);
                return true;
            }
            _ => return false,
        }
        self.keep(cx);
        cx.notify();
        true
    }
}

#[derive(IntoElement)]
pub struct Divider {
    id: ElementId,
    label: SharedString,
    width: Entity<PanelWidth>,
    room: Pixels,
    edge: PanelEdge,
}

/// The divider of the panel `width` is of, which has `room` with what it sits beside. It fills the gap
/// it is given between the two.
pub fn divider(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    width: &Entity<PanelWidth>,
    room: Pixels,
) -> Divider {
    Divider {
        id: id.into(),
        label: label.into(),
        width: width.clone(),
        room,
        edge: PanelEdge::default(),
    }
}

impl Divider {
    pub fn edge(mut self, edge: PanelEdge) -> Self {
        self.edge = edge;
        self
    }
}

impl RenderOnce for Divider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, true, window, cx);
        let (state, edge) = (self.width, self.edge);
        let room = f64::from(self.room.as_f32());
        let (width, least, most, is_dragged) = {
            let own = state.read(cx);
            (
                own.within(room),
                own.least,
                own.most(room),
                own.is_dragged(),
            )
        };
        let hint = match edge {
            PanelEdge::Left => {
                "Drag to resize. Left arrow widens, right arrow narrows; double-click or press Enter to reset."
            }
            PanelEdge::Right => {
                "Drag to resize. Right arrow widens, left arrow narrows; double-click or press Enter to reset."
            }
        };
        let id = held.id.clone();
        let dragged = state.clone();
        let follows = canvas(
            move |bounds, _, cx| measure(|| name_of(&id), bounds, cx),
            move |_, (), window, _| {
                if !is_dragged {
                    return;
                }
                window.set_window_cursor_style(CursorStyle::ResizeColumn);
                // It follows the pointer wherever it goes, until it lets go.
                let moved = dragged.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let active = window.is_window_active();
                    moved.update(cx, |own, cx| {
                        let Some(drag) = own.drag else { return };
                        if !active {
                            return own.finish(false, cx);
                        }
                        let by = f64::from((event.position.x - drag.x).as_f32());
                        let by = match edge {
                            PanelEdge::Left => -by,
                            PanelEdge::Right => by,
                        };
                        own.choose(drag.width + by, room);
                        cx.notify();
                    });
                    cx.stop_propagation();
                });
                let released = dragged;
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        released.update(cx, |own, cx| own.finish(true, cx));
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let (pressed, keyed) = (state.clone(), state);
        let focus = held.focus.clone();
        div()
            .id(held.id.clone())
            .track_focus(&held.focus.clone().tab_stop(true))
            .role(Role::Splitter)
            .aria_label(self.label)
            .aria_orientation(Orientation::Vertical)
            .aria_min_numeric_value(least)
            .aria_max_numeric_value(most)
            .aria_numeric_value(width)
            .aria_value(format!("{width} pixels"))
            .hint(hint)
            .size_full()
            .relative()
            .flex()
            .justify_center()
            .cursor(CursorStyle::ResizeColumn)
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    focus.focus(window, cx);
                    pressed.update(cx, |own, cx| {
                        match event.click_count {
                            2 => own.reset(cx),
                            _ => own.start(event.position.x, room),
                        }
                        cx.notify();
                    });
                },
            )
            .on_key_down(move |event, _, cx| {
                if keyed.update(cx, |own, cx| own.key(event, edge, room, cx)) {
                    cx.stop_propagation();
                }
            })
            // It shows where the keyboard is, and else its cursor alone.
            .when(shows_focus(&held.focus, window), |this| {
                this.child(div().w(px(2.)).h_full().bg(look.accent_border))
            })
            .child(follows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(share: Option<f64>, chosen: Option<f64>) -> PanelWidth {
        PanelWidth {
            key: "",
            least: 360.,
            reserve: 420.,
            usual: None,
            share,
            chosen,
            drag: None,
        }
    }

    #[test]
    fn a_panel_leaves_room_for_what_it_sits_beside() {
        assert_eq!(width(None, None).within(1000.), 420.);
        assert_eq!(width(None, None).within(2000.), 620.);
        assert_eq!(width(None, Some(700.)).within(1000.), 580.);
        assert_eq!(width(None, Some(700.)).within(2000.), 700.);
        // Never less than what it needs itself.
        assert_eq!(width(None, Some(700.)).within(700.), 360.);
        let mut own = width(None, None);
        own.choose(4000., 1000.);
        assert_eq!(own.chosen, Some(580.));
    }

    #[test]
    fn a_share_grows_with_the_window() {
        let mut own = width(Some(0.36), None);
        assert_eq!(own.within(2000.), 720.);
        own.choose(1000., 2000.);
        assert_eq!(own.chosen, Some(0.5));
        assert_eq!(own.within(1000.), 500.);
    }
}
