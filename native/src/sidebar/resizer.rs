//! How wide the sidebar is (`SidebarResize.svelte`): dragged by its right edge or moved by the
//! keyboard, and kept by this device. Without a choice it follows the window's width.
use crate::{
    look::{HasLook, Tokens},
    model::HasModel,
    motion::fading_over,
    ui::{Held, Hinted, Touchable, measured, shows_focus},
};
use gpui_kit::{
    App, Context, CursorStyle, ElementId, FocusHandle, Global, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render, Role,
    Styled, Window, canvas, div, prelude::*, px,
};

/// What this device keeps its width under.
const KEPT: &str = "agent-studio.sidebar-width";
/// What holds the tabs side by side at the usual text size.
const LEAST: f32 = 180.;
const MOST: f32 = 480.;
/// What the rest of the window keeps.
const REST: f32 = 600.;

/// The widths it can have, and has without a choice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Widths {
    pub least: f32,
    pub most: f32,
    usual: f32,
}

impl Widths {
    pub fn of(look: &Tokens, window: f32) -> Self {
        let larger = look.text_scale.max(1.);
        let least = (LEAST * larger).round();
        let usual = match window {
            window if window <= 900. => 190.,
            window if window <= 1150. => 210.,
            _ => 236.,
        };
        Self {
            least,
            most: (MOST * larger).round().min(window - REST).max(least),
            usual: (usual * look.control_scale).round(),
        }
    }

    pub fn width(self, chosen: Option<f32>) -> f32 {
        chosen.unwrap_or(self.usual).min(self.most).max(self.least)
    }

    /// Where a key takes it from `width`: to its usual width by `None` within.
    fn stepped(self, key: &str, far: bool, width: f32) -> Option<Option<f32>> {
        let step = if far { 50. } else { 10. };
        Some(match key {
            "left" => Some((width - step).max(self.least)),
            "right" => Some((width + step).min(self.most)),
            "home" => Some(self.least),
            "end" => Some(self.most),
            "enter" => None,
            _ => return None,
        })
    }
}

/// The width this device keeps, where one was chosen.
fn kept(cx: &App) -> Option<f32> {
    let kept: f32 = cx.model().device.read(cx).get(KEPT)?.parse().ok()?;
    (kept.is_finite() && kept >= LEAST).then_some(kept)
}

/// How wide the sidebar of `window` is, for what is laid out beside it before that is measured.
pub fn width(window: &Window, cx: &App) -> Pixels {
    let widths = Widths::of(&cx.look(), window.viewport_size().width.as_f32());
    // While its edge is dragged it is not kept yet.
    let dragged = cx.try_global::<Chosen>().map(|chosen| chosen.0);
    px(widths.width(dragged.unwrap_or_else(|| kept(cx))))
}

/// The width chosen in the window, kept or not.
struct Chosen(Option<f32>);

impl Global for Chosen {}

/// A drag of its edge.
struct Drag {
    x: Pixels,
    width: f32,
    /// What was chosen before, which Escape brings back.
    before: Option<f32>,
}

pub struct Resizer {
    chosen: Option<f32>,
    drag: Option<Drag>,
    focus: FocusHandle,
    widths: Widths,
}

impl Resizer {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_activation(window, |resizer, window, cx| {
            if !window.is_window_active() {
                resizer.finish(false, cx);
            }
        })
        .detach();
        let viewport = window.viewport_size().width.as_f32();
        Self {
            chosen: kept(cx),
            drag: None,
            focus: cx.focus_handle(),
            widths: Widths::of(&cx.look(), viewport),
        }
    }

    /// How wide the sidebar is in a window as it is now.
    pub fn width(&mut self, window: &Window, cx: &mut App) -> f32 {
        self.widths = Widths::of(&cx.look(), window.viewport_size().width.as_f32());
        cx.set_global(Chosen(self.chosen));
        self.widths.width(self.chosen)
    }

    fn keep(&self, cx: &mut Context<Self>) {
        let device = cx.model().device.clone();
        let kept = self.chosen.map(|width| width.to_string());
        device.update(cx, |device, cx| device.set(KEPT, kept, cx));
    }

    fn finish(&mut self, stays: bool, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if stays {
            self.keep(cx);
        } else {
            self.chosen = drag.before;
        }
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.drag = None;
        self.chosen = None;
        self.keep(cx);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if self.drag.is_some() {
            if key == "escape" {
                self.finish(false, cx);
                cx.stop_propagation();
            }
            return;
        }
        let width = self.widths.width(self.chosen);
        let far = event.keystroke.modifiers.shift;
        if let Some(chosen) = self.widths.stepped(key, far, width) {
            self.chosen = chosen;
            self.keep(cx);
            cx.notify();
            cx.stop_propagation();
        }
    }
}

impl Render for Resizer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let id = ElementId::from("sidebar-resizer");
        let held = Held::new(id.clone(), Some(&self.focus), true, window, cx);
        let drags = self.drag.is_some();
        let shows = drags || held.hovered() || shows_focus(&self.focus, window);
        let line = if shows {
            look.accent_border
        } else {
            look.accent_border.opacity(0.)
        };
        // It comes over a while and goes at once.
        let line = if shows {
            fading_over(&id, "line", line, look.duration, window, cx)
        } else {
            fading_over(&id, "line", line, Default::default(), window, cx)
        };
        let width = self.widths.width(self.chosen);
        let widths = self.widths;
        let (moves, ends) = (cx.entity(), cx.entity());
        let follows = drags.then(|| {
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    // Wherever the pointer is meanwhile.
                    window.set_window_cursor_style(CursorStyle::ResizeColumn);
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if !phase.capture() {
                            return;
                        }
                        moves.update(cx, |this, cx| {
                            let Some(drag) = &this.drag else { return };
                            let to = drag.width + (event.position.x - drag.x).as_f32();
                            this.chosen = Some(to.min(widths.most).max(widths.least).round());
                            cx.notify();
                        });
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase.capture() {
                            ends.update(cx, |this, cx| this.finish(true, cx));
                        }
                    });
                },
            )
            .absolute()
        });
        let edge = div()
            .id(id)
            .occlude()
            .touches(&held.touch)
            .track_focus(&self.focus.clone().tab_stop(true))
            .role(Role::Splitter)
            .aria_label("Resize sidebar")
            .aria_numeric_value(f64::from(width))
            .aria_min_numeric_value(f64::from(widths.least))
            .aria_max_numeric_value(f64::from(widths.most))
            .hint("Drag to resize. Use arrow keys to adjust; double-click or press Enter to reset.")
            .size_full()
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    if event.click_count == 2 {
                        return this.reset(cx);
                    }
                    this.focus.focus(window, cx);
                    this.drag = Some(Drag {
                        x: event.position.x,
                        width: this.widths.width(this.chosen),
                        before: this.chosen,
                    });
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|this, event, _, cx| this.key(event, cx)))
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .bottom(px(0.))
                    .left(px(3.))
                    .w(px(2.))
                    .bg(line),
            )
            .children(follows);
        div()
            .absolute()
            .top(px(0.))
            .bottom(px(0.))
            .right(px(-4.))
            .w(px(8.))
            .child(measured("sidebar-resizer", edge))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_width_leaves_the_rest_of_the_window_its_room() {
        let widths = Widths {
            least: 180.,
            most: 480.,
            usual: 236.,
        };
        assert_eq!(widths.width(None), 236.);
        assert_eq!(widths.width(Some(1000.)), 480.);
        assert_eq!(widths.width(Some(20.)), 180.);
        assert_eq!(widths.stepped("left", false, 185.), Some(Some(180.)));
        assert_eq!(widths.stepped("right", true, 300.), Some(Some(350.)));
        assert_eq!(widths.stepped("home", false, 300.), Some(Some(180.)));
        assert_eq!(widths.stepped("end", false, 300.), Some(Some(480.)));
        assert_eq!(widths.stepped("enter", false, 300.), Some(None));
        assert_eq!(widths.stepped("a", false, 300.), None);
    }
}
