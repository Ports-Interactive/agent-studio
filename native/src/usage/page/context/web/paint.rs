//! What a web looks like: its lines, its dots and as many of their names as have room, in layers. What rests is
//! drawn once and stays as it was; the dots that move are drawn alone, with each frame; and while the pointer or the
//! keyboard is on one of them, a veil lies over both, with that one and those joined to it over that.
use super::{
    Node, Rests, View, Web,
    forces::{Dot, Point},
    names::{Part, Places, Side, begins, cut},
};
use crate::{
    kit::{Child, el, kept_but_for, stands_as},
    look::HasLook,
    ui::made_of,
};
use agent_studio_markup::clipped;
use gpui_kit::{
    App, Bounds, Context, Corners, CursorStyle, Hitbox, HitboxBehavior, Hsla, IntoElement,
    PathBuilder, Pixels, ShapedLine, SharedString, Styled as _, TextAlign, TextRun, Window, canvas,
    fill, point, px, size as area,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// How high a line of names is, by how large its letters are.
const LINE: f32 = 1.35;
/// How long a name is at most, and from how near on all dots have theirs: from further away they would be all one sees.
const LONG: usize = 44;
const READ: f32 = 0.6;
/// How much of its color a line has, one of the dot the pointer is on, and what the veil leaves of all others.
const LINES: [f32; 2] = [0.13, 0.55];
const VEIL: f32 = 0.78;

/// The sides its names stand on, which they keep as the dots move, and where those of what rests are, beside all that
/// has its place there.
pub type Sides = Rc<RefCell<HashMap<usize, Side>>>;
pub type Written = Rc<RefCell<Rc<Places>>>;

/// The letters of a sheet.
#[derive(Clone)]
pub struct Letters {
    size: f32,
    font: gpui_kit::Font,
    color: Hsla,
}

impl Letters {
    pub fn of(signs: &[&'static str], window: &mut Window, cx: &mut App) -> Self {
        let own = &stands_as(signs, window, cx).letters;
        Self {
            size: own.size,
            font: own.font(),
            color: own.color,
        }
    }

    pub fn size(&self) -> f32 {
        self.size
    }

    /// A text in them, in one line.
    pub fn line(&self, text: impl Into<SharedString>, window: &Window) -> ShapedLine {
        let text: SharedString = text.into();
        let run = TextRun {
            len: text.len(),
            font: self.font.clone(),
            color: self.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let texts = window.text_system();
        texts.shape_line(text, px(self.size), &[run], None)
    }
}

#[derive(Clone, Copy)]
struct Colors {
    lines: Hsla,
    /// What it all lies on.
    ground: Hsla,
    /// Around the dot the pointer or the keyboard is on, and the one that is opened.
    on: Hsla,
    opened: Hsla,
}

/// What it is painted from, as it stands now.
#[derive(Clone)]
pub struct Sheet {
    nodes: Rc<Vec<Node>>,
    links: Rc<Vec<(usize, usize)>>,
    /// The dots, those first that are joined to most, and each where it is shown now.
    order: Rc<Vec<usize>>,
    dots: Rc<Vec<Dot>>,
    placed: Rc<Vec<Point>>,
    view: View,
    room: (f32, f32),
    /// Those of the names, and of the one that stands out.
    letters: [Letters; 2],
    colors: Colors,
    inks: Rc<Vec<Hsla>>,
    opened: Option<usize>,
    sides: Sides,
}

/// A name with where it is written.
struct Name {
    line: ShapedLine,
    at: Point,
}

impl Sheet {
    pub fn new(web: &Web, window: &mut Window, cx: &mut App) -> Self {
        let look = cx.look();
        let letters = [
            Letters::of(&["span.cx-word"], window, cx),
            Letters::of(&["span.cx-word.on"], window, cx),
        ];
        let (view, dots) = (web.view(), web.shown.clone());
        let placed = dots.iter().map(|dot| view.place(dot.at)).collect();
        let inks = web.made.nodes.iter().map(|node| node.heat.ink(&look));
        Self {
            nodes: web.made.nodes.clone(),
            links: web.made.links.clone(),
            order: web.made.order.clone(),
            dots,
            placed: Rc::new(placed),
            view,
            room: web.room(),
            letters,
            colors: Colors {
                lines: look.text,
                ground: look.surface_1,
                on: look.text,
                opened: look.accent_strong,
            },
            inks: Rc::new(inks.collect()),
            opened: web.opened(cx),
            sides: web.sides.clone(),
        }
    }

    /// How large its letters are.
    pub fn size(&self) -> f32 {
        self.letters[0].size
    }

    fn radius(&self, at: usize) -> f32 {
        (self.dots[at].radius * self.view.z).max(1.4)
    }

    /// Whether anything so far around the dot is in the room.
    fn shows(&self, at: usize, by: f32) -> bool {
        let ((x, y), (wide, high)) = (self.placed[at], self.room);
        x > -by && y > -by && x < wide + by && y < high + by
    }

    /// The part of the room the dot takes, if it is in it.
    pub fn part(&self, at: usize) -> Option<Part> {
        let ((x, y), by) = (self.placed[at], self.radius(at));
        self.shows(at, by)
            .then_some([x - by, y - by, x + by, y + by])
    }

    fn lines(
        &self,
        of: impl Fn(usize, usize) -> bool,
        (thick, ink): (f32, Hsla),
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let (wide, high) = self.room;
        let is_apart = |from: Point, to: Point| {
            from.0.max(to.0) < 0.
                || from.1.max(to.1) < 0.
                || from.0.min(to.0) > wide
                || from.1.min(to.1) > high
        };
        let place = |(x, y): Point| bounds.origin + point(px(x), px(y));
        let mut path = PathBuilder::stroke(px(thick));
        let mut some = false;
        for (a, b) in self.links.iter().filter(|(a, b)| of(*a, *b)) {
            let (from, to) = (self.placed[*a], self.placed[*b]);
            if !is_apart(from, to) {
                path.move_to(place(from));
                path.line_to(place(to));
                some = true;
            }
        }
        if let Some(path) = some.then(|| path.build().ok()).flatten() {
            window.paint_path(path, ink);
        }
    }

    fn dots(
        &self,
        of: impl Iterator<Item = usize>,
        near: Option<usize>,
        bounds: Bounds<Pixels>,
        (window, cx): (&mut Window, &mut App),
    ) {
        // One place in the drawing order for all of them, in which they lie as they are painted.
        window.paint_layer(|window| {
            for at in of.filter(|at| self.shows(*at, self.radius(*at) + 4.)) {
                let ((x, y), by) = (self.placed[at], self.radius(at));
                let around = |by: f32| {
                    let from = bounds.origin + point(px(x - by), px(y - by));
                    Bounds::new(from, area(px(2. * by), px(2. * by)))
                };
                crate::ui::measure(
                    || format!("web/dot/{}", self.nodes[at].name),
                    around(by),
                    cx,
                );
                let round = |by: f32, color: Hsla| fill(around(by), color).corner_radii(px(by));
                // Its lines end where it does.
                if self.nodes[at].is_joined() {
                    window.paint_quad(round(by + 1., self.colors.ground));
                }
                window.paint_quad(round(by, self.inks[at]));
                let ring = match () {
                    () if self.opened == Some(at) => self.colors.opened,
                    () if near == Some(at) => self.colors.on,
                    () => continue,
                };
                let own = round(by + 3.5, self.colors.ground.opacity(0.));
                window.paint_quad(own.border_widths(px(1.4)).border_color(ring));
            }
        });
    }

    /// The names of these dots, the first of them first, as far as `places` has room for them.
    fn names(
        &self,
        of: impl Iterator<Item = usize>,
        near: Option<usize>,
        places: &mut Places,
        window: &Window,
    ) -> Vec<Name> {
        let tall = self.size() * LINE;
        let mut sides = self.sides.borrow_mut();
        let each = of.filter(|at| self.shows(*at, 0.)).filter_map(|at| {
            let letters = &self.letters[usize::from(near == Some(at))];
            let line = letters.line(cut(&self.nodes[at].name, LONG), window);
            let large = [line.width().as_f32(), tall];
            let (own, by) = (self.placed[at], self.radius(at));
            // One whose name had no room for a moment is written where it was once it has.
            let side = places.name(at, (own, by), large, sides.get(&at).copied())?;
            sides.insert(at, side);
            Some(Name {
                line,
                at: begins(own, by, side, large),
            })
        });
        each.collect()
    }

    fn writes(&self, names: Vec<Name>, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let tall = px(self.size() * LINE);
        window.paint_layer(|window| {
            for own in names {
                let from = bounds.origin + point(px(own.at.0), px(own.at.1));
                let left = TextAlign::Left;
                let _ = own.line.paint(from, tall, left, None, window, cx);
            }
        });
    }

    /// Some of the dots with their lines, and from near on their names.
    fn paints(
        &self,
        is_own: impl Fn(usize) -> bool,
        places: &mut Places,
        bounds: Bounds<Pixels>,
        (window, cx): (&mut Window, &mut App),
    ) {
        let ink = self.colors.lines.opacity(LINES[0]);
        self.lines(|a, _| is_own(a), (1., ink), bounds, window);
        let own = (0..self.dots.len()).filter(|at| is_own(*at));
        self.dots(own, None, bounds, (window, cx));
        if self.view.z >= READ {
            let own = self.order.iter().copied().filter(|at| is_own(*at));
            let names = self.names(own, None, places, window);
            self.writes(names, bounds, window, cx);
        }
    }

    /// A veil on all there is, with the lines of the dot `near` over it.
    fn veils(&self, near: usize, bounds: Bounds<Pixels>, window: &mut Window) {
        // The box it is in has round corners.
        let (seen, corners) = clipped(bounds, Corners::default());
        let veil = fill(seen, self.colors.ground.opacity(VEIL));
        window.paint_quad(veil.corner_radii(corners));
        let ink = self.colors.lines.opacity(LINES[1]);
        self.lines(|a, b| a == near || b == near, (1.2, ink), bounds, window);
    }

    /// The dot `near` with those `beside` it. Their names stand clear of what is written over the web, of one another and
    /// of these dots, and lie over what is behind the veil.
    fn stands_out(
        &self,
        (near, beside, is_told): (usize, &[usize], bool),
        places: &mut Places,
        bounds: Bounds<Pixels>,
        (window, cx): (&mut Window, &mut App),
    ) {
        self.dots(beside.iter().copied(), Some(near), bounds, (window, cx));
        for (at, part) in beside.iter().filter_map(|at| Some((*at, self.part(*at)?))) {
            places.takes(part, Some(at));
        }
        let own = (!is_told).then_some(near);
        let others = beside.iter().copied().filter(|at| *at != near);
        let names = self.names(own.into_iter().chain(others), Some(near), places, window);
        self.writes(names, bounds, window, cx);
    }
}

impl Web {
    /// All of it but its projects' names, and what hears where the pointer goes: what lies beneath these names, and over
    /// them the dot the pointer is on with those joined to it, or one that is taken along would go under each on its way.
    /// `told` is where that dot is told of.
    pub(super) fn painted(
        &self,
        (sheet, rests): (&Sheet, &Rests),
        moves: Option<Places>,
        told: Option<Part>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ([Child; 2], Option<Child>) {
        let (near, is_held) = (self.near, self.held.is_some());
        let moving: Rc<[bool]> = self.moving().into();
        let (wide, high) = self.room();
        let own = (sheet.clone(), moving.clone(), self.written.clone());
        let (dots, over) = (rests.dots.clone(), rests.over.clone());
        let of = made_of((
            (self.stands, &*moving, sheet.opened, sheet.size().to_bits()),
            [wide, high, sheet.view.x, sheet.view.y, sheet.view.z].map(f32::to_bits),
            over.told(),
        ));
        let beneath = over.clone();
        let still = move |_: &mut Window, _: &mut App| {
            let (sheet, moving, written) = own.clone();
            let beneath = vec![dots.clone(), beneath.clone()];
            let paints = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
                let is_still = |at: usize| !moving[sheet.dots[at].group];
                let mut places = Places::over(beneath);
                sheet.paints(is_still, &mut places, bounds, (window, cx));
                written.replace(Rc::new(places));
            };
            let own = canvas(|_, _, _| {}, paints).w(px(wide)).h(px(high));
            own.into_any_element()
        };
        let still = kept_but_for(
            "usage/context/web/rests",
            "web/rests",
            px(wide),
            (of, &[]),
            still,
            window,
            cx,
        );
        // Where these stand out they have the pointer, as large as they are drawn, and nothing beneath them.
        let lit: Rc<RefCell<Rc<[Hitbox]>>> = Rc::new(RefCell::new(Rc::new([])));
        let has_pointer = lit.clone();
        let over = near.map(|near| {
            let (sheet, beside) = (sheet.clone(), self.beside(near));
            let parts: Vec<Part> = beside.iter().filter_map(|at| sheet.part(*at)).collect();
            let lies = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                let own = parts.iter().map(|[left, top, right, foot]| {
                    let from = bounds.origin + point(px(*left), px(*top));
                    let own = Bounds::new(from, area(px(right - left), px(foot - top)));
                    window.insert_hitbox(own, HitboxBehavior::BlockMouseExceptScroll)
                });
                lit.replace(own.collect());
            };
            let paints = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
                let mut places = Places::over(vec![over]);
                if let Some(told) = told {
                    places.takes(told, None);
                }
                let own = (near, beside.as_slice(), told.is_some());
                sheet.stands_out(own, &mut places, bounds, (window, cx));
            };
            let own = canvas(lies, paints).w(px(wide)).h(px(high));
            // In a box as theirs is, or it would lie beneath them: what has a place of its own is drawn after what has none.
            let own = Child::Any(own.into_any_element());
            Child::from(el("div").style("position:absolute;left:0;top:0").child(own))
        });
        let (sheet, web, written) = (sheet.clone(), cx.entity(), self.written.clone());
        let paints =
            move |bounds: Bounds<Pixels>, hitbox: Hitbox, window: &mut Window, cx: &mut App| {
                let cursor = match (is_held, near) {
                    (true, _) => CursorStyle::ClosedHand,
                    (_, Some(_)) => CursorStyle::PointingHand,
                    _ => CursorStyle::OpenHand,
                };
                let over = has_pointer.borrow().clone();
                match is_held {
                    true => window.set_window_cursor_style(cursor),
                    false => {
                        for own in over.iter().chain([&hitbox]) {
                            window.set_cursor_style(cursor, own);
                        }
                    }
                }
                super::hears(&web, &hitbox, over, window);
                if let Some(dots) = moves {
                    // What rests has written its names by now, in this frame or in the last that it was drawn in.
                    let written = written.borrow().clone();
                    let mut places = Places::over(vec![written, Rc::new(dots)]);
                    let is_moving = |at: usize| moving[sheet.dots[at].group];
                    sheet.paints(is_moving, &mut places, bounds, (window, cx));
                }
                if let Some(near) = near {
                    sheet.veils(near, bounds, window);
                }
            };
        let moves = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            paints,
        );
        let moves = moves.absolute().inset_0().into_any_element();
        ([still, Child::Any(moves)], over)
    }
}
