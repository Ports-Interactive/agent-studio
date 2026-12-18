//! GPUI color, font and value editors. The pointer and keyboard paths share
//! the same HSV model so a gray keeps its last hue and black its saturation.
use super::{
    colors::{BLACK, Color, Hsv, WHITE},
    editor::{Change, Editor, Track},
    panel::{COLORS, button, glyph, height},
    settings::{Number, Role as TextRole},
    themes::DESIGN,
    *,
};
use std::{cell::Cell, rc::Rc};

#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;
#[cfg(target_family = "wasm")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=studioHost)]
    fn has_dropper() -> bool;
    #[wasm_bindgen(js_namespace=studioHost,catch)]
    async fn pick_color() -> Result<JsValue, JsValue>;
}

fn hue(h: f64) -> Color {
    Hsv { h, s: 1., v: 1. }.color()
}
fn gradient(angle: f32, start: u32, end: u32) -> Background {
    linear_gradient(
        angle,
        linear_color_stop(rgba(start), 0.),
        linear_color_stop(rgba(end), 1.),
    )
}
fn coords(bounds: Bounds<Pixels>, point: Point<Pixels>) -> (f64, f64) {
    let fraction =
        |n: Pixels, size: Pixels| f64::from((f32::from(n) / f32::from(size).max(1.)).clamp(0., 1.));
    (
        fraction(point.x - bounds.left(), bounds.size.width),
        fraction(point.y - bounds.top(), bounds.size.height),
    )
}
fn pad_key(mut hsv: Hsv, key: &str, shift: bool) -> Option<Hsv> {
    let step = if shift { 0.1 } else { 0.01 };
    match key {
        "left" => hsv.s -= step,
        "right" => hsv.s += step,
        "up" => hsv.v += step,
        "down" => hsv.v -= step,
        "pageup" => hsv.v += 0.1,
        "pagedown" => hsv.v -= 0.1,
        "home" => hsv.s = 0.,
        "end" => hsv.s = 1.,
        _ => return None,
    }
    hsv.s = hsv.s.clamp(0., 1.);
    hsv.v = hsv.v.clamp(0., 1.);
    Some(hsv)
}
fn slide_key(fraction: f64, key: &str, step: f64) -> Option<f64> {
    let at = match key {
        "left" | "down" => fraction - step,
        "right" | "up" => fraction + step,
        "pageup" => fraction + 10. * step,
        "pagedown" => fraction - 10. * step,
        "home" => 0.,
        "end" => 1.,
        _ => return None,
    };
    Some(at.clamp(0., 1.))
}
fn name_of(key: &str) -> &'static str {
    COLORS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, n)| *n)
        .unwrap_or("Color")
}

fn hit_track(track: Track, name: &'static str, cx: &Context<Studio>) -> Stateful<Div> {
    let measured = Rc::new(Cell::new(Bounds::default()));
    let bound = measured.clone();
    div()
        .id(name)
        .relative()
        .role(Role::Slider)
        .aria_label(name)
        .tab_index(0)
        .focus_visible(|d| d.border_2().border_color(rgb(palette().accent_strong)))
        .cursor_pointer()
        .child(
            canvas(move |b, _, _| bound.set(b), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                let b = measured.get();
                s.look.drag = Some((track, b));
                if track == Track::Pad {
                    s.look.pad_focus.focus(w, cx);
                }
                s.track_to(track, b, e.position, w, cx);
                cx.stop_propagation();
            }),
        )
}

impl Studio {
    #[cfg(target_family = "wasm")]
    pub(super) fn pick_from_screen(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(Editor::Color(key, _)) = self.look.editor else {
            return;
        };
        cx.spawn_in(w, async move |weak, cx| {
            let Some(color) = pick_color()
                .await
                .ok()
                .and_then(|v| v.as_string())
                .and_then(|s| Color::parse(&s))
            else {
                return;
            };
            let _ = weak.update_in(cx, |s, w, cx| {
                if matches!(s.look.editor,Some(Editor::Color(current,_)) if current==key) {
                    s.change_appearance(Change::Color(color), w, cx);
                }
            });
        })
        .detach();
    }

    fn update_hsv(&mut self, hsv: Hsv, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Editor::Color(key, _)) = self.look.editor else {
            return;
        };
        self.look.editor = Some(Editor::Color(key, hsv));
        let value = hsv.color();
        if value.rgb() != self.look.specified(key).rgb() {
            let mode = self.look.current();
            self.look
                .settings
                .edit(mode)
                .set_color(key, Some(Color::from_rgb(value.rgb())));
            self.look
                .input
                .update(cx, |input, cx| input.set_value(value.hex(), w, cx));
            self.refresh_appearance(cx);
            if self.look.drag.is_none() {
                self.persist_appearance(cx);
            }
        } else {
            cx.notify();
        }
    }
    fn update_fraction(&mut self, track: Track, at: f64, w: &mut Window, cx: &mut Context<Self>) {
        match track {
            Track::Contrast => {
                let next = ((at * 2. - 1.) * 10.).round() / 10.;
                if self.look.theme().contrast != next {
                    let mode = self.look.current();
                    self.look.settings.edit(mode).contrast = next;
                    self.refresh_appearance(cx);
                    if self.look.drag.is_none() {
                        self.persist_appearance(cx);
                    }
                }
            }
            Track::Hue => {
                if let Some(Editor::Color(_, mut hsv)) = self.look.editor {
                    hsv.h = (at * 359.).round();
                    self.update_hsv(hsv, w, cx);
                }
            }
            Track::Pad => {}
        }
    }
    fn track_to(
        &mut self,
        track: Track,
        b: Bounds<Pixels>,
        point: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (x, y) = coords(b, point);
        if track == Track::Pad {
            if let Some(Editor::Color(_, hsv)) = self.look.editor {
                self.update_hsv(
                    Hsv {
                        h: hsv.h,
                        s: x,
                        v: 1. - y,
                    },
                    w,
                    cx,
                );
            }
        } else {
            self.update_fraction(track, x, w, cx);
        }
    }
    pub(super) fn capture_look_drag(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let input = cx.weak_entity();
        let up = input.clone();
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, app| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = input.update(app, |s, cx| {
                        if let Some((track, b)) = s.look.drag {
                            if e.pressed_button == Some(MouseButton::Left) {
                                s.track_to(track, b, e.position, w, cx);
                            } else {
                                s.look.drag = None;
                                s.persist_appearance(cx);
                            }
                        }
                    });
                });
                w.on_mouse_event(move |e: &MouseUpEvent, phase, w, app| {
                    if phase != DispatchPhase::Capture || e.button != MouseButton::Left {
                        return;
                    }
                    let _ = up.update(app, |s, cx| {
                        if let Some((track, b)) = s.look.drag {
                            s.track_to(track, b, e.position, w, cx);
                            s.look.drag = None;
                            s.persist_appearance(cx);
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }
    pub(super) fn look_track(
        &self,
        track: Track,
        fraction: f64,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        let mut strip = row()
            .w_full()
            .h(zoom_px(if track == Track::Hue {
                if touch_controls() { 16. } else { 12. }
            } else {
                4.
            }))
            .overflow_hidden()
            .rounded_full()
            .bg(rgb(p.strong));
        let (name, from, to, step, thumb) = if track == Track::Hue {
            for k in 0..6 {
                let h = f64::from(k) * 60.;
                strip = strip.child(div().h_full().flex_1().bg(gradient(
                    90.,
                    hue(h).alpha(1.),
                    hue(h + 60.).alpha(1.),
                )));
            }
            ("Hue", 0., 359., 1., hue(fraction * 359.).rgb())
        } else {
            strip = strip.child(
                div()
                    .h_full()
                    .absolute()
                    .left(relative(fraction.min(0.5) as f32))
                    .w(relative((fraction - 0.5).abs() as f32))
                    .bg(rgb(p.accent_strong)),
            );
            ("Contrast", -1., 1., 0.1, p.accent_strong)
        };
        let value = from + (to - from) * fraction;
        let diameter = zoom_px(if touch_controls() { 22. } else { 16. });
        let thumb = center()
            .absolute()
            .left(relative(fraction as f32))
            .ml(-diameter * fraction as f32)
            .size(diameter)
            .rounded_full()
            .when(track == Track::Hue, |d| {
                d.border_2().border_color(rgb(WHITE.rgb())).shadow_md()
            })
            .bg(rgb(thumb));
        hit_track(track, name, cx)
            .h(height())
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .aria_numeric_value(value)
            .aria_min_numeric_value(from)
            .aria_max_numeric_value(to)
            .aria_numeric_value_step(step)
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if let Some(next) =
                    slide_key(fraction, e.keystroke.key.as_str(), step / (to - from))
                {
                    s.update_fraction(track, next, w, cx);
                    cx.stop_propagation();
                    w.prevent_default();
                }
            }))
            .child(strip)
            .child(thumb)
    }
    fn color_editor(&self, key: &'static str, hsv: Hsv, cx: &Context<Self>) -> Div {
        let p = palette();
        let view = &self.look;
        let name = name_of(key);
        let value = view.specified(key);
        let shown = Color::from_rgb(view.shown[key]);
        let pad = hit_track(Track::Pad, "Saturation and brightness", cx)
            .track_focus(&view.pad_focus)
            .w_full()
            .h(zoom_px(132.))
            .flex_none()
            .rounded(radius(7.))
            .bg(gradient(90., WHITE.alpha(1.), hue(hsv.h).alpha(1.)))
            .aria_numeric_value((hsv.s * 100.).round())
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_value(format!(
                "Saturation {:.0}%, brightness {:.0}%",
                hsv.s * 100.,
                hsv.v * 100.
            ))
            .child(div().absolute().inset_0().rounded(radius(7.)).bg(gradient(
                180.,
                BLACK.alpha(0.),
                BLACK.alpha(1.),
            )))
            .child(
                div()
                    .absolute()
                    .left(relative(hsv.s as f32))
                    .top(relative(1. - hsv.v as f32))
                    .ml(-zoom_px(7.))
                    .mt(-zoom_px(7.))
                    .size(zoom_px(14.))
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(WHITE.rgb()))
                    .shadow_md()
                    .bg(rgb(value.rgb())),
            )
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if let Some(next) =
                    pad_key(hsv, e.keystroke.key.as_str(), e.keystroke.modifiers.shift)
                {
                    s.update_hsv(next, w, cx);
                    cx.stop_propagation();
                    w.prevent_default();
                }
            }));
        let mut entry = row().w_full().gap(zoom_px(5.)).child(
            div().min_w_0().flex_1().child(
                Input::new(&view.input)
                    .aria_label(format!("{name} as text"))
                    .with_size(ControlSize::Size(ui_px(15.))),
            ),
        );
        #[cfg(target_family = "wasm")]
        if has_dropper() {
            entry = entry.child(glyph(
                "dropper",
                "pipette",
                "Pick from the screen",
                Change::Dropper,
                cx,
            ));
        }
        if view.reset(key).is_some() {
            entry = entry.child(glyph(
                "reset-swatch",
                "rotate-ccw",
                "Reset",
                Change::Reset(key),
                cx,
            ));
        }
        let mut body = col()
            .w_full()
            .flex_none()
            .gap(zoom_px(7.))
            .child(pad)
            .child(row().w_full().child(self.look_track(
                Track::Hue,
                (hsv.h.round() % 360.) / 359.,
                cx,
            )))
            .child(entry);
        if key == "accent" {
            let mut choices = row()
                .id("suggested-colors")
                .w_full()
                .flex_wrap()
                .gap(zoom_px(5.))
                .role(Role::Group)
                .aria_label("Suggestions");
            let mode = if p.dark { "dark" } else { "light" };
            for (i, (name, color)) in DESIGN.accents[mode].iter().enumerate() {
                let color = *color;
                let active = value.rgb() == color.rgb();
                let tip = name.clone();
                choices = choices.child(
                    button(("suggestion", i), name.clone(), Change::Color(color), cx)
                        .size(control_px(22.))
                        .bg(rgb(color.rgb()))
                        .rounded_full()
                        .hover(move |d| d.bg(rgb(color.rgb())).opacity(0.85))
                        .when(active, |d| d.child(icon("check", 13., color.ink().rgb())))
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
                );
            }
            body = body.child(choices);
        }
        if shown.rgb() != value.rgb() {
            body = body.child(
                row()
                    .gap(zoom_px(6.))
                    .child(
                        div()
                            .size(control_px(13.))
                            .rounded(radius(4.))
                            .bg(rgb(shown.rgb())),
                    )
                    .child(label(
                        format!("Shown as {} to stay readable", shown.hex()),
                        11.5,
                        p.muted,
                    )),
            );
        }
        body
    }

    fn font_editor(&self, role: TextRole, high: f32, cx: &Context<Self>) -> Div {
        let p = palette();
        let view = &self.look;
        let mut body = col().w_full().gap(zoom_px(10.)).child(
            Input::new(&view.input)
                .aria_label("Find a font")
                .with_size(ControlSize::Size(ui_px(15.))),
        );
        let mut list = col()
            .id("font-options")
            .role(Role::ListBox)
            .aria_label("Fonts")
            .w_full()
            .max_h(px((high * 0.47).min(f32::from(control_px(310.))).max(1.)))
            .overflow_y_scroll()
            .track_scroll(&view.popup_scroll);
        for (i, (key, name)) in view.matches(role, cx).into_iter().enumerate() {
            let current = key == view.settings.fonts[role as usize];
            let active = i == view.font_index;
            list = list.child(
                button(
                    ("font", i),
                    name.to_owned(),
                    Change::Font(role, key.to_owned()),
                    cx,
                )
                .role(Role::ListBoxOption)
                .aria_selected(current)
                .tab_stop(false)
                .h(height())
                .w_full()
                .justify_start()
                .flex_none()
                .px(zoom_px(9.))
                .gap(zoom_px(6.))
                .when(active, |d| d.bg(rgb(p.fill)))
                .child(
                    label(
                        name.to_owned(),
                        13.,
                        if current { p.accent_text } else { p.txt },
                    )
                    .flex_1()
                    .truncate(),
                )
                .when(current, |d| d.child(icon("check", 15., p.accent_strong))),
            );
        }
        body = body.child(
            div()
                .w_full()
                .relative()
                .child(list)
                .child(base::Scrollbar::vertical(&view.popup_scroll)),
        );
        #[cfg(target_family = "wasm")]
        if !view.fonts.listed && fonts::can_list_fonts() {
            body = body.child(
                button("local-fonts", "Device fonts", Change::List, cx)
                    .h(height())
                    .child(label(
                        if view.fonts.listing {
                            "Loading…"
                        } else {
                            "Device fonts"
                        },
                        13.,
                        p.sub,
                    )),
            );
        }
        body
    }

    pub(super) fn look_popup(
        &self,
        editor: Editor,
        width: f32,
        high: f32,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let view = &self.look;
        let (caption, primary, wide) = match editor {
            Editor::Name => ("Theme name", "Save", 310.),
            Editor::Import => ("Import theme", "Import", 465.),
            Editor::ConfirmDelete => ("Delete theme", "Delete", 300.),
            Editor::Font(role) => (role.label(), "", 320.),
            Editor::Number(n) => (
                match n {
                    Number::Size(role) => role.label(),
                    Number::Leading => "Line spacing",
                    Number::Zoom => "Zoom",
                },
                "Apply",
                250.,
            ),
            Editor::Color(key, _) => (name_of(key), "", 285.),
        };
        let field = match editor {
            Editor::Import => div().child(
                Textarea::new(&view.paste)
                    .aria_label("Theme to import")
                    .with_size(ControlSize::Size(ui_px(15.))),
            ),
            Editor::Number(_) | Editor::Name => div().child(
                Input::new(&view.input)
                    .aria_label(caption)
                    .with_size(ControlSize::Size(ui_px(15.))),
            ),
            Editor::Font(role) => self.font_editor(role, high, cx),
            Editor::ConfirmDelete => label(format!("Delete “{}”?", view.theme().name), 13., p.sub),
            Editor::Color(key, hsv) => self.color_editor(key, hsv, cx),
        };
        let wide = (width - 16.).max(1.).min(f32::from(ui_px(wide)));
        let host_bounds = view.scroll.bounds();
        let at = view.anchor - host_bounds.origin;
        let local_x = f32::from(at.x).clamp(8., (width - wide - 8.).max(8.));
        let local_y = f32::from(at.y).clamp(0., high.max(0.));
        let above = local_y > high * 0.5;
        let room = if above { local_y } else { high - local_y };
        let anchored = matches!(editor, Editor::Color(..) | Editor::Font(_))
            && !touch_controls()
            && width > wide * 1.6
            && room >= f32::from(ui_px(310.));
        let max = ((if anchored { room } else { high }) - 14.).max(1.);
        let mut form = col()
            .id("look-field")
            .w(px(wide))
            .max_h(px(max))
            .overflow_y_scroll()
            .role(Role::Dialog)
            .aria_label(caption)
            .occlude()
            .tab_group()
            .track_focus(&view.popup_focus)
            .tab_stop(false)
            .p(zoom_px(14.))
            .gap(zoom_px(11.))
            .bg(rgb(p.overlay))
            .rounded(radius(12.))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .shadow_lg()
            .child(
                row()
                    .w_full()
                    .flex_none()
                    .child(title(caption, 14., p.txt))
                    .child(fill_space())
                    .child(glyph("close-editor", "x", "Close", Change::Close, cx)),
            )
            .child(field.flex_none());
        if let Some(error) = view.error {
            form = form.child(
                label(error, 12., token("danger"))
                    .id("look-error")
                    .role(Role::Alert),
            );
        }
        if !primary.is_empty() {
            let deleting = matches!(editor, Editor::ConfirmDelete);
            let (bg, fg) = if deleting {
                (token("danger-solid"), token("on-solid"))
            } else {
                (p.accent, p.accent_fg)
            };
            form = form.child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(zoom_px(8.))
                    .flex_none()
                    .child(
                        button("cancel", "Cancel", Change::Close, cx)
                            .h(height())
                            .px(zoom_px(10.))
                            .child(label("Cancel", 13., p.sub)),
                    )
                    .child(
                        button("save", primary, Change::Save, cx)
                            .h(height())
                            .px(zoom_px(12.))
                            .bg(rgb(bg))
                            .hover(move |d| d.bg(rgb(bg)).opacity(0.9))
                            .child(title(primary, 13., fg)),
                    ),
            );
        }
        let shade = div()
            .absolute()
            .inset_0()
            .id("close-look-popup")
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.close_editor(w, cx);
                    cx.stop_propagation();
                }),
            );
        let host = center().absolute().inset_0().child(shade);
        if anchored {
            host.child(form.absolute().left(px(local_x)).map(|d| {
                if above {
                    d.bottom(px(high - local_y + 6.))
                } else {
                    d.top(px(local_y + 6.))
                }
            }))
        } else {
            host.child(form)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Hsv, coords, pad_key, point, px, size, slide_key};
    #[test]
    fn saturation_keeps_hue_and_clamps_beyond_the_captured_area() {
        let b = Bounds::new(point(px(40.), px(80.)), size(px(120.), px(50.)));
        assert_eq!(coords(b, point(px(2.), px(180.))), (0., 1.));
        assert_eq!(coords(b, point(px(100.), px(105.))), (0.5, 0.5));
        let hsv = Hsv {
            h: 180.,
            s: 0.,
            v: 1.,
        };
        let changed = pad_key(hsv, "right", true).unwrap();
        assert_eq!(changed.h, 180.);
        assert_eq!(changed.s, 0.1);
        assert_eq!(pad_key(changed, "up", false).unwrap().v, 1.);
        assert_eq!(slide_key(0.99, "right", 0.05), Some(1.));
    }
}
