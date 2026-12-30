//! How a box is drawn: its shadows, what fills it, its line, and the corners of the look drawn in
//! pixels, which GPUI's own boxes have none of.
use crate::{
    computed::{Cells, Computed, Layer, Outline, Paint, Reach, Round, places, within},
    draw::{dots, pulsing_box, round_within, turned_line},
    fade::{Way, fade, one_color},
    glow::{glow, to_corner},
    motion::{pulsing, tinted},
    value::{Length, Sum},
};
use gpui_kit::{
    BorderStyle, Bounds, BoxShadow, ContentMask, Corners, Edges, Hsla, LetterLight, PathBuilder,
    Pixels, Point, SharedString, TimedTransformation, TransformationMatrix, Window, checkerboard,
    fill, linear_color_stop, linear_gradient, outline, point, px, quad, size,
};
use smallvec::SmallVec;
use std::cell::{Cell, RefCell};

thread_local! {
    /// While something is drawn in cells: where they begin and what they are.
    static CELLS: Cell<Option<(Point<Pixels>, Cells)>> = const { Cell::new(None) };
}

thread_local! {
    /// The boxes with round corners around what is drawn that cut it there.
    static ROUND: RefCell<Vec<(Bounds<Pixels>, Corners<Pixels>)>> = const { RefCell::new(Vec::new()) };
}

/// Draws `draw` cut by the `corners` of `bounds`, if they are round.
pub fn in_round<R>(
    bounds: Bounds<Pixels>,
    corners: Option<Corners<Pixels>>,
    draw: impl FnOnce() -> R,
) -> R {
    let Some(corners) = corners.filter(|corners| *corners != Corners::default()) else {
        return draw();
    };
    ROUND.with_borrow_mut(|round| round.push((bounds, corners)));
    let result = draw();
    ROUND.with_borrow_mut(|round| round.pop());
    result
}

/// Draws `draw`, which is laid out elsewhere than it shows in the box `within`, and `times` smaller: `before` says
/// where what shows at a place lies. The round corners of that box cut it, and none further around: it goes on being
/// seen as it was drawn as the box is moved among those, or it in the box. The cells of what is around are not its own.
pub fn seen_from<R>(
    within: Bounds<Pixels>,
    before: impl Fn(Point<Pixels>) -> Point<Pixels>,
    times: f32,
    draw: impl FnOnce() -> R,
) -> R {
    let cells = CELLS.take();
    let round = ROUND.take();
    let is_near = |one: Point<Pixels>, other: Point<Pixels>| {
        let far = (one - other).map(|far| far.abs());
        far.x < px(0.1) && far.y < px(0.1)
    };
    let fills = |around: &Bounds<Pixels>| {
        is_near(around.origin, within.origin)
            && is_near(around.bottom_right(), within.bottom_right())
    };
    let own = round.iter().filter(|(around, _)| fills(around));
    let own = own.map(|(bounds, corners)| {
        let corner = before(bounds.origin);
        let bounds = Bounds::from_corners(corner, before(bounds.bottom_right()));
        (bounds, corners.map(|radius| *radius / times))
    });
    ROUND.set(own.collect());
    let result = draw();
    ROUND.set(round);
    CELLS.set(cells);
    result
}

/// What of a box shows within those around it, with its corners as they cut them.
pub fn clipped(
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
) -> (Bounds<Pixels>, Corners<Pixels>) {
    let (mut bounds, mut corners) = (bounds, corners);
    ROUND.with_borrow(|round| {
        for (around, own) in round {
            let inside = bounds.intersect(around);
            if inside.is_empty() {
                continue;
            }
            // How far its sides stand from those of what cuts it.
            let left = inside.left() - around.left();
            let top = inside.top() - around.top();
            let right = around.right() - inside.right();
            let bottom = around.bottom() - inside.bottom();
            let cut = |radius: Pixels, aside: Pixels, above: Pixels, now: Pixels| {
                if aside >= radius || above >= radius {
                    return now;
                }
                // How far down a side at `aside` the round corner begins, less what is above.
                let at = |aside: Pixels| {
                    let far = (radius - aside).as_f32();
                    radius - px((radius.as_f32().powi(2) - far.powi(2)).max(0.).sqrt())
                };
                now.max((at(aside) - above).min(at(above) - aside))
            };
            corners = Corners {
                top_left: cut(own.top_left, left, top, corners.top_left),
                top_right: cut(own.top_right, right, top, corners.top_right),
                bottom_right: cut(own.bottom_right, right, bottom, corners.bottom_right),
                bottom_left: cut(own.bottom_left, left, bottom, corners.bottom_left),
            };
            // One that lies whole in it stays to the last digit, by which its rim is drawn one way or another.
            let sides = [
                bounds.left() >= around.left(),
                bounds.top() >= around.top(),
                bounds.right() <= around.right(),
                bounds.bottom() <= around.bottom(),
            ];
            if sides.contains(&false) {
                bounds = inside;
            }
        }
    });
    (bounds, corners)
}

/// Draws `draw` in the cells `computed` asks for, from the left of `bounds`.
pub fn in_cells<R>(computed: &Computed, bounds: Bounds<Pixels>, draw: impl FnOnce() -> R) -> R {
    let Some(cells) = computed.cells else {
        return draw();
    };
    let before = CELLS.replace(Some((bounds.origin, cells)));
    let result = draw();
    CELLS.set(before);
    result
}

/// The radii of a box as large as `bounds`, none larger than its sides leave room for.
pub fn radii(computed: &Computed, bounds: Bounds<Pixels>) -> Corners<Pixels> {
    let of = |radius: Length| within(radius, bounds.size.width).max(px(0.));
    let [top_left, top_right, bottom_right, bottom_left] = computed.radii.map(of);
    let corners = Corners {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    };
    corners.clamp_radii_for_quad_size(bounds.size)
}

/// A color as much brighter as `filter: brightness()` has it.
fn lit(color: Hsla, computed: &Computed) -> Hsla {
    if computed.brightness == 1. {
        return color;
    }
    let mut shade = gpui_kit::Rgba::from(color);
    for channel in [&mut shade.r, &mut shade.g, &mut shade.b] {
        *channel = (*channel * computed.brightness).min(1.);
    }
    shade.into()
}

/// Draws what lies beneath the children of a box.
pub fn beneath(computed: &Computed, bounds: Bounds<Pixels>, window: &mut Window) {
    // What colors the letters in it fills no box (`letters_in`).
    if !computed.letters.visible || computed.on_letters {
        return;
    }
    if let Some(shape) = computed.shape.as_ref().or(computed.clip.as_ref()) {
        return shaped(computed, shape, bounds, bounds, window);
    }
    if let Some(round) = computed.round {
        return rounded(computed, round, bounds, window);
    }
    let corners = radii(computed, bounds);
    if computed.notched && corners != Corners::default() && CELLS.get().is_none() {
        let (seen, corners) = clipped(bounds, corners);
        return shaped(computed, &notched(seen, corners), seen, bounds, window);
    }
    if computed.shadows.iter().any(|shadow| !shadow.inset) {
        drop_shadows(computed, bounds, corners, window);
    }
    for layer in &computed.layers {
        fill_layer(computed, layer, bounds, corners, window);
    }
    if computed.shadows.iter().any(|shadow| shadow.inset) {
        window.paint_inset_shadows(bounds, corners, &computed.shadows);
    }
    if let Some((widths, line)) = border(computed, window) {
        if computed.turned != 0. {
            let bounds = bounds + to_whole_pixels(bounds.origin, window);
            return turned_line(bounds, widths, computed.turned, line, window);
        }
        let clear = gpui_kit::transparent_black();
        let own = quad(bounds, corners, clear, widths, line, BorderStyle::Solid);
        window.paint_quad(own);
    }
}

/// The light that the letters of an element stand in, where it colors those and not its box, with where that
/// begins: along the first line of its background, whose place goes by the box.
pub fn letters_in(computed: &Computed, bounds: Bounds<Pixels>) -> Option<(Pixels, LetterLight)> {
    let layer = computed.layers.last().filter(|_| computed.on_letters)?;
    let (long, from) = match layer.size {
        Some((wide, _)) if wide != Length::Auto => {
            let long = within(wide, bounds.size.width);
            (long, within(layer.at.0, bounds.size.width - long))
        }
        _ => (bounds.size.width, px(0.)),
    };
    let mut colors: SmallVec<[(Hsla, Pixels); 6]> = match &layer.paint {
        Paint::Plain(color) => SmallVec::from_iter([(*color, px(0.))]),
        Paint::Linear { stops, .. } => {
            let placed = places(stops, long.as_f32()).into_iter();
            placed.map(|(color, at)| (color, long * at)).collect()
        }
        _ => return None,
    };
    if matches!(layer.paint, Paint::Linear { angle, .. } if (angle - 270.).abs() < 0.1) {
        colors.reverse();
        colors.iter_mut().for_each(|(_, at)| *at = long - *at);
    }
    let shown = |color: Hsla| lit(tinted(color), computed);
    colors
        .iter_mut()
        .for_each(|(color, _)| *color = shown(*color));
    let light = LetterLight {
        colors,
        ..LetterLight::default()
    };
    Some((bounds.left() + from, light))
}

/// Draws the round that shows of the one color of a box. One that stands still is drawn as one that pulses,
/// so that its size and its place are the same whether anything moves or not.
fn rounded(computed: &Computed, round: Round, bounds: Bounds<Pixels>, window: &mut Window) {
    let Some(Paint::Plain(color)) = computed.layers.last().map(|layer| &layer.paint) else {
        return;
    };
    round_within(bounds, round, lit(*color, computed), pulsing(), window);
}

/// How far it is from where something was laid out to the pixel of the display its box is drawn from.
fn to_whole_pixels(from: Point<Pixels>, window: &Window) -> Point<Pixels> {
    let scale = window.scale_factor();
    // As the window has it for boxes, one just between two goes on to the further one.
    from.map(|at| px((at.as_f32() * scale + 0.5 + 1. / 256.).floor() / scale) - at)
}

/// How wide the line around a box is at each side, and its color, where it has one.
fn border(computed: &Computed, window: &Window) -> Option<(Edges<Pixels>, Hsla)> {
    let color = computed.border?;
    let of = |width: &Option<gpui_kit::AbsoluteLength>| {
        width.map_or(px(0.), |width| width.to_pixels(window.rem_size()))
    };
    let widths = &computed.style.border_widths;
    let widths = Edges {
        top: of(&widths.top),
        right: of(&widths.right),
        bottom: of(&widths.bottom),
        left: of(&widths.left),
    };
    let all = [widths.top, widths.right, widths.bottom, widths.left];
    let shows = all.iter().any(|width| *width > px(0.));
    shows.then(|| (widths, lit(color, computed)))
}

/// The outline of a box whose corners are cut out square, each by its radius.
fn notched(bounds: Bounds<Pixels>, corners: Corners<Pixels>) -> Outline {
    let near = |radius: Pixels| Sum {
        px: radius.as_f32(),
        share: 0.,
    };
    let far = |radius: Pixels| Sum {
        px: -radius.as_f32(),
        share: 1.,
    };
    let corners = corners.clamp_radii_for_quad_size(bounds.size);
    let (start, end) = (near(px(0.)), far(px(0.)));
    let [top_left, top_right, bottom_right, bottom_left] = [
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    ];
    Outline::from([
        (start, near(top_left)),
        (near(top_left), near(top_left)),
        (near(top_left), start),
        (far(top_right), start),
        (far(top_right), near(top_right)),
        (end, near(top_right)),
        (end, far(bottom_right)),
        (far(bottom_right), far(bottom_right)),
        (far(bottom_right), end),
        (near(bottom_left), end),
        (near(bottom_left), far(bottom_left)),
        (start, far(bottom_left)),
    ])
}

/// Draws the shadows a box casts, which lie around it alone: what is seen through it has none.
fn drop_shadows(
    computed: &Computed,
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    window: &mut Window,
) {
    // Where the box fills a round corner of what cuts it, so does its shadow, which would show beyond it.
    let own = corners;
    let (shown, corners) = clipped(bounds, corners);
    let covers = |layer: &Layer| {
        matches!(layer.paint, Paint::Plain(color) if color.a >= 1.) && layer.size.is_none()
    };
    if !computed.layers.iter().any(covers) {
        return window.paint_outer_shadows(bounds, corners, &computed.shadows);
    }
    if shown == bounds {
        return window.paint_drop_shadows(bounds, corners, &computed.shadows);
    }
    // One that goes on beyond what cuts it leaves its own corners there, and one with a firm edge, as a line
    // around the box, is cut as a box of its own.
    for shadow in computed.shadows.iter().filter(|own| !own.inset) {
        if shadow.blur_radius > px(0.) {
            window.paint_drop_shadows(bounds, corners, std::slice::from_ref(shadow));
            continue;
        }
        let wider = |radius: Pixels| match radius > px(0.) {
            true => (radius + shadow.spread_radius).max(px(0.)),
            false => radius,
        };
        let shape = bounds.dilate(shadow.spread_radius) + shadow.offset;
        let (shape, corners) = clipped(shape, own.map(|radius| wider(*radius)));
        window.paint_quad(gpui_kit::fill(shape, shadow.color).corner_radii(corners));
    }
}

/// Where what is in a box lies: within its line and its padding.
pub fn inside(computed: &Computed, bounds: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
    let padding = &computed.style.padding;
    let of = |length: &Option<gpui_kit::DefiniteLength>| {
        length.map_or(px(0.), |length| {
            length.to_pixels(bounds.size.width.into(), window.rem_size())
        })
    };
    Bounds::from_corners(
        point(
            bounds.left() + of(&padding.left),
            bounds.top() + of(&padding.top),
        ),
        point(
            bounds.right() - of(&padding.right),
            bounds.bottom() - of(&padding.bottom),
        ),
    )
}

/// Draws what lies over them: the ring of what the keyboard is on.
pub fn over(computed: &Computed, bounds: Bounds<Pixels>, window: &mut Window) {
    let Some((wide, color, offset)) = computed.outline else {
        return;
    };
    let scale = window.scale_factor();
    let whole = |length: f32| px((length * scale).trunc() / scale);
    let (wide, offset) = (whole(wide), whole(offset));
    let own = radii(computed, bounds);
    if computed.shape.is_some() || computed.notched && own != Corners::default() {
        let cut = notched(bounds, own);
        let rows = Rows::of(computed.shape.as_ref().unwrap_or(&cut), bounds, scale);
        let whole = |length: Pixels| (length.as_f32() * scale).round();
        let hole = rows.grown(whole(offset), 0., 0.);
        let ring = rows.grown(whole(offset + wide), 0., 0.);
        return ring.paint_around(&hole, color, scale, window);
    }
    let around = bounds.dilate(offset + wide);
    let corners = own.map(|radius| match *radius > px(0.) {
        true => (*radius + offset + wide).max(px(0.)),
        false => px(0.),
    });
    let ring = outline(around, color, BorderStyle::Solid)
        .border_widths(wide)
        .corner_radii(corners);
    window.paint_quad(ring);
}

fn fill_layer(
    computed: &Computed,
    layer: &Layer,
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    window: &mut Window,
) {
    let mut area = bounds;
    if layer.within_padding {
        area = inside(computed, bounds, window);
    }
    let Some((wide, high)) = layer.size else {
        // What goes around is drawn as a line is, at any place: it is to stand as the box it is of does.
        if let Paint::Conic { .. } = layer.paint {
            area.origin += to_whole_pixels(bounds.origin, window);
        }
        return paint_in(computed, &layer.paint, area, corners, window);
    };
    let of = |length: Length, whole: Pixels| match length {
        Length::Auto => whole,
        length => within(length, whole),
    };
    let piece = size(of(wide, area.size.width), of(high, area.size.height));
    // A share of where it stands is one of what it leaves free.
    let first = point(
        area.left() + within(layer.at.0, area.size.width - piece.width),
        area.top() + within(layer.at.1, area.size.height - piece.height),
    );
    let mask = Some(ContentMask { bounds: area });
    if !layer.repeats {
        let own = Bounds::new(first, piece);
        return window.with_content_mask(mask, |window| {
            paint_in(computed, &layer.paint, own, Corners::default(), window)
        });
    }
    // Small squares of two colors, in every other place.
    if let Paint::Conic { stops } = &layer.paint
        && let Some((color, _)) = stops.first()
    {
        return window.paint_quad(fill(
            area,
            checkerboard(*color, (piece.width / 2.).as_f32()),
        ));
    }
    // Dots on a grid are drawn at once.
    if let Paint::Radial { stops, .. } = &layer.paint
        && let [(color, inner), .., (last, outer)] = stops.as_slice()
        && last.a == 0.
        && let (Some(Length::Of(inner)), Some(Length::Of(outer))) = (inner, outer)
        && outer.px > 0.
        && outer.px * 2. < piece.width.min(piece.height).as_f32()
    {
        let radius = (inner.px + outer.px) / 2.;
        return window.with_content_mask(mask, |window| {
            dots(area, piece, first, radius, lit(*color, computed), window)
        });
    }
    window.with_content_mask(mask, |window| {
        let mut top = first.y;
        while top < area.bottom() {
            let mut left = first.x;
            while left < area.right() {
                let own = Bounds::new(point(left, top), piece);
                paint_in(computed, &layer.paint, own, Corners::default(), window);
                left += piece.width.max(px(1.));
            }
            top += piece.height.max(px(1.));
        }
    });
}

/// Paints a box of one color, in cells while a bar is drawn in them.
fn paint_plain(
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    color: impl Into<gpui_kit::Background>,
    window: &mut Window,
) {
    let clear = gpui_kit::transparent_black();
    let color = color.into();
    let Some((from, cells)) = CELLS.get() else {
        let edges = Edges::default();
        let (bounds, corners) = clipped(bounds, corners);
        if let (Some(moves), Some(color)) = (pulsing(), color.as_solid()) {
            return pulsing_box(bounds, corners, color, moves, window);
        }
        return window.paint_quad(quad(
            bounds,
            corners,
            color,
            edges,
            clear,
            BorderStyle::Solid,
        ));
    };
    let columns = stretches(bounds.left(), bounds.right(), from.x, cells.across);
    let rows = stretches(bounds.top(), bounds.bottom(), from.y, cells.down);
    for (top, bottom) in &rows {
        for (left, right) in &columns {
            let own = Bounds::from_corners(point(*left, *top), point(*right, *bottom));
            window.paint_quad(fill(own, color));
        }
    }
}

/// The parts from `start` to `end` that cells show which begin at `from`, all of it without any.
fn stretches(
    start: Pixels,
    end: Pixels,
    from: Pixels,
    cells: Option<(f32, f32)>,
) -> SmallVec<[(Pixels, Pixels); 32]> {
    let Some((all, shows)) = cells.filter(|(all, _)| *all > 0.) else {
        return SmallVec::from_slice(&[(start, end)]);
    };
    let first = ((start - from).as_f32() / all).floor().max(0.);
    let mut at = from + px(all * first);
    let mut found = SmallVec::new();
    while at < end {
        let (low, high) = (at.max(start), (at + px(shows)).min(end));
        if low < high {
            found.push((low, high));
        }
        at += px(all);
    }
    found
}

fn paint_in(
    computed: &Computed,
    paint: &Paint,
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    window: &mut Window,
) {
    match paint {
        Paint::Plain(color) => {
            if color.a > 0. {
                paint_plain(bounds, corners, lit(*color, computed), window);
            }
        }
        Paint::Linear {
            angle,
            stops,
            repeats,
        } => {
            let angle = angle.rem_euclid(360.);
            let across = (angle - 90.).abs() < 0.1 || (angle - 270.).abs() < 0.1;
            let down = angle < 0.1 || (angle - 180.).abs() < 0.1;
            let long = match across {
                true => bounds.size.width,
                false => bounds.size.height,
            };
            if !across && !down {
                return slanted(bounds, angle, stops, window);
            }
            let mut stops = places(stops, long.as_f32());
            if angle < 0.1 || (angle - 270.).abs() < 0.1 {
                stops.reverse();
                stops.iter_mut().for_each(|(_, at)| *at = 1. - *at);
            }
            // What pulses is a mask, which has one color.
            if pulsing().is_some()
                && !repeats
                && CELLS.get().is_none()
                && let Some(color) = one_color(&stops)
            {
                let way = if across { Way::Across } else { Way::Down };
                let (seen, corners) = clipped(bounds, corners);
                return window.with_content_mask(Some(ContentMask { bounds: seen }), |window| {
                    fade(way, &stops, lit(color, computed), bounds, corners, window);
                });
            }
            // Two colors over all of it are one box, which keeps its corners.
            if let [(from, 0.), (to, 1.)] = stops.as_slice()
                && !repeats
                && from.a > 0.
                && to.a > 0.
            {
                let turn = if across { 90. } else { 180. };
                let shades = linear_gradient(
                    turn,
                    linear_color_stop(lit(*from, computed), 0.),
                    linear_color_stop(lit(*to, computed), 1.),
                );
                return paint_plain(bounds, corners, shades, window);
            }
            let ends = stops.last().map_or(1., |stop| stop.1);
            let turns = match repeats {
                true => (1. / ends.max(f32::EPSILON)).ceil() as usize,
                false => 1,
            };
            let mut stretch = |from: f32, to: f32, first: Hsla, last: Hsla| {
                // What is clear fades into the other color, and not into black.
                let (first, last) = match (first.a == 0., last.a == 0.) {
                    (true, false) => (Hsla { a: 0., ..last }, last),
                    (false, true) => (first, Hsla { a: 0., ..first }),
                    _ => (first, last),
                };
                let (from, to) = (from.clamp(0., 1.), to.clamp(0., 1.));
                if to <= from || (first.a == 0. && last.a == 0.) {
                    return;
                }
                let own = match across {
                    true => Bounds::from_corners(
                        point(bounds.left() + long * from, bounds.top()),
                        point(bounds.left() + long * to, bounds.bottom()),
                    ),
                    false => Bounds::from_corners(
                        point(bounds.left(), bounds.top() + long * from),
                        point(bounds.right(), bounds.top() + long * to),
                    ),
                };
                // Only what reaches the corners of the box is round there.
                let own_corners = match (from == 0., to == 1., across) {
                    (true, true, _) => corners,
                    (true, false, true) => Corners {
                        top_right: px(0.),
                        bottom_right: px(0.),
                        ..corners
                    },
                    (false, true, true) => Corners {
                        top_left: px(0.),
                        bottom_left: px(0.),
                        ..corners
                    },
                    (true, false, false) => Corners {
                        bottom_left: px(0.),
                        bottom_right: px(0.),
                        ..corners
                    },
                    (false, true, false) => Corners {
                        top_left: px(0.),
                        top_right: px(0.),
                        ..corners
                    },
                    _ => Corners::default(),
                };
                if first == last {
                    return paint_plain(own, own_corners, lit(first, computed), window);
                }
                let turn = if across { 90. } else { 180. };
                let shades = linear_gradient(
                    turn,
                    linear_color_stop(lit(first, computed), 0.),
                    linear_color_stop(lit(last, computed), 1.),
                );
                paint_plain(own, own_corners, shades, window);
            };
            for turn in 0..turns {
                let from = turn as f32 * ends;
                if !repeats && let Some((color, at)) = stops.first() {
                    stretch(0., *at, *color, *color);
                }
                for pair in stops.windows(2) {
                    stretch(from + pair[0].1, from + pair[1].1, pair[0].0, pair[1].0);
                }
                if !repeats && let Some((color, at)) = stops.last() {
                    stretch(*at, 1., *color, *color);
                }
            }
        }
        Paint::Conic { stops } => {
            let slice = |from: f32, to: f32, color: Hsla, window: &mut Window| {
                slice(
                    bounds,
                    (from, to),
                    computed.hollow,
                    lit(color, computed),
                    window,
                );
            };
            if let Some((color, at)) = places(stops, 1.).first()
                && *at > 0.
                && color.a > 0.
            {
                slice(0., *at, *color, window);
            }
            for pair in places(stops, 1.).windows(2) {
                if pair[0].0.a > 0. && pair[0].0 == pair[1].0 {
                    slice(pair[0].1, pair[1].1, pair[0].0, window);
                }
            }
            // The last color goes on to the end.
            if let Some((color, at)) = places(stops, 1.).last()
                && *at < 1.
                && color.a > 0.
            {
                slice(*at, 1., *color, window);
            }
        }
        Paint::Radial { stops, at, reach } => {
            let whole = bounds;
            let (seen, corners) = clipped(bounds, corners);
            // One that goes to a corner goes by what of its box shows.
            let bounds = if *reach == Reach::Corner { seen } else { whole };
            let (wide, high) = (bounds.size.width, bounds.size.height);
            let from = point(within(at.0, wide), within(at.1, high));
            let out = match *reach {
                Reach::Corner => [to_corner(from, wide, high); 2],
                Reach::Side => [from.x.min(wide - from.x), from.y.min(high - from.y)],
                Reach::Of(across, down) => [within(across, wide), within(down, high)],
            };
            let lit = |(color, at): &(Hsla, Option<Length>)| (lit(*color, computed), *at);
            let stops: Vec<_> = stops.iter().map(lit).collect();
            let placed = places(&stops, out[0].as_f32());
            match one_color(&placed).filter(|_| *reach != Reach::Corner) {
                Some(color) => {
                    let of = |at: Pixels, side: Pixels| at / side.max(px(f32::EPSILON));
                    let way = Way::Out {
                        from: [of(from.x, wide), of(from.y, high)],
                        reach: [of(out[0], wide), of(out[1], high)],
                    };
                    window.with_content_mask(Some(ContentMask { bounds: seen }), |window| {
                        fade(way, &placed, color, bounds, corners, window);
                    });
                }
                None => glow(bounds, corners, from, out, &stops, window),
            }
        }
    }
}

/// A hard band across a box at a slant, as a cross is made of two.
fn slanted(
    bounds: Bounds<Pixels>,
    angle: f32,
    stops: &[(Hsla, Option<Length>)],
    window: &mut Window,
) {
    let turn = angle.to_radians();
    let (sin, cos) = (turn.sin(), turn.cos());
    let (wide, high) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
    let long = (wide * sin).abs() + (high * cos).abs();
    let middle = bounds.center();
    let far = long.max(wide).max(high);
    let mask = Some(ContentMask { bounds });
    window.with_content_mask(mask, |window| {
        for pair in places(stops, long).windows(2) {
            let ((color, from), (next, to)) = (pair[0], pair[1]);
            if color.a == 0. || color != next || to <= from {
                continue;
            }
            // Along the gradient and across it.
            let at = |along: f32, across: f32| {
                let along = (along - 0.5) * long;
                point(
                    middle.x + px(along * sin + across * cos),
                    middle.y + px(-along * cos + across * sin),
                )
            };
            let mut path = PathBuilder::fill();
            path.move_to(at(from, -far));
            path.line_to(at(from, far));
            path.line_to(at(to, far));
            path.line_to(at(to, -far));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    });
}

/// A slice of the round a box holds, from one share of the way around it to another, from the top on,
/// or of the ring around so much of it that is `hollow`.
fn slice(
    bounds: Bounds<Pixels>,
    (from, to): (f32, f32),
    hollow: f32,
    color: Hsla,
    window: &mut Window,
) {
    let radius = bounds.size.width.min(bounds.size.height) / 2.;
    if to <= from {
        return;
    }
    // A ring that is whole is drawn as its parts are, or it would be thinner than they: a box's line is as
    // wide as whole pixels.
    if to - from >= 0.999 && hollow == 0. {
        return window.paint_quad(fill(bounds, color).corner_radii(radius));
    }
    let middle = bounds.center();
    let at = |share: f32, out: Pixels| -> Point<Pixels> {
        let turn = share * std::f32::consts::TAU;
        middle + point(out * turn.sin(), -out * turn.cos())
    };
    let steps = ((to - from) * 48.).ceil().max(1.) as usize;
    let along = |step: usize| from + (to - from) * step as f32 / steps as f32;
    let within = radius * hollow;
    let mut path = PathBuilder::fill();
    path.move_to(at(from, within));
    for step in 0..=steps {
        path.line_to(at(along(step), radius));
    }
    if hollow > 0. {
        for step in (0..=steps).rev() {
            path.line_to(at(along(step), within));
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

// ---------- corners in steps ----------
/// A shape as rows of whole pixels of the display: how high each reaches, and from where to where.
#[derive(Clone, Debug, PartialEq)]
struct Rows(Vec<Row>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    top: f32,
    bottom: f32,
    left: f32,
    right: f32,
}

impl Rows {
    /// The rows of an outline whose sides are upright and level, none of it wider further in.
    fn of(shape: &Outline, bounds: Bounds<Pixels>, scale: f32) -> Self {
        let at = |sum: Sum, from: Pixels, long: Pixels| {
            let place = from.as_f32() + sum.px + long.as_f32() * sum.share;
            // Sides stand on whole pixels of the display.
            (place * scale).round()
        };
        let corners: Vec<(f32, f32)> = shape
            .iter()
            .map(|(x, y)| {
                (
                    at(*x, bounds.left(), bounds.size.width),
                    at(*y, bounds.top(), bounds.size.height),
                )
            })
            .collect();
        let mut heights: Vec<f32> = corners.iter().map(|corner| corner.1).collect();
        heights.sort_by(f32::total_cmp);
        heights.dedup();
        let rows = heights.windows(2).filter_map(|pair| {
            let middle = (pair[0] + pair[1]) / 2.;
            let mut sides: Vec<f32> = Vec::new();
            for (at, from) in corners.iter().enumerate() {
                let to = corners[(at + 1) % corners.len()];
                if from.0 == to.0 && (from.1.min(to.1)..from.1.max(to.1)).contains(&middle) {
                    sides.push(from.0);
                }
            }
            let left = sides.iter().copied().fold(f32::INFINITY, f32::min);
            let right = sides.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            (left < right).then_some(Row {
                top: pair[0],
                bottom: pair[1],
                left,
                right,
            })
        });
        Self(rows.collect())
    }

    /// The same moved by so much and `by` larger on every side, or smaller below zero.
    fn grown(&self, by: f32, dx: f32, dy: f32) -> Self {
        if by == 0. {
            let moved = self.0.iter().map(|row| Row {
                top: row.top + dy,
                bottom: row.bottom + dy,
                left: row.left + dx,
                right: row.right + dx,
            });
            return Self(moved.collect());
        }
        let mut edges: Vec<f32> = Vec::new();
        for row in &self.0 {
            edges.extend([row.top - by, row.top + by, row.bottom - by, row.bottom + by]);
        }
        edges.sort_by(f32::total_cmp);
        edges.dedup();
        let (first, last) = match (self.0.first(), self.0.last()) {
            (Some(first), Some(last)) => (first.top, last.bottom),
            _ => return Self(Vec::new()),
        };
        let rows = edges.windows(2).filter_map(|pair| {
            let middle = (pair[0] + pair[1]) / 2.;
            if middle < first - by || middle > last + by {
                return None;
            }
            let near = self
                .0
                .iter()
                .filter(|row| row.top - by.abs() < middle && row.bottom + by.abs() > middle);
            // Larger, it reaches as far as the widest row near it; smaller, as the narrowest.
            let (mut left, mut right): (Option<f32>, Option<f32>) = (None, None);
            for row in near {
                let pick = |now: Option<f32>, own: f32, least: bool| match now {
                    Some(now) if least => now.min(own),
                    Some(now) => now.max(own),
                    None => own,
                };
                left = Some(pick(left, row.left, by > 0.));
                right = Some(pick(right, row.right, by < 0.));
            }
            let (left, right) = (left? - by, right? + by);
            (left < right).then_some(Row {
                top: pair[0] + dy,
                bottom: pair[1] + dy,
                left: left + dx,
                right: right + dx,
            })
        });
        Self(rows.collect())
    }

    /// The squares at its edge, one deep, each in the color of `places` that goes around its middle there. A
    /// square is as large as the smallest step of the outline.
    fn around(&self, places: &[(Hsla, f32)]) -> Vec<(Self, Hsla)> {
        let sides = self.0.iter().map(|row| row.bottom - row.top);
        let step = sides.fold(f32::INFINITY, f32::min);
        let (Some(first), Some(last)) = (self.0.first(), self.0.last()) else {
            return Vec::new();
        };
        let left = self
            .0
            .iter()
            .map(|row| row.left)
            .fold(f32::INFINITY, f32::min);
        let right = self.0.iter().map(|row| row.right).fold(0., f32::max);
        let (top, bottom) = (first.top, last.bottom);
        let count = |long: f32| (long / step).round() as usize;
        let holds = |x: f32, y: f32| {
            let mut rows = self.0.iter();
            rows.any(|row| (row.top..row.bottom).contains(&y) && (row.left..row.right).contains(&x))
        };
        let beside = [(-step, 0.), (step, 0.), (0., -step), (0., step)];
        let is_edge = |x: f32, y: f32| {
            holds(x, y)
                && beside
                    .iter()
                    .any(|(across, down)| !holds(x + across, y + down))
        };
        let mut squares = Vec::new();
        for down in 0..count(bottom - top) {
            for across in 0..count(right - left) {
                let (x, y) = (left + step * across as f32, top + step * down as f32);
                let (middle, level) = (x + step / 2., y + step / 2.);
                if !is_edge(middle, level) {
                    continue;
                }
                let (aside, above) = (middle - (left + right) / 2., (top + bottom) / 2. - level);
                let turn = aside.atan2(above) / std::f32::consts::TAU;
                let place = places.iter().find(|(_, to)| turn.rem_euclid(1.) < *to);
                let Some((color, _)) = place.or(places.last()) else {
                    continue;
                };
                let square = Row {
                    top: y,
                    bottom: y + step,
                    left: x,
                    right: x + step,
                };
                squares.push((Self(vec![square]), *color));
            }
        }
        squares
    }

    fn paint(&self, color: impl Into<gpui_kit::Background>, scale: f32, window: &mut Window) {
        let color = color.into();
        for row in &self.0 {
            paint_row(
                row.left, row.right, row.top, row.bottom, color, scale, window,
            );
        }
    }

    /// Paints it as one mask, which pulses by itself.
    fn pulse(
        &self,
        bounds: Bounds<Pixels>,
        color: Hsla,
        moves: TimedTransformation,
        scale: f32,
        window: &mut Window,
    ) {
        let left = (bounds.left().as_f32() * scale).round();
        let top = (bounds.top().as_f32() * scale).round();
        let own: Vec<[f32; 4]> = self
            .0
            .iter()
            .map(|row| {
                [
                    row.left - left,
                    row.top - top,
                    row.right - left,
                    row.bottom - top,
                ]
            })
            .collect();
        let key = SharedString::from(format!("rows-{own:?}"));
        let still = TransformationMatrix::unit();
        let _ = window.paint_mask(bounds, key, still, Some(moves), color, &mut |size, room| {
            let size = size.map(|side| i32::from(side) as u32);
            // How many of its own pixels one of the display's is.
            let fine = room.width / (bounds.size.width.as_f32() * scale).max(1.);
            let mut mask = Vec::with_capacity((size.width * size.height) as usize);
            for y in 0..size.height {
                for x in 0..size.width {
                    let at = [(x as f32 + 0.5) / fine, (y as f32 + 0.5) / fine];
                    let inside = own.iter().any(|[left, top, right, bottom]| {
                        (*left..*right).contains(&at[0]) && (*top..*bottom).contains(&at[1])
                    });
                    mask.push(if inside { 255 } else { 0 });
                }
            }
            mask
        });
    }

    /// Paints what of it lies outside of `hole`.
    fn paint_around(&self, hole: &Self, color: Hsla, scale: f32, window: &mut Window) {
        let mut edges: Vec<f32> = Vec::new();
        for row in self.0.iter().chain(&hole.0) {
            edges.extend([row.top, row.bottom]);
        }
        edges.sort_by(f32::total_cmp);
        edges.dedup();
        let at = |rows: &Self, middle: f32| {
            let row = rows
                .0
                .iter()
                .find(|row| row.top < middle && row.bottom > middle);
            row.copied()
        };
        for pair in edges.windows(2) {
            let middle = (pair[0] + pair[1]) / 2.;
            let Some(own) = at(self, middle) else {
                continue;
            };
            let mut paint = |left: f32, right: f32| {
                if left < right {
                    paint_row(left, right, pair[0], pair[1], color.into(), scale, window);
                }
            };
            match at(hole, middle) {
                Some(hole) => {
                    paint(own.left, hole.left.min(own.right));
                    paint(hole.right.max(own.left), own.right);
                }
                None => paint(own.left, own.right),
            }
        }
    }
}

fn paint_row(
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    color: gpui_kit::Background,
    scale: f32,
    window: &mut Window,
) {
    let bounds = Bounds::from_corners(
        point(px(left / scale), px(top / scale)),
        point(px(right / scale), px(bottom / scale)),
    );
    window.paint_quad(fill(bounds, color));
}

/// Draws a box of another outline than a rounded one, whose shadows and lines follow that. `bounds` is what of it
/// shows, and what its colors go by the `whole` of it.
fn shaped(
    computed: &Computed,
    shape: &Outline,
    bounds: Bounds<Pixels>,
    whole: Bounds<Pixels>,
    window: &mut Window,
) {
    let scale = window.scale_factor();
    let rows = Rows::of(shape, bounds, scale);
    if let (Some(moves), Some(Paint::Plain(color))) =
        (pulsing(), computed.layers.first().map(|layer| &layer.paint))
    {
        return rows.pulse(bounds, *color, moves, scale, window);
    }
    let device = |length: Pixels| (length.as_f32() * scale).round();
    let shadow = |shadow: &BoxShadow| {
        (
            device(shadow.spread_radius),
            device(shadow.offset.x),
            device(shadow.offset.y),
        )
    };
    for own in computed.shadows.iter().filter(|shadow| !shadow.inset) {
        let (spread, x, y) = shadow(own);
        if own.blur_radius > px(0.) {
            // What is soft takes no steps.
            let corners = Corners::all(px(5.));
            window.paint_drop_shadows(bounds, corners, std::slice::from_ref(own));
            continue;
        }
        rows.grown(spread, x, y)
            .paint_around(&rows, own.color, scale, window);
    }
    for layer in &computed.layers {
        match &layer.paint {
            Paint::Plain(color) if layer.size.is_none() => {
                if color.a > 0. {
                    rows.paint(lit(*color, computed), scale, window);
                }
            }
            Paint::Conic { stops } if computed.hollow > 0. => {
                for (square, color) in rows.around(&places(stops, 1.)) {
                    let color = lit(color, computed);
                    if color.a > 0. {
                        square.paint(color, scale, window);
                    }
                }
            }
            _ => window.with_content_mask(Some(ContentMask { bounds }), |window| {
                fill_layer(computed, layer, whole, Corners::default(), window);
            }),
        }
    }
    for own in computed.shadows.iter().filter(|shadow| shadow.inset) {
        let (spread, x, y) = shadow(own);
        let hole = rows.grown(-spread, x, y);
        rows.paint_around(&hole, own.color, scale, window);
    }
    let Some((widths, line)) = border(computed, window) else {
        return;
    };
    if widths == Edges::all(widths.top) {
        let hole = rows.grown(-device(widths.top).max(1.), 0., 0.);
        return rows.paint_around(&hole, line, scale, window);
    }
    let clear = gpui_kit::transparent_black();
    let square = Corners::default();
    window.paint_quad(quad(
        bounds,
        square,
        clear,
        widths,
        line,
        BorderStyle::Solid,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    fn stepped() -> Rows {
        // Cut by two and one pixel at each corner.
        let of = |px: f32, share: f32| Sum { px, share };
        let shape: Outline = Rc::new([
            (of(0., 0.), of(2., 0.)),
            (of(1., 0.), of(2., 0.)),
            (of(1., 0.), of(1., 0.)),
            (of(2., 0.), of(1., 0.)),
            (of(2., 0.), of(0., 0.)),
            (of(-2., 1.), of(0., 0.)),
            (of(-2., 1.), of(1., 0.)),
            (of(-1., 1.), of(1., 0.)),
            (of(-1., 1.), of(2., 0.)),
            (of(0., 1.), of(2., 0.)),
            (of(0., 1.), of(0., 1.)),
            (of(0., 0.), of(0., 1.)),
        ]);
        Rows::of(
            &shape,
            Bounds::new(point(px(0.), px(0.)), size(px(10.), px(8.))),
            1.,
        )
    }

    fn told(rows: &Rows) -> Vec<[f32; 4]> {
        rows.0
            .iter()
            .map(|row| [row.top, row.bottom, row.left, row.right])
            .collect()
    }

    #[test]
    fn corners_in_steps_are_rows() {
        assert_eq!(
            told(&stepped()),
            [[0., 1., 2., 8.], [1., 2., 1., 9.], [2., 8., 0., 10.]]
        );
    }

    /// A ring of eight pixels across, a quarter of the way around it done.
    #[test]
    fn what_goes_around_in_steps_is_squares_at_their_edge() {
        let of = |share: f32| Sum { px: 0., share };
        let corners = [
            (0.25, 0.),
            (0.75, 0.),
            (0.75, 0.125),
            (0.875, 0.125),
            (0.875, 0.25),
            (1., 0.25),
            (1., 0.75),
            (0.875, 0.75),
            (0.875, 0.875),
            (0.75, 0.875),
            (0.75, 1.),
            (0.25, 1.),
            (0.25, 0.875),
            (0.125, 0.875),
            (0.125, 0.75),
            (0., 0.75),
            (0., 0.25),
            (0.125, 0.25),
            (0.125, 0.125),
            (0.25, 0.125),
        ];
        let shape: Outline = corners.iter().map(|(x, y)| (of(*x), of(*y))).collect();
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(16.), px(16.)));
        let round = Rows::of(&shape, bounds, 1.);
        let (done, rest) = (gpui_kit::red(), gpui_kit::blue());
        let squares = round.around(&[(done, 0.25), (rest, 0.25)]);
        assert_eq!(squares.len(), 20);
        let lit = squares.iter().filter(|(_, color)| *color == done);
        let lit: Vec<[f32; 2]> = lit.map(|(own, _)| [own.0[0].left, own.0[0].top]).collect();
        assert_eq!(lit, [[8., 0.], [10., 0.], [12., 2.], [14., 4.], [14., 6.]]);
        assert!(round.around(&[]).is_empty());
    }

    #[test]
    fn a_line_around_them_keeps_their_steps() {
        assert_eq!(
            told(&stepped().grown(1., 0., 0.)),
            [
                [-1., 0., 1., 9.],
                [0., 1., 0., 10.],
                [1., 2., -1., 11.],
                [2., 3., -1., 11.],
                [3., 7., -1., 11.],
                [7., 9., -1., 11.]
            ]
        );
        assert_eq!(
            told(&stepped().grown(-1., 0., 0.)),
            [[1., 2., 3., 7.], [2., 3., 2., 8.], [3., 7., 1., 9.]]
        );
    }
}
