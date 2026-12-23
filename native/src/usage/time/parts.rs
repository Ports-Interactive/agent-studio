//! What the sections of a time report are made of: their cards, and the tiles of who spent the time.
use super::{kinds::Share, words};
use crate::{
    look::HasLook,
    ui::{TextStyles, icon, spoken_heading, spoken_item},
    usage::{
        figures::{Figures, beside},
        words::reply_time,
    },
};
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Corners, Div, Edges, IntoElement, ParentElement,
    Stateful, Styled, Window, canvas, div, px, quad, size, transparent_black,
};

/// The heading of a card, whose room below it is its card's to say.
pub fn heading(sign: &'static str, title: &'static str, cx: &App) -> Stateful<Div> {
    let look = cx.look();
    spoken_heading(title)
        .flex()
        .items_center()
        .gap(px(7.))
        .sized(look.text_base, &look)
        .weight(600.)
        .letter_spacing(look.tracking_tight, &look)
        .text_color(look.text)
        .whitespace_nowrap()
        .child(icon(sign, 14.).color(look.text_muted))
        .child(title)
}

/// A card, without its heading.
pub fn bare_card(cx: &App) -> Div {
    let look = cx.look();
    div()
        .min_w(px(0.))
        .px(px(16.))
        .py(px(14.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.surface_1)
}

/// A card under a heading.
pub fn card(sign: &'static str, title: &'static str, cx: &App) -> Div {
    bare_card(cx).child(heading(sign, title, cx).mb(px(10.)))
}

/// How wide a tile's own edge is.
const EDGE: f32 = 3.;

/// Whose time it was, and how much, beside an edge of their color.
pub fn family(share: Share, cx: &App) -> AnyElement {
    let look = cx.look();
    let (time, percent) = (reply_time(share.ms), words::share(share.share));
    let (color, radius) = (share.family.color(&look), look.radius_md);
    // A browser joins two borders of unlike colors where a line from the box's corner to the inside's
    // meets them: around the corner, up to there, the edge has its own.
    let edge = canvas(
        |_, _, _| {},
        move |bounds: Bounds<_>, _, window: &mut Window, _| {
            let widths = Edges {
                left: px(EDGE),
                ..Edges::all(px(1.))
            };
            let side = Bounds::new(
                bounds.origin,
                size(px(joint(radius.as_f32())), bounds.size.height),
            );
            let drawn = quad(
                bounds,
                Corners::all(radius),
                transparent_black(),
                widths,
                color,
                Default::default(),
            );
            window.with_content_mask(Some(ContentMask { bounds: side }), |window| {
                window.paint_quad(drawn);
            });
        },
    );
    let large = look.text_lg;
    let amount = div()
        .sized(large, &look)
        .weight(600.)
        .figures(&look)
        .text_color(look.text)
        .child(time.clone());
    let part = beside(div(), look.text_sm, large, &look)
        .text_color(look.text_muted)
        .child(percent.clone());
    let name = share.family.name();
    spoken_item(name, format!("{name} {time} {percent}"))
        .relative()
        .border_1()
        .border_l(px(EDGE))
        .border_color(look.border)
        .rounded(radius)
        .bg(look.surface_1)
        .px(px(12.))
        .py(px(9.))
        .child(
            edge.absolute()
                .top(px(-1.))
                .bottom(px(-1.))
                .right(px(-1.))
                .left(px(-EDGE)),
        )
        .child(
            div()
                .sized(look.text_xs, &look)
                .mb(px(2.))
                .text_color(look.text_muted)
                .child(name),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(8.))
                .child(amount)
                .child(part),
        )
        .into_any_element()
}

/// How far along the top of a box with round corners of `radius` its left edge, `EDGE` wide, meets
/// the top one, a pixel wide: where the line from its corner to that of what is inside crosses the
/// round of it.
fn joint(radius: f32) -> f32 {
    if radius <= EDGE {
        return EDGE;
    }
    let slope = 1. / EDGE;
    let (square, along) = (1. + slope * slope, 2. * radius * (1. + slope));
    let under = (along * along - 4. * square * radius * radius).max(0.);
    (along - under.sqrt()) / (2. * square)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edge_keeps_its_color_around_the_corner() {
        assert_eq!(joint(0.), 3.);
        assert!((joint(8.) - 3.72).abs() < 0.01, "{}", joint(8.));
    }
}
