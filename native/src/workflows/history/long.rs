//! What a run was given or made, as text that may be long (`.output`): its beginning at first, all of
//! it once asked for, in a box of its own that scrolls.
use super::History;
use crate::{
    chat::{
        Piece,
        column::{Handle, Lies, Messages, column},
    },
    look::{HasLook, Tokens},
    ui::{Button, Kind, TextStyles, scroll_box, selectable, spoken_heading},
};
use gpui_kit::{
    AnyElement, App, Div, Entity, FontWeight, IntoElement, ParentElement, SharedString, Stateful,
    Styled, Window, base::ScrollbarHandle, div, linear_color_stop, linear_gradient, px,
};
use std::{ops::Range, rc::Rc};

/// How many letters show until all of them are asked for.
const FIRST: usize = 600;
/// How high the box gets before it scrolls.
const HIGHEST: f32 = 420.;
/// Text longer than this is laid out in parts about as long, and only those in sight.
const PART: usize = 16_000;

/// The first `count` letters of `text`, as a page counts them.
fn beginning(text: &str, count: usize) -> &str {
    agent_studio_core::workflows::js::head(text, count)
}

/// Where a long text is divided, each part ending with a line where it has any.
fn parts(text: &str) -> Vec<Range<usize>> {
    let mut parts = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let mut to = (from + PART).min(text.len());
        while !text.is_char_boundary(to) {
            to += 1;
        }
        if to < text.len()
            && let Some(line) = text[from..to].rfind('\n')
        {
            to = from + line + 1;
        }
        parts.push(from..to);
        from = to;
    }
    parts
}

fn set(look: &Tokens) -> Div {
    div()
        .font(look.code.font(FontWeight(400.)))
        .sized(look.text_xs, look)
        .text_color(look.text)
}

/// The parts of a long text as its column asks for them.
struct Parts {
    id: SharedString,
    text: SharedString,
    parts: Rc<Vec<Range<usize>>>,
}

impl Messages for Parts {
    fn generation(&self, _: usize, _: &SharedString, _: &mut App) -> u64 {
        self.text.len() as u64
    }

    fn pieces(&self, at: usize, id: &SharedString, _: &mut Window, _: &mut App) -> Vec<Piece> {
        let range = self.parts[at].clone();
        // The line it ends with ends where the next part begins.
        let text = self.text[range].strip_suffix('\n');
        let text = text
            .unwrap_or(&self.text[self.parts[at].clone()])
            .to_owned();
        let (name, text) = (id.clone(), SharedString::from(text));
        let named = SharedString::from(format!("{}/{name}", self.id));
        vec![Piece::new(name, 0, move |_, cx| {
            let look = cx.look();
            set(&look)
                .child(selectable(named.clone(), text.clone()))
                .into_any_element()
        })]
    }
}

/// A box of `text`, whole, which scrolls where it is higher than it gets.
fn whole(id: &SharedString, text: &SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    if text.len() <= PART {
        return scroll_box(id.clone())
            .max_h(px(HIGHEST))
            .child(set(&look).px(px(10.)).py(px(8.)).child(selectable(
                SharedString::from(format!("{id}/text")),
                text.clone(),
            )))
            .into_any_element();
    }
    let kept = window.use_keyed_state((id.clone().into(), "parts"), cx, |_, _| {
        (
            Handle::from_the_beginning(),
            0,
            Rc::<Vec<Range<usize>>>::default(),
        )
    });
    kept.update(cx, |(handle, length, divided), _| {
        if *length != text.len() {
            *length = text.len();
            *divided = Rc::new(parts(text));
            let names = (0..divided.len()).map(|at| (SharedString::from(at.to_string()), 4000.));
            handle.set_messages(names);
        }
    });
    let (handle, parts) = {
        let (handle, _, parts) = kept.read(cx);
        (handle.clone(), parts.clone())
    };
    let high = handle.content_size().height.min(px(HIGHEST));
    let messages = Rc::new(Parts {
        id: id.clone(),
        text: text.clone(),
        parts,
    });
    let lies = Lies {
        widest: px(f32::MAX),
        aside: px(10.),
        above: px(8.),
        below: px(8.),
    };
    div()
        .w_full()
        .h(high.max(px(HIGHEST / 2.)))
        .child(column(id.clone(), &handle, messages, lies, false))
        .into_any_element()
}

/// `text` under the name `id`, its beginning alone while it is long and nobody asked for all of it.
pub fn long(
    history: &Entity<History>,
    id: SharedString,
    text: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if text.is_empty() {
        return None;
    }
    let look = cx.look();
    let first = beginning(text, FIRST);
    let is_long = first.len() < text.len();
    let shows_all = history.read(cx).whole.contains(&id);
    let clipped = is_long && !shows_all;
    let shown = match clipped {
        true => first.to_owned().into(),
        false => text.clone(),
    };
    let words = whole(&id, &shown, window, cx);
    // Its end fades where there is more.
    let clear = look.surface_1.opacity(0.);
    let fades = clipped.then(|| {
        div().absolute().inset_0().bg(linear_gradient(
            180.,
            linear_color_stop(clear, 0.7),
            linear_color_stop(look.surface_1, 1.),
        ))
    });
    let boxed = div()
        .relative()
        .flex_none()
        .min_w(px(0.))
        .rounded(look.radius_md)
        .bg(look.code_bg)
        .overflow_hidden()
        .child(words)
        .children(fades);
    let (toggles, name) = (history.clone(), id.clone());
    let more = is_long.then(|| {
        let words = if shows_all { "Show less" } else { "Show all" };
        let button = Button::new(SharedString::from(format!("{id}/more")), words)
            .kind(Kind::Text)
            .on_click(move |_, _, cx| {
                toggles.update(cx, |history, cx| history.show_whole(&name, cx));
            });
        div().flex().flex_none().child(button)
    });
    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .min_w(px(0.))
            .gap(px(6.))
            .child(boxed)
            .children(more)
            .into_any_element(),
    )
}

/// A quiet name over such a text (`h4`).
pub fn heading(name: &'static str, look: &Tokens) -> Stateful<Div> {
    spoken_heading(name)
        .flex_none()
        .mt(px(2.))
        .sized(look.text_xs, look)
        .weight(500.)
        .letter_spacing(look.tracking_tight, look)
        .text_color(look.text_muted)
        .child(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_divided_at_its_lines() {
        let line = "a".repeat(99);
        let text = vec![line; 1000].join("\n");
        let divided = parts(&text);
        assert!(divided.len() > 5);
        let whole: String = divided.iter().map(|range| &text[range.clone()]).collect();
        assert_eq!(whole, text, "nothing of it is lost");
        let ends = divided.iter().rev().skip(1);
        assert!(
            ends.clone()
                .all(|range| text[range.clone()].ends_with('\n'))
        );
        assert!(divided.iter().all(|range| range.len() <= PART));
        // A single line is divided between its letters.
        let single = "é".repeat(PART);
        let divided = parts(&single);
        let whole: String = divided.iter().map(|range| &single[range.clone()]).collect();
        assert_eq!(whole, single);
        assert!(parts("").is_empty());
    }
}
