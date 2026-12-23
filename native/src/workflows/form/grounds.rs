//! What lies behind a text's values, whose corners are round and which are as high as its letters
//! rather than its lines (`.value` of TemplateField.svelte): Kit draws neither.
use gpui_kit::{
    Bounds, Entity, Hsla, IntoElement, Pixels, Styled, Window, base::input::TextareaState, canvas,
    fill, px,
};
use std::ops::Range;

/// The corners of what lies behind a value.
const RADIUS: Pixels = px(3.);

/// Draws each color behind its part of `text`, in the lines this very frame lays out: this has to
/// stand before the text it lies under.
pub fn grounds(
    text: &Entity<TextareaState>,
    values: Vec<(Range<usize>, Hsla)>,
) -> impl IntoElement + use<> {
    let text = text.clone();
    canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            let state = text.read(cx);
            let written = state.value();
            for (place, color) in values {
                for part in rows(state, &written, place) {
                    let bounds = letters(part, window);
                    window.paint_quad(fill(bounds, color).corner_radii(RADIUS));
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// Where the part `place` of `written` stands, a box for each row it goes over.
fn rows(state: &TextareaState, written: &str, place: Range<usize>) -> Vec<Bounds<Pixels>> {
    let ends = |from: usize, to: usize| state.range_to_bounds(&(from..to));
    let Some(whole) = ends(place.start, place.end) else {
        return Vec::new();
    };
    let high = ends(place.start, place.start).map_or(whole.size.height, |at| at.size.height);
    if whole.size.height < high * 1.5 {
        return vec![whole];
    }
    // A value that goes on in the next row: what stands in each, a letter at a time.
    let mut found: Vec<Bounds<Pixels>> = Vec::new();
    let part = written.get(place.clone()).unwrap_or_default();
    for (at, letter) in part.char_indices() {
        let from = place.start + at;
        let Some(letter) = ends(from, from + letter.len_utf8()) else {
            continue;
        };
        match found.last_mut() {
            Some(row) if (row.top() - letter.top()).abs() < high / 2. => {
                let right = letter.right().max(row.right());
                row.size.width = right - row.left();
            }
            _ if letter.size.height < high * 1.5 => found.push(letter),
            _ => {}
        }
    }
    found
}

/// The height letters take of the row `row`, in its middle.
fn letters(row: Bounds<Pixels>, window: &mut Window) -> Bounds<Pixels> {
    let style = window.text_style();
    let size = style.font_size.to_pixels(window.rem_size());
    let text = window.text_system();
    let font = text.resolve_font(&style.font());
    let scale = window.scale_factor();
    let whole = |length: Pixels| (f32::from(length) * scale).round() / scale;
    let high = px(whole(text.ascent(font, size)) + whole(text.descent(font, size).abs()));
    let above = (f32::from(row.size.height - high) * scale / 2.).floor() / scale;
    let mut bounds = row;
    bounds.origin.y += px(above);
    bounds.size.height = high;
    bounds
}
