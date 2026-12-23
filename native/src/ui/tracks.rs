//! What depends on how large it is laid out: `grid-template-columns: repeat(auto-fill, …)`, and what a
//! page binds to its `clientWidth` or `clientHeight`. All go by the size they were laid out at last, and
//! are drawn again, before the frame shows, once that is another.
use gpui_kit::{
    AnyElement, App, ElementId, Global, IntoElement, ParentElement, Pixels, RenderOnce, Size,
    Styled, Window, canvas, div, prelude::*, px,
};
use std::collections::HashMap;

/// How large each was as it was laid out last, for the next time it is drawn after it was gone: a page
/// mostly comes back as large as it was left.
#[derive(Default)]
struct Last(HashMap<(ElementId, &'static str), Pixels>);

impl Global for Last {}

/// How wide what holds the answered element is, none until it was laid out once. It must be placed
/// relatively. The element draws nothing.
pub fn container_width(
    id: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> (Option<Pixels>, impl IntoElement + use<>) {
    container_length(id, "width", |size| size.width, window, cx)
}

/// As `container_width`, how high it is.
pub fn container_height(
    id: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> (Option<Pixels>, impl IntoElement + use<>) {
    container_length(id, "height", |size| size.height, window, cx)
}

fn container_length(
    id: &ElementId,
    name: &'static str,
    of: fn(Size<Pixels>) -> Pixels,
    window: &mut Window,
    cx: &mut App,
) -> (Option<Pixels>, impl IntoElement + use<>) {
    let key = (id.clone(), name);
    let last = cx.default_global::<Last>().0.get(&key).copied();
    let kept = window.use_keyed_state(key.clone(), cx, move |_, _| last);
    let known: Option<Pixels> = *kept.read(cx);
    let measures = canvas(
        move |bounds, window, cx| {
            let long = of(bounds.size);
            if known.is_none_or(|known| (known - long).abs() > px(0.01)) {
                cx.default_global::<Last>().0.insert(key, long);
                window.defer(cx, move |_, cx| {
                    kept.update(cx, |kept, cx| {
                        *kept = Some(long);
                        cx.notify();
                    });
                });
            }
        },
        |_, _, _, _| {},
    );
    (known, measures.absolute().inset_0())
}

/// As many equal columns as fit at `least` wide each.
#[derive(IntoElement)]
pub struct AutoFill {
    id: ElementId,
    least: Pixels,
    share: f32,
    gaps: [Pixels; 2],
    children: Vec<AnyElement>,
}

/// A grid of columns `least` wide or more, `down` apart one below the other and `across` side by side.
pub fn auto_fill(id: impl Into<ElementId>, least: Pixels, [down, across]: [Pixels; 2]) -> AutoFill {
    AutoFill {
        id: id.into(),
        least,
        share: 1.,
        gaps: [down, across],
        children: Vec::new(),
    }
}

impl AutoFill {
    /// No column has to be wider than this share of the whole, however narrow that is.
    pub fn at_most(mut self, share: f32) -> Self {
        self.share = share;
        self
    }
}

impl ParentElement for AutoFill {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// How many columns fit in `wide`.
fn columns(wide: Pixels, least: Pixels, share: f32, across: Pixels) -> u16 {
    let least = least.min(wide * share);
    // A hair of rounding takes no column away.
    let fit = ((wide + across) / (least + across) + 1e-3).floor();
    fit.clamp(1., f32::from(u16::MAX)) as u16
}

/// How wide each of `count` columns is that share `wide` out, `across` apart: a browser has them begin
/// and end at whole 64ths of the display's pixels, and what one is cut by the next has more.
fn shares(wide: Pixels, count: u16, across: Pixels, scale: f32) -> Vec<Pixels> {
    let fine = scale * 64.;
    let one = (wide - across * f32::from(count - 1)) / f32::from(count);
    let edge = |at: u16| (one.as_f32() * f32::from(at) * fine + 1. / 64.).floor();
    let share = |at| px((edge(at + 1) - edge(at)) / fine);
    (0..count).map(share).collect()
}

impl RenderOnce for AutoFill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let [down, across] = self.gaps;
        let (wide, measures) = container_width(&self.id, window, cx);
        let columns = wide.map_or(1, |wide| columns(wide, self.least, self.share, across));
        let scale = window.scale_factor();
        let shares = wide.map(|wide| shares(wide, columns, across, scale));
        let children = self.children.into_iter().enumerate().map(|(at, child)| {
            let share = shares.as_ref().map(|shares| shares[at % shares.len()]);
            let cell = div().min_w(px(0.)).child(child);
            cell.when_some(share, |cell, share| cell.w(share))
        });
        let children: Vec<_> = children.collect();
        div().relative().child(measures).child(
            div()
                .grid()
                .grid_cols(columns)
                .gap_x(across)
                .gap_y(down)
                .children(children),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_columns_as_fit() {
        let of = |wide: f32| columns(px(wide), px(98.), 0.3, px(10.));
        assert_eq!(of(678.), 6);
        assert_eq!(of(746.), 7);
        assert_eq!(of(745.), 6);
        // Never fewer than three where each may take 30% of the whole.
        assert_eq!(of(200.), 3);
        assert_eq!(columns(px(150.), px(220.), 1., px(10.)), 1);
    }

    #[test]
    fn columns_share_all_of_the_width() {
        // 1018 of the display's pixels at 150%, as native/pictures measures them in 1.x.
        let shares = shares(px(1018. / 1.5), 6, px(10.), 1.5);
        let wide: Vec<f32> = shares.iter().map(|share| share.as_f32() * 1.5).collect();
        let [short, long] = [10., 11.].map(|parts| 157. + parts / 64.);
        for (at, (is, was)) in wide
            .iter()
            .zip([short, long, long, short, long, long])
            .enumerate()
        {
            assert!((is - was).abs() < 1e-3, "{is} for {was} at {at}");
        }
    }
}
