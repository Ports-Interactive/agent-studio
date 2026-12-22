//! What scrolls, as 1.x's boxes do: the wheel and the keyboard glide it as they glide a page in
//! Chromium (wheel.rs), and while there is more than fits, a scrollbar stands beside it as styles.css
//! asks for one (`scrollbar-width: thin`) and Chromium draws it on Windows.
use crate::{
    look::HasLook,
    wheel::{Glide, LINE, Taker},
};
use gpui_kit::{
    Along, AnyElement, App, Axis, Bounds, Context, Div, ElementId, Entity, FocusHandle, Hitbox,
    HitboxBehavior, Hsla, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Point,
    RenderOnce, ScrollDelta, ScrollEvent, ScrollHandle, StatefulInteractiveElement,
    StyleRefinement, Styled, Task, Window, base::ScrollbarHandle, canvas, div, fill, point,
    prelude::*, px,
};
use std::{rc::Rc, time::Duration};

/// How much room a scrollbar takes beside what it scrolls, and how wide its thumb is within it.
const ROOM: f32 = 10.;
const THUMB: f32 = 6.;
/// The room of the arrow at either end.
const END: f32 = 12.;
/// How far from the end an arrow lies, and how long it is.
const ARROW: [f32; 2] = [4., 4.];
/// The thumb is never shorter.
const SHORTEST: f32 = 17.;
/// How far an arrow, or an arrow key, goes, and which part of what shows a page is.
const STEP: f32 = 40.;
const PAGE: f32 = 0.875;
/// How long a press waits before it goes on, and how often it does then.
const HOLDS: Duration = Duration::from_millis(250);
const REPEATS: Duration = Duration::from_millis(50);

type Handle = Rc<dyn ScrollbarHandle>;

/// A part of a scrollbar.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    /// The arrow towards the beginning.
    Back,
    /// The one towards the end.
    On,
    Thumb,
    /// Beside the thumb, towards the beginning or the end.
    Before,
    After,
}

/// Where a scrollbar's thumb lies along it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lies {
    start: Pixels,
    length: Pixels,
    /// How far it can go.
    free: Pixels,
}

/// A scrollbar as long as `bar` for `content` of which `shown` shows, `past` of it scrolled past.
fn lies(bar: Pixels, shown: Pixels, content: Pixels, past: Pixels) -> Lies {
    let track = (bar - px(END * 2.)).max(px(0.));
    let length = (track * (shown / content)).max(px(SHORTEST)).min(track);
    let free = track - length;
    let share = (past / (content - shown).max(px(1.))).clamp(0., 1.);
    Lies {
        start: px(END) + free * share,
        length,
        free,
    }
}

impl Lies {
    fn part(&self, at: Pixels, bar: Pixels) -> Part {
        match at {
            at if at < px(END) => Part::Back,
            at if at >= bar - px(END) => Part::On,
            at if at < self.start => Part::Before,
            at if at < self.start + self.length => Part::Thumb,
            _ => Part::After,
        }
    }
}

/// What a box that scrolls keeps.
struct Scroller {
    handle: ScrollHandle,
    focus: FocusHandle,
    taker: Taker,
    glides: [Option<Glide>; 2],
    /// A frame is asked for to go on gliding.
    goes: bool,
    over: Option<(Axis, Part)>,
    held: Option<(Axis, Part)>,
    /// Where on the thumb it was taken, from its start.
    grip: Pixels,
    repeats: Option<Task<()>>,
}

fn at(axis: Axis) -> usize {
    match axis {
        Axis::Horizontal => 0,
        Axis::Vertical => 1,
    }
}

/// How far the content was scrolled past along `axis`, and how far it can be.
fn reach(handle: &Handle, axis: Axis) -> (Pixels, Pixels) {
    let shown = handle.viewport_bounds().size.along(axis);
    let most = (handle.content_size().along(axis) - shown).max(px(0.));
    ((-handle.offset().along(axis)).clamp(px(0.), most), most)
}

/// Whether there is more than fits along `axis`, a hair aside.
fn overflows(handle: &Handle, axis: Axis) -> bool {
    reach(handle, axis).1 > px(0.5)
}

impl Scroller {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            handle: ScrollHandle::new(),
            focus: cx.focus_handle(),
            taker: Taker::default(),
            glides: [None, None],
            goes: false,
            over: None,
            held: None,
            grip: px(0.),
            repeats: None,
        }
    }

    /// Goes to `past`, at once.
    fn put(&mut self, axis: Axis, past: Pixels, handle: &Handle, cx: &mut Context<Self>) {
        let offset = handle.offset();
        handle.set_offset(offset.apply_along(axis, |_| -past));
        cx.notify();
    }

    /// Moves by `by`, gliding there unless the system asks for less motion.
    fn go(
        &mut self,
        axis: Axis,
        by: Pixels,
        handle: &Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (past, most) = reach(handle, axis);
        let now = cx.background_executor().now();
        let glide = &mut self.glides[at(axis)];
        let from = glide.as_ref().map_or(past, |glide| px(glide.end() as f32));
        let to = (from + by).clamp(px(0.), most);
        if cx.reduce_motion() {
            *glide = None;
            return self.put(axis, to, handle, cx);
        }
        match glide {
            Some(glide) => glide.go_on(f64::from(to.as_f32()), now),
            None => {
                let [past, to] = [past, to].map(|place| f64::from(place.as_f32()));
                *glide = Some(Glide::new(past, to, now));
            }
        }
        self.glide_on(handle, window, cx);
    }

    /// Moves with each frame while anything glides.
    fn glide_on(&mut self, handle: &Handle, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.goes, true) {
            return;
        }
        let (own, handle) = (cx.weak_entity(), handle.clone());
        window.on_next_frame(move |window, cx| {
            let _ = own.update(cx, |this, cx| {
                this.goes = false;
                let now = cx.background_executor().now();
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let Some(glide) = &this.glides[at(axis)] else {
                        continue;
                    };
                    let (place, over) = (glide.at(now), glide.is_over(now));
                    if over {
                        this.glides[at(axis)] = None;
                    }
                    let (_, most) = reach(&handle, axis);
                    this.put(axis, px(place as f32).clamp(px(0.), most), &handle, cx);
                }
                if this.glides.iter().any(Option::is_some) {
                    this.glide_on(&handle, window, cx);
                }
            });
        });
    }

    /// The wheel turned over it. Answers whether it is its own turn.
    fn turned(
        &mut self,
        event: &ScrollEvent,
        axes: [bool; 2],
        handle: &Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // With Ctrl it would zoom, which nothing here does.
        if event.modifiers.control {
            return false;
        }
        let page = handle.viewport_bounds().size;
        let (by, glides) = match event.delta {
            // A system that turns whole screens has no number of lines for them.
            ScrollDelta::Lines(lines) if lines.x.abs().max(lines.y.abs()) > 1000. => {
                let pages = lines.map(|lines| lines.signum() * f32::from(lines != 0.) * PAGE);
                (point(page.width * pages.x, page.height * pages.y), true)
            }
            ScrollDelta::Lines(lines) => (lines.map(|lines| px(lines * LINE)), true),
            ScrollDelta::Pixels(pixels) => (pixels, false),
        };
        let moves = |axis: Axis| {
            let by = -by.along(axis);
            let (past, most) = reach(handle, axis);
            axes[at(axis)] && ((by < px(0.) && past > px(0.)) || (by > px(0.) && past < most))
        };
        let can = || moves(Axis::Horizontal) || moves(Axis::Vertical);
        let now = cx.background_executor().now();
        if !self.taker.takes(event.position, now, can) {
            return false;
        }
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let by = -by.along(axis);
            if !axes[at(axis)] || by == px(0.) {
                continue;
            }
            if glides {
                self.go(axis, by, handle, window, cx);
            } else {
                let (past, most) = reach(handle, axis);
                self.glides[at(axis)] = None;
                self.put(axis, (past + by).clamp(px(0.), most), handle, cx);
            }
        }
        true
    }

    /// A key that scrolls, as in a browser. Answers whether it is one.
    fn key(
        &mut self,
        event: &KeyDownEvent,
        axes: [bool; 2],
        handle: &Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let keys = &event.keystroke;
        let held = keys.modifiers;
        if held.control || held.alt || held.platform {
            return false;
        }
        let page = handle.viewport_bounds().size.height * PAGE;
        let whole = handle.content_size().height;
        let (axis, by) = match keys.key.as_str() {
            "up" => (Axis::Vertical, px(-STEP)),
            "down" => (Axis::Vertical, px(STEP)),
            "left" => (Axis::Horizontal, px(-STEP)),
            "right" => (Axis::Horizontal, px(STEP)),
            "pageup" => (Axis::Vertical, -page),
            "pagedown" => (Axis::Vertical, page),
            "space" if held.shift => (Axis::Vertical, -page),
            "space" => (Axis::Vertical, page),
            "home" => (Axis::Vertical, -whole),
            "end" => (Axis::Vertical, whole),
            _ => return false,
        };
        if !axes[at(axis)] || !overflows(handle, axis) {
            return false;
        }
        self.go(axis, by, handle, window, cx);
        true
    }

    /// Does once what a press on `part` does.
    fn press(
        &mut self,
        axis: Axis,
        part: Part,
        handle: &Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = handle.viewport_bounds().size.along(axis) * PAGE;
        let by = match part {
            Part::Back => px(-STEP),
            Part::On => px(STEP),
            Part::Before => -page,
            Part::After => page,
            Part::Thumb => return,
        };
        self.go(axis, by, handle, window, cx);
    }
}

/// The scrollbar along `axis`, over the edge of what holds it.
fn bar(axis: Axis, kept: &Entity<Scroller>, handle: &Handle, cx: &App) -> impl IntoElement + use<> {
    let look = cx.look();
    let state = kept.read(cx);
    let answers = state.held.or(state.over).filter(|(on, _)| *on == axis);
    let answers = answers.map(|(_, part)| part);
    let color = |parts: &[Part]| match answers {
        Some(part) if parts.contains(&part) => look.scrollbar_held(),
        _ => look.scrollbar,
    };
    let colors = [
        color(&[Part::Back]),
        color(&[Part::Thumb]),
        color(&[Part::On]),
    ];
    let (measured, drawn) = (handle.clone(), handle.clone());
    let kept = kept.clone();
    canvas(
        move |bounds, window, _| {
            let shown = measured.viewport_bounds().size.along(axis);
            let content = measured.content_size().along(axis);
            let past = reach(&measured, axis).0;
            let lies = lies(bounds.size.along(axis), shown, content, past);
            (
                lies,
                window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll),
            )
        },
        move |bounds, (lies, hitbox), window, _| {
            draw(axis, bounds, lies, colors, window);
            hears(axis, bounds, lies, hitbox, &kept, &drawn, window);
        },
    )
    .absolute()
    .map(|this| match axis {
        Axis::Vertical => this.top_0().bottom_0().right_0().w(px(ROOM)),
        Axis::Horizontal => this.left_0().right_0().bottom_0().h(px(ROOM)),
    })
}

/// A place along `axis` and across it, from the corner of `bounds`.
fn place(axis: Axis, bounds: &Bounds<Pixels>, along: Pixels, across: Pixels) -> Point<Pixels> {
    bounds.origin
        + match axis {
            Axis::Vertical => point(across, along),
            Axis::Horizontal => point(along, across),
        }
}

fn draw(
    axis: Axis,
    bounds: Bounds<Pixels>,
    lies: Lies,
    [back, thumb, on]: [Hsla; 3],
    window: &mut Window,
) {
    let within = |along: Pixels, across: f32| place(axis, &bounds, along, px(across));
    let beside = (ROOM - THUMB) / 2.;
    let corners = Bounds::from_corners(
        within(lies.start, beside),
        within(lies.start + lies.length, beside + THUMB),
    );
    window.paint_quad(fill(corners, thumb).corner_radii(px(THUMB / 2.)));
    // A blunt triangle at either end.
    let length = bounds.size.along(axis);
    let middle = ROOM / 2.;
    for (color, towards_end) in [(back, false), (on, true)] {
        let along = |down: f32| {
            let from = px(ARROW[0] + down);
            if towards_end { length - from } else { from }
        };
        let mut path = PathBuilder::fill();
        path.move_to(within(along(0.), middle - 0.6));
        path.line_to(within(along(0.), middle + 0.6));
        path.line_to(within(along(ARROW[1] - 0.9), middle + 2.8));
        path.line_to(within(along(ARROW[1]), middle + 2.6));
        path.line_to(within(along(ARROW[1]), middle - 2.6));
        path.line_to(within(along(ARROW[1] - 0.9), middle - 2.8));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

/// Answers the pointer on a scrollbar.
fn hears(
    axis: Axis,
    bounds: Bounds<Pixels>,
    lies: Lies,
    hitbox: Hitbox,
    kept: &Entity<Scroller>,
    handle: &Handle,
    window: &mut Window,
) {
    let length = bounds.size.along(axis);
    let along = move |at: Point<Pixels>| at.along(axis) - bounds.origin.along(axis);
    let (state, scrolled, over) = (kept.clone(), handle.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if !phase.bubble() || event.button != MouseButton::Left || !over.is_hovered(window) {
            return;
        }
        // The keyboard stays where it is.
        window.prevent_default();
        cx.stop_propagation();
        let at = along(event.position);
        let part = lies.part(at, length);
        let handle = scrolled.clone();
        state.update(cx, |this, cx| {
            this.held = Some((axis, part));
            this.grip = at - lies.start;
            if part == Part::Thumb {
                this.glides = [None, None];
                handle.start_drag();
            } else {
                this.press(axis, part, &handle, window, cx);
                this.repeats = Some(cx.spawn_in(window, async move |this, cx| {
                    let mut wait = HOLDS;
                    loop {
                        cx.background_executor().timer(wait).await;
                        wait = REPEATS;
                        // Paging stops where the thumb comes under the pointer.
                        let went_on = this.update_in(cx, |this, window, cx| {
                            let goes = this.held == Some((axis, part)) && this.over == this.held;
                            if goes {
                                this.press(axis, part, &handle, window, cx);
                            }
                            this.held.is_some()
                        });
                        if !went_on.unwrap_or(false) {
                            break;
                        }
                    }
                }));
            }
            cx.notify();
        });
    });
    let (state, scrolled, over) = (kept.clone(), handle.clone(), hitbox);
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if !phase.bubble() {
            return;
        }
        let at = along(event.position);
        let held = state.read(cx).held;
        if held == Some((axis, Part::Thumb)) {
            let (_, most) = reach(&scrolled, axis);
            state.update(cx, |this, cx| {
                let share = (at - this.grip - px(END)) / lies.free.max(px(1.));
                this.put(axis, most * share.clamp(0., 1.), &scrolled, cx);
            });
            return cx.stop_propagation();
        }
        let hovers = over.is_hovered(window);
        let now = hovers.then(|| (axis, lies.part(at, length)));
        let before = state.read(cx).over;
        // Each of two bars speaks for itself.
        if now != before && (now.is_some() || before.is_some_and(|(on, _)| on == axis)) {
            state.update(cx, |this, cx| {
                this.over = now;
                cx.notify();
            });
        }
    });
    let (state, scrolled) = (kept.clone(), handle.clone());
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase.bubble() && state.read(cx).held.is_some_and(|(on, _)| on == axis) {
            state.update(cx, |this, cx| {
                if this.held.take() == Some((axis, Part::Thumb)) {
                    scrolled.end_drag();
                }
                this.repeats = None;
                cx.notify();
            });
        }
    });
}

/// Hears the wheel over what `handle` scrolls. What is painted after it hears it before.
fn wheel(
    kept: &Entity<Scroller>,
    handle: &Handle,
    axes: [bool; 2],
    shown: [bool; 2],
) -> impl IntoElement + use<> {
    let (measured, scrolled) = (handle.clone(), handle.clone());
    let kept = kept.clone();
    let redraws = kept.clone();
    canvas(
        move |_, window, cx| {
            // What fits is known only once it was laid out: the scrollbar comes, or goes, with the
            // next frame.
            let now = [Axis::Horizontal, Axis::Vertical]
                .map(|axis| axes[at(axis)] && overflows(&measured, axis));
            if now != shown {
                window.defer(cx, move |_, cx| redraws.update(cx, |_, cx| cx.notify()));
            }
            window.insert_hitbox(measured.viewport_bounds(), HitboxBehavior::Normal)
        },
        move |_, hitbox: Hitbox, window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if !phase.bubble() || !hitbox.should_handle_scroll(window) {
                    return;
                }
                let taken = kept.update(cx, |this, cx| {
                    this.turned(event, axes, &scrolled, window, cx)
                });
                if taken {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
}

/// Scrolls one of Kit's text areas as the boxes here are scrolled.
pub(super) fn of_text(
    id: &ElementId,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::base::input::EditorScrollbarRenderer {
    let key = (id.clone(), "scroller");
    let kept = window.use_keyed_state(key, cx, |_, cx| Scroller::new(cx));
    Rc::new(move |text, _, cx| {
        let handle: Handle = Rc::new(text);
        let shown = [false, overflows(&handle, Axis::Vertical)];
        let bar = shown[1].then(|| bar(Axis::Vertical, &kept, &handle, cx));
        div()
            .relative()
            .size_full()
            .child(wheel(&kept, &handle, [false, true], shown))
            .children(bar)
            .into_any_element()
    })
}

/// A box whose content scrolls within it. What it is styled with is the box's own; the content's
/// padding belongs in what it holds.
#[derive(IntoElement)]
pub struct ScrollBox {
    id: ElementId,
    outer: Div,
    handle: Option<ScrollHandle>,
    axes: [bool; 2],
    children: Vec<AnyElement>,
}

/// A box that scrolls down.
pub fn scroll_box(id: impl Into<ElementId>) -> ScrollBox {
    ScrollBox {
        id: id.into(),
        outer: div(),
        handle: None,
        axes: [false, true],
        children: Vec::new(),
    }
}

impl ScrollBox {
    /// Scrolls sideways instead, over what it holds side by side: `flex_none` keeps each as wide as
    /// it is.
    pub fn sideways(mut self) -> Self {
        self.axes = [true, false];
        self
    }

    /// Scrolls by `handle`, which others read and move too.
    pub fn track(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}

impl Styled for ScrollBox {
    fn style(&mut self) -> &mut StyleRefinement {
        self.outer.style()
    }
}

impl ParentElement for ScrollBox {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ScrollBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = (self.id.clone(), "scroller");
        let kept = window.use_keyed_state(key, cx, |_, cx| Scroller::new(cx));
        let own = kept.read(cx);
        let tracked = self.handle.unwrap_or_else(|| own.handle.clone());
        let focus = own.focus.clone();
        let handle: Handle = Rc::new(tracked.clone());
        let axes = self.axes;
        let shown = [Axis::Horizontal, Axis::Vertical]
            .map(|axis| axes[at(axis)] && overflows(&handle, axis));
        let bars = [Axis::Horizontal, Axis::Vertical]
            .into_iter()
            .filter(|axis| shown[at(*axis)])
            .map(|axis| bar(axis, &kept, &handle, cx).into_any_element())
            .collect::<Vec<_>>();
        let (keyed, pressed) = (kept.clone(), handle.clone());
        self.outer
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(self.id)
                    .track_focus(&focus)
                    .on_key_down(move |event, window, cx| {
                        let taken = keyed
                            .update(cx, |this, cx| this.key(event, axes, &pressed, window, cx));
                        if taken {
                            cx.stop_propagation();
                        }
                    })
                    .flex_auto()
                    .w_full()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .track_scroll(&tracked)
                    .when(shown[1], |this| this.pr(px(ROOM)))
                    .when(shown[0], |this| this.pb(px(ROOM)))
                    .when(axes[0], |this| this.flex())
                    .child(wheel(&kept, &handle, axes, shown))
                    .children(self.children),
            )
            .children(bars)
    }
}

/// One of GPUI's own lists, which draws only the rows in view, scrolled as the boxes here are.
#[derive(IntoElement)]
pub struct ScrollList {
    id: ElementId,
    outer: Div,
    handle: Handle,
    list: AnyElement,
}

/// `list`, which `handle` scrolls, and which fills what this is styled as.
pub fn scroll_list(
    id: impl Into<ElementId>,
    handle: &(impl ScrollbarHandle + Clone),
    list: impl IntoElement,
) -> ScrollList {
    ScrollList {
        id: id.into(),
        outer: div(),
        handle: Rc::new(handle.clone()),
        list: list.into_any_element(),
    }
}

impl Styled for ScrollList {
    fn style(&mut self) -> &mut StyleRefinement {
        self.outer.style()
    }
}

impl RenderOnce for ScrollList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = (self.id.clone(), "scroller");
        let kept = window.use_keyed_state(key, cx, |_, cx| Scroller::new(cx));
        let axes = [false, true];
        let shown = [false, overflows(&self.handle, Axis::Vertical)];
        let bar = shown[1].then(|| bar(Axis::Vertical, &kept, &self.handle, cx));
        self.outer
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_auto()
                    .w_full()
                    .min_h(px(0.))
                    .when(shown[1], |this| this.pr(px(ROOM)))
                    .child(self.list),
            )
            // Heard before the list hears the wheel, which would jump.
            .child(wheel(&kept, &self.handle, axes, shown))
            .children(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thumb_lies_as_the_content_does() {
        // 672 pixels in 180, as native/pictures measures it in 1.x.
        let lies = |past: f32| lies(px(180.), px(180.), px(672.), px(past));
        let top = lies(0.);
        assert_eq!(top.start, px(12.));
        assert!((top.length.as_f32() - 41.79).abs() < 0.01, "{top:?}");
        let end = lies(492.);
        assert!((end.start + end.length - px(168.)).abs() < px(0.01));
        assert_eq!(top.part(px(5.), px(180.)), Part::Back);
        assert_eq!(top.part(px(13.), px(180.)), Part::Thumb);
        assert_eq!(top.part(px(100.), px(180.)), Part::After);
        assert_eq!(end.part(px(100.), px(180.)), Part::Before);
        assert_eq!(end.part(px(170.), px(180.)), Part::On);
        // However long the content, there is something to take hold of.
        let long = super::lies(px(180.), px(180.), px(1e6), px(0.));
        assert_eq!(long.length, px(17.));
    }
}
