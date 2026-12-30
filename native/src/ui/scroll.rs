//! What scrolls, as 1.x's boxes do: the wheel and the keyboard glide it as they glide a page in
//! Chromium (wheel.rs), and while there is more than fits, a scrollbar stands beside it as styles.css
//! asks for one (`scrollbar-width: thin`) and Chromium draws it on Windows. The middle button scrolls
//! it as well (pan.rs).
pub(super) mod pan;

use super::{Held, layered, ringed, typing};
use crate::{
    look::HasLook,
    wheel::{Glide, LINE, Taker},
};
use gpui_kit::{
    Along, AnyElement, App, Axis, Bounds, Context, Div, Edges, ElementId, Entity, FocusHandle,
    Global, Hitbox, HitboxBehavior, Hsla, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels,
    Point, RenderOnce, Role, ScrollDelta, ScrollEvent, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement, StyleRefinement, Styled, Task, WeakEntity, Window,
    base::{Scrollbar, ScrollbarAxis, ScrollbarHandle},
    canvas, div, fill, point,
    prelude::*,
    px, size,
};
use std::{
    cell::Cell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// How wide a scrollbar is, and its thumb within it.
const WIDTH: f32 = 10.;
const THUMB: f32 = 6.;
/// The room of the arrow at either end.
const END: f32 = 12.;
/// How far from the end an arrow lies, and how long it is.
const ARROW: [f32; 2] = [4., 4.];
/// The thumb is never shorter, in the display's own pixels.
const SHORTEST: f32 = 17.;
/// How far an arrow, or an arrow key, goes, and which part of what shows a page is.
const STEP: f32 = 40.;
const PAGE: f32 = 0.875;
/// How long a press waits before it goes on, and how often it does then.
const HOLDS: Duration = Duration::from_millis(250);
const REPEATS: Duration = Duration::from_millis(50);

/// How much room a scrollbar takes beside what it scrolls: whole pixels of the display.
pub fn bar_room(window: &Window) -> Pixels {
    window.pixel_snap(px(WIDTH))
}

/// A page of what shows `view` long: a browser takes both in whole pixels of the display.
fn page(view: Pixels, window: &Window) -> Pixels {
    let scale = window.scale_factor();
    let shown = (window.pixel_snap(view) * scale).round();
    (shown * PAGE).floor() / scale
}

type Handle = Rc<dyn ScrollbarHandle>;
/// How much further from its beginning what is scrolled came to be since this was last asked,
/// without having moved.
type Drifts = Rc<dyn Fn() -> Pixels>;
type Keys = Rc<dyn Fn(&KeyDownEvent, &mut App)>;
/// Hears which way it is scrolled, down or not.
type Turns = Rc<dyn Fn(bool, &mut App)>;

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
    /// There is nothing else of the bar that answers.
    alone: bool,
}

/// A scrollbar as long as `bar` for `content` of which `shown` shows, `past` of it scrolled past, on
/// a display at `scale`.
fn lies(bar: Pixels, shown: Pixels, content: Pixels, past: Pixels, scale: f32) -> Lies {
    let track = (bar - px(END * 2.)).max(px(0.));
    let shortest = px(SHORTEST / scale);
    let length = (track * (shown / content)).max(shortest).min(track);
    let free = track - length;
    let share = (past / (content - shown).max(px(1.))).clamp(0., 1.);
    Lies {
        start: px(END) + free * share,
        length,
        free,
        alone: false,
    }
}

/// How the thumb lies on a bar `length` long, with what `handle` moves scrolled to `past`.
fn lies_at(axis: Axis, length: Pixels, past: Pixels, handle: &Handle, scale: f32) -> Lies {
    let shown = handle.viewport_bounds().size.along(axis);
    lies(
        length,
        shown,
        handle.content_size().along(axis),
        past,
        scale,
    )
}

impl Lies {
    fn part(&self, at: Pixels, bar: Pixels) -> Part {
        match at {
            _ if self.alone => Part::Thumb,
            at if at < px(END) => Part::Back,
            at if at >= bar - px(END) => Part::On,
            at if at < self.start => Part::Before,
            at if at < self.start + self.length => Part::Thumb,
            _ => Part::After,
        }
    }
}

/// Where something goes.
#[derive(Clone, Copy)]
enum Way {
    By(Pixels),
    To(Pixels),
    /// To its beginning or its end, wherever those turn out to be.
    Beginning,
    End,
}

/// What a box that scrolls keeps.
struct Scroller {
    handle: ScrollHandle,
    focus: FocusHandle,
    /// Where the keyboard is when it is on all of what it holds, rather than on a control there.
    within: Option<FocusHandle>,
    taker: Taker,
    glides: [Option<Glide>; 2],
    /// A frame is asked for to go on gliding.
    goes: bool,
    over: Option<(Axis, Part)>,
    held: Option<(Axis, Part)>,
    /// Where on the thumb it was taken, from its start.
    grip: Pixels,
    repeats: Option<Task<()>>,
    /// Where its bars were drawn last.
    bars: Cell<[Bounds<Pixels>; 2]>,
    drifts: Option<Drifts>,
    /// The wheel moves it sideways whichever way it turns.
    across: bool,
    clear: Pixels,
    /// It is a column that finds out as it goes how long it is.
    guesses: bool,
    turns: Option<Turns>,
    /// What it moves, and along which axes, as last drawn.
    moves: Option<(Handle, [bool; 2])>,
}

/// Which pages had more than fits as they were drawn last, along each axis: one that is drawn after it
/// was gone has its scrollbar, and with it the width of what it holds, from the first.
#[derive(Default)]
struct Overflowed(HashMap<ElementId, [bool; 2]>);

impl Global for Overflowed {}

/// Every box that scrolls something, for what brings itself into view.
#[derive(Default)]
struct Scrollers(Vec<WeakEntity<Scroller>>);

impl Global for Scrollers {}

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
        let own = cx.weak_entity();
        let all = &mut cx.default_global::<Scrollers>().0;
        all.retain(|other| other.upgrade().is_some());
        all.push(own);
        Self {
            handle: ScrollHandle::new(),
            focus: cx.focus_handle(),
            within: None,
            taker: Taker::default(),
            glides: [None, None],
            goes: false,
            over: None,
            held: None,
            grip: px(0.),
            repeats: None,
            bars: Cell::default(),
            drifts: None,
            across: false,
            clear: px(0.),
            guesses: false,
            turns: None,
            moves: None,
        }
    }

    /// Its place for the keyboard, which is `given` where that says one.
    fn stands(&mut self, given: Option<FocusHandle>) -> FocusHandle {
        if let Some(focus) = given {
            self.focus = focus;
        }
        self.focus.clone()
    }

    /// Has what glides go on from where what it scrolls says it is by now.
    fn follow_drift(&mut self, now: Instant) {
        let drift = self.drifts.as_ref().map_or(px(0.), |drifts| drifts());
        if drift != px(0.)
            && let Some(glide) = &mut self.glides[at(Axis::Vertical)]
        {
            glide.shift(f64::from(drift.as_f32()), now);
        }
    }

    /// Where `handle` was scrolled to along `axis`, and the places between which it goes. What a column
    /// knows of its beginning and end is a guess until it was there, and it goes as far as it is asked
    /// to.
    fn lies(&self, handle: &Handle, axis: Axis) -> (Pixels, [Pixels; 2]) {
        let (past, most) = reach(handle, axis);
        match self.guesses && axis == Axis::Vertical {
            true => (-handle.offset().along(axis), [Pixels::MIN, Pixels::MAX]),
            false => (past, [px(0.), most]),
        }
    }

    /// Whether it stands at its end, as it was laid out last, and nobody is moving it.
    fn rests_at_end(&self, handle: &Handle) -> bool {
        let (past, most) = reach(handle, Axis::Vertical);
        let moves = self.glides[at(Axis::Vertical)].is_some() || self.held.is_some();
        !moves && most - past <= px(0.5)
    }

    /// How far along `axis` it is on its way to be.
    fn aims(&self, axis: Axis, handle: &Handle) -> Pixels {
        let glide = self.glides[at(axis)].as_ref();
        glide.map_or(reach(handle, axis).0, |glide| px(glide.end() as f32))
    }

    /// Goes to `past`, at once.
    fn put(&mut self, axis: Axis, past: Pixels, handle: &Handle, cx: &mut Context<Self>) {
        let offset = handle.offset();
        handle.set_offset(offset.apply_along(axis, |_| -past));
        cx.notify();
    }

    /// Moves by `by` at once, as the middle button has it with each frame.
    fn pan(&mut self, axis: Axis, by: Pixels, handle: &Handle, cx: &mut Context<Self>) {
        let (past, most) = reach(handle, axis);
        self.glides[at(axis)] = None;
        if let Some(turns) = &self.turns {
            turns(by > px(0.), cx);
        }
        self.put(axis, (past + by).clamp(px(0.), most), handle, cx);
    }

    /// Moves so far, gliding there unless the system asks for less motion.
    fn go(
        &mut self,
        axis: Axis,
        way: Way,
        handle: &Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        self.follow_drift(now);
        let (past, [least, most]) = self.lies(handle, axis);
        let glide = &mut self.glides[at(axis)];
        let from = glide.as_ref().map_or(past, |glide| px(glide.end() as f32));
        let to = match way {
            Way::By(by) => (from + by).clamp(least, most),
            Way::To(to) => to.clamp(least, most),
            Way::Beginning => px(0.),
            Way::End => reach(handle, axis).1,
        };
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
                this.follow_drift(now);
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let Some(glide) = &this.glides[at(axis)] else {
                        continue;
                    };
                    let (place, over) = (px(glide.at(now) as f32), glide.is_over(now));
                    let (to, (past, end)) = (px(glide.end() as f32), reach(&handle, axis));
                    // Asked further than there is anything, it is there once it cannot go on.
                    let ends = (to < px(0.) && past <= px(0.)) || (to > end && past >= end);
                    let [least, most] = this.lies(&handle, axis).1;
                    if over || ends {
                        this.glides[at(axis)] = None;
                    }
                    if !ends {
                        this.put(axis, place.clamp(least, most), &handle, cx);
                    }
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
        let view = handle.viewport_bounds().size;
        // Whichever way it turns, before that is a number of anything: a screen of it is as wide as it shows.
        let turned = |by: Point<f32>| match self.across && by.y.abs() > by.x.abs() {
            true => point(by.y, 0.),
            false => by,
        };
        let (by, glides) = match event.delta {
            ScrollDelta::Lines(lines) => {
                let lines = turned(lines);
                let by = match lines.x.abs().max(lines.y.abs()) > 1000. {
                    // A system that turns whole screens has no number of lines for them.
                    true => {
                        let pages = lines.map(|lines| lines.signum() * f32::from(lines != 0.));
                        let page = view.map(|side| page(side, window));
                        point(page.width * pages.x, page.height * pages.y)
                    }
                    false => lines.map(|lines| px(lines * LINE)),
                };
                (by, true)
            }
            ScrollDelta::Pixels(pixels) => (turned(pixels.map(Pixels::as_f32)).map(px), false),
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
                self.go(axis, Way::By(by), handle, window, cx);
            } else {
                let (past, [least, most]) = self.lies(handle, axis);
                self.glides[at(axis)] = None;
                self.put(axis, (past + by).clamp(least, most), handle, cx);
            }
        }
        true
    }

    /// Lets go of a bar that is gone, as once what it moved along fits: nobody hears its button come up there.
    fn loses(&mut self, shown: [bool; 2], handle: &Handle) {
        let is_gone = |bar: Option<(Axis, Part)>| bar.is_some_and(|(axis, _)| !shown[at(axis)]);
        if is_gone(self.over) {
            self.over = None;
        }
        if is_gone(self.held) {
            if self
                .held
                .take()
                .is_some_and(|(_, part)| part == Part::Thumb)
            {
                handle.end_drag();
            }
            self.repeats = None;
        }
    }

    /// Whether a key may scroll it: in a field it moves the caret, and Space presses the control
    /// that has the keyboard.
    fn heeds(&self, event: &KeyDownEvent, window: &Window) -> bool {
        let mut own = std::iter::once(&self.focus).chain(&self.within);
        !typing(window)
            && (event.keystroke.key != "space" || own.any(|focus| focus.is_focused(window)))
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
        if held.control || held.alt || held.platform || !self.heeds(event, window) {
            return false;
        }
        let page = page(handle.viewport_bounds().size.height, window);
        let (axis, way) = match keys.key.as_str() {
            "up" => (Axis::Vertical, Way::By(px(-STEP))),
            "down" => (Axis::Vertical, Way::By(px(STEP))),
            "left" => (Axis::Horizontal, Way::By(px(-STEP))),
            "right" => (Axis::Horizontal, Way::By(px(STEP))),
            "pageup" => (Axis::Vertical, Way::By(-page)),
            "pagedown" => (Axis::Vertical, Way::By(page)),
            "space" if held.shift => (Axis::Vertical, Way::By(-page)),
            "space" => (Axis::Vertical, Way::By(page)),
            "home" => (Axis::Vertical, Way::Beginning),
            "end" => (Axis::Vertical, Way::End),
            _ => return false,
        };
        if !axes[at(axis)] || !overflows(handle, axis) {
            return false;
        }
        self.go(axis, way, handle, window, cx);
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
        let page = page(handle.viewport_bounds().size.along(axis), window);
        let by = match part {
            Part::Back => px(-STEP),
            Part::On => px(STEP),
            Part::Before => -page,
            Part::After => page,
            Part::Thumb => return,
        };
        self.go(axis, Way::By(by), handle, window, cx);
    }
}

/// The scrollbar along `axis`, over the edge of what holds it.
fn bar(
    axis: Axis,
    id: &ElementId,
    kept: &Entity<Scroller>,
    handle: &Handle,
    window: &Window,
    cx: &App,
) -> impl Styled + IntoElement + use<> {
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
    let (id, kept) = (id.clone(), kept.clone());
    canvas(
        move |bounds, window, cx| {
            let (past, length) = (reach(&measured, axis).0, bounds.size.along(axis));
            let lies = lies_at(axis, length, past, &measured, window.scale_factor());
            tells(axis, &id, thumb_of(axis, &bounds, &lies), window, cx);
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll);
            Bar {
                axis,
                bounds,
                lies,
                hitbox: Some(hitbox),
            }
        },
        move |bounds, bar, window, cx| {
            draw(axis, bounds, bar.lies, colors, window);
            hears(bar, &kept, &drawn, window, cx);
        },
    )
    .absolute()
    .map(|this| match axis {
        Axis::Vertical => this.top_0().bottom_0().right_0().w(bar_room(window)),
        Axis::Horizontal => this.left_0().right_0().bottom_0().h(bar_room(window)),
    })
}

/// Tells the checks where the thumb of the box `id` can be taken, as much of it as shows.
fn tells(axis: Axis, id: &ElementId, thumb: Bounds<Pixels>, window: &Window, cx: &mut App) {
    let seen = thumb.intersect(&window.sight());
    if !seen.is_empty() {
        let along = match axis {
            Axis::Horizontal => "across",
            Axis::Vertical => "down",
        };
        super::measure(|| format!("thumb/{along}/{}", super::name_of(id)), seen, cx);
    }
}

/// A place along `axis` and across it, from the corner of `bounds`.
fn place(axis: Axis, bounds: &Bounds<Pixels>, along: Pixels, across: Pixels) -> Point<Pixels> {
    bounds.origin
        + match axis {
            Axis::Vertical => point(across, along),
            Axis::Horizontal => point(along, across),
        }
}

/// The thumb of a bar at `bounds`, in the middle of its width.
fn thumb_of(axis: Axis, bounds: &Bounds<Pixels>, lies: &Lies) -> Bounds<Pixels> {
    let beside = (bounds.size.along(axis.invert()) - px(THUMB)) / 2.;
    Bounds::from_corners(
        place(axis, bounds, lies.start, beside),
        place(axis, bounds, lies.start + lies.length, beside + px(THUMB)),
    )
}

fn draw(
    axis: Axis,
    bounds: Bounds<Pixels>,
    lies: Lies,
    [back, thumb, on]: [Hsla; 3],
    window: &mut Window,
) {
    let within = |along: Pixels, across: f32| place(axis, &bounds, along, px(across));
    let wide = bounds.size.along(axis.invert()).as_f32();
    let own = thumb_of(axis, &bounds, &lies);
    window.paint_quad(fill(own, thumb).corner_radii(px(THUMB / 2.)));
    // A blunt triangle at either end.
    let length = bounds.size.along(axis);
    let middle = wide / 2.;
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

/// Where a scrollbar answers the pointer.
#[derive(Clone)]
struct Bar {
    axis: Axis,
    bounds: Bounds<Pixels>,
    lies: Lies,
    /// None while it is not there to be seen.
    hitbox: Option<Hitbox>,
}

impl Bar {
    fn length(&self) -> Pixels {
        self.bounds.size.along(self.axis)
    }

    fn along(&self, at: Point<Pixels>) -> Pixels {
        at.along(self.axis) - self.bounds.origin.along(self.axis)
    }

    /// The part of it that has the pointer, which is at `at`.
    fn part(&self, at: Point<Pixels>, window: &Window) -> Option<(Axis, Part)> {
        let part = || self.lies.part(self.along(at), self.length());
        let hitbox = self.hitbox.as_ref();
        let has_it = hitbox.is_some_and(|hitbox| hitbox.is_hovered(window));
        has_it.then(|| (self.axis, part()))
    }
}

/// Answers the pointer on a scrollbar.
fn hears(bar: Bar, kept: &Entity<Scroller>, handle: &Handle, window: &mut Window, cx: &mut App) {
    let axis = bar.axis;
    let bars = &kept.read(cx).bars;
    let mut lie = bars.get();
    lie[at(axis)] = bar.bounds;
    bars.set(lie);
    // Asked of each frame as well: it may come under a pointer that is still, or go from there.
    let now = bar.part(window.mouse_position(), window);
    if is_news(axis, now, kept.read(cx).over) {
        let state = kept.clone();
        window.defer(cx, move |_, cx| comes_to(&state, axis, now, cx));
    }
    let (own, state, scrolled) = (bar.clone(), kept.clone(), handle.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if !phase.bubble() || event.button != MouseButton::Left {
            return;
        }
        let Some((_, part)) = own.part(event.position, window) else {
            return;
        };
        // The keyboard stays where it is.
        window.prevent_default();
        cx.stop_propagation();
        let (own, handle) = (own.clone(), scrolled.clone());
        state.update(cx, |this, cx| {
            this.held = Some((axis, part));
            this.grip = own.along(event.position) - own.lies.start;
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
                        let went_on = this.update_in(cx, |this, window, cx| {
                            // Paging stops where the thumb comes under the pointer, wherever the bar is by now.
                            let own = Bar {
                                bounds: this.bars.get()[at(axis)],
                                ..own.clone()
                            };
                            let (to, scale) = (this.aims(axis, &handle), window.scale_factor());
                            let then = lies_at(axis, own.length(), to, &handle, scale);
                            let at = own.along(window.mouse_position());
                            let goes = this.held == Some((axis, part))
                                && this.over == this.held
                                && then.part(at, own.length()) == part;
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
    let (state, scrolled) = (kept.clone(), handle.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if !phase.bubble() {
            return;
        }
        // Its button came up where nobody heard of it, as while something else showed here.
        if event.pressed_button.is_none() {
            lets_go(&state, axis, &scrolled, cx);
        }
        if state.read(cx).held == Some((axis, Part::Thumb)) {
            let (_, most) = reach(&scrolled, axis);
            let at = bar.along(event.position);
            state.update(cx, |this, cx| {
                let share = (at - this.grip - px(END)) / bar.lies.free.max(px(1.));
                this.put(axis, most * share.clamp(0., 1.), &scrolled, cx);
            });
            return cx.stop_propagation();
        }
        comes_to(&state, axis, bar.part(event.position, window), cx);
    });
    let (state, scrolled) = (kept.clone(), handle.clone());
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase.bubble() && event.button == MouseButton::Left {
            lets_go(&state, axis, &scrolled, cx);
        }
    });
}

/// Whether the pointer on the part `now` of the bar along `axis`, or on none, is news to a box that had it on
/// `before`: each of two bars speaks for itself.
fn is_news(axis: Axis, now: Option<(Axis, Part)>, before: Option<(Axis, Part)>) -> bool {
    now != before && (now.is_some() || before.is_some_and(|(on, _)| on == axis))
}

/// The pointer came to the part `now` of the bar along `axis`, or left that.
fn comes_to(state: &Entity<Scroller>, axis: Axis, now: Option<(Axis, Part)>, cx: &mut App) {
    if is_news(axis, now, state.read(cx).over) {
        state.update(cx, |this, cx| {
            this.over = now;
            cx.notify();
        });
    }
}

/// The button that held the scrollbar along `axis` came up.
fn lets_go(state: &Entity<Scroller>, axis: Axis, scrolled: &Handle, cx: &mut App) {
    if state.read(cx).held.is_none_or(|(on, _)| on != axis) {
        return;
    }
    state.update(cx, |this, cx| {
        if this.held.take() == Some((axis, Part::Thumb)) {
            scrolled.end_drag();
        }
        this.repeats = None;
        cx.notify();
    });
}

/// How far a box that shows `view` along an axis scrolls on for `part` to show, by no more than it
/// takes: what is longer than the box begins with it, unless that is all the box shows already.
fn nearest(part: [Pixels; 2], view: [Pixels; 2]) -> Pixels {
    let ([start, end], [first, last]) = (part, view);
    if start < first + px(1.) && end > last - px(1.) {
        px(0.)
    } else if start < first || end - start > last - first {
        start - first
    } else {
        (end - last).max(px(0.))
    }
}

/// Scrolls what lies at `bounds` into view, where of all that `seen` shows: in the innermost of the
/// boxes that hold it, then in those around that.
pub(crate) fn bring_into_view(bounds: Bounds<Pixels>, seen: Bounds<Pixels>, cx: &mut App) {
    bring(bounds, seen, false, cx);
}

/// The same for what took the keyboard. Where `seen` shows it `whole` that moves only in a box whose ends lie
/// beneath something (`ScrollsBy::clear`).
pub(crate) fn has_the_keyboard(
    bounds: Bounds<Pixels>,
    seen: Bounds<Pixels>,
    whole: bool,
    cx: &mut App,
) {
    bring(bounds, seen, whole, cx);
}

fn bring(bounds: Bounds<Pixels>, seen: Bounds<Pixels>, whole: bool, cx: &mut App) {
    let all = cx.default_global::<Scrollers>().0.clone();
    let holds = |view: &Bounds<Pixels>| {
        // The display's own pixels cut what shows a hair short of the box.
        let view = view.dilate(px(1.));
        view.contains(&seen.origin) && view.contains(&seen.bottom_right())
    };
    let around = all.iter().filter_map(|scroller| {
        let scroller = scroller.upgrade()?;
        let own = scroller.read(cx);
        if whole && own.clear == px(0.) {
            return None;
        }
        let (handle, axes) = own.moves.clone()?;
        let view = handle.viewport_bounds();
        holds(&view).then_some((scroller, handle, axes, view))
    });
    let around: Vec<_> = around.collect();
    scroll_to(bounds, around, cx);
}

/// A box that scrolls something: what it moves, along which axes, and where it shows that.
type Around = (Entity<Scroller>, Handle, [bool; 2], Bounds<Pixels>);

/// Scrolls what lies at `bounds` into view in each of the boxes `around` it, the smallest first, and
/// answers where it lies then.
fn scroll_to(bounds: Bounds<Pixels>, mut around: Vec<Around>, cx: &mut App) -> Bounds<Pixels> {
    let size = |view: &Bounds<Pixels>| view.size.width.as_f32() * view.size.height.as_f32();
    around.sort_by(|(.., a), (.., b)| size(a).total_cmp(&size(b)));
    let mut bounds = bounds;
    for (scroller, handle, axes, view) in around {
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let ends = |of: &Bounds<Pixels>| [of.origin.along(axis), of.bottom_right().along(axis)];
            let ([start, end], clear) = (ends(&bounds), scroller.read(cx).clear);
            let by = nearest([start - clear, end + clear], ends(&view));
            if !axes[at(axis)] || by == px(0.) {
                continue;
            }
            let (past, most) = reach(&handle, axis);
            let to = (past + by).clamp(px(0.), most);
            // What is at its end already is no reason to draw the window again.
            if to == past {
                continue;
            }
            bounds.origin = bounds.origin.apply_along(axis, |place| place - (to - past));
            scroller.update(cx, |scroller, cx| {
                scroller.glides[at(axis)] = None;
                scroller.put(axis, to, &handle, cx);
            });
        }
    }
    bounds
}

/// Has the boxes within `view` that scroll what lies at `bounds` show it, where `seen` shows of all that
/// it is part of, and answers where it lies then. What `view` itself scrolls stays where it is.
pub fn show_within(
    bounds: Bounds<Pixels>,
    seen: Bounds<Pixels>,
    view: Bounds<Pixels>,
    cx: &mut App,
) -> Bounds<Pixels> {
    let all = cx.default_global::<Scrollers>().0.clone();
    let holds = |own: Bounds<Pixels>, axes: [bool; 2]| {
        let own = own.dilate(px(1.));
        let is_around = |part: &Bounds<Pixels>| {
            own.contains(&part.origin) && own.contains(&part.bottom_right())
        };
        // Code and tables are parts of a text, which is seen beside them too.
        let beside = axes == [true, false]
            && own.top() <= bounds.top()
            && own.bottom() >= bounds.bottom()
            && own.left() >= seen.left()
            && own.right() <= seen.right() + px(2.);
        !is_around(&view) && (is_around(&seen) || beside)
    };
    let within = all.iter().filter_map(|scroller| {
        let scroller = scroller.upgrade()?;
        let (handle, axes) = scroller.read(cx).moves.clone()?;
        let own = handle.viewport_bounds();
        (own.intersects(&view) && holds(own, axes)).then_some((scroller, handle, axes, own))
    });
    let within: Vec<_> = within.collect();
    scroll_to(bounds, within, cx)
}

/// The beginning of the name a box that scrolls has in a frame: the axes follow, and what tells it from others.
#[cfg(test)]
pub const SCROLLS: &str = "scrolls ";

/// Hears the wheel over what `handle` scrolls. What is painted after it hears it before. Where
/// `shown` says which scrollbars were drawn, they come and go with what fits.
fn wheel(
    kept: &Entity<Scroller>,
    handle: &Handle,
    axes: [bool; 2],
    shown: Option<[bool; 2]>,
) -> impl IntoElement + use<> {
    let (measured, scrolled) = (handle.clone(), handle.clone());
    let kept = kept.clone();
    let redraws = kept.clone();
    canvas(
        move |_, window, cx| {
            redraws.update(cx, |this, _| {
                this.moves = Some((measured.clone(), axes));
                if let Some(shown) = shown {
                    this.loses(shown, &measured);
                }
            });
            // What fits is known only once it was laid out: the scrollbar comes, or goes, with the
            // next frame.
            let now = [Axis::Horizontal, Axis::Vertical]
                .map(|axis| axes[at(axis)] && overflows(&measured, axis));
            if shown.is_some_and(|shown| now != shown) {
                window.defer(cx, move |_, cx| redraws.update(cx, |_, cx| cx.notify()));
            }
            window.insert_hitbox(measured.viewport_bounds(), HitboxBehavior::Normal)
        },
        move |_, hitbox: Hitbox, window, _| {
            #[cfg(test)]
            {
                let along = [(axes[0], "x"), (axes[1], "y")]
                    .map(|(is_one, axis)| if is_one { axis } else { "" });
                let name = format!("{SCROLLS}{} {}", along.concat(), kept.entity_id());
                window.record_debug_bounds(name, hitbox.bounds);
            }
            let (pressed, panned, over) = (kept.clone(), scrolled.clone(), hitbox.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                let is_own = event.button == MouseButton::Middle && over.is_hovered(window);
                // What goes with the wheel whichever way it turns lies over what hears that button.
                if phase.bubble() && is_own && !pressed.read(cx).across {
                    pan::press(&pressed, &panned, axes, event, window, cx);
                }
            });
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

/// Scrolls one of Kit's text areas as the boxes here are scrolled. The corner of one that `stretches`
/// is as high as its scrollbar is wide, and stands beneath that.
pub(crate) fn of_text(
    id: &ElementId,
    stretches: bool,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::base::input::EditorScrollbarRenderer {
    let key = (id.clone(), "scroller");
    let kept = window.use_keyed_state(key, cx, |_, cx| Scroller::new(cx));
    let id = id.clone();
    Rc::new(move |text, window, cx| {
        let handle: Handle = Rc::new(text);
        let shown = [false, overflows(&handle, Axis::Vertical)];
        let beneath = if stretches { bar_room(window) } else { px(0.) };
        let bar = shown[1].then(|| bar(Axis::Vertical, &id, &kept, &handle, window, cx));
        div()
            .relative()
            .size_full()
            .child(wheel(&kept, &handle, [false, true], Some(shown)))
            .children(bar.map(|bar| bar.bottom(beneath)))
            .into_any_element()
    })
}

/// What has an element of the window's sheets scroll what is in it (`kit::scrolled`): the handle that
/// moves that, the keyboard's place on all of it, what hears the wheel beneath it, the thumbs that lie
/// over it and take no room, and what the keys do.
pub struct Scrolls {
    pub handle: ScrollHandle,
    pub focus: FocusHandle,
    pub hears: AnyElement,
    pub bars: Vec<AnyElement>,
    pub keys: OnKey,
    pub mover: Mover,
}

/// What moves something that scrolls sideways, for whoever knows what of it is to show.
#[derive(Clone)]
pub struct Mover {
    kept: Entity<Scroller>,
    handle: Handle,
}

impl Mover {
    /// How far it is scrolled now.
    pub fn past(&self) -> Pixels {
        -self.handle.offset().x
    }

    /// How far it is on its way to be.
    pub fn aims(&self, cx: &App) -> Pixels {
        let glide = &self.kept.read(cx).glides[at(Axis::Horizontal)];
        glide
            .as_ref()
            .map_or(self.past(), |glide| px(glide.end() as f32))
    }

    /// Glides there, as far as that is.
    pub fn glides(&self, to: Pixels, window: &mut Window, cx: &mut App) {
        self.kept.update(cx, |this, cx| {
            this.go(Axis::Horizontal, Way::To(to), &self.handle, window, cx);
        });
    }

    /// Is there at once, and with what is drawn next.
    pub fn stands(&self, to: Pixels, cx: &mut App) {
        self.kept
            .update(cx, |this, _| this.glides[at(Axis::Horizontal)] = None);
        let offset = self.handle.offset();
        self.handle.set_offset(point(-to, offset.y));
    }
}

/// What a key does.
type OnKey = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

/// What moves it beside the wheel, the keys and its thumb.
#[derive(Default)]
pub struct ScrollsBy {
    /// Others read this and move it too.
    pub handle: Option<ScrollHandle>,
    /// How much further from its beginning what it holds came to be since this was last asked, without
    /// having moved: what glides goes on from there.
    pub drifts: Option<Drifts>,
    /// The keyboard's place on all of what it holds, from which Space scrolls it too.
    pub within: Option<FocusHandle>,
    /// The wheel moves it sideways whichever way it turns, where there is nothing below to turn to, and the
    /// middle button does not.
    pub across: bool,
    /// So far from its ends stands what comes into view in it, as long as there is more beyond that.
    pub clear: Pixels,
    /// Its thumbs show only while the pointer is over it, or holds one.
    pub comes: bool,
}

/// What scrolls the element `id` along `axes`.
pub fn scrolls(
    id: ElementId,
    axes: [bool; 2],
    by: ScrollsBy,
    window: &mut Window,
    cx: &mut App,
) -> Scrolls {
    let key = (id.clone(), "scroller");
    let kept = window.use_keyed_state(key, cx, |_, cx| Scroller::new(cx));
    let (own, focus) = kept.update(cx, |this, _| {
        this.within = by.within;
        this.drifts = by.drifts;
        this.across = by.across;
        this.clear = by.clear;
        (this.handle.clone(), this.stands(None))
    });
    let tracked = by.handle.unwrap_or(own);
    let handle: Handle = Rc::new(tracked.clone());
    let along = [Axis::Horizontal, Axis::Vertical];
    let shown = along.map(|axis| axes[at(axis)] && overflows(&handle, axis));
    let bars = along.into_iter().filter(|axis| shown[at(*axis)]);
    let bars = bars.map(|axis| thumb(axis, &id, by.comes, &kept, &handle, cx));
    let bars = bars.collect();
    let (keyed, pressed) = (kept.clone(), handle.clone());
    let mover = Mover {
        kept: kept.clone(),
        handle: handle.clone(),
    };
    Scrolls {
        mover,
        focus,
        hears: wheel(&kept, &handle, axes, Some(shown)).into_any_element(),
        bars,
        handle: tracked,
        keys: Box::new(move |event, window, cx| {
            let taken = keyed.update(cx, |this, cx| this.key(event, axes, &pressed, window, cx));
            if taken {
                cx.stop_propagation();
            }
        }),
    }
}

/// A thumb alone, over the edge of what it is of: it takes no room there, and what is under the rest of
/// the edge answers the pointer. One that `comes` shows while the pointer is over the box, on the thumb as well,
/// and as long as it is held, wherever the pointer goes with it.
fn thumb(
    axis: Axis,
    id: &ElementId,
    comes: bool,
    kept: &Entity<Scroller>,
    handle: &Handle,
    cx: &App,
) -> AnyElement {
    let look = cx.look();
    let state = kept.read(cx);
    let on = state.held.or(state.over) == Some((axis, Part::Thumb));
    let is_held = state.held.is_some_and(|(held, _)| held == axis);
    let color = if on {
        look.scrollbar_held()
    } else {
        look.scrollbar
    };
    let (id, kept, handle) = (id.clone(), kept.clone(), handle.clone());
    let measured = handle.clone();
    canvas(
        move |bounds, window, cx| {
            let handle = measured;
            let past = reach(&handle, axis).0;
            // From one end to the other, but for a hair at each.
            let whole = bounds.size.along(axis) + px(END * 2. - 4.);
            let lies = Lies {
                alone: true,
                ..lies_at(axis, whole, past, &handle, window.scale_factor())
            };
            let from = place(axis, &bounds, px(2. - END), px(0.));
            let bounds = Bounds::new(
                from,
                match axis {
                    Axis::Vertical => size(bounds.size.width, whole),
                    Axis::Horizontal => size(whole, bounds.size.height),
                },
            );
            let wide = if on { THUMB + 2. } else { THUMB };
            let beside = WIDTH - 1. - wide;
            let own = Bounds::from_corners(
                place(axis, &bounds, lies.start, px(beside)),
                place(axis, &bounds, lies.start + lies.length, px(beside + wide)),
            );
            tells(axis, &id, own, window, cx);
            let over = comes
                .then(|| window.insert_hitbox(handle.viewport_bounds(), HitboxBehavior::Normal));
            // Where none shows a press is of what lies there.
            let answers = !comes || is_held || by_mouse(window);
            let behavior = HitboxBehavior::BlockMouseExceptScroll;
            let hitbox = answers.then(|| window.insert_hitbox(own.dilate(px(2.)), behavior));
            let bar = Bar {
                axis,
                bounds,
                lies,
                hitbox,
            };
            (own, over, bar)
        },
        move |_, (own, over, bar), window, cx| {
            let shows = over.is_none_or(|over| comes_over(over, window));
            if shows || is_held {
                let round = own.size.width.min(own.size.height) / 2.;
                window.paint_quad(fill(own, color).corner_radii(round));
            }
            hears(bar, &kept, &handle, window, cx);
        },
    )
    .absolute()
    .map(|this| match axis {
        Axis::Vertical => this.top_0().bottom_0().right_0().w(px(WIDTH)),
        Axis::Horizontal => this.left_0().right_0().bottom_0().h(px(WIDTH)),
    })
    .into_any_element()
}

/// Whether the pointer is a mouse's, and did something since the last key.
fn by_mouse(window: &Window) -> bool {
    !window.last_input_was_keyboard() && !window.last_input_was_touch()
}

/// Whether the pointer is over `area` now: where the wheel would turn what is there, as it does over a thumb and
/// over a button that lies on the box. The view is drawn again as that changes.
fn comes_over(area: Hitbox, window: &mut Window) -> bool {
    let is_over = move |window: &Window| by_mouse(window) && area.should_handle_scroll(window);
    let (view, before) = (window.current_view(), is_over(window));
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
        if phase.capture() && is_over(window) != before {
            cx.notify(view);
        }
    });
    before
}

/// What is said of a box Tab comes to, and where its ring stands.
struct Stop {
    role: Role,
    name: SharedString,
    text: Option<SharedString>,
    /// How far out of the box, or inside it below zero.
    offset: Pixels,
    radius: Pixels,
}

/// A box whose content scrolls within it. What it is styled with is the box's own; the content's
/// padding belongs in what it holds.
#[derive(IntoElement)]
pub struct ScrollBox {
    id: ElementId,
    outer: Div,
    handle: Option<ScrollHandle>,
    focus: Option<FocusHandle>,
    within: Option<FocusHandle>,
    stop: Option<Stop>,
    axes: [bool; 2],
    column: Option<(Pixels, Edges<Pixels>)>,
    gutter: bool,
    overflows: Option<bool>,
    drifts: Option<Drifts>,
    /// It stays at its end as that moves on.
    ends: bool,
    shows_through: bool,
    children: Vec<AnyElement>,
}

/// A box that scrolls down.
pub fn scroll_box(id: impl Into<ElementId>) -> ScrollBox {
    ScrollBox {
        id: id.into(),
        outer: div(),
        handle: None,
        focus: None,
        within: None,
        stop: None,
        axes: [false, true],
        column: None,
        gutter: false,
        overflows: None,
        drifts: None,
        shows_through: false,
        ends: false,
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

    /// Scrolls down and sideways, over one thing that takes its own width and height.
    pub fn both_ways(mut self) -> Self {
        self.axes = [true, true];
        self
    }

    /// Whether there is more than fits, where that is known before it is laid out: its scrollbar is
    /// there from the first frame on.
    pub fn overflowing(mut self, overflows: bool) -> Self {
        self.overflows = Some(overflows);
        self
    }

    /// Scrolls by `handle`, which others read and move too.
    pub fn track(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }

    /// Begins at its end, where `ends`, and stays there as what it holds grows, until its reader scrolls
    /// up; and again once they are back there.
    pub fn stays_at_end(mut self, ends: bool) -> Self {
        self.ends = ends;
        self
    }

    /// Has the keyboard as `focus`, for whoever gives it that.
    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Tab comes to it, as to a box of a page with `tabindex="0"`, so that the keys scroll it without a
    /// pointer. Assistive technology finds it by `name`, with `text` where what it holds is not told by
    /// itself.
    pub fn stop(
        mut self,
        role: Role,
        name: impl Into<SharedString>,
        text: Option<SharedString>,
    ) -> Self {
        self.stop = Some(Stop {
            role,
            name: name.into(),
            text,
            offset: px(2.),
            radius: px(0.),
        });
        self
    }

    /// Where the ring of one Tab comes to stands, rather than two pixels out: `offset` from its edge,
    /// inside it below zero, and as round as `radius`.
    pub fn ring(mut self, offset: Pixels, radius: Pixels) -> Self {
        if let Some(stop) = &mut self.stop {
            (stop.offset, stop.radius) = (offset, radius);
        }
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
        let (own, focus) = kept.update(cx, |this, _| {
            this.within = self.within;
            this.drifts = self.drifts;
            (this.handle.clone(), this.stands(self.focus))
        });
        let tracked = self.handle.unwrap_or(own);
        let handle: Handle = Rc::new(tracked.clone());
        if self.ends && kept.read(cx).rests_at_end(&handle) {
            tracked.scroll_to_bottom();
        }
        let axes = self.axes;
        let known = self.overflows;
        let last = &mut cx.default_global::<Overflowed>().0;
        let is_new = handle.viewport_bounds().size == gpui_kit::Size::default();
        let shown = [Axis::Horizontal, Axis::Vertical].map(|axis| {
            // A page seldom fits, which is what to begin with.
            let page = self.shows_through && axis == Axis::Vertical;
            let before = || last.get(&self.id).map_or(page, |before| before[at(axis)]);
            let measured = || match is_new {
                true => before(),
                false => overflows(&handle, axis),
            };
            axes[at(axis)] && known.unwrap_or_else(measured)
        });
        if self.shows_through && !is_new && last.get(&self.id) != Some(&shown) {
            last.insert(self.id.clone(), shown);
        }
        let renews = known.is_none().then_some(shown);
        let room = bar_room(window);
        let bars = [Axis::Horizontal, Axis::Vertical]
            .into_iter()
            .filter(|axis| shown[at(*axis)])
            .map(|axis| {
                let bar = bar(axis, &self.id, &kept, &handle, window, cx);
                if !(shown[0] && shown[1]) {
                    return bar.into_any_element();
                }
                // Where both show, neither lies over the other's end.
                let along = div().absolute().top_0().left_0();
                let along = match axis {
                    Axis::Horizontal => along.bottom_0().right(room),
                    Axis::Vertical => along.right_0().bottom(room),
                };
                along.child(bar).into_any_element()
            })
            .collect::<Vec<_>>();
        let (keyed, pressed) = (kept.clone(), handle.clone());
        // What the keyboard goes to comes into view, as in a page.
        let follows = match axes {
            [true, false] => ScrollbarAxis::Horizontal,
            _ => ScrollbarAxis::Vertical,
        };
        let stands = div().id(self.id.clone());
        let (stands, focus, ring) = match self.stop {
            Some(stop) => {
                let focus = focus.tab_stop(true);
                let held = Held::new(self.id, Some(&focus), true, window, cx);
                let stands = heard(stands, stop.role, stop.name)
                    .when_some(stop.text, |this, text| this.aria_value(text));
                (stands, focus, Some((held, stop.offset, stop.radius)))
            }
            None => (stands, focus, None),
        };
        let whole = self
            .outer
            .relative()
            .flex()
            .flex_col()
            .child(
                Scrollbar::bind_scroll_parent(stands, handle.clone(), follows)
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
                    .when(shown[1] || self.gutter, |this| this.pr(room))
                    // Nothing shows through beneath the scrollbar.
                    .when(shown[0], |this| this.mb(room))
                    .when(axes[0], |this| this.flex())
                    // As high as what it holds, which stretching would keep to what shows.
                    .when(axes[0] && axes[1], |this| this.items_start())
                    .when_some(self.column, |this, (gap, pads)| {
                        let bar = if shown[1] || self.gutter {
                            room
                        } else {
                            px(0.)
                        };
                        let this = this.flex().flex_col().gap(gap);
                        let this = this.pt(pads.top).pr(pads.right + bar);
                        this.pb(pads.bottom).pl(pads.left)
                    })
                    .child(wheel(&kept, &handle, axes, renews))
                    .children(self.children),
            )
            .children(bars);
        let whole = match ring {
            Some((held, offset, radius)) => ringed(whole, &held, radius)
                .offset(offset)
                .into_any_element(),
            None => whole.into_any_element(),
        };
        match self.shows_through && (shown[0] || shown[1]) {
            true => layered(whole).into_any_element(),
            false => whole,
        }
    }
}

/// `stands` as what assistive technology finds by `name`.
fn heard(stands: Stateful<Div>, role: Role, name: SharedString) -> Stateful<Div> {
    stands.role(role).aria_label(name)
}

/// One of GPUI's own lists, which draws only the rows in view, scrolled as the boxes here are.
#[derive(IntoElement)]
pub struct ScrollList {
    id: ElementId,
    outer: Div,
    handle: Handle,
    gutter: bool,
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
        gutter: false,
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
        let bar = shown[1].then(|| bar(Axis::Vertical, &self.id, &kept, &self.handle, window, cx));
        self.outer
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_auto()
                    .w_full()
                    .min_h(px(0.))
                    .when(shown[1] || self.gutter, |this| this.pr(bar_room(window)))
                    .child(self.list),
            )
            // Heard before the list hears the wheel, which would jump.
            .child(wheel(&kept, &self.handle, axes, Some(shown)))
            .children(bar)
    }
}

/// What draws only the part of something large that is in view, as a table's grid does, scrolled both
/// ways as the boxes here are.
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    outer: Div,
    handle: Handle,
    axes: [bool; 2],
    within: Option<FocusHandle>,
    content: AnyElement,
}

/// `content`, which fills what this is styled as and draws what `handle` scrolled to.
pub fn scroll_area(
    id: impl Into<ElementId>,
    handle: &(impl ScrollbarHandle + Clone),
    content: impl IntoElement,
) -> ScrollArea {
    ScrollArea {
        id: id.into(),
        outer: div(),
        handle: Rc::new(handle.clone()),
        axes: [true, true],
        within: None,
        content: content.into_any_element(),
    }
}

impl ScrollArea {
    /// The keys scroll it while the content has the keyboard as `focus`.
    pub fn keys_from(mut self, focus: &FocusHandle) -> Self {
        self.within = Some(focus.clone());
        self
    }
}

impl Styled for ScrollArea {
    fn style(&mut self) -> &mut StyleRefinement {
        self.outer.style()
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = (self.id.clone(), "scroller");
        let kept = window.use_keyed_state(key, cx, |_, cx| Scroller::new(cx));
        let hears = self.within.is_some();
        kept.update(cx, |this, _| this.within = self.within);
        let (handle, axes) = (self.handle, self.axes);
        let shown = [Axis::Horizontal, Axis::Vertical]
            .map(|axis| axes[at(axis)] && overflows(&handle, axis));
        let room = bar_room(window);
        let bars = [Axis::Horizontal, Axis::Vertical]
            .into_iter()
            .filter(|axis| shown[at(*axis)])
            .map(|axis| {
                // Where both show, neither lies over the other's end.
                let bar = bar(axis, &self.id, &kept, &handle, window, cx);
                let both = shown[0] && shown[1];
                let along = div().absolute().top_0().left_0();
                let along = match (axis, both) {
                    (Axis::Horizontal, true) => along.bottom_0().right(room),
                    (Axis::Vertical, true) => along.right_0().bottom(room),
                    _ => along.right_0().bottom_0(),
                };
                along.child(bar).into_any_element()
            })
            .collect::<Vec<_>>();
        let (keyed, pressed) = (kept.clone(), handle.clone());
        self.outer
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(self.id)
                    .when(hears, |this| {
                        this.on_key_down(move |event, window, cx| {
                            let taken = keyed
                                .update(cx, |this, cx| this.key(event, axes, &pressed, window, cx));
                            if taken {
                                cx.stop_propagation();
                            }
                        })
                    })
                    .flex_auto()
                    .w_full()
                    .min_h(px(0.))
                    .when(shown[1], |this| this.pr(room))
                    .when(shown[0], |this| this.pb(room))
                    .child(self.content),
            )
            .child(wheel(&kept, &handle, axes, Some(shown)))
            .children(bars)
    }
}

/// A column that lays itself out and finds out as it goes how long it is, such as a chat's messages
/// (chat/column), scrolled as the boxes here are. Room for its scrollbar is always there
/// (`scrollbar-gutter: stable`), so what it holds never gets narrower.
#[derive(IntoElement)]
pub struct ScrollColumn {
    id: ElementId,
    outer: Div,
    handle: Handle,
    drifts: Drifts,
    hears: Option<AnyElement>,
    over: Option<AnyElement>,
    keys: Option<Keys>,
    turns: Option<Turns>,
    focus: Option<FocusHandle>,
    heard: Option<(Role, SharedString)>,
    column: AnyElement,
}

/// `column`, which `handle` scrolls and which fills what this is styled as. `drifts` answers how
/// much further from its beginning it came to be since it was last asked, without having moved: what
/// glides goes on from there.
pub fn scroll_column(
    id: impl Into<ElementId>,
    handle: &(impl ScrollbarHandle + Clone),
    drifts: impl Fn() -> Pixels + 'static,
    column: impl IntoElement,
) -> ScrollColumn {
    ScrollColumn {
        id: id.into(),
        outer: div(),
        handle: Rc::new(handle.clone()),
        drifts: Rc::new(drifts),
        hears: None,
        over: None,
        keys: None,
        turns: None,
        focus: None,
        heard: None,
        column: column.into_any_element(),
    }
}

impl ScrollColumn {
    /// Lies beneath what the column holds and over what scrolls it, to hear the wheel after the one
    /// and before the other.
    pub fn hears(mut self, hears: impl IntoElement) -> Self {
        self.hears = Some(hears.into_any_element());
        self
    }

    /// Lies over all that the column holds, and beneath its bar.
    pub fn over(mut self, over: impl IntoElement) -> Self {
        self.over = Some(over.into_any_element());
        self
    }

    /// Hears each key that may scroll it, before it does.
    pub fn keys(mut self, keys: impl Fn(&KeyDownEvent, &mut App) + 'static) -> Self {
        self.keys = Some(Rc::new(keys));
        self
    }

    /// Hears whether it goes down, as the middle button scrolls it.
    pub fn turns(mut self, turns: impl Fn(bool, &mut App) + 'static) -> Self {
        self.turns = Some(Rc::new(turns));
        self
    }

    /// Has the keyboard as `focus`, for whoever gives it that.
    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// Assistive technology finds it by `name`, for one Tab comes to.
    pub fn heard(mut self, role: Role, name: SharedString) -> Self {
        self.heard = Some((role, name));
        self
    }
}

impl Styled for ScrollColumn {
    fn style(&mut self) -> &mut StyleRefinement {
        self.outer.style()
    }
}

impl RenderOnce for ScrollColumn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = (self.id.clone(), "scroller");
        let kept = window.use_keyed_state(key, cx, |_, cx| Scroller::new(cx));
        let focus = kept.update(cx, |this, _| {
            this.drifts = Some(self.drifts);
            this.guesses = true;
            this.turns = self.turns;
            this.stands(self.focus)
        });
        let hears = self.keys;
        let axes = [false, true];
        let shown = [false, overflows(&self.handle, Axis::Vertical)];
        // It lies over what it scrolls, and takes no room from that.
        let bar = shown[1].then(|| thumb(Axis::Vertical, &self.id, false, &kept, &self.handle, cx));
        let (keyed, pressed) = (kept.clone(), self.handle.clone());
        self.outer
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(self.id)
                    .when_some(self.heard, |this, (role, name)| heard(this, role, name))
                    .track_focus(&focus)
                    .on_key_down(move |event, window, cx| {
                        if let Some(hears) = &hears
                            && keyed.read(cx).heeds(event, window)
                        {
                            hears(event, cx);
                        }
                        let taken = keyed
                            .update(cx, |this, cx| this.key(event, axes, &pressed, window, cx));
                        if taken {
                            cx.stop_propagation();
                        }
                    })
                    .flex()
                    .flex_col()
                    .flex_auto()
                    .w_full()
                    .min_h(px(0.))
                    .child(wheel(&kept, &self.handle, axes, Some(shown)))
                    .children(self.hears)
                    .child(self.column)
                    .children(self.over),
            )
            .children(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thumb_lies_as_the_content_does() {
        // 672 pixels in 180, as native/pictures measures it in 1.x.
        let lies = |past: f32| lies(px(180.), px(180.), px(672.), px(past), 1.);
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
        let long = |scale: f32| super::lies(px(180.), px(180.), px(1e6), px(0.), scale);
        assert_eq!(long(1.).length, px(17.));
        assert_eq!(long(2.).length, px(8.5));
    }
}
