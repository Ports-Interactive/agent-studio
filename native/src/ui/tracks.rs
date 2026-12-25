//! What depends on how large it is laid out: `grid-template-columns: repeat(auto-fill, …)`, and what a
//! page binds to its `clientWidth` or `clientHeight`. All go by the size they were laid out at last, and
//! are drawn again, before the frame shows, once that is another.
use gpui_kit::{App, ElementId, Global, IntoElement, Pixels, Size, Styled, Window, canvas, px};
use std::collections::HashMap;

/// How long something was as it was laid out last, and what it was expected to be then.
#[derive(Clone, Copy, Default, PartialEq)]
struct Known {
    long: Option<Pixels>,
    expected: Option<Pixels>,
}

/// The same for the next time each is drawn after it was gone: a page mostly comes back as large as it
/// was left.
#[derive(Default)]
struct Last(HashMap<(ElementId, &'static str), Known>);

impl Global for Last {}

/// As `container_width`, of something that is about to be `expected` wide, or was as much more or less
/// than expected the last time: as the window is made larger or smaller, what goes by it is drawn once
/// for each size.
pub fn container_width_of(
    id: &ElementId,
    expected: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> (Pixels, impl IntoElement + use<>) {
    let of = |size: Size<Pixels>| size.width;
    let (wide, measures) = container_length((id, "width"), of, Some(expected), window, cx);
    (wide.unwrap_or(expected), measures)
}

fn container_length(
    (id, name): (&ElementId, &'static str),
    of: fn(Size<Pixels>) -> Pixels,
    expected: Option<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> (Option<Pixels>, impl IntoElement + use<>) {
    let key = (id.clone(), name);
    let last = cx.default_global::<Last>().0.get(&key).copied();
    let kept = window.use_keyed_state(key.clone(), cx, move |_, _| last.unwrap_or_default());
    let known = *kept.read(cx);
    let taken = match (expected, known.long, known.expected) {
        (Some(now), Some(long), Some(then)) => Some(long + (now - then)),
        _ => known.long.or(expected),
    };
    let measures = canvas(
        move |bounds, window, cx| {
            let long = of(bounds.size);
            // A browser cuts lengths to a 64th of the display's pixels, and what is expected is not.
            let is_right = taken.is_some_and(|taken| (taken - long).abs() < px(0.02));
            let now = Known {
                long: if is_right { taken } else { Some(long) },
                expected,
            };
            if now != known {
                cx.default_global::<Last>().0.insert(key, now);
                kept.update(cx, |kept, _| *kept = now);
            }
            if !is_right {
                window.defer(cx, move |_, cx| kept.update(cx, |_, cx| cx.notify()));
            }
        },
        |_, _, _, _| {},
    );
    (taken, measures.absolute().inset_0())
}
