//! ColorPicker.svelte: a color, which opens its picker: saturation across and brightness up, the
//! hue below, the color as text and colors to start from.
use super::{
    Button, Held, TextStyles, Touchable, field, hairline, icon, part, popover, popover_surface,
    ringed, value_slider,
};
use crate::{
    look::{
        HasLook,
        colors::{Hsv, Rgb},
    },
    motion::{crossing_over, fading},
};
use gpui_kit::{
    App, Bounds, BoxShadow, Corners, DispatchPhase, ElementId, Entity, FocusHandle, Focusable,
    Hsla, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window,
    base::input::{InputEvent, InputState},
    canvas, div, hsla, linear_color_stop, linear_gradient, point,
    prelude::*,
    px,
};
use std::{cell::Cell, rc::Rc};

type OnChange = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnReset = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ColorPicker {
    id: ElementId,
    label: SharedString,
    value: Rgb,
    shown: Option<Rgb>,
    compact: bool,
    suggestions: Vec<(SharedString, Rgb)>,
    on_change: Option<OnChange>,
    on_reset: Option<OnReset>,
}

pub fn color_picker(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: Rgb,
) -> ColorPicker {
    ColorPicker {
        id: id.into(),
        label: label.into(),
        value,
        shown: None,
        compact: false,
        suggestions: Vec::new(),
        on_change: None,
        on_reset: None,
    }
}

impl ColorPicker {
    /// What shows in the color's place when that would be hard to read.
    pub fn shown(mut self, shown: Rgb) -> Self {
        self.shown = (shown != self.value).then_some(shown);
        self
    }

    /// Leaves the color as text to the picker.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub fn suggestions(mut self, suggestions: Vec<(SharedString, Rgb)>) -> Self {
        self.suggestions = suggestions;
        self
    }

    pub fn on_change(mut self, on_change: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }

    /// Gives back the color it had before it was changed.
    pub fn on_reset(mut self, on_reset: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(Rc::new(on_reset));
        self
    }
}

/// What an open picker keeps. A gray has no hue and black no saturation, so where the picker stands
/// is kept beside the color, and read from it only once something else changed it.
struct Picking {
    open: bool,
    picked: Hsv,
    area: FocusHandle,
    dragging: bool,
    text: Entity<InputState>,
    /// The color the text showed last.
    written: SharedString,
    apply: Option<OnChange>,
    _typed: Subscription,
}

/// Where the picker stands for `value`.
fn standing(picked: Hsv, value: Rgb) -> Hsv {
    if Rgb::from(picked).hex() == value.hex() {
        return picked;
    }
    let next = value.hsv();
    if next.s == 0. {
        Hsv {
            h: picked.h,
            ..next
        }
    } else {
        next
    }
}

/// Where a key takes the saturation and brightness.
fn stepped(key: &str, far: bool, at: Hsv) -> Option<Hsv> {
    let step = if far { 0.1 } else { 0.01 };
    let within = |share: f64| share.clamp(0., 1.);
    Some(match key {
        "right" => Hsv {
            s: within(at.s + step),
            ..at
        },
        "left" => Hsv {
            s: within(at.s - step),
            ..at
        },
        "up" => Hsv {
            v: within(at.v + step),
            ..at
        },
        "down" => Hsv {
            v: within(at.v - step),
            ..at
        },
        "pageup" => Hsv {
            v: within(at.v + 0.1),
            ..at
        },
        "pagedown" => Hsv {
            v: within(at.v - 0.1),
            ..at
        },
        "home" => Hsv { s: 0., ..at },
        "end" => Hsv { s: 1., ..at },
        _ => return None,
    })
}

impl RenderOnce for ColorPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id.clone(), None, true, window, cx);
        let value = self.value;
        let hex: SharedString = value.hex().into();
        let first = hex.clone();
        let picking = kept(&held.id, first, window, cx);
        let change = changing(value, self.on_change);
        let (area_focus, text) = follow(&picking, &hex, change.clone(), window, cx);
        let open = picking.read(cx).open;
        let at = standing(picking.read(cx).picked, value);

        let (background, color) = match () {
            () if open => (look.active, look.text),
            () if held.hovered() => (look.hover, look.text),
            () => (look.hover.opacity(0.), look.text_secondary),
        };
        let background = fading(&held.id, "background", background, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let set = {
            let (picking, trigger, area) =
                (picking.clone(), held.focus.clone(), area_focus.clone());
            Rc::new(move |open: bool, window: &mut Window, cx: &mut App| {
                if open { &area } else { &trigger }.focus(window, cx);
                picking.update(cx, |picking, cx| {
                    picking.open = open;
                    cx.notify();
                });
            })
        };
        let swatch = |side: f32, radius: Pixels, color: Hsla| {
            div()
                .flex_none()
                .size(px(side))
                .border_1()
                .border_color(look.border_hover)
                .rounded(radius)
                .bg(color)
        };
        let shows = set.clone();
        let tone = crossing_over(&held.id, "well", value.into(), window, cx);
        let well = div()
            .id(held.id.clone())
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(true))
            .role(Role::Button)
            .aria_label(format!("{}, {hex}", self.label))
            .aria_expanded(open)
            .flex()
            .items_center()
            .w_full()
            .min_h(look.control_px(34.))
            .px(px(8.))
            .py(px(5.))
            .gap(px(9.))
            .rounded(look.radius_md)
            .bg(background)
            .text_color(color)
            .cursor_pointer()
            .on_click(move |_, window, cx| shows(!open, window, cx))
            .child(swatch(22., look.radius_sm, tone))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.))
                    .text_size(look.text_sm)
                    .leading(1.3)
                    .weight(500.)
                    .child(self.label.clone())
                    .when(!self.compact, |this| {
                        this.child(
                            div()
                                .text_color(look.text_muted)
                                .font(look.code.font(gpui_kit::FontWeight(400.)))
                                .text_size(look.text_xs)
                                .leading(1.3)
                                .child(hex.clone()),
                        )
                    }),
            );
        let well = ringed(well, &held, look.radius_md);

        let panel = open.then(|| {
            let id = held.id.clone();
            let (label, suggestions) = (self.label, self.suggestions);
            let (on_reset, shown) = (self.on_reset, self.shown);
            let pick = picks(&picking, change.clone());
            let set = set.clone();
            let least = look.control_px(244.);
            popover(part(&held.id, "popover"), least, move |room, window, cx| {
                let look = cx.look();
                let area = area(
                    &id,
                    &picking,
                    at,
                    value,
                    &area_focus,
                    pick.clone(),
                    window,
                    cx,
                );
                let hue = hues(&id, at, pick.clone());
                let entry = {
                    let done = set.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .font(look.code.font(gpui_kit::FontWeight(400.)))
                        .on_key_down(move |event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "enter" {
                                done(false, window, cx);
                                cx.stop_propagation();
                            }
                        })
                        .child(
                            field(part(&id, "text"), format!("{label} as text"), &text)
                                .slim(look.text_sm),
                        )
                        .children(on_reset.map(|reset| {
                            let area = area_focus.clone();
                            let name = format!("Reset {}", label.to_lowercase());
                            Button::icon(part(&id, "reset"), icon("rotate-ccw", 15.), name)
                                .on_click(move |_, window, cx| {
                                    reset(window, cx);
                                    // The button goes with what it undid.
                                    area.focus(window, cx);
                                })
                        }))
                };
                let inner = room.width - px(20.) - hairline(&look) * 2.;
                let side = (inner - px(9. * 6.)) / 10.;
                let picks: Vec<_> = suggestions
                    .iter()
                    .map(|(name, color)| {
                        let held = Held::new(part(&id, name.clone()), None, true, window, cx);
                        let (chosen, change) = (*color == value, change.clone());
                        let (tone, hex): (Hsla, _) = ((*color).into(), color.hex());
                        let ring = |spread: f32, color: Hsla| BoxShadow {
                            color,
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(spread),
                            inset: false,
                        };
                        let rings = match (chosen, held.hovered()) {
                            (true, _) => vec![ring(3.5, tone), ring(2., look.surface_overlay)],
                            (_, true) => vec![ring(2., tone.opacity(0.32))],
                            _ => Vec::new(),
                        };
                        let dot = div()
                            .id(held.id.clone())
                            .touches(&held.touch)
                            .track_focus(&held.focus.clone().tab_stop(true))
                            .role(Role::Button)
                            .aria_label(name.clone())
                            .size(side)
                            .rounded(side / 2.)
                            .bg(tone)
                            .shadow(rings)
                            .cursor_pointer()
                            .on_click(move |_, window, cx| change(&hex, window, cx));
                        ringed(dot, &held, side / 2.)
                    })
                    .collect();
                let (close, trigger) = (set.clone(), room.trigger);
                let outside = set.clone();
                popover_surface(part(&id, "surface"), room, cx)
                    .role(Role::Dialog)
                    .aria_label(label)
                    .p(px(10.))
                    .gap(px(10.))
                    .on_mouse_down_out(move |event, window, cx| {
                        if !trigger.contains(&event.position) {
                            outside(false, window, cx);
                        }
                    })
                    .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            close(false, window, cx);
                            cx.stop_propagation();
                        }
                    })
                    .child(area)
                    .child(div().flex().flex_none().child(hue))
                    .child(entry)
                    .when(!picks.is_empty(), |this| {
                        this.child(div().flex().flex_none().gap(px(6.)).children(picks))
                    })
                    .children(shown.map(|shown| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .text_color(look.text_muted)
                            .text_size(look.text_xs)
                            .leading(1.4)
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(14.))
                                    .border_1()
                                    .border_color(look.border_hover)
                                    .rounded(look.radius_xs)
                                    .bg(Hsla::from(shown)),
                            )
                            .child(format!("Shown as {} to stay readable", shown.hex()))
                    }))
                    .into_any_element()
            })
        });
        div().relative().min_w(px(0.)).child(well).children(panel)
    }
}

/// What a color is picked with, without the button that opens it: saturation across and brightness up, the
/// hue below, and the color as text.
#[derive(IntoElement)]
pub struct ColorBody {
    id: ElementId,
    label: SharedString,
    value: Rgb,
    change: OnChange,
}

pub fn color_body(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: Rgb,
    change: impl Fn(&str, &mut Window, &mut App) + 'static,
) -> ColorBody {
    ColorBody {
        id: id.into(),
        label: label.into(),
        value,
        change: Rc::new(change),
    }
}

impl RenderOnce for ColorBody {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self {
            id,
            label,
            value,
            change,
        } = self;
        let hex: SharedString = value.hex().into();
        let picking = kept(&id, hex.clone(), window, cx);
        let change = changing(value, Some(change));
        let (focus, text) = follow(&picking, &hex, change.clone(), window, cx);
        let at = standing(picking.read(cx).picked, value);
        let pick = picks(&picking, change);
        let area = area(&id, &picking, at, value, &focus, pick.clone(), window, cx);
        let hue = hues(&id, at, pick);
        let entry = div()
            .font(look.code.font(gpui_kit::FontWeight(400.)))
            .child(field(part(&id, "text"), format!("{label} as text"), &text).slim(look.text_sm));
        div()
            .flex()
            .flex_col()
            .p(px(6.))
            .gap(px(10.))
            .child(area)
            .child(div().flex().flex_none().child(hue))
            .child(entry)
    }
}

/// What a picker keeps from one frame to the next.
fn kept(id: &ElementId, first: SharedString, window: &mut Window, cx: &mut App) -> Entity<Picking> {
    window.use_keyed_state((id.clone(), "picking"), cx, |window, cx| {
        let text = cx.new(|cx| InputState::new(window, cx).default_value(first.clone()));
        let typed = cx.subscribe_in(
            &text,
            window,
            |this: &mut Picking, text, event, window, cx| {
                let whole = matches!(event, InputEvent::Blur);
                if !whole && !matches!(event, InputEvent::Change) {
                    return;
                }
                let typed = text.read(cx).value();
                let typed = typed.trim();
                // Three digits may be the start of six, so those wait until the field is left.
                let digits = typed.trim_start_matches('#').len();
                if (whole || digits == 6)
                    && let Some(color) = Rgb::parse(typed)
                    && let Some(apply) = this.apply.clone()
                    && color.hex() != *this.written
                {
                    apply(&color.hex(), window, cx);
                }
                if whole {
                    this.written = SharedString::default();
                    cx.notify();
                }
            },
        );
        Picking {
            open: false,
            picked: Hsv {
                h: 0.,
                s: 0.,
                v: 0.,
            },
            area: cx.focus_handle(),
            dragging: false,
            text,
            written: first,
            apply: None,
            _typed: typed,
        }
    })
}

/// Tells `on_change` of a color that is another than `value`.
fn changing(value: Rgb, on_change: Option<OnChange>) -> OnChange {
    let now = value.hex();
    Rc::new(move |color, window, cx| {
        if color != now
            && let Some(on_change) = &on_change
        {
            on_change(color, window, cx);
        }
    })
}

/// Has the picker go by the color that shows: answers where the keyboard is in its square, and its text.
fn follow(
    picking: &Entity<Picking>,
    hex: &SharedString,
    change: OnChange,
    window: &mut Window,
    cx: &mut App,
) -> (FocusHandle, Entity<InputState>) {
    let (area, text) = {
        let picking = picking.read(cx);
        (picking.area.clone(), picking.text.clone())
    };
    picking.update(cx, |picking, _| picking.apply = Some(change));
    let typing = text.focus_handle(cx).is_focused(window);
    if !typing && picking.read(cx).written != *hex {
        picking.update(cx, |picking, _| picking.written = hex.clone());
        let next = hex.clone();
        text.update(cx, |text, cx| text.set_value(next, window, cx));
    }
    (area, text)
}

fn picks(picking: &Entity<Picking>, change: OnChange) -> Pick {
    let picking = picking.clone();
    Rc::new(move |to, window, cx| {
        picking.update(cx, |picking, cx| {
            picking.picked = to;
            cx.notify();
        });
        change(&Rgb::from(to).hex(), window, cx);
    })
}

fn hues(id: &ElementId, at: Hsv, pick: Pick) -> impl IntoElement + use<> {
    let hue = at.h.round() % 360.;
    value_slider(part(id, "hue"), "Hue", hue, [0., 359., 1.], format!("{hue}°"))
        .hue(hsla(at.h as f32 / 360., 1., 0.5, 1.))
        .on_change(move |h, window, cx| pick(Hsv { h, ..at }, window, cx))
}

/// Told of each color picked in the panel.
type Pick = Rc<dyn Fn(Hsv, &mut Window, &mut App)>;

/// The square saturation and brightness are picked in.
#[allow(clippy::too_many_arguments)]
fn area(
    id: &ElementId,
    picking: &Entity<Picking>,
    at: Hsv,
    value: Rgb,
    focus: &FocusHandle,
    pick: Pick,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let held = Held::new(part(id, "area"), Some(focus), true, window, cx);
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let dragging = picking.read(cx).dragging;
    let to = move |area: Bounds<Pixels>, at_pointer: gpui_kit::Point<Pixels>| {
        let within = |share: f32| share.clamp(0., 1.) as f64;
        Hsv {
            s: within((at_pointer.x - area.left()) / area.size.width),
            v: within(1. - (at_pointer.y - area.top()) / area.size.height),
            ..at
        }
    };
    let radius = look.radius_md;
    let layer = |angle: f32, color: Hsla| {
        div()
            .absolute()
            .inset_0()
            .rounded(radius)
            .bg(linear_gradient(
                angle,
                linear_color_stop(color, 0.),
                linear_color_stop(color.opacity(0.), 1.),
            ))
    };
    let thumb = {
        let (edge, shadow, color) = (look.on_solid, look.shadow_md.clone(), Hsla::from(value));
        canvas(
            |_, _, _| {},
            move |area, _, window, _| {
                let middle = point(
                    area.left() + area.size.width * at.s as f32,
                    area.top() + area.size.height * (1. - at.v as f32),
                );
                let half = point(px(8.), px(8.));
                let circle = Bounds::from_corners(middle - half, middle + half);
                let radii = Corners::all(px(8.));
                window.paint_drop_shadows(circle, radii, &shadow);
                let dot = gpui_kit::fill(circle, color).corner_radii(radii);
                window.paint_quad(dot.border_widths(px(2.)).border_color(edge));
            },
        )
        .absolute()
        .size_full()
    };
    let follows = {
        let (bounds, picking, pick) = (bounds.clone(), picking.clone(), pick.clone());
        canvas(
            move |area, _, _| bounds.set(area),
            move |area, _, window, _| {
                if !dragging {
                    return;
                }
                let moved = picking.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && moved.read(cx).dragging {
                        pick(to(area, event.position), window, cx);
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        picking.update(cx, |picking, cx| {
                            picking.dragging = false;
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .size_full()
    };
    let percent = |share: f64| (share * 100.).round();
    let (pressed, picks, focused) = (picking.clone(), pick.clone(), focus.clone());
    let square = div()
        .id(held.id.clone())
        .track_focus(&held.focus.clone().tab_stop(true))
        .role(Role::Slider)
        .aria_label("Saturation and brightness")
        .aria_value(format!(
            "Saturation {}%, brightness {}%",
            percent(at.s),
            percent(at.v)
        ))
        .aria_numeric_value(percent(at.s))
        .relative()
        .flex_none()
        .w_full()
        .h(look.control_px(140.))
        .rounded(radius)
        .bg(hsla(at.h as f32 / 360., 1., 0.5, 1.))
        .cursor_crosshair()
        .on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window, cx| {
                window.prevent_default();
                focused.focus(window, cx);
                pressed.update(cx, |picking, cx| {
                    picking.dragging = true;
                    cx.notify();
                });
                picks(to(bounds.get(), event.position), window, cx);
            },
        )
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let stroke = &event.keystroke;
            if let Some(to) = stepped(&stroke.key, stroke.modifiers.shift, at) {
                pick(to, window, cx);
                cx.stop_propagation();
            }
        })
        .child(layer(90., hsla(0., 0., 1., 1.)))
        .child(layer(0., hsla(0., 0., 0., 1.)))
        .child(thumb)
        .child(follows);
    ringed(square, &held, radius)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gray_keeps_the_hue_it_was_picked_with() {
        let picked = Hsv {
            h: 200.,
            s: 0.,
            v: 0.5,
        };
        let gray = Rgb::from(picked);
        assert_eq!(standing(picked, gray).h, 200.);
        // Another gray from elsewhere keeps the hue too, and a color brings its own.
        assert_eq!(standing(picked, Rgb::parse("#101010").unwrap()).h, 200.);
        assert_eq!(standing(picked, Rgb::parse("#ff0000").unwrap()).h, 0.);
    }

    #[test]
    fn keys_step_saturation_and_brightness_within_the_square() {
        let at = Hsv {
            h: 10.,
            s: 0.5,
            v: 0.99,
        };
        assert!((stepped("right", false, at).unwrap().s - 0.51).abs() < 1e-9);
        assert_eq!(stepped("up", true, at).unwrap().v, 1.);
        assert_eq!(stepped("home", false, at).unwrap().s, 0.);
        assert!(stepped("a", false, at).is_none());
    }
}
