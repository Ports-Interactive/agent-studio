//! How a canvas's cards, ports and connections are painted: a card at its own size and then scaled, as
//! a page scales what a transform holds, and what lies between the display's pixels in part of its color.
use super::{
    Pointed,
    march::Piece,
    pen::{Pen, covered, rim, shadows, slivers},
    routes::Route,
    scene::Placed,
    shape::{Glyph, PORT, Shape},
};
use crate::{look::Tokens, motion::fading};
use agent_studio_core::workflows::model::Position;
use gpui_kit::{
    AnyElement, App, AvailableSpace, BorderStyle, Bounds, BoxShadow, ContentMask, Corners, Edges,
    ElementId, Hsla, IntoElement, PaintQuad, Pixels, Point, SharedString, Styled,
    TimedTransformation, Transformation, TransformationMatrix, Window, fill, outline, point, px,
    quad, size, svg, transparent_black,
};
use std::{rc::Rc, time::Duration};

/// How wide a connection is, and one being dragged.
pub const WIRE: f32 = 1.5;
pub const DRAGGED: f32 = 1.0;
/// How opaque a card is that its run never reached, and while it is chosen.
const UNREACHED: f32 = 0.5;
const UNREACHED_CHOSEN: f32 = 0.8;
/// How wide a port's border is.
const RIM: Pixels = px(2.);
/// How far around a card its shadow, its ring and its ports reach.
const AROUND: Pixels = px(24.);

/// A connection as this frame draws it.
pub struct Way {
    pub route: Rc<Route>,
    pub color: Hsla,
    /// What it leads to works now.
    pub marches: bool,
    /// Its dashes then, as the window moves them: none while the view moves.
    pub pieces: Vec<Piece>,
    /// It stands above the cards, with those chosen.
    pub above: bool,
}

/// A button of a card as this frame draws it.
pub struct Button {
    pub fill: Hsla,
    pub color: Hsla,
    pub pointed: bool,
    pub ringed: bool,
}

/// A card as this frame draws it.
pub struct Drawn {
    pub placed: Placed,
    pub corner: Point<Pixels>,
    pub border: Hsla,
    pub fill: Hsla,
    pub chosen: bool,
    pub ringed: bool,
    /// How much of the error port nothing leaves shows.
    pub unused: f32,
    pub buttons: Vec<Button>,
    /// Its signs that turn, which the window turns without drawing anything again.
    pub turning: Vec<AnyElement>,
}

/// The colors of a card's buttons, on their way there from where they were.
pub fn buttons(
    placed: &Placed,
    pointed: Option<&Pointed>,
    id: &ElementId,
    look: &Tokens,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Button> {
    let count = placed.shape.openers.len();
    let mut buttons = Vec::with_capacity(count);
    for index in 0..count {
        let is_pointed = pointed.is_some_and(|pointed| pointed.opener == Some(index));
        let (ground, ink) = match is_pointed {
            true => (look.hover, look.text),
            false => (transparent_black(), look.text_muted),
        };
        let id = ElementId::NamedChild(
            std::sync::Arc::new(id.clone()),
            SharedString::from(index.to_string()),
        );
        buttons.push(Button {
            fill: fading(&id, "fill", ground, window, cx),
            color: fading(&id, "color", ink, window, cx),
            pointed: is_pointed,
            ringed: false,
        });
    }
    buttons
}

/// The sign `glyph` of a card at `corner` as it turns.
pub fn turning(
    glyph: &Glyph,
    corner: Point<Pixels>,
    pen: &Pen,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let at = pen.within(corner, pen.icon(glyph.at, window));
    let turn = TimedTransformation::rotation(Duration::from_secs(1), Transformation::default());
    let mut sign = svg()
        .path(glyph.path.clone())
        .size(at.size.width)
        .text_color(glyph.color)
        .with_timed_transformation(turn)
        .into_any_element();
    let room = at.size.map(AvailableSpace::Definite);
    sign.prepaint_as_root(at.origin, room, window, cx);
    sign
}

pub fn paint_ways(ways: &mut [Way], pen: &Pen, share: f32, window: &mut Window, cx: &mut App) {
    window.paint_layer(|window| {
        for way in ways.iter().filter(|way| !way.marches) {
            pen.wire(&way.route, WIRE, way.color, window);
        }
    });
    for way in ways.iter_mut().filter(|way| way.marches) {
        if way.pieces.is_empty() {
            pen.marching(&way.route, WIRE, share, way.color, window);
        }
        for piece in &mut way.pieces {
            piece.paint(WIRE, way.color, pen, window, cx);
        }
    }
}

pub fn paint_card(card: &mut Drawn, pen: &Pen, look: &Tokens, window: &mut Window, cx: &mut App) {
    if !card.placed.card.unreached {
        return window.paint_layer(|window| paint_whole(card, pen, look, window, cx));
    }
    let shown = if card.chosen {
        UNREACHED_CHOSEN
    } else {
        UNREACHED
    };
    let rect = pen.rect(&card.placed.reach());
    window.with_group_opacity(shown, rect, |window| {
        window.paint_layer(|window| paint_whole(card, pen, look, window, cx));
    });
}

fn paint_whole(card: &mut Drawn, pen: &Pen, look: &Tokens, window: &mut Window, cx: &mut App) {
    let shape = card.placed.shape.clone();
    let extent = size(
        px(super::super::cards::CARD_WIDTH as f32),
        px(shape.height as f32),
    );
    // As far to its right as the longest name of a port at its side reaches.
    let after = size(extent.width + AROUND + px(48.), extent.height + AROUND);
    pen.at_its_size(
        card.corner,
        size(AROUND, AROUND),
        after,
        window,
        |window, corner| {
            paint_shapes(card, &shape, Bounds::new(corner, extent), look, window);
        },
    );
    let zoom = pen.zoom();
    let whole = Bounds::new(card.corner, extent.map(|side| side * zoom));
    slivers(whole, look.radius_xl * zoom, card.border, window);
    if let Some(rule) = shape.rule {
        covered(pen.within(card.corner, rule), look.border, window);
    }
    if card.placed.card.input {
        let middle = shape.entrance(Position::default());
        port(
            card.corner,
            middle,
            look.border_strong,
            1.0,
            pen,
            look,
            window,
        );
    }
    for exit in &shape.exits {
        let shown = if exit.unused { card.unused } else { 1.0 };
        if shown > 0.0 {
            port(card.corner, exit.at, exit.color, shown, pen, look, window);
        }
    }
    for glyph in shape
        .glyphs
        .iter()
        .filter(|glyph| !glyph.turns || card.turning.is_empty())
    {
        paint_glyph(glyph, card.corner, pen, window, cx);
    }
    for text in &shape.texts {
        pen.text(card.corner, text, None, window);
    }
    for (opener, button) in shape.openers.iter().zip(&card.buttons) {
        paint_glyph(&opener.icon(button.color), card.corner, pen, window, cx);
        if let Some(words) = opener.words(button.pointed) {
            pen.text(card.corner, words, Some(button.color), window);
        }
    }
    for exit in shape
        .exits
        .iter()
        .filter(|exit| !exit.unused || card.unused > 0.)
    {
        if let Some(label) = &exit.label {
            let color = exit.unused.then(|| look.danger.opacity(card.unused));
            pen.text(card.corner, &label.words, color, window);
        }
    }
    for sign in &mut card.turning {
        sign.paint(window, cx);
    }
}

/// An icon as large as it is and where it is, between the display's pixels: it is drawn on whole ones,
/// the next larger, and then brought to its place. In the card, before the zoom, it lies on whole ones.
fn paint_glyph(glyph: &Glyph, corner: Point<Pixels>, pen: &Pen, window: &mut Window, cx: &App) {
    let scale = window.scale_factor();
    let at = pen.within(corner, pen.icon(glyph.at, window));
    let from = at.origin.map(|at| f32::from(at) * scale);
    let side = f32::from(at.size.width) * scale;
    let (whole, first) = (side.ceil().max(1.0), from.map(f32::floor));
    let shrinks = side / whole;
    let place = Bounds::new(
        first.map(|at| px(at / scale)),
        size(px(whole / scale), px(whole / scale)),
    );
    let to_its_place = TransformationMatrix {
        rotation_scale: [[shrinks, 0.0], [0.0, shrinks]],
        translation: [from.x - first.x * shrinks, from.y - first.y * shrinks],
    };
    // One that cannot be drawn leaves its place empty.
    let _ = window.paint_svg(
        place,
        glyph.path.clone(),
        None,
        to_its_place,
        glyph.color,
        cx,
    );
}

/// A card's fills, borders and shadow, laid out at `bounds` at their own size.
fn paint_shapes(
    card: &Drawn,
    shape: &Shape,
    bounds: Bounds<Pixels>,
    look: &Tokens,
    window: &mut Window,
) {
    let radius = Corners::all(look.radius_xl);
    let corner = bounds.origin;
    if card.chosen {
        // One its run never reached has none (`.unreached`).
        let mut cast = Vec::new();
        if !card.placed.card.unreached {
            // The ring lies over the others, which are painted before it.
            cast.extend(look.shadow_md.iter().cloned());
            cast.push(BoxShadow {
                color: look.accent_border,
                offset: Point::default(),
                blur_radius: px(0.),
                spread_radius: px(1.),
                inset: false,
            });
        }
        match card.fill.is_opaque() {
            true => window.paint_drop_shadows(bounds, radius, &cast),
            false => shadows(bounds, radius, &cast, window),
        }
    } else if !card.placed.card.unreached {
        match card.fill.is_opaque() {
            true => window.paint_drop_shadows(bounds, radius, &look.shadow_sm),
            false => shadows(bounds, radius, &look.shadow_sm, window),
        }
    }
    let solid = BorderStyle::Solid;
    window.paint_quad(quad(bounds, radius, card.fill, px(1.), card.border, solid));
    let at = |within: Bounds<Pixels>| Bounds::new(corner + within.origin, within.size);
    let (tile, tint) = &shape.tile;
    window.paint_quad(fill(at(*tile), *tint).corner_radii(look.radius_md));
    for (opener, button) in shape.openers.iter().zip(&card.buttons) {
        let place = at(opener.at);
        window.paint_quad(fill(place, button.fill).corner_radii(look.radius_sm));
        if button.ringed {
            ring(place, look.radius_sm, look.focus_ring, window);
        }
    }
    if card.ringed {
        ring(bounds, look.radius_xl, look.focus_ring, window);
    }
    for exit in &shape.exits {
        let shown = if exit.unused { card.unused } else { 1.0 };
        if let Some(label) = exit.label.as_ref().filter(|_| shown > 0.0) {
            let ground = look.surface_1.opacity(shown);
            window.paint_quad(fill(at(label.room), ground).corner_radii(look.radius_xs));
        }
    }
}

/// A port whose middle is at `middle` from the card's corner, which is at `corner` in the window. It
/// stands half over the card's edge, so its own lie between the pixels the card is laid out in.
fn port(
    corner: Point<Pixels>,
    middle: Position,
    color: Hsla,
    shown: f32,
    pen: &Pen,
    look: &Tokens,
    window: &mut Window,
) {
    let zoom = pen.zoom();
    let side = px(PORT as f32);
    // It is moved by half of itself from a whole pixel of the card's.
    let middle = point(px(middle.x as f32), px(middle.y as f32));
    let from = window.pixel_snap_point(middle) - point(side, side) / 2.;
    let whole = Bounds::new(corner + from * zoom, size(side * zoom, side * zoom));
    // Its border, in the card's own color, leaves the middle of it to see, and the card's through that.
    covered(whole, color.opacity(shown), window);
    rim(whole, RIM * zoom, look.surface_1.opacity(shown), window);
}

/// The ring around what the keyboard is on.
fn ring(bounds: Bounds<Pixels>, radius: Pixels, color: Hsla, window: &mut Window) {
    window.paint_quad(PaintQuad {
        corner_radii: Corners::all(radius + px(4.)),
        border_widths: Edges::all(px(2.)),
        ..outline(bounds.dilate(px(4.)), color, BorderStyle::Solid)
    });
}

/// The canvas's border, whose round corners cover what the graph has under them.
pub fn frame(bounds: Bounds<Pixels>, look: &Tokens, window: &mut Window) {
    let (bounds, outside) = (window.pixel_snap_bounds(bounds), look.bg_sidebar);
    let radius = look.radius_xl;
    let cover = radius / 2. + px(1.);
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        window.paint_quad(PaintQuad {
            corner_radii: Corners::all(radius + cover),
            border_widths: Edges::all(cover),
            ..outline(bounds.dilate(cover), outside, BorderStyle::Solid)
        });
        window.paint_quad(PaintQuad {
            corner_radii: Corners::all(radius),
            ..outline(bounds, look.border, BorderStyle::Solid)
        });
    });
}
