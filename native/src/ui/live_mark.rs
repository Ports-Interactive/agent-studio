//! A mark of something under way whose parts move as long as it lasts, as 1.x's are moved by CSS
//! (HourglassMark.svelte, GaugeMark.svelte, WorkMark.svelte): each part is a drawing of its own as
//! large as the mark, turned, scaled and moved by its keyframes. The window moves them itself with
//! each frame of the display, without drawing anything again. They stand still where the system asks
//! for less motion, and where Settings → Appearance has the sidebar's marks stand.
use crate::{
    look::{self, Curve, HasLook},
    motion::eased,
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, ElementId, Hsla, IntoElement,
    ParentElement, Pixels, RenderOnce, Size, Styled, Svg, TimedTransformation, Transformation,
    Window, canvas, div, point, px, radians, size, svg,
};
use std::time::{Duration, Instant};

/// Where a part is: as CSS moves a box, scaled and turned about a point of its own and then moved,
/// with the whole mark turned about its middle. Lengths are shares of the mark's side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub about: [f32; 2],
    /// Clockwise, in degrees.
    pub turn: f32,
    pub scale: f32,
    pub down: f32,
    /// How far the mark has turned with all of its parts.
    pub whole: f32,
    pub opacity: f32,
}

impl Pose {
    /// Where the part was drawn.
    pub const REST: Self = Self {
        about: [0.5, 0.5],
        turn: 0.,
        scale: 1.,
        down: 0.,
        whole: 0.,
        opacity: 1.,
    };

    /// How far the middle of a mark as large as `side` goes, as the part is scaled and turned about
    /// that rather than about its own point.
    fn middle(self, side: Size<Pixels>) -> [f32; 2] {
        let turned = |[x, y]: [f32; 2], degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            [x * cos - y * sin, x * sin + y * cos]
        };
        let [width, height] = [side.width.as_f32(), side.height.as_f32()];
        let about = [
            (self.about[0] - 0.5) * width,
            (self.about[1] - 0.5) * height,
        ];
        let own = turned(about, self.turn);
        let moved = [
            about[0] - self.scale * own[0],
            about[1] - self.scale * own[1] + self.down * height,
        ];
        turned(moved, self.whole)
    }

    /// The same as the window has it, which scales and turns about the middle.
    pub fn on(self, side: Size<Pixels>) -> Transformation {
        let [x, y] = self.middle(side);
        Transformation::rotate(radians((self.whole + self.turn).to_radians()))
            .with_scaling(size(self.scale, self.scale))
            .with_translation(point(px(x), px(y)))
            .with_alpha(self.opacity)
    }
}

/// Where a part is once a time has passed since the mark appeared, as large as the mark is.
pub type Moves = fn(Duration, Size<Pixels>) -> Transformation;

/// A part of a mark.
#[derive(Clone, Copy)]
pub struct Part {
    /// Its folder among the assets, and its name there.
    drawing: [&'static str; 2],
    still: Pose,
    moves: Option<Moves>,
    across: Option<Duration>,
}

/// The drawing `drawing` of assets/marks, where it was drawn.
pub const fn mark_part(drawing: &'static str) -> Part {
    part_of(["marks", drawing])
}

/// The icon `icon`, where it was drawn.
pub const fn icon_part(icon: &'static str) -> Part {
    part_of(["icons", icon])
}

const fn part_of(drawing: [&'static str; 2]) -> Part {
    Part {
        drawing,
        still: Pose::REST,
        moves: None,
        across: None,
    }
}

impl Part {
    /// Where it is while nothing moves.
    pub const fn still(mut self, still: Pose) -> Self {
        self.still = still;
        self
    }

    pub const fn moves(mut self, moves: Moves) -> Self {
        self.moves = Some(moves);
        self
    }

    /// Has each column of the display's pixels move by itself, the further right the later, up to
    /// `later` at the mark's end: so light crosses a drawing that stands.
    pub const fn across(mut self, later: Duration) -> Self {
        self.across = Some(later);
        self
    }

    /// The part, `side` pixels large in `color`, moving since `began` or standing.
    fn draw(self, side: Pixels, color: Hsla, began: Option<Instant>) -> AnyElement {
        let [folder, name] = self.drawing;
        let still = self.still.on(size(side, side));
        let drawn = move || {
            svg()
                .path(format!("{folder}/{name}.svg"))
                .size(side)
                .text_color(color)
        };
        let whole = || drawn().absolute().inset_0();
        let Some((moves, began)) = self.moves.zip(began) else {
            return whole().with_transformation(still).into_any_element();
        };
        let motion = move |began| TimedTransformation::following(began, moves).from(still);
        let Some(later) = self.across else {
            let moving = whole().with_timed_transformation(motion(began));
            return moving.into_any_element();
        };
        let column = move |share: f32| {
            drawn().with_timed_transformation(motion(began + later.mul_f32(share)))
        };
        canvas(
            move |bounds, window, cx| columns(column, bounds, window, cx),
            |_, columns, window, cx| {
                for (mut column, bounds) in columns {
                    let mask = Some(ContentMask { bounds });
                    window.with_content_mask(mask, |window| column.paint(window, cx));
                }
            },
        )
        .absolute()
        .inset_0()
        .size(side)
        .into_any_element()
    }
}

/// A drawing over `bounds` once for each column of the display's pixels there, with what shows of it:
/// `column` draws the one so far along. A mask covers every pixel it touches, so each lies within its
/// own.
fn columns(
    column: impl Fn(f32) -> Svg,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<(AnyElement, Bounds<Pixels>)> {
    let pixel = 1. / window.scale_factor();
    let [left, right] = [bounds.left(), bounds.right()].map(|edge| window.pixel_snap(edge));
    let count = ((right - left).as_f32() / pixel).round() as usize;
    let room = bounds.size.map(AvailableSpace::Definite);
    let columns = (0..count).map(|at| {
        let mut drawn = column((at as f32 + 0.5) / count as f32).into_any_element();
        drawn.prepaint_as_root(bounds.origin, room, window, cx);
        let from = left + px((at as f32 + 0.25) * pixel);
        let within = size(px(pixel / 2.), bounds.size.height);
        (drawn, Bounds::new(point(from, bounds.top()), within))
    });
    columns.collect()
}

/// A moment of a CSS animation: the share of its period, what it has then, and the curve on the way
/// to the next.
pub type Key = (f32, f32, Curve);

/// The curve of what goes at one pace, and CSS's `ease-out`.
pub const LINEAR: Curve = [0., 0., 1., 1.];
pub const EASE_OUT: Curve = [0., 0., 0.58, 1.];

/// What `keys` have at `share` of their period.
pub fn keyed(keys: &[Key], share: f32) -> f32 {
    let next = keys.iter().position(|(at, ..)| *at > share);
    let (before, next) = match next {
        Some(0) => return keys[0].1,
        Some(next) => (keys[next - 1], keys[next]),
        None => return keys.last().map_or(0., |key| key.1),
    };
    let passed = (share - before.0) / (next.0 - before.0);
    let passed = if before.2 == LINEAR {
        passed
    } else {
        eased(before.2, passed)
    };
    before.1 + (next.1 - before.1) * passed
}

/// How far into its period what repeats each `seconds` is.
pub fn cycle(passed: Duration, seconds: f64) -> f32 {
    (passed.as_secs_f64() / seconds).fract() as f32
}

/// How far along its way what goes there and back, each in `seconds`, is.
pub fn sway(passed: Duration, seconds: f64) -> f32 {
    1. - (cycle(passed, seconds * 2.) * 2. - 1.).abs()
}

#[derive(IntoElement)]
pub struct LiveMark {
    id: ElementId,
    side: f32,
    color: Hsla,
    parts: Vec<Part>,
    lives: bool,
}

/// A mark of `parts`, `side` pixels large at the interface's usual size, in `color`. `id` stays the
/// same while the mark does: its motion begins as it first shows.
pub fn live_mark(
    id: impl Into<ElementId>,
    side: f32,
    color: Hsla,
    parts: impl Into<Vec<Part>>,
) -> LiveMark {
    LiveMark {
        id: id.into(),
        side,
        color,
        parts: parts.into(),
        lives: true,
    }
}

impl LiveMark {
    /// Has it stand, as in a card.
    pub fn stands(mut self) -> Self {
        self.lives = false;
        self
    }
}

/// Whether the sidebar's marks of agents at work move (`sidebarMoves`).
pub fn marks_move(cx: &App) -> bool {
    look::settings(cx).sidebar_motion && !cx.reduce_motion()
}

impl RenderOnce for LiveMark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let side = cx.look().control_px(self.side);
        let began = (self.lives && marks_move(cx)).then(|| {
            let now = cx.background_executor().now();
            let began = window.use_keyed_state((self.id, "began"), cx, |_, _| now);
            *began.read(cx)
        });
        let parts = self.parts.into_iter();
        div()
            .relative()
            .flex_none()
            .size(side)
            .children(parts.map(|part| part.draw(side, self.color, began)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{motion::EASE_IN_OUT, testing};
    use gpui_kit::TestAppContext;
    use std::{cell::RefCell, rc::Rc};

    #[gpui_kit::test]
    fn light_crosses_a_mark_by_whole_columns_of_the_display(cx: &mut TestAppContext) {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let kept = seen.clone();
        let (_, cx) = testing::stage(cx, move |_, _| {
            let kept = kept.clone();
            let mark = canvas(
                move |bounds, window, cx| {
                    let columns = columns(|_| svg(), bounds, window, cx).into_iter();
                    *kept.borrow_mut() = columns.map(|(_, mask)| mask).collect();
                },
                |_, _, _, _| {},
            );
            div()
                .pl(px(3.25))
                .child(mark.size(px(14.)))
                .into_any_element()
        });
        let scale = cx.update(|window, _| window.scale_factor());
        let pixels = |edge: Pixels| edge.as_f32() * scale;
        let shown: Vec<[f32; 2]> = seen
            .borrow()
            .iter()
            .map(|mask| [pixels(mask.left()).floor(), pixels(mask.right()).ceil()])
            .collect();
        let first = (3.25 * scale + 0.5).floor();
        let wanted: Vec<[f32; 2]> = (0..(14. * scale) as usize)
            .map(|at| [first + at as f32, first + at as f32 + 1.])
            .collect();
        assert_eq!(shown, wanted);
    }

    #[test]
    fn keyframes_go_from_one_to_the_next_by_their_curves() {
        let keys = [
            (0., 0., LINEAR),
            (0.5, 10., EASE_IN_OUT),
            (0.7, 20., LINEAR),
            (1., 20., LINEAR),
        ];
        assert_eq!(keyed(&keys, 0.25), 5.);
        // A curve that is even is halfway there halfway.
        assert!((keyed(&keys, 0.6) - 15.).abs() < 1e-3);
        assert!(keyed(&keys, 0.52) < 11.);
        assert_eq!((keyed(&keys, 0.9), keyed(&keys, 1.)), (20., 20.));
        let at = Duration::from_millis;
        assert!((cycle(at(4500), 3.) - 0.5).abs() < 1e-6);
        assert!((sway(at(1500), 1.) - 0.5).abs() < 1e-6);
        assert!((sway(at(2250), 1.) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn a_part_turns_about_its_own_point() {
        let square = size(px(24.), px(24.));
        let moves = |pose: Pose, wanted: [f32; 2]| {
            let middle = pose.middle(square);
            let near = |at: usize| (middle[at] - wanted[at]).abs() < 1e-3;
            assert!(near(0) && near(1), "{middle:?} for {wanted:?}");
        };
        // A quarter turn about the lower left corner carries the middle from (12, -12) off that
        // corner to (12, 12), which is 24 further down.
        let corner = Pose {
            about: [0., 1.],
            turn: 90.,
            ..Pose::REST
        };
        moves(corner, [0., 24.]);
        // Half as large about its foot, it comes down by a quarter.
        let foot = Pose {
            about: [0.5, 1.],
            scale: 0.5,
            ..Pose::REST
        };
        moves(foot, [0., 6.]);
        // Turned over with its mark, what went down goes up.
        let over = Pose {
            down: 0.25,
            whole: 180.,
            ..Pose::REST
        };
        moves(over, [0., -6.]);
    }
}
