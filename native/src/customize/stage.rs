//! The stage of Customize: the part one customizes, in the window it belongs to or by itself. The window is looked at
//! as a map is: the wheel makes it larger where the pointer is, a drag moves it, and Center leads back to the part.
//! Nothing in it answers a press: it is there to be looked at.
use super::{
    bench::{Bench, Moves, Play},
    camera::{Camera, View, WHOLE, bounds_of, place_in},
    parts::Named,
    samples::{self, HIGH, Lies, Moment, Sample, WIDE, Worn},
    shots::{Goes, still},
    templates,
};
use crate::{
    frame::Fit,
    kit::{Child, El, Seen, el, follows, ib_of, icon, scaled, soft, tabs},
    look::{self, HasLook, arranged::Lines},
    ui,
    wheel::LINE,
};
use agent_studio_markup::clipped;
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Context, Corners, CursorStyle, Entity,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, PaintQuad,
    Pixels, Point, ScrollDelta, ScrollEvent, SharedString, Styled as _, Window, canvas, point, px,
    quad, size,
};
use std::{cell::RefCell, rc::Rc};

/// How far the pointer goes before what it holds moves.
const FIRM: f32 = 5.;

/// The window around the part, and where one looks at it from.
#[derive(Default)]
pub(super) struct Scene {
    pub camera: Camera,
    /// Where the parts of the window lie in it.
    lies: Lies,
    /// Where the floor lies that it stands on.
    floor: Bounds<Pixels>,
    held: Option<Held>,
    /// How it was seen as it was drawn, which it is not again before it comes to rest elsewhere: until then it is
    /// stretched. Whether it was drawn just now, and how often because of that.
    drawn: Option<View>,
    fresh: bool,
    redraws: u64,
}

struct Held {
    from: Point<Pixels>,
    view: View,
    moved: bool,
}

impl Scene {
    /// Whether the window is dragged now, or on its way to elsewhere.
    pub fn is_moved(&self) -> bool {
        self.camera.is_on_way() || self.held.as_ref().is_some_and(|held| held.moved)
    }

    /// Whether what was drawn of it is as sharp where it is seen now as it would be drawn there.
    fn is_sharp(&self, now: std::time::Instant, pixels: f32) -> bool {
        let (view, _) = self.camera.now(now);
        self.drawn
            .is_none_or(|drawn| drawn.is_as_sharp(view, pixels))
    }
}

/// A point of the floor in numbers.
fn on_floor(at: Point<Pixels>, floor: Bounds<Pixels>) -> Point<f32> {
    (at - floor.origin).map(|at| at.as_f32())
}

impl Bench {
    /// The name of the part, with what has it be as it was and what keeps it as a template.
    pub(super) fn title(&self, part: &'static Named, cx: &mut Context<Self>) -> El {
        let (id, own) = (part.id, look::chosen(cx));
        let first = templates::is_first(&own, id);
        let back = ib_of("rotate-ccw", 14., "As it was")
            .key("customize/restore")
            .class("back-it")
            .class_if(first, "dim")
            .disabled(first)
            .press(move |_, _, cx| templates::restore(id, cx));
        let known = || {
            let all = templates::of(id, cx);
            all.is_empty() || all.iter().any(|one| templates::wears(&own, id, &one.set))
        };
        let keeps = (!first && !known()).then(|| {
            soft("Keep")
                .class("small")
                .class("keep-it")
                .key("customize/keep")
                .title("Keep it as a template")
                .press(move |_, _, cx| templates::keep(id, cx))
        });
        let views = (!matches!(id, "window" | "do")).then(|| self.views(cx));
        el("div.d-title")
            .child(el("h2").child(part.name))
            .child(back)
            .children(keeps)
            .child(el("span.gap"))
            .children(views)
    }

    /// The part in the window it belongs to, or by itself.
    fn views(&self, cx: &mut Context<Self>) -> El {
        let bench = cx.weak_entity();
        let views = [(false, "app-window", "Window"), (true, "scan", "Focused")];
        let views = views.map(|(alone, glyph, name)| {
            let bench = bench.clone();
            el("button")
                .key(SharedString::from(format!("customize/view/{name}")))
                .role("tab")
                .selected(self.left.alone == alone)
                .child(icon(glyph, 14.))
                .child(name)
                .press(move |_, _, cx| {
                    let _ = bench.update(cx, |bench, cx| {
                        bench.left.alone = alone;
                        bench.keeps_time(cx);
                        bench.keep(cx);
                        cx.notify();
                    });
                })
        });
        el("div.tabs.evenly.views")
            .role("tablist")
            .says("Shown")
            .children(views)
    }

    /// The number a sample is drawn again by.
    fn drawn_by(&self, sample: Sample, worn: &Worn, at: Moment, cx: &App) -> u64 {
        let now = cx.background_executor().now();
        let just = self
            .world
            .chats
            .iter()
            .any(|own| self.world.just(own.id, now));
        let still = cx.reduce_motion();
        ui::made_of((sample, worn.number, self.world.revision, at, just, still))
    }

    /// The part by itself, as large as it is.
    pub(super) fn alone(
        &mut self,
        part: &'static str,
        sample: Sample,
        worn: &Worn,
        at: Moment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Child> {
        let of = self.drawn_by(sample, worn, at, cx);
        let (worn, bench) = (worn.clone(), cx.weak_entity());
        let draw = move |_: &mut Window, cx: &mut App| {
            let own = bench.update(cx, |bench, cx| {
                samples::draw(sample, &worn, &bench.world, at, None, cx)
            });
            let Ok(own) = own else {
                return gpui_kit::div().into_any_element();
            };
            own.class("worn").into_any_element()
        };
        let id = SharedString::from(format!("customize/alone/{part}"));
        let own = still("customize/sample", id, of, Goes::On, draw, window, cx);
        vec![Child::Any(own)]
    }

    /// The part in the window it belongs to, in the light, and the rest of that around it.
    pub(super) fn scene(
        &mut self,
        part: &'static str,
        sample: Sample,
        worn: &Worn,
        at: Moment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Child> {
        let scene = self.scene.clone();
        let (moves, own) = (self.moves.clone(), self.drawn_by(sample, worn, at, cx));
        let (worn, bench, shown) = (worn.clone(), cx.entity(), scene.clone());
        let draw = move |window: &mut Window, cx: &mut App| {
            // It is looked at again as those are told of.
            moves.read(cx);
            let (worn, of, shows) = (worn.clone(), bench.clone(), shown.clone());
            let draw = move |_: &mut Window, cx: &mut App| {
                let lies = {
                    let mut scene = shows.borrow_mut();
                    scene.fresh = true;
                    // Each part it has tells where it lies as it is laid out, and one it has no more never would.
                    scene.lies.borrow_mut().clear();
                    scene.lies.clone()
                };
                let own = of.update(cx, |bench, cx| {
                    samples::draw(sample, &worn, &bench.world, at, Some(lies), cx)
                });
                own.class("in-scene").into_any_element()
            };
            let of = {
                let now = cx.background_executor().now();
                let mut scene = shown.borrow_mut();
                // Where it rests its letters are drawn at the size they show at.
                if !scene.camera.is_on_way() && !scene.is_sharp(now, window.scale_factor()) {
                    scene.redraws += 1;
                }
                (own, scene.redraws)
            };
            let goes = Goes::Seen(laid(), bench.entity_id());
            let own = still(
                "customize/seen",
                "customize/seen",
                of,
                goes,
                draw,
                window,
                cx,
            );
            seen(own, part, shown.clone(), moves.clone()).into_any_element()
        };
        let of = (own, part);
        let picture = still(
            "customize/scene",
            "customize/scene",
            of,
            Goes::On,
            draw,
            window,
            cx,
        );
        let bench = cx.entity();
        let hears = {
            let held = scene.borrow().held.is_some();
            held.then(|| {
                let (moves, ends) = (bench.clone(), bench.clone());
                follows(
                    move |at, _, cx| moves.update(cx, |bench, cx| bench.drags(at, cx)),
                    move |_, cx| ends.update(cx, |bench, cx| bench.lets_go(cx)),
                )
            })
        };
        let is_short = Fit::of(window).short();
        let wheel = move |event: &ScrollEvent, _: &mut Window, cx: &mut App| {
            // Where one goes down from it to its choices the wheel does that, and zooms with Ctrl alone.
            if is_short && !event.modifiers.control {
                return;
            }
            bench.update(cx, |bench, cx| bench.turns(event, cx));
            cx.stop_propagation();
        };
        let floor = scene.clone();
        let whole = el("div.scene")
            .key("customize/window")
            .role("group")
            .says("The window")
            .tab(true)
            .lies(move |bounds, _, _| floor.borrow_mut().floor = bounds)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|bench, event: &MouseDownEvent, _, cx| {
                    let now = cx.background_executor().now();
                    let scene = &mut *bench.scene.borrow_mut();
                    let view = scene.camera.hold(now);
                    scene.held = Some(Held {
                        from: event.position,
                        view,
                        moved: false,
                    });
                    cx.notify();
                }),
            )
            .on_scroll(wheel)
            .on_key_down(cx.listener(|bench, event: &KeyDownEvent, _, cx| {
                if bench.key(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .put(picture);
        let whole = match hears {
            Some(hears) => whole.still(hears),
            None => whole,
        };
        vec![whole.into()]
    }

    /// What makes the window larger and smaller, and leads back to its part.
    pub(super) fn tools(&self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let (moves, scene) = (self.moves.clone(), self.scene.clone());
        let says = move |_: &mut Window, cx: &mut App| {
            moves.read(cx);
            let says = format!("{} %", scene.borrow().camera.percent());
            el("span").child(says).into_any_element()
        };
        let name = "customize/percent";
        let says = still(name, name, (), Goes::On, says, window, cx);
        let bench = cx.entity();
        let button =
            |glyph, size, title: &'static str, does: fn(&mut Bench, &mut Context<Bench>)| {
                let bench = bench.clone();
                ib_of(glyph, size, title)
                    .key(SharedString::from(format!(
                        "customize/{}",
                        title.to_lowercase()
                    )))
                    .press(move |_, _, cx| bench.update(cx, does))
            };
        el("div.cv-tools")
            .key("customize/tools")
            .block_mouse_except_scroll()
            .child(button("minus", 14., "Smaller", |bench, cx| {
                bench.zooms(0.8, cx)
            }))
            .child(el("span.w-zoom").put(says))
            .child(button("plus", 14., "Larger", |bench, cx| {
                bench.zooms(1.25, cx)
            }))
            .child(el("i"))
            .child(button("locate", 15., "Center", Self::centers))
    }

    /// Something of the camera changes by its reader's hand.
    fn moves(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Scene, std::time::Instant),
    ) {
        let now = cx.background_executor().now();
        change(&mut self.scene.borrow_mut(), now);
        self.moves.update(cx, |_, cx| cx.notify());
    }

    fn zooms(&mut self, by: f32, cx: &mut Context<Self>) {
        self.moves(cx, |scene, now| scene.camera.zoom(by, None, false, now));
    }

    fn centers(&mut self, cx: &mut Context<Self>) {
        self.moves(cx, |scene, now| scene.camera.center(now));
    }

    fn turns(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let (down, notch) = match event.delta {
            ScrollDelta::Lines(lines) => (lines.y * LINE, true),
            ScrollDelta::Pixels(pixels) => (pixels.y.as_f32(), false),
        };
        // A pinch comes as a turn with Ctrl, in small steps.
        let pinches = event.modifiers.control && !notch;
        let by = (down * if pinches { 0.008 } else { 0.0016 }).exp();
        let at = event.position;
        self.moves(cx, |scene, now| {
            let at = on_floor(at, scene.floor);
            scene.camera.zoom(by, Some(at), true, now);
        });
    }

    fn drags(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let moves = {
            let mut scene = self.scene.borrow_mut();
            let Some(held) = &mut scene.held else { return };
            let by = (at - held.from).map(|far| far.as_f32());
            held.moved |= by.x.hypot(by.y) >= FIRM;
            held.moved.then_some((held.view, by))
        };
        if let Some((view, by)) = moves {
            self.moves(cx, |scene, _| scene.camera.drag(view, by));
        }
    }

    fn lets_go(&mut self, cx: &mut Context<Self>) {
        self.scene.borrow_mut().held = None;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        const FAR: f32 = 60.;
        let key = &event.keystroke;
        if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
            return false;
        }
        let by = match key.key.as_str() {
            "left" => point(FAR, 0.),
            "right" => point(-FAR, 0.),
            "up" => point(0., FAR),
            "down" => point(0., -FAR),
            "+" | "=" => {
                self.zooms(1.25, cx);
                return true;
            }
            "-" => {
                self.zooms(0.8, cx);
                return true;
            }
            "0" => {
                self.centers(cx);
                return true;
            }
            _ => return false,
        };
        self.moves(cx, |scene, now| scene.camera.step(by, now));
        true
    }

    /// What one can have happen in the sample.
    pub(super) fn plays(&self, part: &'static str, cx: &mut Context<Self>) -> Option<El> {
        let bench = cx.weak_entity();
        let own = el("div.d-plays").key("customize/plays");
        let list: &[(Play, &'static str)] = match part {
            "row" | "sidebar" => {
                let button = |name: &'static str, asks: bool| {
                    let bench = bench.clone();
                    soft(name)
                        .class("small")
                        .key(SharedString::from(format!("customize/plays/{asks}")))
                        .press(move |_, _, cx| {
                            let _ = bench.update(cx, |bench, cx| bench.has_one(asks, cx));
                        })
                };
                let both = [button("Finish one", false), button("Have one ask", true)];
                return Some(own.children(both));
            }
            "messages" => &[(Play::Rests, "Finished"), (Play::Works, "At work")],
            "composer" => &[
                (Play::Rests, "Empty"),
                (Play::Written, "Written"),
                (Play::Works, "At work"),
            ],
            _ => return None,
        };
        let list = list
            .iter()
            .map(|(play, name)| (*play, (*name).into(), None));
        let plays = tabs("Sample", &self.play, list.collect(), move |play, _, cx| {
            let _ = bench.update(cx, |bench, cx| {
                bench.play = play;
                bench.keeps_time(cx);
                cx.notify();
            });
        });
        Some(own.child(plays))
    }
}

/// How large the window is laid out.
fn laid() -> gpui_kit::Size<Pixels> {
    size(px(WIDE), px(HIGH))
}

/// The window `own` seen by the camera of `scene`, with its `part` in the light.
fn seen(
    own: AnyElement,
    part: &'static str,
    scene: Rc<RefCell<Scene>>,
    moves: Entity<Moves>,
) -> impl IntoElement {
    let looks = scene.clone();
    let sees = move |room: gpui_kit::Size<Pixels>, window: &mut Window, cx: &mut App| {
        let now = cx.background_executor().now();
        let mut scene = looks.borrow_mut();
        let lies = |id: &str| {
            let lies = scene.lies.borrow();
            lies.iter().find(|own| own.0 == id).map(|own| own.1)
        };
        // Without its part the window has none of that, and all of it is what one looks at.
        let whole = lies("window").unwrap_or_default();
        let place = lies(part).filter(|_| part != "window");
        let place = place.map_or(WHOLE, |bounds| place_in(bounds, whole.origin));
        let calm = cx.reduce_motion();
        let room = room.map(|side| side.as_f32());
        let pixels = window.scale_factor();
        scene.camera.rests_on(pixels);
        let before = scene.camera.percent();
        scene.camera.stands(part, place, room, calm, now);
        if scene.camera.percent() != before {
            moves.update(cx, |_, cx| cx.notify());
        }
        let is_on_way = scene.camera.moves(now);
        let (view, _) = scene.camera.now(now);
        if std::mem::take(&mut scene.fresh) {
            scene.drawn = Some(view);
        }
        if is_on_way || !scene.is_sharp(now, pixels) {
            window.request_animation_frame();
        }
        Seen {
            at: view.at.map(px),
            times: view.times,
        }
    };
    let veil = canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let now = cx.background_executor().now();
            let scene = scene.borrow();
            let (view, lit) = scene.camera.now(now);
            if scene.held.as_ref().is_some_and(|held| held.moved) {
                window.set_window_cursor_style(CursorStyle::ClosedHand);
            }
            if lit == WHOLE && !scene.camera.is_on_way() {
                return;
            }
            let lit = bounds_of(view.shows(lit), bounds.origin);
            shade(lit, view.times, window, cx);
        },
    );
    // What is seen from anywhere cannot be cut where the box around it is round.
    let corners = canvas(
        |_, _, _| {},
        |bounds, (), window, cx| round_off(bounds, window, cx),
    );
    let shown = scaled(own, laid(), sees);
    gpui_kit::ParentElement::children(
        gpui_kit::div().relative().size_full(),
        [
            shown.into_any_element(),
            veil.absolute().inset_0().into_any_element(),
            corners.absolute().inset_0().into_any_element(),
        ],
    )
}

/// Draws what is around the floor over the corners of that which the box around it cuts: the ground of the workbench,
/// and the line that runs along it.
fn round_off(floor: Bounds<Pixels>, window: &mut Window, cx: &App) {
    let (_, corners) = clipped(floor, Corners::default());
    if corners == Corners::default() {
        return;
    }
    let (look, far) = (cx.look(), px(40.));
    let line = match cx.own().lines {
        Lines::None => gpui_kit::transparent_black(),
        Lines::Soft => look.border,
        Lines::Strong => look.border_hover,
    };
    let ring = |wide: Pixels, color: gpui_kit::Hsla| -> PaintQuad {
        let round = corners.map(|radius| match *radius > px(0.) {
            true => *radius + wide,
            false => px(0.),
        });
        let around = floor.dilate(wide);
        quad(
            around,
            round,
            gpui_kit::transparent_black(),
            wide,
            color,
            Default::default(),
        )
    };
    window.with_content_mask(Some(ContentMask { bounds: floor }), |window| {
        window.paint_quad(ring(far, look.bg_sidebar));
        window.paint_quad(ring(px(1.), line));
    });
}

/// Dims all but what lies in `lit`, around which a line in the accent runs.
fn shade(lit: Bounds<Pixels>, times: f32, window: &mut Window, cx: &App) {
    /// Farther than any floor goes.
    const FAR: Pixels = px(6000.);
    let look = cx.look();
    let line = px(1.5);
    let round = look.radius_md * times.clamp(0.4, 1.5);
    let ring = |around: Pixels, wide: Pixels, color: gpui_kit::Hsla| -> PaintQuad {
        quad(
            lit.dilate(around + wide),
            round + around + wide,
            gpui_kit::transparent_black(),
            wide,
            color,
            Default::default(),
        )
    };
    let mut dark = look.bg_sidebar;
    dark.a *= 0.58;
    window.paint_quad(ring(px(0.), FAR, dark));
    window.paint_quad(ring(px(0.), line, look.accent_border));
}
