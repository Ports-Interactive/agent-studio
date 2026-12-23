//! Draws what a canvas shows, and hears the pointer over it. Nothing here is laid out: each frame
//! paints the cards and connections in sight from their shapes, at the place and zoom of the view.
use super::{
    Canvas,
    hand::Held,
    keys::Stop,
    march::{self, MARCH},
    paint::{Button, DRAGGED, Drawn, WIRE, Way, buttons, frame, paint_card, paint_ways, turning},
    pen::Pen,
    routes::Route,
    scene::Placed,
    shape::ground,
    view::Rect,
};
use crate::{
    look::{HasLook, Tokens},
    motion::{EASE, fading, moving},
    ui::{hairline, measure, shows_focus},
};
use gpui_kit::{
    App, BorderStyle, Bounds, ContentMask, DispatchPhase, Element, ElementId, Entity, FocusHandle,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, LayoutId, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent, Size, Style, Window, fill, px, quad,
    relative, size,
};

pub struct Plane {
    canvas: Entity<Canvas>,
    focus: FocusHandle,
}

impl Plane {
    pub fn new(canvas: Entity<Canvas>, focus: FocusHandle) -> Self {
        Self { canvas, focus }
    }
}

pub struct Prepared {
    hitbox: Hitbox,
    pen: Pen,
    ways: Vec<Way>,
    cards: Vec<Drawn>,
    area: Option<Rect>,
    dragged: Option<Route>,
    /// How far the dashes have gone on by one, as they are drawn while the view moves.
    share: f32,
}

/// The inside of the canvas's border, where the graph lies.
fn inside(bounds: Bounds<Pixels>, look: &Tokens) -> Bounds<Pixels> {
    bounds.dilate(-hairline(look))
}

impl Element for Plane {
    type RequestLayoutState = ();
    type PrepaintState = Prepared;

    fn id(&self) -> Option<ElementId> {
        Some("plane".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            size: Size {
                width: relative(1.).into(),
                height: relative(1.).into(),
            },
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepared {
        let look = cx.look();
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let room = inside(bounds, &look);
        let clip = room.intersect(&window.content_mask().bounds);
        let now = cx.background_executor().now();
        let (pen, moves) = self.canvas.update(cx, |canvas, cx| {
            let (width, height) = (f64::from(room.size.width), f64::from(room.size.height));
            canvas.measure(width, height, cx);
            let flies = canvas.follow_flight(now);
            // What moves and grows as one begins at a whole pixel of the display.
            let origin = window.pixel_snap_point(room.origin);
            let pen = Pen {
                origin,
                rest: room.origin - origin,
                clip,
                view: canvas.view,
            };
            canvas.pen = Some(pen);
            let drifts = canvas.drift(window, cx);
            let pen = Pen {
                view: canvas.view,
                ..pen
            };
            canvas.pen = Some(pen);
            (pen, flies || drifts)
        });
        if moves {
            window.request_animation_frame();
        }
        let shown = pen.shown();
        let mut ways = self.ways(&shown, &look, cx);
        let marches = ways.iter().any(|way| way.marches);
        // The window moves the dashes by itself, unless each frame draws them elsewhere.
        let moving = marches && self.canvas.read(cx).is_moving(cx);
        for way in ways.iter_mut().filter(|way| way.marches && !moving) {
            way.pieces = march::pieces(&way.route, WIRE, way.color, &pen, window, cx);
        }
        let focused = shows_focus(&self.focus, window);
        let mut placed: Vec<(Placed, bool)> = {
            let canvas = self.canvas.read(cx);
            let cards = canvas.scene.cards.iter();
            let cards = cards.filter(|placed| placed.reach().meets(&shown));
            cards
                .map(|placed| (placed.clone(), canvas.is_chosen(&placed.card.id)))
                .collect()
        };
        // Those chosen are drawn over the others.
        placed.sort_by_key(|(_, chosen)| *chosen);
        let cards = placed.into_iter();
        let cards = cards
            .map(|(placed, chosen)| self.prepare(placed, chosen, focused, &pen, &look, window, cx));
        let cards: Vec<Drawn> = cards.collect();
        // A page says where they are as they are laid out, not as they are drawn.
        let laid = room.origin - pen.origin;
        for Drawn { placed, corner, .. } in &cards {
            let rect = placed.rect();
            let extent = size(px(rect.width as f32), px(placed.shape.height as f32));
            let extent = extent.map(|length| length * pen.zoom());
            let name = || format!("card/{}", placed.card.id);
            measure(name, Bounds::new(*corner + laid, extent), cx);
        }
        let canvas = self.canvas.read(cx);
        let area = match &canvas.held {
            Some(Held::Area { from, to }) => Some(Rect::between(*from, *to)),
            _ => None,
        };
        let dragged = canvas.dragged(&pen, window.mouse_position());
        let marched = now.saturating_duration_since(canvas.began);
        let share = marched.as_secs_f32() / MARCH.as_secs_f32();
        let marches = moving && !cx.reduce_motion();
        if marches {
            self.canvas.update(cx, |canvas, cx| canvas.march(cx));
        }
        Prepared {
            hitbox,
            pen,
            ways,
            cards,
            area,
            dragged,
            share: if marches { share.fract() } else { 0.0 },
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) {
        let look = cx.look();
        let pen = prepared.pen;
        let mask = ContentMask { bounds: pen.clip };
        window.paint_quad(fill(bounds, look.surface_sunken));
        window.with_content_mask(Some(mask), |window| {
            let color = look.text_muted.opacity(0.38);
            let mut dots = self
                .canvas
                .update(cx, |canvas, _| std::mem::take(&mut canvas.dots));
            dots.paint(&pen, color, window);
            self.canvas.update(cx, |canvas, _| canvas.dots = dots);
            let ways = std::mem::take(&mut prepared.ways).into_iter();
            let (mut above, mut below): (Vec<Way>, Vec<Way>) = ways.partition(|way| way.above);
            paint_ways(&mut below, &pen, prepared.share, window, cx);
            let mut cards = std::mem::take(&mut prepared.cards);
            let first = cards.partition_point(|card| !card.chosen);
            let mut chosen = cards.split_off(first);
            for card in &mut cards {
                paint_card(card, &pen, &look, window, cx);
            }
            paint_ways(&mut above, &pen, prepared.share, window, cx);
            for card in &mut chosen {
                paint_card(card, &pen, &look, window, cx);
            }
            if let Some(route) = &prepared.dragged {
                pen.curve(route, DRAGGED * pen.zoom(), look.accent_strong, window);
            }
            if let Some(area) = &prepared.area {
                let bounds = pen.rect(area);
                window.paint_quad(quad(
                    bounds,
                    px(0.),
                    look.accent_soft,
                    px(1.),
                    look.accent_border,
                    BorderStyle::Dashed,
                ));
            }
        });
        frame(bounds, &look, window);
        self.hear(&prepared.hitbox, window, cx);
    }
}

impl Plane {
    /// The connections in sight, as they look now.
    fn ways(&self, shown: &Rect, look: &Tokens, cx: &App) -> Vec<Way> {
        let canvas = self.canvas.read(cx);
        let wires = canvas.scene.wires.iter();
        let wires = wires.filter(|wire| wire.route.bounds.grown(2.0).meets(shown));
        let ways = wires.map(|wire| {
            let link = &wire.link;
            let chosen = canvas.chosen_links.contains(&link.id);
            let focused = canvas.stop == Some(Stop::Link(link.id.clone()));
            let ends = canvas.is_chosen(&link.source) || canvas.is_chosen(&link.target);
            let stands_out = chosen || focused || link.active;
            Way {
                route: wire.route.clone(),
                color: match stands_out {
                    true => look.accent_strong,
                    false => look.border_strong,
                },
                marches: link.active,
                pieces: Vec::new(),
                above: chosen || ends,
            }
        });
        ways.collect()
    }

    /// How a card looks now, its colors on their way there from where they were.
    #[allow(clippy::too_many_arguments)]
    fn prepare(
        &self,
        placed: Placed,
        chosen: bool,
        focused: bool,
        pen: &Pen,
        look: &Tokens,
        window: &mut Window,
        cx: &mut App,
    ) -> Drawn {
        let (pointed, stop, unused) = {
            let canvas = self.canvas.read(cx);
            let pointed = &canvas.pointed;
            let pointed = match pointed.card.as_ref() == Some(&placed.card.id) {
                true => Some(pointed.clone()),
                false => None,
            };
            let unused = canvas.shows_unused(&placed.card.id);
            (pointed, canvas.stop.clone(), unused)
        };
        let id = ElementId::Name(placed.card.id.clone());
        let look_of = ground(&placed.card, chosen, pointed.is_some(), look);
        let border = fading(&id, "border", look_of.border, window, cx);
        let has_unused = placed.shape.exits.iter().any(|exit| exit.unused);
        let unused = match has_unused {
            true => {
                let shows = if unused { 1.0 } else { 0.0 };
                moving(
                    &id,
                    "error port",
                    shows,
                    look.duration_fast,
                    EASE,
                    window,
                    cx,
                )
            }
            false => 0.0,
        };
        let on = |stop: &Option<Stop>, wanted: Stop| focused && *stop == Some(wanted);
        let buttons = buttons(&placed, pointed.as_ref(), &id, look, window, cx);
        let ringed_at = |index: usize| on(&stop, Stop::Opener(placed.card.id.clone(), index));
        let buttons = buttons.into_iter().enumerate();
        let buttons = buttons.map(|(index, button)| Button {
            ringed: ringed_at(index),
            ..button
        });
        let buttons: Vec<Button> = buttons.collect();
        let corner = pen.place(placed.at);
        let turning = match cx.reduce_motion() {
            true => Vec::new(),
            false => {
                let signs = placed.shape.glyphs.iter().filter(|glyph| glyph.turns);
                let signs = signs.map(|glyph| turning(glyph, corner, pen, window, cx));
                signs.collect()
            }
        };
        Drawn {
            ringed: on(&stop, Stop::Card(placed.card.id.clone())),
            placed,
            corner,
            border,
            fill: look_of.fill,
            chosen,
            unused,
            buttons,
            turning,
        }
    }

    fn hear(&self, hitbox: &Hitbox, window: &mut Window, cx: &App) {
        let canvas = self.canvas.read(cx);
        window.set_cursor_style(canvas.cursor(), hitbox);
        if canvas.held.as_ref().is_some_and(Held::drags) {
            // What it drags goes on over whatever it passes.
            window.set_window_cursor_style(canvas.cursor());
        }
        let (canvas, over) = (self.canvas.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.is_hovered(window) {
                canvas.update(cx, |canvas, cx| canvas.press(event, window, cx));
            }
        });
        let (canvas, over) = (self.canvas.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let over = over.is_hovered(window);
                canvas.update(cx, |canvas, cx| canvas.drag(event.position, over, cx));
            }
        });
        let canvas = self.canvas.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                canvas.update(cx, |canvas, cx| {
                    canvas.release(event.button, event.position, event.modifiers, cx);
                });
            }
        });
        let (canvas, over) = (self.canvas.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.should_handle_scroll(window) {
                canvas.update(cx, |canvas, cx| canvas.wheel(event, cx));
                cx.stop_propagation();
            }
        });
    }
}
