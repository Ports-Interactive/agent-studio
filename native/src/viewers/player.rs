//! A sound as the design has it (docs/REVAMP.md, Chat): what plays it, how far it is in a wave, and its
//! time. One strip shows it in the chat, in the panel and in the viewer. The wave is drawn of the
//! sound's name, not of what is heard: it says how far the sound is, and is what moves that.
use super::{
    card::{Act, fails, own_keys},
    media_time,
    sound::Sound,
};
use crate::{
    kit::{El, el, ib_of, icon},
    ui::part,
    web::web_view,
};
use gpui_kit::{
    App, Bounds, DispatchPhase, Entity, InteractiveElement as _, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, StatefulInteractiveElement as _,
    Styled as _, Window, canvas,
};
use std::{cell::Cell, rc::Rc, time::Duration};

/// How many bars a wave has.
const BARS: usize = 42;

/// How high the bar `at` of the wave of a sound stands, in percent, which `own` makes its own.
fn high(at: usize, own: f64) -> f64 {
    let at = at as f64 + own;
    16. + 74. * ((at * 0.7).sin() * (at * 0.23).cos()).abs()
}

/// A number from 0 to 40 of a sound's name.
fn own_of(name: &str) -> f64 {
    let sum = name.bytes().fold(7u32, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(byte.into())
    });
    f64::from(sum % 40)
}

/// How many bars of a sound `length` long were heard at `time`.
fn heard(time: f64, length: f64) -> usize {
    ((time / length * BARS as f64).round() as usize).min(BARS)
}

/// How long a sound takes until another bar of it was heard, or its next second.
fn until_it_moves(time: f64, length: f64) -> Duration {
    let second = 1. - time.fract();
    let bar = length / BARS as f64;
    let next = (heard(time, length) as f64 + 0.5) * bar - time;
    let next = if next > 0. { next } else { bar };
    // No more often than a display that shows sixty frames a second.
    Duration::from_secs_f64(second.min(next).max(1. / 60.))
}

/// Where a press at `x` of a wave `wide` long is in the sound.
fn time_at(x: Pixels, wide: Pixels, length: f64) -> f64 {
    let share = x.as_f32() / wide.as_f32().max(1.);
    f64::from(share.clamp(0., 1.)) * length
}

fn play_button(sound: &Entity<Sound>, cx: &App) -> El {
    let state = sound.read(cx);
    let (glyph, act) = match state.plays() {
        true => ("pause", "Pause"),
        false => ("play", "Play"),
    };
    let (pressed, near) = (sound.clone(), sound.clone());
    el("button.go.round")
        .key(part(&state.kept.element("sound"), "play"))
        .says(format!("{act} {}", state.name()))
        .child(icon(glyph, 16.))
        .on_hover(move |over, _, cx| near.update(cx, |sound, cx| sound.point(*over, cx)))
        .press(move |_, _, cx| pressed.update(cx, Sound::toggle))
}

/// How far a sound is, which a press, a drag and the keys change.
fn wave(sound: &Entity<Sound>, window: &mut Window, cx: &mut App) -> El {
    let now = cx.background_executor().now();
    let state = sound.read(cx);
    let id = part(&state.kept.element("sound"), "track");
    let (time, length, plays) = (state.time(now), state.length(), state.plays());
    let name = state.name().clone();
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle());
    let focus = focus.read(cx).clone().tab_stop(length.is_some());
    let dragged = window.use_keyed_state(part(&id, "dragged"), cx, |_, _| false);
    let (is_dragged, grab) = (*dragged.read(cx), dragged.clone());
    let lies = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let (placed, ticks) = (lies.clone(), sound.clone());
    let follows = sound.clone();
    // While it is dragged it follows the pointer wherever that goes, until it lets go.
    let drags = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let Some(length) = length.filter(|_| is_dragged) else {
                return;
            };
            let moving = dragged.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && *moving.read(cx) {
                    let to = time_at(event.position.x - area.left(), area.size.width, length);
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
    );
    let place = match length {
        Some(length) => format!("{} of {}", media_time::text(time), media_time::text(length)),
        None => media_time::text(time),
    };
    let on = length.map_or(0, |length| heard(time, length));
    let own = own_of(&name);
    let bars = (0..BARS).map(|at| {
        el("i")
            .class_if(at < on, "on")
            .style(format!("height:{:.1}%", high(at, own)))
    });
    let (pressed, keyed) = (sound.clone(), sound.clone());
    let wave = el("span.wave")
        .key(id)
        .role("slider")
        .says(format!("Position in {name}"))
        .attr_if(length.is_some(), "data-knows")
        .aria_value(place)
        .aria_numeric_value(time)
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(length.unwrap_or(0.))
        .focused_by(&focus)
        .lies(move |bounds, _, cx| {
            placed.set(bounds);
            if let Some(length) = length.filter(|_| plays) {
                let after = until_it_moves(time, length);
                ticks.update(cx, |sound, cx| sound.moves_in(after, cx));
            }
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
        });
    let wave = match length {
        Some(length) => {
            wave.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                let area = lies.get();
                let to = time_at(event.position.x - area.left(), area.size.width, length);
                pressed.update(cx, |sound, cx| sound.seek(to, cx));
                grab.update(cx, |dragged, cx| {
                    *dragged = true;
                    cx.notify();
                });
            })
        }
        None => wave,
    };
    wave.children(bars.collect::<Vec<_>>())
        .still(drags.absolute().inset_0())
}

/// A sound with all that can be done with it, and below it why it cannot play.
fn strip(sound: &Entity<Sound>, expand: Option<Act>, window: &mut Window, cx: &mut App) -> Vec<El> {
    sound.update(cx, |sound, cx| sound.near(cx));
    let now = cx.background_executor().now();
    let state = sound.read(cx);
    let id = state.kept.element("sound");
    let (name, muted, error) = (
        state.name().clone(),
        state.is_muted(),
        state.error().cloned(),
    );
    let page = state.page().cloned();
    let small = match (state.is_reading(), state.length()) {
        (true, _) => el("small")
            .role("status")
            .says("Loading")
            .child(el("i.light.work"))
            .child("Loading"),
        (_, Some(length)) => el("small").key(part(&id, "time")).child(format!(
            "{} / {}",
            media_time::text(state.time(now)),
            media_time::text(length)
        )),
        (_, None) => el("small").child(crate::format::bytes(state.kept.file.bytes)),
    };
    let mutes = sound.clone();
    let (glyph, act) = match muted {
        true => ("volume-x", "Unmute"),
        false => ("volume-2", "Mute"),
    };
    let mute = ib_of(glyph, 14., act)
        .key(part(&id, "mute"))
        .says(format!("{act} {name}"))
        .press(move |_, _, cx| mutes.update(cx, Sound::toggle_mute));
    let expand = expand.map(|expand| {
        ib_of("maximize-2", 14., "As large as the window")
            .key(part(&id, "expand"))
            .press(move |_, window, cx| expand(window, cx))
    });
    // The page that plays it, which needs a place on screen and shows nothing.
    let heard = page.map(|page| el("i.heard").put(web_view(&page).uncovered()));
    let row = el("div.sound")
        .key(part(&id, "strip"))
        .child(play_button(sound, cx))
        .child(wave(sound, window, cx))
        .child(small)
        .child(mute)
        .children(expand)
        .children(heard);
    let again = sound.clone();
    let failed = error.map(|error| {
        fails(error, part(&id, "retry"), move |window, cx| {
            again.update(cx, |sound, cx| sound.retry(window, cx));
        })
        .style("justify-content:flex-start;padding:0")
    });
    [Some(row), failed].into_iter().flatten().collect()
}

/// The card of a sound in the chat, with what it is called.
pub fn card(sound: &Entity<Sound>, expand: Act, window: &mut Window, cx: &mut App) -> El {
    let shown = strip(sound, Some(expand), window, cx);
    let state = sound.read(cx);
    let name = el("p.said")
        .title(state.detail())
        .child(state.name().clone());
    el("div.shows").children(shown).child(name)
}

/// The same alone, at full size.
pub fn large(sound: &Entity<Sound>, window: &mut Window, cx: &mut App) -> El {
    el("div.shows")
        .occlude()
        .children(strip(sound, None, window, cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::px;

    #[test]
    fn a_press_lands_where_the_wave_shows_it() {
        let at = |x: f32| time_at(px(x), px(200.), 100.);
        assert_eq!((at(0.), at(100.), at(200.)), (0., 50., 100.));
        assert_eq!((at(-40.), at(400.)), (0., 100.));
    }

    #[test]
    fn it_is_drawn_again_as_its_place_shows_as_another() {
        // Four minutes and twelve seconds are six seconds a bar: it is the next second that shows first.
        assert_eq!(heard(0., 252.), 0);
        assert_eq!((heard(3.1, 252.), heard(252., 252.)), (1, BARS));
        assert_eq!(until_it_moves(0.25, 252.).as_millis(), 750);
        assert_eq!(until_it_moves(2.5, 252.).as_millis(), 500);
        // A short sound no more often than sixty times a second.
        assert_eq!(until_it_moves(0., 0.5).as_millis(), 16);
    }
}
