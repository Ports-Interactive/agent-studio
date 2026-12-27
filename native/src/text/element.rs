//! Draws the blocks of a text, only those in sight: their lines by itself, and what a user does
//! something with, links, blocks of code and artifacts, as elements over them.
use super::{
    choosing,
    chosen::{self, Place, Stretch, Told as Text},
    code_block::CodeBlock,
    document::Part,
    found::{Marked, Marks},
    layout::{Item, Laid, Notes, What},
    lines::Paragraph,
    link::LinkSpot,
    page::Page,
    paint::{Behind, Painter, sight},
    runs::{FlowRuns, Shifts, copied},
    style::Sheet,
    tree::{Card, Code},
    unit::Unit,
};
use crate::{
    look::{HasLook, Tokens},
    panels,
    text::artifacts::Artifact,
    ui::{Measures, scroll_box},
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, CursorStyle, Element, ElementId, Entity,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, InteractiveElement,
    IntoElement, LayoutId, ParentElement, Pixels, Point, Role, SharedString, Size,
    StatefulInteractiveElement, Style, Styled, Window, div, point, px, size,
};
use std::{cell::RefCell, ops::Range, panic::Location, rc::Rc};

/// How a text is drawn, wherever it stands.
#[derive(Clone)]
pub struct Manner {
    pub sheet: Rc<Sheet>,
    /// The color of its plain text.
    pub plain: Hsla,
    /// Nothing in it answers the pointer or the keyboard.
    pub inert: bool,
    /// Who is told that a link could not be opened.
    pub fails: Option<Fails>,
    /// Who follows a link that names something within the app.
    pub leads: Option<Leads>,
    pub notes: Told,
}

pub type Fails = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
pub type Leads = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// What went wrong with blocks of code, told beneath each until its next attempt.
#[derive(Clone)]
pub struct Told(pub Entity<Notes>);

impl Told {
    pub fn tell(&self, of: *const Code, note: Option<SharedString>, cx: &mut App) {
        if note.is_none() && self.0.read(cx).is_empty() {
            return;
        }
        self.0.update(cx, |notes, cx| {
            match note {
                Some(note) => notes.insert(of, note),
                None => notes.remove(&of),
            };
            cx.notify();
        });
    }
}

/// What an element shows.
#[derive(Clone)]
pub enum Shows {
    Blocks(Rc<[Rc<Part>]>),
    /// An item wider than its room, within what scrolls it, and which of whose text that is.
    Wide(Rc<Laid>, Option<Within>),
}

/// An item of a text, for an element that draws what stands in it.
#[derive(Clone)]
pub struct Within {
    pub text: Rc<Text>,
    pub place: (u32, u32),
    /// Where it is scrolled to, which places in it are found by.
    pub shifts: Shifts,
}

pub struct Flow {
    pub id: ElementId,
    pub shows: Shows,
    pub manner: Rc<Manner>,
}

/// A page, and the width it was laid out for.
type Fitted = (Unit, Rc<Page>);

/// The pages laid out for the widths last asked of an element.
#[derive(Clone)]
pub struct Pages {
    shows: Shows,
    sheet: Rc<Sheet>,
    notes: Rc<Notes>,
    pages: Rc<RefCell<Vec<Fitted>>>,
}

/// How many widths an element stays laid out for: its own, and those its size is found by.
const WIDTHS: usize = 3;

impl Pages {
    /// Those kept from the frame before, as long as they show the same.
    fn new(flow: &Flow, kept: Option<Self>, cx: &App) -> Self {
        let notes = flow.manner.notes.0.read(cx);
        if let Some(kept) = kept {
            let is_same = match (&kept.shows, &flow.shows) {
                (Shows::Blocks(own), Shows::Blocks(other)) => Rc::ptr_eq(own, other),
                (Shows::Wide(own, _), Shows::Wide(other, _)) => Rc::ptr_eq(own, other),
                _ => false,
            };
            if is_same && *kept.notes == *notes && kept.sheet == flow.manner.sheet {
                return kept;
            }
        }
        Self {
            shows: flow.shows.clone(),
            sheet: flow.manner.sheet.clone(),
            notes: Rc::new(notes.clone()),
            pages: Rc::default(),
        }
    }

    fn page(&self, width: Unit, window: &Window) -> Rc<Page> {
        let mut pages = self.pages.borrow_mut();
        if let Some((_, page)) = pages.iter().find(|(own, _)| *own == width) {
            return page.clone();
        }
        let shaper = window.text_system();
        let page = Rc::new(match &self.shows {
            Shows::Blocks(parts) => Page::new(parts, &self.sheet, width, &**shaper, &self.notes),
            Shows::Wide(laid, _) => Page::of(laid),
        });
        pages.truncate(WIDTHS - 1);
        pages.insert(0, (width, page.clone()));
        page
    }
}

/// `length` in the window's pixels.
pub fn length(length: Unit, scale: f32) -> Pixels {
    px(length.pixels() / scale)
}

/// A frame's page, where its corner is on the display, and what lies over it.
pub struct Drawn {
    page: Rc<Page>,
    corner: Point<f32>,
    over: Vec<AnyElement>,
    /// Its text where it can be chosen, the place of all of it, and that of each line in sight.
    text: Option<(Rc<Text>, Hitbox, Vec<Hitbox>)>,
}

impl Element for Flow {
    type RequestLayoutState = Pages;
    type PrepaintState = Drawn;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Pages) {
        let id = id.expect("the element has an id");
        let pages = window.with_element_state(id, |kept: Option<Pages>, _| {
            let pages = Pages::new(self, kept, cx);
            (pages.clone(), pages)
        });
        let measured = pages.clone();
        let scale = self.manner.sheet.scale;
        let measure = move |known: Size<Option<Pixels>>,
                            room: Size<AvailableSpace>,
                            window: &mut Window,
                            _: &mut App| {
            if let Shows::Wide(laid, _) = &measured.shows {
                return size(length(laid.right, scale), length(laid.height, scale));
            }
            let width = match (known.width, room.width) {
                (Some(width), _) => Unit::new(width.as_f32() * scale),
                // No wider than its longest line, where what holds it does not stretch it.
                (None, AvailableSpace::Definite(width)) => {
                    let room = Unit::new(width.as_f32() * scale);
                    measured.page(Unit::MOST, window).right.min(room)
                }
                // Its text can be broken anywhere, so there is nothing it needs.
                (None, AvailableSpace::MinContent) => return size(px(0.), px(0.)),
                (None, AvailableSpace::MaxContent) => measured.page(Unit::MOST, window).right,
            };
            let page = measured.page(width, window);
            size(length(width, scale), length(page.height, scale))
        };
        let layout = window.request_measured_layout(Style::default(), measure);
        (layout, pages)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        pages: &mut Pages,
        window: &mut Window,
        cx: &mut App,
    ) -> Drawn {
        let scale = self.manner.sheet.scale;
        let page = pages.page(Unit::new(bounds.size.width.as_f32() * scale), window);
        let corner = bounds.origin.map(|place| place.as_f32() * scale);
        let within = self.told(id, &page, corner, window, cx);
        let text = within.as_ref().map(|within| {
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            (within.text.clone(), hitbox)
        });
        let chosen = text.as_ref();
        let chosen = chosen.and_then(|(text, _)| chosen::chosen(text, window, cx));
        let mut lines = Vec::new();
        let mut over = Vec::new();
        for (spot, item) in in_sight(&page, corner, sight(window, scale)) {
            if text.is_some()
                && let What::Lines { lines: own, .. } = &item.what
            {
                lines.extend(line_boxes(own, spot.corner, scale, window));
            }
            if window.is_a11y_active() && !self.manner.inert {
                over.extend(self.spoken(item, spot, window, cx));
            }
            let parts = (within.as_ref(), chosen.as_ref());
            self.over(item, spot, parts, &mut over, window, cx);
        }
        self.measure(&page, bounds, cx);
        Drawn {
            page,
            corner,
            over,
            text: text.map(|(text, hitbox)| (text, hitbox, lines)),
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Pages,
        drawn: &mut Drawn,
        window: &mut Window,
        cx: &mut App,
    ) {
        let look = cx.look();
        let painter = Painter {
            look: &look,
            plain: self.manner.plain,
            sight: sight(window, look.scale),
        };
        let text = drawn.text.as_ref().map(|(text, ..)| text.clone());
        let marks = text.as_deref().and_then(Marks::of);
        let chosen = text.and_then(|text| Some((chosen::chosen(&text, window, cx)?, text)));
        if let Some((text, hitbox, lines)) = &drawn.text {
            for line in lines {
                window.set_cursor_style(CursorStyle::IBeam, line);
            }
            choosing::listen(text, hitbox, window);
        }
        window.paint_layer(|window| {
            let shown = in_sight(&drawn.page, drawn.corner, painter.sight.clone());
            for (spot, item) in shown {
                let chosen = chosen.as_ref();
                let chosen =
                    chosen.and_then(|(chosen, text)| self.chosen(item, spot, chosen, text));
                let marked = marks.as_ref().map(|marks| self.marked(item, spot, marks));
                let behind = Behind {
                    chosen: chosen.as_ref(),
                    marked: marked.as_deref().unwrap_or_default(),
                };
                paint(&painter, item, spot.corner, behind, window, cx);
            }
        });
        for element in &mut drawn.over {
            element.paint(window, cx);
        }
    }
}

/// An item, by where it stands: on the display, and among the blocks and their items.
#[derive(Clone, Copy)]
struct Spot {
    corner: Point<f32>,
    block: usize,
    number: usize,
}

/// The items of a page with anything in `sight`.
fn in_sight(
    page: &Page,
    corner: Point<f32>,
    sight: Range<f32>,
) -> impl Iterator<Item = (Spot, &Item)> {
    let from = Unit::new(sight.start - corner.y);
    let shown = page.between(from, Unit::new(sight.end - corner.y));
    let items = shown.flat_map(move |block| {
        let (top, laid) = &page.blocks[block];
        laid.items.iter().enumerate().map(move |(number, item)| {
            let across = corner.x + item.x.pixels();
            let down = corner.y + (*top + item.y).pixels();
            let spot = Spot {
                corner: point(across, down),
                block,
                number,
            };
            (spot, item)
        })
    });
    items.filter(move |(spot, item)| {
        spot.corner.y < sight.end && spot.corner.y + item.height.pixels() > sight.start
    })
}

/// The places of the lines in sight, where the pointer stands in text.
fn line_boxes(
    lines: &Paragraph,
    corner: Point<f32>,
    scale: f32,
    window: &mut Window,
) -> Vec<Hitbox> {
    let sight = sight(window, scale);
    let from = Unit::new(sight.start - corner.y);
    let shown = lines.lines_between(from, Unit::new(sight.end - corner.y));
    let boxes = lines.lines[shown].iter().map(|line| {
        let top = corner.y + line.top.pixels();
        let bounds = Bounds::new(
            point(px(corner.x / scale), px(top / scale)),
            size(length(line.width, scale), length(line.height, scale)),
        );
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    });
    boxes.collect()
}

fn paint(
    painter: &Painter,
    item: &Item,
    corner: Point<f32>,
    behind: Behind,
    window: &mut Window,
    cx: &mut App,
) {
    match &item.what {
        What::Lines { lines, ink, .. } => painter.lines(lines, *ink, corner, behind, window, cx),
        What::Mark(mark, side) => painter.mark(*mark, *side, corner, window),
        What::Number { glyphs, size } => {
            let look: &Tokens = painter.look;
            let baseline = corner.y + (size * look.scale * look.chat.ascent).round();
            let stands = point(corner.x, baseline);
            painter.glyphs(
                glyphs,
                stands,
                *size,
                look.text_faint,
                Behind::default(),
                window,
            );
        }
        What::Fill { width, color } => {
            painter.fill(painter.whole(corner, *width, item.height), *color, window);
        }
        // Elements of their own, over the text.
        What::Code { .. } | What::Card { .. } | What::Wide { .. } => {}
    }
}

impl Flow {
    /// Tells the text it draws, so that it can be chosen, or answers whose it draws a part of.
    fn told(
        &self,
        id: Option<&GlobalElementId>,
        page: &Rc<Page>,
        corner: Point<f32>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Within> {
        if let Shows::Wide(_, within) = &self.shows {
            if let Some(within) = within {
                within.shifts.put(within.place, corner);
            }
            return within.clone();
        }
        let id = id.filter(|_| !self.manner.inert)?;
        let shifts = window.with_element_state(id, |kept: Option<Shifts>, _| {
            let shifts = kept.unwrap_or_default();
            (shifts.clone(), shifts)
        });
        let runs = FlowRuns {
            page: page.clone(),
            sheet: self.manner.sheet.clone(),
            corner,
            shifts: shifts.clone(),
        };
        let scale = self.manner.sheet.scale;
        Some(Within {
            text: chosen::tell(id, Rc::new(runs), corner, scale, window, cx),
            place: (0, 0),
            shifts,
        })
    }

    /// What of an item is chosen.
    fn chosen(
        &self,
        item: &Item,
        spot: Spot,
        chosen: &Stretch,
        text: &Text,
    ) -> Option<Range<usize>> {
        let What::Lines { lines, .. } = &item.what else {
            return None;
        };
        chosen.within(text, self.place(spot), lines.shaped.text.text.len())
    }

    /// What of an item is marked.
    fn marked(&self, item: &Item, spot: Spot, marks: &Marks) -> Vec<Marked> {
        let What::Lines { lines, .. } = &item.what else {
            return Vec::new();
        };
        marks.within(self.place(spot), &lines.shaped.text.text, 0)
    }

    /// Where the run an item is stands among those of the text.
    fn place(&self, spot: Spot) -> Place {
        let (block, number) = (spot.block as u32, spot.number as u32);
        match &self.shows {
            Shows::Wide(_, Some(within)) => (within.place.0, within.place.1, number),
            _ => (block, number, 0),
        }
    }

    /// Notes where each block is, for native/pictures.
    fn measure(&self, page: &Page, bounds: Bounds<Pixels>, cx: &mut App) {
        if !cx.has_global::<Measures>() || matches!(self.shows, Shows::Wide(..)) {
            return;
        }
        let scale = self.manner.sheet.scale;
        for (number, (top, laid)) in page.blocks.iter().enumerate() {
            let bounds = Bounds::new(
                bounds.origin + point(px(0.), length(*top, scale)),
                size(bounds.size.width, length(laid.height, scale)),
            );
            let name = format!("{}/{number}", self.id);
            cx.global_mut::<Measures>().0.insert(name.into(), bounds);
        }
    }

    /// What assistive technology reads of an item, which is drawn as letters alone: its text, with
    /// the mark of the list it stands in.
    fn spoken(
        &self,
        item: &Item,
        spot: Spot,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let (text, width, level) = match &item.what {
            What::Lines { lines, level, .. } => {
                let text = copied(lines, 0..lines.shaped.text.text.len());
                (text, lines.width, *level)
            }
            What::Code { code, width, .. } => (code.text.to_string(), *width, None),
            _ => return None,
        };
        let text = format!("{}{text}", item.joint.mark);
        let number = (spot.block as u64) << 32 | spot.number as u64;
        let own = div().id(("spoken", number)).size_full();
        let own = match level {
            Some(level) => own
                .role(Role::Heading)
                .aria_level(level.into())
                .aria_label(text),
            None => own.role(Role::Label).aria_value(text),
        };
        let scale = self.manner.sheet.scale;
        let place = spot.corner.map(|place| px(place / scale));
        let room = size(length(width, scale), length(item.height, scale));
        let mut own = own.into_any_element();
        own.prepaint_as_root(place, room.map(AvailableSpace::Definite), window, cx);
        Some(own)
    }

    /// Adds the elements a user does something with in an item, given whose text it is and what of
    /// that is chosen.
    fn over(
        &self,
        item: &Item,
        spot: Spot,
        (within, chosen): (Option<&Within>, Option<&Stretch>),
        over: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let sheet = &self.manner.sheet;
        let scale = sheet.scale;
        let place = (spot.block as u32, spot.number as u32);
        let own = within.map(|within| Within {
            place,
            ..within.clone()
        });
        let id = |name: &'static str| {
            let number = u64::from(place.0) << 32 | u64::from(place.1);
            ElementId::from((name, number))
        };
        let (element, width) = match &item.what {
            What::Lines { lines, .. } if !self.manner.inert => {
                let id = id("text");
                for spot in LinkSpot::all(lines, spot.corner, sheet, &sight(window, scale)) {
                    spot.show(&id, lines, &self.manner, over, window, cx);
                }
                return;
            }
            What::Code {
                code,
                lines,
                width,
                scrolls,
            } => {
                let chosen = own.as_ref().zip(chosen).and_then(|(own, chosen)| {
                    chosen.within(&own.text, (place.0, place.1, 0), code.text.len())
                });
                let block = CodeBlock {
                    id: id("code"),
                    code: code.clone(),
                    lines: lines.clone(),
                    width: *width,
                    scrolls: *scrolls,
                    manner: self.manner.clone(),
                    within: own,
                    chosen,
                };
                (block.into_any_element(), *width)
            }
            What::Card { card, width } => (self.card(card, id("card"), cx), *width),
            What::Wide { laid, width } => {
                let wide = Flow {
                    id: "wide".into(),
                    shows: Shows::Wide(laid.clone(), own),
                    manner: self.manner.clone(),
                };
                let scrolls = scroll_box(id("scroll"))
                    .sideways()
                    .overflowing(true)
                    .size_full()
                    .child(div().flex_none().child(wide));
                (scrolls.into_any_element(), *width)
            }
            _ => return,
        };
        // An element's own place is on a whole pixel, and what is over of it goes within.
        let (left, top) = (spot.corner.x.floor(), spot.corner.y.floor());
        let rest = |at: f32, whole: f32| px((at - whole) / scale);
        let mut element = div()
            .pl(rest(spot.corner.x, left))
            .pt(rest(spot.corner.y, top))
            .child(
                div()
                    .w(length(width, scale))
                    .h(length(item.height, scale))
                    .child(element),
            )
            .into_any_element();
        let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        element.prepaint_as_root(point(px(left / scale), px(top / scale)), room, window, cx);
        over.push(element);
    }

    fn card(&self, card: &Card, id: ElementId, cx: &App) -> AnyElement {
        if card.writing {
            return panels::writing_card(&card.title, &card.source, cx);
        }
        panels::artifact_card(id, &Artifact::of_card(card), cx)
    }
}
