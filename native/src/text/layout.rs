//! Where each part of a text stands: its blocks one under another, as Chromium lays out what `.prose`
//! styles, down to the margins that fall together.
use super::{
    chosen::Joint,
    code,
    lines::{Glyph, Paragraph, Shaped},
    shaper::Shaper,
    style::{Ink, Set, Sheet, line, reach, room},
    table,
    tree::{Block, Card, Code, Inline, LineKind, List},
    unit::Unit,
};
use gpui_kit::{Font, SharedString};
use std::{collections::HashMap, rc::Rc, sync::Arc};

/// What was laid out, with its places from its own corner.
#[derive(Default)]
pub struct Laid {
    /// In the order they are drawn.
    pub items: Vec<Item>,
    pub height: Unit,
    /// How far to the right anything in it reaches.
    pub right: Unit,
}

pub struct Item {
    pub x: Unit,
    pub y: Unit,
    pub height: Unit,
    /// How its text follows the one before it where both are copied.
    pub joint: Joint,
    pub what: What,
}

pub enum What {
    Lines {
        lines: Rc<Paragraph>,
        ink: Ink,
        /// How deep it stands among a text's headings, if it is one.
        level: Option<u8>,
    },
    /// The mark of a list's item, and how large it is in the display's pixels.
    Mark(Mark, i32),
    /// Its number, which is drawn as text.
    Number {
        glyphs: Vec<Glyph>,
        size: f32,
    },
    Fill {
        width: Unit,
        color: Fill,
    },
    Code {
        code: Arc<Code>,
        lines: Rc<code::Lines>,
        width: Unit,
        scrolls: bool,
    },
    Card {
        card: Arc<Card>,
        width: Unit,
    },
    /// What is wider than its room, and scrolls sideways in it.
    Wide {
        laid: Rc<Laid>,
        width: Unit,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Disc,
    Circle,
    Square,
}

/// A color of the look that something is filled with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    /// A line across the text.
    Border,
    /// A quote's bar and a table's lines.
    Strong,
    /// Behind a table's head.
    Head,
}

/// How high a scrollbar is beneath what scrolls sideways.
const BAR: f32 = 10.;

/// How much room it takes: whole pixels of the display.
fn bar_room(sheet: &Sheet) -> Unit {
    Unit::whole((BAR * sheet.scale).round() as i32)
}

/// Text shaped before, by what holds it: another width breaks it anew and shapes nothing again.
#[derive(Default)]
pub struct Shapes {
    lines: HashMap<*const Inline, Rc<Shaped>>,
    code: HashMap<*const Code, Rc<code::Lines>>,
}

/// What went wrong with blocks of code, told beneath each.
pub type Notes = HashMap<*const Code, SharedString>;

/// Lays blocks out for one sheet.
pub struct Layout<'a> {
    pub sheet: &'a Rc<Sheet>,
    pub shaper: &'a dyn Shaper,
    pub notes: &'a Notes,
    pub shapes: &'a mut Shapes,
    pub items: Vec<Item>,
    /// How the next text follows the one before it.
    pub joint: Joint,
}

/// Where some blocks go: from `x`, one under another from `y`, in `width`.
#[derive(Clone, Copy)]
pub struct Place {
    pub x: Unit,
    pub y: Unit,
    pub width: Unit,
    /// How many lists stand around them.
    pub lists: usize,
}

/// What some blocks came to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Took {
    pub height: Unit,
    pub right: Unit,
    /// Where the letters of the first line stand.
    pub baseline: Option<Unit>,
}

/// The room a block keeps above or beneath it: its own margin, and that of what it begins or ends
/// with, which falls together with it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Margin {
    pub own: Unit,
    pub within: Unit,
}

impl Margin {
    pub fn whole(self) -> Unit {
        self.own.max(self.within)
    }
}

/// A block that takes no room, whose margins fall together.
fn is_empty(block: &Block) -> bool {
    match block {
        Block::Lines(_, text) => text.text.is_empty(),
        Block::List(list) => list.items.is_empty(),
        Block::Table(table) => table.rows.iter().all(Vec::is_empty),
        _ => false,
    }
}

/// The margins above and beneath a block that stands in text set as `set`.
pub fn margins(block: &Block, set: &Set, sheet: &Sheet) -> [Margin; 2] {
    let own = |above: f32, below: f32| {
        [above, below].map(|own| Margin {
            own: sheet.chat_px(own),
            within: Unit::ZERO,
        })
    };
    let sheet_own = |above: f32| {
        [above, above].map(|own| Margin {
            own: sheet.px(own),
            within: Unit::ZERO,
        })
    };
    if sheet.flat {
        // Those of a card's rows.
        return match block {
            Block::Lines(LineKind::Bare, _) => own(0., 0.),
            Block::Lines(LineKind::Paragraph, _) => own(0., 10.),
            Block::Lines(LineKind::Heading(_), _) => own(14., 10.),
            _ => own(10., 10.),
        };
    }
    match block {
        Block::Lines(LineKind::Bare, _) => own(0., 0.),
        Block::Lines(LineKind::Paragraph, _) => own(0., 12.),
        Block::Lines(LineKind::Heading(1..=4), _) => own(24., 10.),
        Block::Lines(kind @ LineKind::Heading(depth), _) => {
            let times = if *depth == 5 { 1.67 } else { 2.33 };
            sheet_own(sheet.set(*kind, *set).size * times)
        }
        Block::Rule => sheet_own(24.),
        Block::Quote(_) => sheet_own(16.),
        Block::Code(_) | Block::Card(_) | Block::Table(_) => sheet_own(14.),
        Block::List(list) => {
            let mut margins = own(10., 14.);
            let item = |blocks: Option<&Vec<Block>>, end: usize| {
                let blocks = blocks?;
                Some(item_margins(blocks, set, sheet)[end])
            };
            margins[0].within = item(list.items.first(), 0).unwrap_or_default();
            margins[1].within = item(list.items.last(), 1).unwrap_or_default();
            margins
        }
    }
}

/// The margins above the first and beneath the last of some blocks.
pub fn outer(blocks: &[Block], set: &Set, sheet: &Sheet) -> [Margin; 2] {
    let ends = |blocks: &mut dyn Iterator<Item = &Block>, end: usize| {
        let mut margin = Margin::default();
        for block in blocks {
            let own = margins(block, set, sheet);
            if !is_empty(block) {
                margin.own = margin.own.max(own[end].own);
                margin.within = margin.within.max(own[end].within);
                break;
            }
            margin.own = margin.own.max(own[0].whole()).max(own[1].whole());
        }
        margin
    };
    [
        ends(&mut blocks.iter(), 0),
        ends(&mut blocks.iter().rev(), 1),
    ]
}

fn item_margins(blocks: &[Block], set: &Set, sheet: &Sheet) -> [Unit; 2] {
    let own = if sheet.flat {
        sheet.px(4.)
    } else {
        sheet.chat_px(5.)
    };
    outer(blocks, set, sheet).map(|margin| margin.whole().max(own))
}

impl Layout<'_> {
    /// Text of a block, shaped as it is set.
    pub fn shaped(&mut self, text: &Arc<Inline>, set: &Set) -> Rc<Shaped> {
        let (sheet, shaper) = (self.sheet, self.shaper);
        let shaped = self.shapes.lines.entry(Arc::as_ptr(text));
        let shaped = shaped.or_insert_with(|| Rc::new(Shaped::new(text, set, sheet, shaper)));
        shaped.clone()
    }

    fn add(&mut self, x: Unit, y: Unit, height: Unit, what: What) {
        let is_text = matches!(what, What::Lines { .. } | What::Code { .. });
        let joint = match is_text {
            true => std::mem::take(&mut self.joint),
            false => Joint::default(),
        };
        self.items.push(Item {
            x,
            y,
            height,
            joint,
            what,
        });
    }

    pub fn fill(&mut self, [x, y]: [Unit; 2], [width, height]: [Unit; 2], color: Fill) {
        self.add(x, y, height, What::Fill { width, color });
    }

    /// Lays blocks out one under another. The margins above the first and beneath the last are
    /// left to what holds them.
    pub fn blocks(&mut self, blocks: &[Block], set: &Set, place: Place) -> Took {
        let mut took = Took::default();
        let mut margin = None;
        for block in blocks {
            let [above, below] = margins(block, set, self.sheet).map(Margin::whole);
            if is_empty(block) {
                margin = margin.map(|margin: Unit| margin.max(above).max(below));
                continue;
            }
            took.height += margin.map_or(Unit::ZERO, |margin| margin.max(above));
            let y = place.y + took.height;
            let own = self.block(block, set, Place { y, ..place });
            took.height += own.height;
            took.right = took.right.max(own.right);
            took.baseline = took.baseline.or(own.baseline);
            margin = Some(below);
        }
        took
    }

    pub fn block(&mut self, block: &Block, set: &Set, place: Place) -> Took {
        let Place { x, y, width, .. } = place;
        let sheet = self.sheet;
        match block {
            Block::Lines(kind, text) => {
                let set = sheet.set(*kind, *set);
                let lines = Rc::new(self.shaped(text, &set).broken(width));
                let (height, right) = (lines.height, x + lines.width);
                let baseline = lines.lines.first().map(|line| y + line.baseline);
                self.joint.is_paragraph = *kind == LineKind::Paragraph;
                self.add(
                    x,
                    y,
                    height,
                    What::Lines {
                        lines,
                        ink: set.ink,
                        level: match kind {
                            LineKind::Heading(level) => Some(*level),
                            _ => None,
                        },
                    },
                );
                Took {
                    height,
                    right,
                    baseline,
                }
            }
            Block::Rule => {
                let height = sheet.border(1.);
                self.fill([x, y], [width, height], Fill::Border);
                Took {
                    height,
                    ..Took::default()
                }
            }
            Block::Quote(blocks) => {
                let bar = sheet.border(3.);
                let (beside, above) = (bar + sheet.px(16.), sheet.px(2.));
                let set = Set {
                    ink: Ink::Quiet,
                    ..*set
                };
                let [before, after] = outer(blocks, &set, sheet).map(Margin::whole);
                let within = Place {
                    x: x + beside,
                    y: y + above + before,
                    width: (width - beside).max(Unit::ZERO),
                    ..place
                };
                let own = self.blocks(blocks, &set, within);
                let height = above + before + own.height + after + above;
                self.fill([x, y], [bar, height], Fill::Strong);
                Took { height, ..own }
            }
            Block::List(list) => self.list(list, set, place),
            Block::Code(code) => self.code(code, place),
            Block::Card(card) => {
                let height = sheet.px(32.);
                let what = What::Card {
                    card: card.clone(),
                    width,
                };
                self.add(x, y, height, what);
                Took {
                    height,
                    right: x,
                    baseline: Some(y + height / 2),
                }
            }
            Block::Table(table) => self.table(table, set, place),
        }
    }

    fn list(&mut self, list: &List, set: &Set, place: Place) -> Took {
        let sheet = self.sheet;
        let (indent, beside) = match (sheet.flat, list.ordered) {
            (false, _) => (sheet.chat_px(22.), sheet.px(4.)),
            (true, false) => (sheet.px(17.), Unit::ZERO),
            // Its numbers stand in a column of their own.
            (true, true) => {
                let last = list.start + list.items.len().saturating_sub(1) as i64;
                (self.number(last, set).1, sheet.px(9.))
            }
        };
        let x = place.x + indent;
        let mut took = Took::default();
        let mut margin = Unit::ZERO;
        for (number, item) in list.items.iter().enumerate() {
            let [above, below] = item_margins(item, set, sheet);
            if number > 0 {
                took.height += margin.max(above);
            }
            margin = below;
            let number = list.ordered.then(|| list.start + number as i64);
            self.name(number, place.lists);
            let y = place.y + took.height;
            let within = Place {
                x: x + beside,
                y,
                width: (place.width - (x - place.x) - beside).max(Unit::ZERO),
                lists: place.lists + 1,
            };
            let mut own = self.blocks(item, set, within);
            if own.height == Unit::ZERO {
                // An empty one is as high as the line its mark stands in.
                let size = set.size * sheet.scale;
                let line = line(set.leading, size);
                let (above, _) = room(line, reach(&sheet.chat, size));
                own.height = line;
                own.baseline = Some(y + above);
                self.joint.mark = SharedString::default();
            }
            if let Some(baseline) = own.baseline {
                self.mark(number, place.lists, set, x, baseline);
            }
            took.height += own.height;
            took.right = took.right.max(own.right);
            took.baseline = took.baseline.or(own.baseline);
        }
        took
    }

    /// What an item's mark is where its text is copied, further in by how many lists it stands in.
    fn name(&mut self, number: Option<i64>, lists: usize) {
        let mark = match number {
            Some(number) => format!("{number}. "),
            None => "- ".to_owned(),
        };
        let before = match self.joint.mark.is_empty() {
            true => "  ".repeat(lists),
            false => self.joint.mark.to_string(),
        };
        self.joint.mark = (before + &mark).into();
    }

    /// The mark of an item whose box begins at `x`: its number, or the shape for how deep it stands.
    fn mark(&mut self, number: Option<i64>, lists: usize, set: &Set, x: Unit, baseline: Unit) {
        let sheet = self.sheet;
        let (above, below) = reach(&sheet.chat, set.size * sheet.scale);
        let y = baseline - Unit::whole(above);
        if let Some(number) = number {
            let (what, width) = self.number(number, set);
            return self.add(x - width, y, Unit::whole(above + below), what);
        }
        let mark = match lists {
            0 => Mark::Disc,
            1 => Mark::Circle,
            _ => Mark::Square,
        };
        // As Chromium has them, in whole pixels of the display.
        let offset = above * 2 / 3;
        let side = (offset + 1) / 2;
        let x = x - Unit::whole(offset + 7);
        let y = y + Unit::whole(3 * (above - offset) / 2);
        self.add(x, y, Unit::whole(side), What::Mark(mark, side));
    }

    /// The number of an item, and how wide it is.
    fn number(&self, number: i64, set: &Set) -> (What, Unit) {
        let sheet = self.sheet;
        let mut font: Font = sheet.font(set, set.weight, false, false);
        // Numbers are as wide as one another.
        font.features = sheet.chat.with(&[("tnum", 1)]);
        let text = match sheet.flat {
            true => number.to_string(),
            false => format!("{number}. "),
        };
        let line = self.shaper.shape(&text, set.size, &[(text.len(), font)]);
        let glyphs = line.runs.iter().flat_map(|run| {
            run.glyphs.iter().map(|glyph| Glyph {
                id: glyph.id,
                font: run.font_id,
                is_emoji: glyph.is_emoji,
                at: glyph.index,
                x: glyph.position.x.as_f32() * sheet.scale,
                y: glyph.position.y.as_f32() * sheet.scale,
            })
        });
        let what = What::Number {
            glyphs: glyphs.collect(),
            size: set.size,
        };
        (what, Unit::holding(line.width.as_f32() * sheet.scale))
    }

    fn code(&mut self, code: &Arc<Code>, place: Place) -> Took {
        let Place { x, y, width, .. } = place;
        let sheet = self.sheet;
        let shaper = self.shaper;
        let lines = self.shapes.code.entry(Arc::as_ptr(code));
        let lines = lines
            .or_insert_with(|| Rc::new(code::Lines::new(code.text.clone(), sheet, shaper)))
            .clone();
        let wide = lines.width;
        let frame = code::Frame::new(sheet);
        let scrolls = frame.beside + wide > width - frame.border * 2;
        let bar = if scrolls { bar_room(sheet) } else { Unit::ZERO };
        let height = frame.top() * 2 + frame.line * lines.count() as i32 + bar;
        let what = What::Code {
            code: code.clone(),
            lines,
            width,
            scrolls,
        };
        self.add(x, y, height, what);
        let height = height
            + self.note(
                code,
                Place {
                    y: y + height,
                    ..place
                },
            );
        Took {
            height,
            right: x + frame.border * 2 + frame.beside * 2 + wide,
            baseline: Some(y + frame.top() + frame.baseline),
        }
    }

    /// What went wrong with some code, beneath it, and how much room that takes.
    fn note(&mut self, code: &Arc<Code>, place: Place) -> Unit {
        let Some(note) = self.notes.get(&Arc::as_ptr(code)) else {
            return Unit::ZERO;
        };
        let sheet = self.sheet;
        let set = Set {
            size: sheet.note.0,
            leading: sheet.note.1,
            ink: Ink::Danger,
            ..sheet.plain()
        };
        let (above, beside) = (sheet.px(6.), sheet.px(2.));
        let text = Arc::new(Inline::plain(note.clone()));
        let shaped = Rc::new(Shaped::new(&text, &set, sheet, self.shaper));
        let lines = Rc::new(shaped.broken((place.width - beside * 2).max(Unit::ZERO)));
        let height = lines.height;
        let what = What::Lines {
            lines,
            ink: set.ink,
            level: None,
        };
        self.add(place.x + beside, place.y + above, height, what);
        above + height
    }

    fn table(&mut self, table: &super::tree::Table, set: &Set, place: Place) -> Took {
        let set = Set {
            size: 13. * self.sheet.chat_scale,
            ..*set
        };
        let grid = table::Grid::new(table, &set, place.width, self);
        if grid.width() <= place.width {
            return self.grid(table, &grid, &set, place);
        }
        let mut within = Layout {
            sheet: self.sheet,
            shaper: self.shaper,
            notes: self.notes,
            shapes: &mut *self.shapes,
            items: Vec::new(),
            joint: std::mem::take(&mut self.joint),
        };
        let corner = Place {
            x: Unit::ZERO,
            y: Unit::ZERO,
            ..place
        };
        let own = within.grid(table, &grid, &set, corner);
        let laid = Laid {
            items: within.items,
            height: own.height,
            right: grid.width(),
        };
        let height = own.height + bar_room(self.sheet);
        let what = What::Wide {
            laid: Rc::new(laid),
            width: place.width,
        };
        self.add(place.x, place.y, height, what);
        Took {
            height,
            right: place.x + own.right,
            baseline: own.baseline.map(|baseline| place.y + baseline),
        }
    }
}

/// Lays one block of a text out from its own corner, in `width`.
pub fn lay(
    block: &Block,
    set: &Set,
    width: Unit,
    sheet: &Rc<Sheet>,
    shapes: &mut Shapes,
    shaper: &dyn Shaper,
    notes: &Notes,
) -> Laid {
    let mut layout = Layout {
        sheet,
        shaper,
        notes,
        shapes,
        items: Vec::new(),
        joint: Joint::default(),
    };
    let place = Place {
        x: Unit::ZERO,
        y: Unit::ZERO,
        width,
        lists: 0,
    };
    let took = layout.blocks(std::slice::from_ref(block), set, place);
    Laid {
        items: layout.items,
        height: took.height,
        right: took.right,
    }
}
