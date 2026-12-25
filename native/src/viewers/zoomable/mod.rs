//! A picture the reader zooms and pans (ZoomableImage.svelte): with the wheel, a touchpad's pinch, by
//! dragging it, with a double click and with the keys. Alone it covers its stage, under the controls
//! that float on it; in a comparison it is a pane, which fills with it however small it is.
mod pointer;

use super::{
    corners::cover_corners,
    picture::{Area, Check, Drawing, Kept, Need, Showing, paint_check},
    picture_menu,
    zoom::{self, Inset, Point, Shared, Size, Stage, View, Zoom},
};
use crate::{
    look::HasLook,
    motion::{EASE, eased},
    ui::{Menu, menu},
    wheel::LINE,
};
use gpui_kit::{
    AppContext as _, Bounds, Context, Corners, CursorStyle, Entity, EventEmitter, FocusHandle,
    HitboxBehavior, IntoElement, KeyDownEvent, MouseDownEvent, ParentElement, PinchEvent, Pixels,
    Render, Role, ScrollDelta, ScrollEvent, SharedString, Styled, Window, canvas, div, prelude::*,
    px,
};
use pointer::hears;
use std::time::{Duration, Instant};

/// Two presses this close together, in time and in pixels, are a double click.
const TWICE: Duration = Duration::from_millis(350);
const NEARBY: f64 = 30.;
/// A press that moved no further than this is a click.
const STILL: f64 = 8.;
/// How far a swipe goes to step to the next file.
const SWIPE: f64 = 60.;
/// From how many of the window's pixels on a picture's own they show as squares.
const SQUARES: f64 = 2.;

/// Where a picture is zoomed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Alone, over the window or in the panel beside the chat.
    Alone,
    /// A pane of a comparison in the chat, whose wheel scrolls the chat until the reader works in the
    /// comparison.
    Inline,
    /// A pane of one opened large.
    Expanded,
}

/// What a picture tells who shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Told {
    /// The reader moved it, which the panes beside it follow.
    Moved(Shared),
    /// It shows for the first time, and takes what the panes beside it show.
    Drawn,
    /// A swipe across the whole picture steps to the next file, or the one before.
    Swiped { next: bool },
    /// A click beside it.
    Beside,
    /// A click on a pane in the chat, or Enter.
    Opened,
}

enum Gesture {
    Pan { from: Point, start: View },
    Swipe { from: Point },
}

pub struct Zoomable {
    kept: Entity<Kept>,
    name: SharedString,
    /// What assistive technology calls it.
    label: SharedString,
    reported: Option<(u32, u32)>,
    place: Place,
    zoom: Zoom,
    view: View,
    /// Until the reader zooms, the picture stays whole however its stage changes size.
    fitted: bool,
    /// What a pane shows as shares of its picture, so that another size of its stage, or a view it
    /// was given before it was drawn, shows the same region.
    shared: Option<Shared>,
    stage: Stage,
    image: Size,
    bounds: Bounds<Pixels>,
    /// The stage and the size its view was last worked out for.
    laid: Option<(Stage, Size)>,
    is_drawn: bool,
    gesture: Option<Gesture>,
    /// How far the pointer moved since it went down, and where it is.
    travel: f64,
    last: Point,
    /// How far a swipe drew the whole picture aside, and when and from where it eases back.
    swipe: f64,
    eases: Option<(Instant, f64)>,
    tapped: Option<(Instant, Point)>,
    /// The reader works in the comparison that holds it.
    pub engaged: bool,
    /// It can step to another file, by a swipe.
    pub steps: bool,
    focus: FocusHandle,
    showing: Entity<Showing>,
    menu: Option<Entity<Menu>>,
}

impl EventEmitter<Told> for Zoomable {}

impl Zoomable {
    pub fn new(
        kept: Entity<Kept>,
        name: SharedString,
        label: impl Into<SharedString>,
        reported: Option<(u32, u32)>,
        place: Place,
        cx: &mut Context<Self>,
    ) -> Self {
        let showing = cx.new(|cx| Showing::new(kept.clone(), cx));
        Self {
            kept,
            name,
            label: label.into(),
            reported,
            place,
            zoom: Zoom {
                fill: place != Place::Alone,
            },
            view: View::default(),
            fitted: true,
            shared: None,
            stage: Stage::default(),
            image: Size::default(),
            bounds: Bounds::default(),
            laid: None,
            is_drawn: false,
            gesture: None,
            travel: 0.,
            last: Point::default(),
            swipe: 0.,
            eases: None,
            tapped: None,
            engaged: false,
            steps: false,
            focus: cx.focus_handle().tab_stop(place != Place::Alone),
            showing,
            menu: None,
        }
    }

    pub fn kept(&self) -> &Entity<Kept> {
        &self.kept
    }

    /// How large it shows, as a share of its own pixels.
    pub fn scale(&self) -> f64 {
        self.view.scale
    }

    /// The room it keeps clear around the whole picture.
    pub fn keep_clear(&mut self, inset: Inset) {
        self.stage.inset = inset;
    }

    /// Its size and its stage's are known.
    fn is_ready(&self) -> bool {
        let known = |size: Size| size.width > 0. && size.height > 0.;
        known(self.image) && known(self.stage.size)
    }

    fn is_zoomed(&self) -> bool {
        self.is_ready() && self.zoom.is_zoomed(self.view, self.image, self.stage)
    }

    fn show(&mut self, view: View) {
        self.view = view;
        let fit = self.zoom.fit_scale(self.image, self.stage);
        self.fitted = (view.scale / fit - 1.).abs() < 1e-3;
    }

    /// The reader moved it.
    fn apply(&mut self, view: View, cx: &mut Context<Self>) {
        self.show(view);
        if self.place != Place::Alone {
            let shared = self.zoom.share(view, self.image, self.stage);
            self.shared = Some(shared);
            cx.emit(Told::Moved(shared));
        }
        cx.notify();
    }

    /// Zooms around the middle of its stage, as the buttons do.
    pub fn zoom_by(&mut self, factor: f64, cx: &mut Context<Self>) {
        if self.is_ready() {
            let at = self.stage.center();
            let view = self
                .zoom
                .zoom_at(self.view, factor, at, self.image, self.stage);
            self.apply(view, cx);
        }
    }

    /// Shows the whole picture again.
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        if self.is_ready() {
            self.apply(self.zoom.fit(self.image, self.stage), cx);
        }
    }

    /// It shows whole.
    pub fn is_fitted(&self) -> bool {
        self.fitted
    }

    /// Shows the picture at its own size.
    pub fn own_size(&mut self, cx: &mut Context<Self>) {
        if self.is_ready() {
            let at = self.stage.center();
            let view = self.zoom.zoom_to(self.view, 1., at, self.image, self.stage);
            self.apply(view, cx);
        }
    }

    /// What it shows, for another picture to take, once it is drawn.
    pub fn current(&self) -> Option<Shared> {
        self.is_ready()
            .then(|| self.zoom.share(self.view, self.image, self.stage))
    }

    /// Shows what another picture of its comparison does, without telling of it.
    pub fn take(&mut self, shared: Shared, cx: &mut Context<Self>) {
        self.shared = Some(shared);
        if self.is_ready() {
            self.show(self.zoom.take(shared, self.image, self.stage));
        } else {
            self.fitted = (shared.zoom - 1.).abs() < 1e-3;
        }
        cx.notify();
    }

    /// It was laid out in `bounds`, or its size came to be known.
    fn laid_out(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.bounds = bounds;
        let length = |length: Pixels| f64::from(length.as_f32());
        let size = Size::new(length(bounds.size.width), length(bounds.size.height));
        let stage = Stage { size, ..self.stage };
        let known = self.kept.read(cx).size().or(self.reported);
        let image = known.map_or(Size::default(), |(width, height)| {
            Size::new(f64::from(width), f64::from(height))
        });
        self.stage = stage;
        self.image = image;
        if !self.is_ready() || self.laid == Some((stage, image)) {
            return;
        }
        self.laid = Some((stage, image));
        self.view = match self.shared.filter(|_| !self.fitted) {
            Some(shared) => self.zoom.take(shared, image, stage),
            None if self.fitted => self.zoom.fit(image, stage),
            None => self.zoom.clamp(self.view, image, stage),
        };
        if !std::mem::replace(&mut self.is_drawn, true) {
            cx.emit(Told::Drawn);
        }
    }

    /// Where the picture lies in the window.
    fn area(&self) -> Area {
        let corner = self.bounds.origin;
        Area {
            x: f64::from(corner.x.as_f32()) + self.view.x + self.swipe,
            y: f64::from(corner.y.as_f32()) + self.view.y,
            width: self.image.width * self.view.scale,
            height: self.image.height * self.view.scale,
        }
    }

    /// How large it shows on the display. One whose size nobody told may take all of its stage.
    fn need(&self, scale: f64) -> Need {
        let area = self.area();
        let (width, height) = match self.is_ready() {
            true => (area.width, area.height),
            false => (self.stage.size.width, self.stage.size.height),
        };
        Need {
            width: width * scale,
            height: height * scale,
        }
    }

    fn local(&self, at: gpui_kit::Point<Pixels>) -> Point {
        let at = at - self.bounds.origin;
        Point::new(f64::from(at.x.as_f32()), f64::from(at.y.as_f32()))
    }

    /// The pointer went down on it. It is followed before the picture is there too, so that a click
    /// beside one still coming closes the viewer.
    fn press(&mut self, at: Point, cx: &mut Context<Self>) {
        self.travel = 0.;
        self.last = at;
        self.eases = None;
        self.gesture = Some(match self.is_zoomed() || !self.steps {
            true => Gesture::Pan {
                from: at,
                start: self.view,
            },
            false => Gesture::Swipe { from: at },
        });
        cx.notify();
    }

    fn drag(&mut self, at: Point, cx: &mut Context<Self>) {
        let gone = (at.x - self.last.x).hypot(at.y - self.last.y);
        self.travel += gone;
        self.last = at;
        if !self.is_ready() {
            return;
        }
        match self.gesture {
            Some(Gesture::Pan { from, start }) => {
                let by = Point::new(at.x - from.x, at.y - from.y);
                let view = self.zoom.pan(start, by, self.image, self.stage);
                // A drag that moves nothing, as on a picture seen whole, tells of nothing either.
                if view != self.view {
                    self.apply(view, cx);
                }
            }
            Some(Gesture::Swipe { from }) => {
                self.swipe = at.x - from.x;
                cx.notify();
            }
            None => {}
        }
    }

    fn release(&mut self, at: Point, cx: &mut Context<Self>) {
        self.drag(at, cx);
        let gesture = self.gesture.take();
        cx.notify();
        if let Some(Gesture::Swipe { from }) = gesture {
            let (across, down) = (at.x - from.x, at.y - from.y);
            if across.abs() > SWIPE && across.abs() > down.abs() * 1.5 {
                self.swipe = 0.;
                return cx.emit(Told::Swiped { next: across < 0. });
            }
            // It eases back, unless the viewer stepped away.
            if self.swipe != 0. {
                self.eases = Some((cx.background_executor().now(), self.swipe));
            }
        }
        if self.travel < STILL {
            self.tap(at, cx);
        }
    }

    /// A click on a pane in the chat opens its comparison, and one beside the picture closes the
    /// viewer. Otherwise a second click in the same place zooms in there, or back out.
    fn tap(&mut self, at: Point, cx: &mut Context<Self>) {
        if self.place == Place::Inline {
            return cx.emit(Told::Opened);
        }
        let there = self.is_ready() && self.kept.read(cx).picture().is_some();
        let is_beside = !there || !self.view.is_on(at, self.image);
        if self.place == Place::Alone && is_beside {
            self.tapped = None;
            return cx.emit(Told::Beside);
        }
        if !self.is_ready() {
            return;
        }
        let now = cx.background_executor().now();
        let again = self.tapped.take().is_some_and(|(before, there)| {
            now.saturating_duration_since(before) < TWICE
                && (at.x - there.x).hypot(at.y - there.y) < NEARBY
        });
        if again {
            let view = self.zoom.toggle(self.view, at, self.image, self.stage);
            self.apply(view, cx);
        } else {
            self.tapped = Some((now, at));
        }
    }

    /// The wheel turned over it. Answers whether it is its own turn.
    fn turn(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) -> bool {
        let control = event.modifiers.control;
        // In the chat the wheel is a pane's only while the reader works in the comparison; a pinch,
        // which comes with Ctrl held, zooms what is under the fingers either way.
        if !self.is_ready() || (self.place == Place::Inline && !self.engaged && !control) {
            return false;
        }
        let by = match event.delta {
            ScrollDelta::Lines(lines) => {
                Point::new(f64::from(lines.x * LINE), f64::from(lines.y * LINE))
            }
            ScrollDelta::Pixels(pixels) => {
                Point::new(f64::from(pixels.x.as_f32()), f64::from(pixels.y.as_f32()))
            }
        };
        let at = self.local(event.position);
        let (image, stage) = (self.image, self.stage);
        let view = if !control && by.x.abs() > by.y.abs() {
            self.zoom.pan(self.view, Point::new(by.x, 0.), image, stage)
        } else {
            let factor = zoom::wheel_factor(-by.y, control);
            self.zoom.zoom_at(self.view, factor, at, image, stage)
        };
        self.apply(view, cx);
        true
    }

    fn pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        if self.is_ready() {
            let factor = (1. + f64::from(event.delta)).max(0.01);
            let at = self.local(event.position);
            let view = self
                .zoom
                .zoom_at(self.view, factor, at, self.image, self.stage);
            self.apply(view, cx);
        }
    }

    /// A key that zooms, or pans a picture zoomed in. Answers whether it is one.
    pub fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let stroke = &event.keystroke;
        let held = stroke.modifiers;
        if !self.is_ready() || held.alt || held.control || held.platform {
            return false;
        }
        if stroke.key == "enter" && self.place == Place::Inline {
            cx.emit(Told::Opened);
            return true;
        }
        let step = if held.shift { 0.3 } else { 0.1 };
        let towards = match stroke.key.as_str() {
            "left" => Some([step, 0.]),
            "right" => Some([-step, 0.]),
            "up" => Some([0., step]),
            "down" => Some([0., -step]),
            _ => None,
        };
        if let Some([across, down]) = towards {
            let zoomed = self.is_zoomed();
            if zoomed {
                let size = self.stage.size;
                let by = Point::new(across * size.width, down * size.height);
                let view = self.zoom.pan(self.view, by, self.image, self.stage);
                self.apply(view, cx);
            }
            return zoomed;
        }
        // A key's own letter says `+` wherever a layout has it.
        match stroke.key_char.as_deref().unwrap_or(&stroke.key) {
            "+" | "=" => self.zoom_by(1.25, cx),
            "-" => self.zoom_by(0.8, cx),
            "0" => self.fit(cx),
            "1" => self.own_size(cx),
            _ => return false,
        }
        true
    }

    /// The whole picture on its way back from a swipe that fell short.
    fn ease_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((began, from)) = self.eases else {
            return;
        };
        let over = cx.look().duration_fast;
        let passed = cx
            .background_executor()
            .now()
            .saturating_duration_since(began);
        if passed >= over || cx.reduce_motion() {
            self.eases = None;
            self.swipe = 0.;
            return;
        }
        window.request_animation_frame();
        let left = 1. - eased(EASE, passed.as_secs_f32() / over.as_secs_f32());
        self.swipe = from * f64::from(left);
    }

    fn cursor(&self) -> CursorStyle {
        match (&self.gesture, self.is_zoomed()) {
            (Some(Gesture::Pan { .. }), true) => CursorStyle::ClosedHand,
            (_, true) => CursorStyle::OpenHand,
            (_, false) if self.place == Place::Inline => CursorStyle::PointingHand,
            _ => CursorStyle::Arrow,
        }
    }

    fn open_menu(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.local(event.position);
        if self.kept.read(cx).picture().is_some() && self.view.is_on(at, self.image) {
            let open = Menu::open(event.position, window, cx);
            self.menu = Some(cx.new(|_| open));
            cx.notify();
        }
    }
}

impl Render for Zoomable {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ease_back(window, cx);
        let look = cx.look();
        let state = self.kept.read(cx);
        let picture = state.picture().cloned();
        let pieces = state.pieces().clone();
        let (own, measured) = (cx.entity(), cx.entity());
        let is_pane = self.place != Place::Alone;
        let around = match self.place {
            Place::Inline => Some(look.surface_1),
            _ => None,
        };
        let drawn = canvas(
            move |bounds, window, cx| {
                measured.update(cx, |this, cx| {
                    this.laid_out(bounds, cx);
                    let need = this.need(f64::from(window.scale_factor()));
                    this.showing
                        .update(cx, |showing, cx| showing.needs(need, cx));
                });
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |bounds, hitbox, window, cx| {
                let this = own.read(cx);
                let (area, scale, ready) = (this.area(), this.view.scale, this.is_ready());
                window.set_cursor_style(this.cursor(), &hitbox);
                if let Some(picture) = picture.filter(|_| ready) {
                    if !picture.is_opaque() {
                        let whole = area.bounds().intersect(&bounds);
                        let square = Check::Grown(8. * scale, area.bounds().origin);
                        paint_check(whole, square, cx.look().hover, window);
                    }
                    let drawing = Drawing {
                        picture: &picture,
                        area,
                        clip: bounds,
                        corners: Corners::default(),
                        pixelated: (scale >= SQUARES).then_some(&pieces),
                    };
                    drawing.paint(window, cx);
                }
                if let Some(around) = around {
                    cover_corners(bounds, cx.look().radius_xs, around, window, cx);
                }
                hears(&own, hitbox, window, cx);
            },
        )
        .size_full();
        let focus = self.focus.clone();
        let closes = cx.entity();
        let open = self.menu.clone().map(|open| {
            let items = picture_menu::items(&self.kept, &self.name);
            menu(("picture-menu", cx.entity_id()), "Picture", &open, items, {
                move |_, cx| {
                    closes.update(cx, |this, cx| {
                        this.menu = None;
                        cx.notify();
                    });
                }
            })
        });
        let ring = super::card::ring_within(&focus, px(0.), window, cx);
        div()
            .id(("zoomable", cx.entity_id()))
            .role(Role::Image)
            .aria_label(self.label.clone())
            .size_full()
            .relative()
            .when(is_pane, |this| {
                let enter = if self.place == Place::Inline {
                    "Enter "
                } else {
                    ""
                };
                this.track_focus(&focus)
                    .aria_keyshortcuts(format!(
                        "{enter}+ - 0 1 ArrowLeft ArrowRight ArrowUp ArrowDown"
                    ))
                    .on_key_down(cx.listener(|this, event, _, cx| {
                        if this.key(event, cx) {
                            cx.stop_propagation();
                        }
                    }))
            })
            .child(drawn)
            .children(ring.filter(|_| is_pane))
            .children(open)
    }
}
