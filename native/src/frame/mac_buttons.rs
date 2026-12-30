//! The window's own buttons on macOS, which the system draws at its upper left over whatever stands there: the
//! list, the prints alone, the tabs or the head of the page, as the window is arranged, or that of Customize.
//! That keeps clear of them, and they stand in the middle of its row. In full screen they are away, and so is
//! their room.
use super::{Fit, RAIL, lay, on_mac, tabbed};
use crate::{
    look::{
        HasLook,
        arranged::{self, Edge, SideKind},
    },
    model::HasModel,
};
use gpui_kit::{App, Pixels, Point, Window, point, px};

/// Where the first begins, how far the last reaches with the room beside it, and half of how high they are.
/// These are points of the screen: a window that is zoomed has buttons of the usual size.
const LEFT: f32 = 18.;
const REACH: f32 = 88.;
const HALF: f32 = 8.;
/// What the rail leaves free beneath them, and the list where it begins there.
const BENEATH: f32 = 8.;
/// How far a button that begins a head reaches out of it (`.head > .ib:first-child`).
const OUT: f32 = 8.;

/// How far from the window's left they reach, in its own pixels, or nothing where there are none.
fn reach(window: &Window) -> Option<f32> {
    let shows = on_mac() && !window.is_fullscreen();
    shows.then(|| REACH / window.content_zoom())
}

/// Whether the list stands at the window's left, and none of the page does.
fn lists(window: &Window, cx: &App) -> bool {
    let (side, frame) = (cx.own().side.clone(), cx.model().frame.read(cx));
    match (Fit::of(window).phone(), side.kind) {
        (true, _) => !frame.deep,
        (false, SideKind::Hidden) => frame.drawer && side.at == Edge::Left,
        (false, kind) => kind == SideKind::List && side.at == Edge::Left,
    }
}

/// How far below the window's edge the middle of the row lies that stands at its upper left (`.side`,
/// `.toptabs`, `.sheet` and `.head` in the stylesheets).
fn middle(window: &Window, cx: &App) -> f32 {
    if cx.model().frame.read(cx).edit.is_some() {
        // `.desk-head`
        return 22.;
    }
    let full = cx.own().frame == arranged::Frame::Full;
    match (Fit::of(window).phone(), lists(window, cx)) {
        (true, _) => 26.,
        (false, true) => 30.,
        (false, false) if tabbed(window, cx) => {
            if full {
                20.
            } else {
                23.5
            }
        }
        (false, false) if full => 23.,
        (false, false) => 30.,
    }
}

/// Where the system is to draw them, or nothing where it draws none.
pub fn place(window: &Window, cx: &App) -> Option<Point<Pixels>> {
    reach(window)?;
    let middle = middle(window, cx) * window.content_zoom();
    Some(point(px(LEFT), px((middle - HALF).max(0.).round())))
}

/// Has them drawn in the middle of the row that is beneath them now. They stand at `last`.
pub fn follow(last: &mut Option<Point<Pixels>>, window: &mut Window, cx: &mut App) {
    #[cfg(target_os = "macos")]
    fn draws(at: Point<Pixels>, window: &mut Window) {
        window.set_traffic_light_position(at);
    }
    #[cfg(not(target_os = "macos"))]
    fn draws(_: Point<Pixels>, _: &mut Window) {}
    let Some(at) = place(window, cx).filter(|at| *last != Some(*at)) else {
        return;
    };
    *last = Some(at);
    // Never while the window is drawn.
    window.defer(cx, move |window, _| draws(at, window));
}

/// What the first row of the list leaves free for them: at its left, or above it where that would leave less than
/// `least` of the `wide` it is. Neither where they are not over it.
pub fn by_list(wide: f32, least: f32, window: &Window, cx: &App) -> (f32, f32) {
    let phone = Fit::of(window).phone();
    let Some(reach) = reach(window).filter(|_| phone || lists(window, cx)) else {
        return (0., 0.);
    };
    if wide - reach >= least {
        return (reach, 0.);
    }
    // Where the row would begin beside them (`.side`).
    let begins = if phone { 0. } else { 7. };
    (0., beneath(window, cx) - begins)
}

/// How far below the window's edge what stands beneath them begins.
fn beneath(window: &Window, cx: &App) -> f32 {
    middle(window, cx) + HALF / window.content_zoom() + BENEATH
}

/// How far from the window's edge the prints of the rail begin for them, or 0 where they are not over it.
pub fn above_rail(window: &Window, cx: &App) -> f32 {
    let over = cx.own().side.at == Edge::Left && reach(window).is_some();
    if over { beneath(window, cx) } else { 0. }
}

/// How far they reach over what stands atop the page, from its left, or nothing where they do not. A list that lies
/// over the page for a moment moves nothing in it.
fn over_page(window: &Window, cx: &App) -> Option<f32> {
    let own = cx.own();
    let begins = match own.side.kind {
        _ if Fit::of(window).phone() => 0.,
        SideKind::List if own.side.at == Edge::Left => return None,
        SideKind::Rail if own.side.at == Edge::Left => RAIL,
        // The tabs begin at the edge of the window, and the sheet stands off it.
        _ if tabbed(window, cx) || own.frame == arranged::Frame::Full => 0.,
        _ => 7.,
    };
    let over = reach(window)? - begins;
    (over > 0.).then_some(over)
}

/// How far from its own left what stands atop the page begins for them, be that the tabs or its head, or 0 where
/// they are not over it.
pub fn beside_page(window: &Window, cx: &App) -> f32 {
    let lists = Fit::of(window).phone() || cx.own().side.kind == SideKind::Hidden;
    // The button that shows the list.
    let out = lists && !tabbed(window, cx);
    over_page(window, cx).map_or(0., |over| over + if out { OUT } else { 0. })
}

/// The same for the head of what lies over the end of the page, `wide` of it: one that leaves little of a narrow
/// page in sight lies under them as well.
pub fn beside_over(wide: f32, window: &Window, cx: &App) -> f32 {
    let over = over_page(window, cx).filter(|_| !tabbed(window, cx));
    let free = (lay(window, cx).page - wide).max(0.);
    over.map_or(0., |over| (over + OUT - free).max(0.))
}

/// How far from the window's left the head of Customize begins for them, which has them in its middle.
pub fn beside_customize(window: &Window) -> Option<f32> {
    reach(window)
}

/// Where the head of what fills the window begins for them, as that of a large picture does: how far from the
/// window's left, and from its upper edge for a row `high` pixels high to have them in its middle.
pub fn beside_large(high: f32, window: &Window, cx: &App) -> Option<(f32, f32)> {
    reach(window).map(|reach| (reach, (middle(window, cx) - high / 2.).max(0.)))
}
