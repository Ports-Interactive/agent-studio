//! The controls of a sound (AudioView.svelte): small in its card in the chat, and larger on a panel of
//! its own in the viewer, which is dark in every theme.
use super::{
    card::{Figures, Tone, file_card, own_keys, retry},
    media_time,
    sound::Sound,
};
use crate::{
    look::{HasLook, Tokens},
    motion::{EASE, fading, moving},
    ui::{
        Held, TextStyles, Touchable, at_scale, icon, measured, part, ringed, shows_focus, spinner,
        spoken_state, touch,
    },
    web::web_view,
};
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Corners, CursorStyle, DispatchPhase, ElementId, Entity,
    HitboxBehavior, Hsla, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Role, SharedString, Styled, Window, base, canvas, div,
    fill, point, prelude::*, px, svg,
};
use std::{cell::Cell, rc::Rc, time::Duration};

/// The colors and lengths of a player.
struct Shape {
    large: bool,
    thumb: f32,
    line: f32,
    fill: Hsla,
    ring: Hsla,
    track: Hsla,
}

impl Shape {
    fn new(large: bool, look: &Tokens) -> Self {
        match large {
            true => Self {
                large,
                thumb: 14.,
                line: 6.,
                fill: look.accent,
                ring: look.accent,
                track: look.viewer_control_hover,
            },
            false => Self {
                large,
                thumb: 12.,
                line: 4.,
                fill: look.accent_strong,
                ring: look.focus_ring,
                track: look.border_strong,
            },
        }
    }
}

/// How long a sound takes until it shows somewhere else on a line `wide` pixels of the display, or
/// at its next second.
fn until_it_moves(time: f64, length: f64, wide: f64) -> Duration {
    let second = 1. - time.fract();
    let pixel = length / wide.max(1.);
    // No more often than a display that shows sixty frames a second.
    Duration::from_secs_f64(second.min(pixel).max(1. / 60.))
}

fn play_button(
    sound: &Entity<Sound>,
    id: ElementId,
    shape: &Shape,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let state = sound.read(cx);
    let (plays, reads, name) = (state.plays(), state.is_reading(), state.name().clone());
    let held = Held::new(id, None, true, window, cx);
    sound.update(cx, |sound, cx| sound.point(held.hovered(), cx));
    let (background, color) = match held.hovered() {
        true => (look.accent_hover, look.text),
        false => (look.accent, look.accent_fg),
    };
    let background = fading(&held.id, "background", background, window, cx);
    let color = fading(&held.id, "color", color, window, cx);
    let (side, glyph) = if shape.large { (48., 22.) } else { (32., 15.) };
    let side = look.control_px(side);
    let mark = |file: &'static str| {
        svg()
            .path(file)
            .flex_none()
            .size(look.control_px(glyph))
            .text_color(color)
    };
    let mark = match (reads, plays) {
        (true, _) => spinner(glyph, color, cx).into_any_element(),
        (_, true) => mark("marks/pause.svg").into_any_element(),
        // A triangle's weight sits left of its box, so it moves right to look centred.
        (_, false) => div()
            .relative()
            .left(px(1.))
            .child(mark("marks/play.svg"))
            .into_any_element(),
    };
    let act = if plays { "Pause" } else { "Play" };
    let sound = sound.clone();
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(format!("{act} {name}"))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(side)
        .rounded_full()
        .bg(background)
        .cursor_pointer()
        .on_click(move |_, _, cx| sound.update(cx, Sound::toggle))
        .child(mark);
    ringed(button, &held, side / 2.).into_any_element()
}

fn mute_button(
    sound: &Entity<Sound>,
    id: ElementId,
    shape: &Shape,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let state = sound.read(cx);
    let (muted, name) = (state.is_muted(), state.name().clone());
    let held = Held::new(id, None, true, window, cx);
    let (rest, lit, over) = match shape.large {
        true => (
            look.viewer_text_muted,
            look.viewer_text,
            look.viewer_control_hover,
        ),
        false => (look.text_muted, look.text, look.hover),
    };
    let (color, background) = match held.hovered() {
        true => (lit, over),
        false => (rest, over.opacity(0.)),
    };
    let color = fading(&held.id, "color", color, window, cx);
    let background = fading(&held.id, "background", background, window, cx);
    let (side, glyph) = if shape.large { (36., 18.) } else { (28., 14.) };
    let (glyph_name, act) = match muted {
        true => ("volume-x", "Unmute"),
        false => ("volume-2", "Mute"),
    };
    let sound = sound.clone();
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(format!("{act} {name}"))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(look.control_px(side))
        .rounded(look.radius_sm)
        .bg(background)
        .cursor_pointer()
        .on_click(move |_, _, cx| sound.update(cx, Sound::toggle_mute))
        .child(icon(glyph_name, glyph).color(color));
    ringed(button, &held, look.radius_sm).into_any_element()
}

/// Where a press at `x` of a line `wide` long is in the sound, whose thumb is `thumb` wide.
fn time_at(x: Pixels, wide: Pixels, thumb: f32, length: f64) -> f64 {
    let share = (x.as_f32() - thumb / 2.) / (wide.as_f32() - thumb).max(1.);
    f64::from(share.clamp(0., 1.)) * length
}

/// The line a sound goes along, which a press, a drag and the keys move it on.
fn track(
    sound: &Entity<Sound>,
    id: ElementId,
    shape: &Shape,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let now = cx.background_executor().now();
    let state = sound.read(cx);
    let (time, length) = (state.time(now), state.length());
    let name = state.name().clone();
    let touched = touch(&id, window, cx);
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle());
    let focus = focus.read(cx).clone().tab_stop(length.is_some());
    let dragged = window.use_keyed_state(part(&id, "dragged"), cx, |_, _| false);
    let (is_dragged, grab) = (*dragged.read(cx), dragged.clone());
    let share = length.map_or(0., |length| (time / length).min(1.) as f32);
    let grown = match (length, touched.read(cx).hovered) {
        (None, _) => 0.,
        (_, true) => 1.2,
        _ => 1.,
    };
    let quick = look.duration_fast;
    let grown = moving(&id, "thumb", grown, quick, look.ease_out, window, cx);
    let rings = if shows_focus(&focus, window) { 1. } else { 0. };
    let rings = moving(&id, "ring", rings, quick, EASE, window, cx);
    let (thumb, line) = (shape.thumb, shape.line);
    let (color, back) = (shape.fill, shape.track);
    let ring = BoxShadow {
        color: shape.ring.opacity(rings),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(3.),
        inset: false,
    };
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let (placed, ticks, follows) = (bounds.clone(), sound.clone(), sound.clone());
    let drawn = canvas(
        move |area, window, cx| {
            placed.set(area);
            if let Some(length) = length.filter(|_| ticks.read(cx).plays()) {
                let wide = area.size.width.as_f32() * window.scale_factor();
                let after = until_it_moves(time, length, f64::from(wide));
                ticks.update(cx, |sound, cx| sound.moves_in(after, cx));
            }
            window.insert_hitbox(area, HitboxBehavior::Normal)
        },
        move |area, hitbox, window, _| {
            if length.is_some() {
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            }
            let (half, middle) = (px(thumb / 2.), area.center().y);
            let along = Bounds::from_corners(
                point(area.left() + half, middle - px(line / 2.)),
                point(area.right() - half, middle + px(line / 2.)),
            );
            let round = px(line / 2.);
            window.paint_quad(fill(along, back).corner_radii(round));
            let far = along.size.width * share;
            if far > px(0.) {
                let mut filled = along;
                filled.size.width = far;
                // Cut where it ends, but at the line's own end.
                let ends = (round - (along.size.width - far)).max(px(0.));
                let corners = Corners {
                    top_left: round.min(far),
                    bottom_left: round.min(far),
                    top_right: ends,
                    bottom_right: ends,
                };
                window.paint_quad(fill(filled, color).corner_radii(corners));
            }
            let wide = area.size.width - px(thumb);
            let at = point(area.left() + half + wide * share, middle);
            let half = half * grown;
            let circle = Bounds::from_corners(at - point(half, half), at + point(half, half));
            if rings > 0. {
                window.paint_drop_shadows(circle, Corners::all(half), &[ring]);
            }
            window.paint_quad(fill(circle, color).corner_radii(half));
            let Some(length) = length.filter(|_| is_dragged) else {
                return;
            };
            // A drag follows the pointer wherever it goes, until it lets go.
            let moving = dragged.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && *moving.read(cx) {
                    let x = event.position.x - area.left();
                    let to = time_at(x, area.size.width, thumb, length);
                    follows.update(cx, |sound, cx| sound.seek(to, cx));
                    cx.stop_propagation();
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    dragged.update(cx, |dragged, cx| {
                        *dragged = false;
                        cx.notify();
                    });
                }
            });
        },
    )
    .absolute()
    .inset_0();
    let place = match length {
        Some(length) => format!("{} of {}", media_time::text(time), media_time::text(length)),
        None => media_time::text(time),
    };
    let (pressed, keyed) = (sound.clone(), sound.clone());
    div()
        .id(id)
        .touches(&touched)
        .track_focus(&focus)
        .role(Role::Slider)
        .aria_label(format!("Position in {name}"))
        .aria_value(place)
        .aria_numeric_value(time)
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(length.unwrap_or(0.))
        .relative()
        .flex_1()
        .min_w(px(48.))
        .h(px(24.))
        .when_some(length, |this, length| {
            this.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                let area = bounds.get();
                let x = event.position.x - area.left();
                let to = time_at(x, area.size.width, thumb, length);
                pressed.update(cx, |sound, cx| sound.seek(to, cx));
                grab.update(cx, |dragged, cx| {
                    *dragged = true;
                    cx.notify();
                });
            })
        })
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let key = event.keystroke.key.as_str();
            keyed.update(cx, |sound, cx| {
                if key == "space" {
                    sound.toggle(cx);
                    return cx.stop_propagation();
                }
                let now = cx.background_executor().now();
                let to = sound
                    .length()
                    .and_then(|length| media_time::after(key, sound.time(now), length));
                if let Some(to) = to {
                    sound.seek(to, cx);
                    cx.stop_propagation();
                }
            });
            own_keys(event, window, cx);
        })
        .child(drawn)
        .into_any_element()
}

/// A sound's controls, and why it cannot play below them.
fn controls(
    sound: &Entity<Sound>,
    large: bool,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    sound.update(cx, |sound, cx| sound.near(cx));
    let look = cx.look();
    let shape = Shape::new(large, &look);
    let now = cx.background_executor().now();
    let state = sound.read(cx);
    let id = match large {
        true => state.kept.element("sound-large"),
        false => state.kept.element("sound"),
    };
    let (time, length) = (state.time(now), state.length());
    let (page, error) = (state.page().cloned(), state.error().cloned());
    let (size, color) = match large {
        true => (look.text_sm, look.viewer_text_muted),
        false => (look.text_xs, look.text_muted),
    };
    // Room for 0:00 on both sides, so that the line keeps its length as the numbers change.
    let place = |name: &'static str, text: String| {
        let digits = SharedString::from(text);
        measured(
            name,
            div()
                .flex_none()
                .min_w(four_figures(size, &look, window))
                .text_center()
                .figures(&look)
                .sized(size, &look)
                .child(digits),
        )
    };
    let here = place("sound/time", media_time::text(time));
    let whole = place(
        "sound/length",
        length.map(media_time::text).unwrap_or_default(),
    );
    let row = div()
        .flex()
        .items_center()
        .gap(px(if large { 12. } else { 10. }))
        .w_full()
        .min_w(px(0.))
        .text_color(color)
        .child(play_button(sound, part(&id, "play"), &shape, window, cx))
        .child(here)
        .child(track(sound, part(&id, "track"), &shape, window, cx))
        .child(whole)
        .child(mute_button(sound, part(&id, "mute"), &shape, window, cx))
        // The page that plays it, which needs a place on screen and shows nothing.
        .children(page.map(|page| {
            let under = if large { panel(&look) } else { look.bg };
            div()
                .absolute()
                .size(px(1.))
                .top(px(8.))
                .left(px(28.))
                .child(web_view(&page).on(under))
        }));
    let mut shown = vec![row.into_any_element()];
    if let Some(error) = error {
        let again = sound.clone();
        let tone = if large { Tone::Viewer } else { Tone::Chat };
        let again = retry(part(&id, "retry"), move |window, cx| {
            again.update(cx, |sound, cx| sound.retry(window, cx));
        });
        shown.push(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .when(large, |this| this.justify_center())
                .text_color(look.danger)
                .sized(look.text_xs, &look)
                .child(spoken_state(part(&id, "error"), error.clone(), true).child(error))
                .child(again.tone(tone))
                .into_any_element(),
        );
    }
    shown
}

/// The color of a player's panel, as it is over the scrim: its shadow would show through the glass it
/// is on a page.
fn panel(look: &Tokens) -> Hsla {
    let scrim = Hsla {
        a: 1.,
        ..look.viewer_scrim
    };
    scrim.blend(look.viewer_control)
}

/// `4ch`: the width of four zeros.
fn four_figures(size: Pixels, look: &Tokens, window: &Window) -> Pixels {
    let font = look.interface.font(gpui_kit::FontWeight(400.));
    let texts = window.text_system();
    let font = texts.resolve_font(&font);
    texts.ch_advance(font, size).unwrap_or(size * 0.6) * 4.
}

/// The card of a sound in the chat.
pub fn card(
    sound: &Entity<Sound>,
    expand: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let state = sound.read(cx);
    let id = state.kept.element("sound-card");
    let (name, detail) = (state.name().clone(), state.detail());
    let shown = controls(sound, false, window, cx);
    file_card(id, "audio-lines", name, detail, expand)
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(6.))
                .pt(px(8.))
                .pr(px(10.))
                .pb(px(8.))
                .pl(px(8.))
                .rounded(look.radius_xs)
                .bg(look.bg)
                .children(shown),
        )
        .into_any_element()
}

/// The same player, larger, alone on its panel.
pub fn large(sound: &Entity<Sound>, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let state = sound.read(cx);
    let (plays, id) = (state.plays(), state.kept.element("sound-panel"));
    let shown = controls(sound, true, window, cx);
    let grown = if plays { 1.06 } else { 1. };
    let mark = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(96.))
        .rounded_full()
        .bg(look.accent_soft)
        .child(icon("audio-lines", 40.).unscaled().color(look.accent));
    let grown = moving(
        &id,
        "mark",
        grown,
        look.duration_slow,
        look.ease_out,
        window,
        cx,
    );
    div()
        .id(id)
        .occlude()
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(28.))
        .w_full()
        .max_w(px(560.))
        .pt(px(40.))
        .px(px(28.))
        .pb(px(28.))
        .border_1()
        .border_color(look.viewer_border)
        .rounded(look.radius_2xl)
        .bg(panel(&look))
        .shadow(look.shadow_xl.clone())
        .child(at_scale(grown, mark))
        .children(shown)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_lands_where_the_line_shows_it() {
        let at = |x: f32| time_at(px(x), px(212.), 12., 100.);
        assert_eq!(at(6.), 0.);
        assert_eq!(at(106.), 50.);
        assert_eq!(at(206.), 100.);
        assert_eq!((at(-40.), at(400.)), (0., 100.));
    }

    #[test]
    fn it_is_drawn_again_as_its_place_shows_as_another() {
        let ms = |time, length, wide| until_it_moves(time, length, wide).as_millis();
        // A minute over 600 pixels moves ten a second, and one of an hour once a second.
        assert_eq!(ms(0.5, 60., 600.), 100);
        assert_eq!(ms(0.25, 3600., 600.), 750);
        // A short sound no more often than sixty times a second.
        assert_eq!(ms(0., 1., 600.), 16);
    }
}
