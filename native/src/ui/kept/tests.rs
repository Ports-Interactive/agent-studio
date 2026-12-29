//! Parts within parts, drawn at random: a window that keeps them shows what one does that draws all of it anew, whichever
//! of them changed, wherever they were moved, however much room they have and whatever hides them for a while. Until
//! 2026-12-29 a third of these windows were wrong.
use super::{kept_but_for, sliding_but_for, sliding_up_to};
use crate::testing::{node_called, presses_node, shapes};
use gpui_kit::accesskit;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ContentMask, Context, DispatchPhase, Element,
    ElementId, Entity, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId,
    InteractiveElement as _, IntoElement, LayoutId, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement as _, Pixels, PlatformInput, Render, ScrollDelta, ScrollEvent,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled as _, TestAppContext,
    VisualTestContext, Window, canvas, div, fill, point, px, rgb, size,
};
use std::{
    cell::{Cell, RefCell},
    panic::Location,
    rc::Rc,
    time::Duration,
};

/// Numbers that look random, and are the same for the same seed.
struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn roll(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % most
    }

    fn some(&mut self, most: u64) -> f32 {
        self.roll(most) as f32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// Drawn with the part around it.
    Plain,
    Kept,
    Slides,
}

struct Node {
    name: &'static str,
    kind: Kind,
    /// What it reads as it is drawn, which is how high it is, and what it is of beside that.
    reads: Entity<u32>,
    of: Cell<u64>,
    /// It slides where it comes out no higher than that.
    most: Cell<f32>,
    /// It stands in a box so high, whose contents are so far up.
    room: Cell<Option<(f32, f32)>>,
    /// What is around it shows this share of it, as while that fades in.
    shows: Cell<f32>,
    within: Vec<Rc<Node>>,
}

/// Each with the one around it, which reads what it is of and how much of it shows.
type Nodes = Vec<(Rc<Node>, Option<Rc<Node>>)>;

impl Node {
    fn grow(name: String, deep: u32, dice: &mut Dice, cx: &mut App) -> Rc<Self> {
        let kind = match (deep, dice.roll(5)) {
            (0, _) => Kind::Slides,
            (_, 0) => Kind::Plain,
            (_, 1) => Kind::Kept,
            _ => Kind::Slides,
        };
        let count = match deep {
            0 => 1 + dice.roll(3),
            1 | 2 => dice.roll(3),
            _ => 0,
        };
        let within = (0..count)
            .map(|at| Self::grow(format!("{name}.{at}"), deep + 1, dice, cx))
            .collect();
        let has_room = deep > 0 && dice.roll(3) == 0;
        let has_most = dice.roll(3) == 0;
        let most = if has_most {
            20. + dice.some(100)
        } else {
            f32::MAX
        };
        Rc::new(Self {
            name: Box::leak(name.into_boxed_str()),
            kind,
            reads: cx.new(|_| dice.roll(20) as u32),
            of: Cell::new(0),
            most: Cell::new(most),
            room: Cell::new(has_room.then(|| (30. + dice.some(60), dice.some(30)))),
            shows: Cell::new(1.),
            within,
        })
    }

    fn all(own: &Rc<Self>, around: Option<&Rc<Self>>, out: &mut Nodes) {
        out.push((own.clone(), around.cloned()));
        for within in &own.within {
            Self::all(within, Some(own), out);
        }
    }

    fn draws(own: &Rc<Self>, wide: f32, window: &mut Window, cx: &mut App) -> AnyElement {
        let node = own.clone();
        let draw = move |window: &mut Window, cx: &mut App| {
            let count = *node.reads.read(cx);
            let within = node.within.iter();
            let within = within.map(|other| Self::draws(other, wide - 20., window, cx));
            let within: Vec<AnyElement> = within.collect();
            let color = rgb(0x20_2020 + node.of.get() as u32 * 0x1100 + count);
            let whole = div().pl(px(10.)).child(mark(color, 8. + count as f32));
            let foot = div().h(px(5.)).w(px(30.)).bg(rgb(0xff));
            whole.children(within).child(foot).into_any_element()
        };
        let (of, id) = ((own.of.get(), &[][..]), SharedString::from(own.name));
        let drawn = match own.kind {
            Kind::Plain => draw(window, cx),
            Kind::Kept => kept_but_for(own.name, id, px(wide), of, draw, window, cx),
            Kind::Slides => {
                let sizes = [px(wide), px(own.most.get())];
                sliding_up_to(own.name, id, sizes, of, draw, window, cx)
            }
        };
        let drawn = Hides {
            shows: own.shows.get(),
            within: drawn,
        };
        let Some((high, up)) = own.room.get() else {
            return drawn.into_any_element();
        };
        let room = div().h(px(high)).w(px(wide)).overflow_hidden();
        let within = div().mt(px(-up)).child(drawn);
        room.child(within).into_any_element()
    }
}

/// Shows the upper part of what is in it, or nothing of it, as that is painted and not before: so does an element of the
/// window that is not to be seen, the first frame of one that fades in included.
struct Hides {
    shows: f32,
    within: AnyElement,
}

impl Element for Hides {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.within.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.within.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.shows == 1. {
            return self.within.paint(window, cx);
        }
        let all = size(bounds.size.width, bounds.size.height * self.shows);
        let shown = if self.shows > 0. {
            all
        } else {
            size(px(0.), px(0.))
        };
        let mask = ContentMask {
            bounds: Bounds::new(bounds.origin, shown),
        };
        window.with_content_mask(Some(mask), |window| self.within.paint(window, cx));
    }
}

/// A box that shows whether the pointer is on it, as the window's own elements do: by where that is as it is painted.
fn mark(color: gpui_kit::Rgba, high: f32) -> impl IntoElement {
    let own = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox: Hitbox, window, _| {
            let is_on = hitbox.is_hovered(window);
            let color = if is_on { rgb(0xff_ff00) } else { color };
            window.paint_quad(fill(bounds, color));
            let view = window.current_view();
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && hitbox.is_hovered(window) != is_on {
                    cx.notify(view);
                }
            });
        },
    );
    div().h(px(high)).w(px(60.)).child(own.size_full())
}

/// The tree in a page that scrolls: how high that is, and how far up its contents are.
struct Page {
    tree: Rc<Node>,
    room: Rc<Cell<(f32, f32)>>,
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (high, up) = self.room.get();
        let own = Node::draws(&self.tree, 300., window, cx);
        let page = div().absolute().top(px(-up)).left(px(0.)).w(px(300.));
        let room = div().h(px(high)).w(px(300.)).relative().overflow_hidden();
        div().size_full().child(room.child(page.child(own)))
    }
}

/// Changes a random tree in `steps` steps, and compares the window that keeps its parts with the other after each: with the
/// pointer somewhere once all came to rest, or without one at any moment.
fn compares(seed: u64, steps: usize, pointer: bool, cx: &mut TestAppContext) -> Result<(), String> {
    let mut dice = Dice::new(seed);
    let tree = cx.update(|cx| Node::grow("a".into(), 0, &mut dice, cx));
    let room = Rc::new(Cell::new((200., 0.)));
    let mut nodes = Vec::new();
    Node::all(&tree, None, &mut nodes);
    let page = |cx: &mut TestAppContext| {
        let (tree, room) = (tree.clone(), room.clone());
        let window = cx.add_window(move |_, _| Page { tree, room });
        let own = VisualTestContext::from_window(window.into(), cx);
        own.simulate_resize(size(px(400.), px(500.)));
        (window, own)
    };
    let ((one, mut kept), (other, mut whole)) = (page(cx), page(cx));
    let mut told = Vec::new();
    for step in 0..steps {
        for _ in 0..=dice.roll(3) {
            let (node, around) = nodes[dice.roll(nodes.len() as u64) as usize].clone();
            let tells = |cx: &mut TestAppContext| {
                if let Some(around) = &around {
                    cx.update(|cx| around.reads.update(cx, |_, cx| cx.notify()));
                }
            };
            let does = dice.roll(12);
            match (does, node.room.get()) {
                (0..=2, _) => {
                    // As often as not it is told of what it knows.
                    let to = (does < 2).then(|| dice.roll(20) as u32);
                    cx.update(|cx| {
                        node.reads.update(cx, |own, cx| {
                            *own = to.unwrap_or(*own);
                            cx.notify();
                        });
                    });
                }
                (3, _) => {
                    node.of.set(dice.roll(6));
                    tells(cx);
                }
                (4, Some((_, up))) => {
                    node.room.set(Some((20. + dice.some(80), up)));
                    tells(cx);
                }
                (5, Some((high, _))) => {
                    node.room.set(Some((high, dice.some(60) / 2.)));
                    tells(cx);
                }
                (9 | 10, _) => {
                    let less = [0., 0.5][dice.roll(2) as usize];
                    let hides = node.shows.get() == 1.;
                    node.shows.set(if hides { less } else { 1. });
                    tells(cx);
                }
                (11, _) => {
                    // It slides by itself from then on, or with what is around it, or neither.
                    let most = [f32::MAX, 20. + dice.some(100)][dice.roll(2) as usize];
                    node.most.set(most);
                    tells(cx);
                }
                (6, _) => room.set((20. + dice.some(400), room.get().1)),
                (7 | 8, _) => room.set((room.get().0, dice.some(240) / 4.)),
                _ => continue,
            }
            told.push(format!("{step}: {does} of {}", node.name));
        }
        cx.update(|cx| {
            for page in [one, other] {
                page.update(cx, |_, _, cx| cx.notify()).unwrap();
            }
        });
        // What tells assistive technology of the window has its parts drawn another way.
        if dice.roll(30) == 0 {
            kept.simulate_accessibility_activation();
        }
        let at = point(px(dice.some(320)), px(dice.some(400)));
        let moves = pointer && dice.roll(3) == 0;
        // Each part in sight that was moved is drawn anew with a frame of its own.
        let frames = if pointer { 45 } else { dice.roll(3) };
        for own in [&mut kept, &mut whole] {
            if moves {
                own.simulate_mouse_move(at, None, Modifiers::default());
            }
            own.run_until_parked();
            for _ in 0..frames {
                own.update(|window, cx| window.simulate_next_frame(cx));
                own.run_until_parked();
            }
        }
        if pointer && kept.update(|window, cx| window.simulate_next_frame(cx)) > 0 {
            return Err(format!("seed {seed}: it never rests after {told:#?}"));
        }
        whole.update(|window, _| window.refresh());
        whole.run_until_parked();
        let [kept, whole] =
            [&mut kept, &mut whole].map(|own| own.update(|window, _| shapes(window)));
        if kept != whole {
            let only = |these: &[String], others: &[String]| -> Vec<String> {
                let these = these.iter().filter(|line| !others.contains(line));
                these.cloned().collect()
            };
            let (own, others) = (only(&kept, &whole), only(&whole, &kept));
            return Err(format!(
                "seed {seed}: {own:#?} for {others:#?} after {told:#?}"
            ));
        }
    }
    Ok(())
}

/// How many of these seeds show something that is out of date, and the shortest way there.
#[track_caller]
fn compares_many(seeds: std::ops::Range<u64>, pointer: bool, cx: &mut TestAppContext) {
    let mut wrong = Vec::new();
    let all = seeds.clone().count();
    for seed in seeds {
        wrong.extend(compares(seed, 16, pointer, cx).err());
        cx.update(|cx| {
            for window in cx.windows() {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            }
        });
        cx.run_until_parked();
    }
    if let Some(first) = wrong.iter().min_by_key(|says| says.len()) {
        panic!(
            "{} of {all} show what is out of date, as {first}",
            wrong.len()
        );
    }
}

/// A page so high with one part in another, whose way of drawing it is told of here.
struct Within<D> {
    high: f32,
    up: f32,
    draws: D,
}

impl<D: Fn(&mut Window, &mut App) -> AnyElement + 'static> Render for Within<D> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().top(px(-self.up)).left(px(0.)).w(px(200.));
        let page = page.child((self.draws)(window, cx));
        let room = div()
            .h(px(self.high))
            .w(px(200.))
            .relative()
            .overflow_hidden();
        div().size_full().child(room.child(page))
    }
}

type Counts = Rc<Cell<[usize; 2]>>;

fn counts(counts: &Counts, at: usize) {
    let mut now = counts.get();
    now[at] += 1;
    counts.set(now);
}

/// So many frames of a display, and how many views ask for the one after.
fn frames(count: usize, cx: &mut VisualTestContext) -> usize {
    let mut asks = 0;
    for _ in 0..count {
        cx.executor().advance_clock(Duration::from_millis(17));
        asks = cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    asks
}

/// What is around something may be drawn anew with more room while that waits for its turn: a press meets what shows, and
/// not what takes the place of that. What slid is drawn anew for it, since whatever answers a press in it knows where it
/// was and how much of it showed.
#[gpui_kit::test]
fn a_press_meets_what_shows(cx: &mut TestAppContext) {
    let becomes: [&[(f32, f32, u64)]; 5] = [
        &[(80., 0., 0)],
        &[(80., 0., 1)],
        &[(60., 6., 0)],
        &[(80., 6., 0)],
        &[(80., 0., 1), (80., 6., 0)],
    ];
    for becomes in becomes {
        // How far down in the button it is, as that knows.
        let meets = match becomes {
            [(.., 1)] => [(0, 15), (1, 15)],
            [(_, 0., _)] => [(1, 15), (1, 15)],
            _ => [(1, 21), (1, 21)],
        };
        for beside in [false, true] {
            for after_a_key in [false, true] {
                let pressed = pressed_as_it_becomes(becomes, (beside, after_a_key), cx);
                assert_eq!(pressed, meets, "{becomes:?} {beside} {after_a_key}");
            }
        }
    }
}

/// Which button has a press right after a page became so high and was scrolled so far up, once or twice, with news of the
/// button that has yet to have its turn, and which has one after that. What is around it slides, but where it is drawn anew
/// for a change of its own. What is `beside` it goes along, and is drawn anew for the press. The first one `after a key`
/// has all of the window drawn anew.
fn pressed_as_it_becomes(
    becomes: &[(f32, f32, u64)],
    (beside, after_a_key): (bool, bool),
    cx: &mut TestAppContext,
) -> Vec<(u32, i32)> {
    let news = cx.new(|_| 0_u32);
    cx.update(|cx| cx.tell_as_news(&news));
    let room = cx.new(|_| 0_u64);
    let pressed: Rc<RefCell<Vec<(u32, i32)>>> = Rc::default();
    let (feed, of, presses) = (news.clone(), room.clone(), pressed.clone());
    let draws = move |window: &mut Window, cx: &mut App| {
        let first = feed.clone();
        // What takes all the time a frame has for what waits.
        let slow = move |_: &mut Window, cx: &mut App| {
            if *first.read(cx) > 0 {
                std::thread::sleep(Duration::from_millis(12));
            }
            div().h(px(10.)).into_any_element()
        };
        let slow = kept_but_for("slow", "slow", px(100.), (0, &[]), slow, window, cx);
        let (feed, presses) = (feed.clone(), presses.clone());
        let of = *of.read(cx);
        let around = move |window: &mut Window, cx: &mut App| {
            let (feed, presses) = (feed.clone(), presses.clone());
            let button = move |_: &mut Window, cx: &mut App| {
                let (own, presses) = (*feed.read(cx), presses.clone());
                let hears = |bounds, window: &mut Window, _: &mut App| {
                    window.insert_hitbox(bounds, HitboxBehavior::Normal)
                };
                let answers = move |bounds: Bounds<Pixels>,
                                    hitbox: Hitbox,
                                    window: &mut Window,
                                    _: &mut App| {
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                        if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                            let down = (event.position.y - bounds.origin.y).as_f32();
                            presses.borrow_mut().push((own, down.round() as i32));
                        }
                    });
                };
                let button = canvas(hears, answers).h(px(30.)).w(px(100.));
                button.into_any_element()
            };
            let id = "button/part";
            sliding_but_for("button", id, px(100.), (0, &[]), button, window, cx)
        };
        let around = sliding_but_for("around", "around", px(150.), (of, &[]), around, window, cx);
        let plain = |_: &mut Window, _: &mut App| div().h(px(10.)).into_any_element();
        let beside = beside
            .then(|| sliding_but_for("beside", "beside", px(150.), (0, &[]), plain, window, cx));
        let page = div().child(slow).child(around).children(beside);
        page.into_any_element()
    };
    let (page, cx) = cx.add_window_view(|_, _| Within {
        high: 60.,
        up: 0.,
        draws,
    });
    let at = point(px(12.), px(25.));
    if after_a_key {
        cx.simulate_keystrokes("escape");
    }
    cx.simulate_mouse_move(at, None, Modifiers::none());
    frames(5, cx);
    // Something moves, so that what waits does not have its turn at once.
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-1.))),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
    for (nth, &(high, up, own)) in becomes.iter().enumerate() {
        cx.update(|_, cx| {
            page.update(cx, |page, cx| {
                (page.high, page.up) = (high, up);
                cx.notify();
            });
            room.update(cx, |room, _| *room += own);
            if nth == 0 {
                news.update(cx, |own, cx| {
                    *own = 1;
                    cx.notify();
                });
            }
        });
        cx.run_until_parked();
    }
    // That frame is over as the press comes, and one drawn for it would have time for what waits.
    let press = MouseDownEvent {
        position: at,
        click_count: 1,
        ..MouseDownEvent::default()
    };
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
        window.dispatch_event(PlatformInput::MouseDown(press), cx);
    });
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    frames(40, cx);
    cx.simulate_click(at, Modifiers::none());
    pressed.take()
}

/// What assistive technology presses is what it named, also once that is cut off, in part or all of it, and another lies
/// where it was, and while it waits for its turn.
#[gpui_kit::test]
fn what_is_cut_off_is_not_pressed_for_another(cx: &mut TestAppContext) {
    let whether = [false, true];
    for becomes in [(40., 0.), (30., 0.), (60., 20.), (60., 28.)] {
        for within in whether {
            for (waits, renews) in whether
                .into_iter()
                .flat_map(|own| whether.map(|other| (own, other)))
            {
                for rests in [0, 1, 40] {
                    let own = pressed_once_cut_off(becomes, [within, waits, renews], rests, cx);
                    assert_eq!(own, [1], "{becomes:?} {within} {waits} {renews} {rests}");
                }
            }
        }
    }
}

/// Which button has a press on the second of two as the box they are in becomes so high, and they go so far down in it, with
/// a third right below that, and so many frames went by. They are one part, or one `within` another, there may be news of
/// them, which `waits`, and what is around both `renews` with that, or slides.
fn pressed_once_cut_off(
    becomes: (f32, f32),
    [within, waits, renews]: [bool; 3],
    rests: usize,
    cx: &mut TestAppContext,
) -> Vec<u32> {
    let news = cx.new(|_| 0_u32);
    cx.update(|cx| cx.tell_as_news(&news));
    let pressed: Rc<RefCell<Vec<u32>>> = Rc::default();
    let before = (60., 0.);
    let (presses, room) = (pressed.clone(), Rc::new(Cell::new(before)));
    let button = move |at: u32| {
        let presses = presses.clone();
        let own = div().id(("button", at as usize)).h(px(30.)).w(px(100.));
        let own = own.role(accesskit::Role::Button);
        let own = own.aria_label(format!("button {at}"));
        own.on_click(move |_, _, _| presses.borrow_mut().push(at))
    };
    let (own, feed) = (room.clone(), news.clone());
    let draws = move |window: &mut Window, cx: &mut App| {
        if waits && own.get() == before {
            // Something moves by itself, so that what waits does not have its turn at once, and all of it is told of.
            window.request_animation_frame();
        }
        // What takes all the time a frame has for what waits.
        let slow = feed.clone();
        let slow = move |_: &mut Window, cx: &mut App| {
            if *slow.read(cx) > 0 {
                std::thread::sleep(Duration::from_millis(6));
            }
            div().into_any_element()
        };
        let slow = kept_but_for("slow", "slow", px(100.), (0, &[]), slow, window, cx);
        let (second, feed) = (button.clone(), feed.clone());
        let second = move |_: &mut Window, cx: &mut App| {
            feed.read(cx);
            second(1).into_any_element()
        };
        let first = button.clone();
        let both = move |window: &mut Window, cx: &mut App| {
            let second = match within {
                true => {
                    let second = second.clone();
                    sliding_but_for("second", "second", px(120.), (0, &[]), second, window, cx)
                }
                false => second(window, cx),
            };
            div().child(first(0)).child(second).into_any_element()
        };
        let (high, down): (f32, f32) = own.get();
        let of = if renews {
            (high + 100. * down) as u64
        } else {
            0
        };
        let both = sliding_but_for("buttons", "buttons", px(150.), (of, &[]), both, window, cx);
        let room = div().h(px(high)).w(px(150.)).relative().overflow_hidden();
        let both = div().absolute().top(px(down)).left(px(0.)).child(both);
        div()
            .child(slow)
            .child(room.child(both))
            .child(button(2))
            .into_any_element()
    };
    let (page, cx) = cx.add_window_view(|_, _| Within {
        high: 120.,
        up: 0.,
        draws,
    });
    cx.simulate_accessibility_activation();
    frames(40, cx);
    let node = node_called("button 1", cx);
    room.set(becomes);
    cx.update(|_, cx| {
        page.update(cx, |_, cx| cx.notify());
        if waits {
            news.update(cx, |own, cx| {
                *own = 1;
                cx.notify();
            });
        }
    });
    cx.run_until_parked();
    frames(rests, cx);
    presses_node(node, cx);
    pressed.take()
}

/// What is to stay as it was drawn is not waited for, however much of it shows by now, or where it went since.
#[gpui_kit::test]
fn a_window_rests_with_a_part_that_stands(cx: &mut TestAppContext) {
    for up in [0., 6.] {
        let stands = Rc::new(Cell::new(false));
        let own = stands.clone();
        let draws = move |window: &mut Window, cx: &mut App| {
            let stands = own.clone();
            let of = u64::from(stands.get());
            let around = move |window: &mut Window, cx: &mut App| {
                let red = |_: &mut Window, _: &mut App| {
                    div().size_full().bg(rgb(0xff_0000)).into_any_element()
                };
                let id: ElementId = "stands".into();
                let part = super::part("stands", &id, Rc::new(red), window, cx);
                let fills = StyleRefinement::default().w(px(100.)).h(px(90.));
                let part = part.cached_while(fills, 1).named(id).stands(stands.get());
                div().h(px(120.)).child(part).into_any_element()
            };
            sliding_but_for("around", "around", px(150.), (of, &[]), around, window, cx)
        };
        let (page, cx) = cx.add_window_view(|_, _| Within {
            high: 50.,
            up: 0.,
            draws,
        });
        frames(5, cx);
        stands.set(true);
        for (high, up) in [(70., 0.), (70., up)] {
            page.update(cx, |page, cx| {
                (page.high, page.up) = (high, up);
                cx.notify();
            });
            cx.run_until_parked();
            assert_eq!(frames(60, cx), 0, "{up}");
        }
        let own = cx.update(|window, _| shapes(window));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(own, cx.update(|window, _| shapes(window)));
    }
}

/// A part that is all cut off by the box it is in is not drawn again once what is around it rests, nor is that for it.
#[gpui_kit::test]
fn what_nobody_sees_is_not_drawn_again_as_it_rests(cx: &mut TestAppContext) {
    let drawn = Counts::default();
    let own = drawn.clone();
    let draws = move |window: &mut Window, cx: &mut App| {
        let drawn = own.clone();
        let around = move |window: &mut Window, cx: &mut App| {
            counts(&drawn, 0);
            let each = (0..8).map(|at| {
                let drawn = drawn.clone();
                let part = move |_: &mut Window, _: &mut App| {
                    counts(&drawn, 1);
                    div()
                        .h(px(8.))
                        .w(px(70.))
                        .bg(rgb(0xff_0000))
                        .into_any_element()
                };
                let id = SharedString::from(format!("hidden/{at}"));
                sliding_but_for("hidden", id, px(100.), (0, &[]), part, window, cx)
            });
            let each: Vec<AnyElement> = each.collect();
            let room = div().h(px(20.)).w(px(120.)).overflow_hidden();
            let room = room.child(div().h(px(40.)).bg(rgb(0xff00))).children(each);
            div().h(px(180.)).child(room).into_any_element()
        };
        sliding_but_for("around", "around", px(150.), (0, &[]), around, window, cx)
    };
    let (page, cx) = cx.add_window_view(|_, _| Within {
        high: 170.,
        up: 0.,
        draws,
    });
    frames(5, cx);
    let before = drawn.get();
    page.update(cx, |page, cx| {
        page.up = 6.;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(frames(40, cx), 0);
    let now = drawn.get();
    assert_eq!((now[0] - before[0], now[1] - before[1]), (1, 0));
}

#[gpui_kit::test]
fn parts_within_parts_show_what_a_window_drawn_whole_does(cx: &mut TestAppContext) {
    compares_many(1..220, false, cx);
}

#[gpui_kit::test]
fn parts_within_parts_know_where_the_pointer_is_once_they_rest(cx: &mut TestAppContext) {
    compares_many(1..90, true, cx);
}
