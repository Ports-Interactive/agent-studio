//! The runs of a laid-out text as they are chosen and copied: its paragraphs, cells and code, in the
//! order they are read.
use super::{
    chosen::{Joint, Place, Runs},
    code::Frame,
    layout::{Item, What},
    lines::{Line, Paragraph},
    page::Page,
    style::Sheet,
    tree::{OBJECT, Object},
    unit::Unit,
};
use gpui_kit::{Bounds, Point, SharedString, Size, Window, point};
use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

/// Where on the display the corner of each item is that scrolls, by where the item stands in its text.
type Corners = HashMap<(u32, u32), Point<f32>>;

/// Where what scrolls sideways in a text was drawn.
#[derive(Clone, Default)]
pub struct Shifts(Rc<RefCell<Corners>>);

impl Shifts {
    /// Notes where the corner of what scrolls is on the display now.
    pub fn put(&self, place: (u32, u32), corner: Point<f32>) {
        self.0.borrow_mut().insert(place, corner);
    }

    fn of(&self, place: Place) -> Option<Point<f32>> {
        self.0.borrow().get(&(place.0, place.1)).copied()
    }
}

pub struct FlowRuns {
    pub page: Rc<Page>,
    pub sheet: Rc<Sheet>,
    /// Where the text's corner is on the display.
    pub corner: Point<f32>,
    pub shifts: Shifts,
}

/// A run with where its text begins, from the corner of the element, and how large it is.
struct Lies<'a> {
    item: &'a Item,
    corner: Point<f32>,
    size: Point<f32>,
}

impl FlowRuns {
    fn item(&self, (block, item, _): Place) -> (Unit, &Item) {
        let (top, laid) = &self.page.blocks[block as usize];
        (*top, &laid.items[item as usize])
    }

    fn lies(&self, run: usize) -> Lies<'_> {
        let place = self.page.runs[run];
        let (top, item) = self.item(place);
        let corner = point(item.x.pixels(), (top + item.y).pixels());
        // Where what scrolls sideways is, once it was drawn.
        let shift = self.shifts.of(place).map(|own| own.x - self.corner.x);
        match &item.what {
            What::Wide { laid, .. } => {
                let within = &laid.items[place.2 as usize];
                let left = shift.unwrap_or(corner.x) + within.x.pixels();
                Lies {
                    item: within,
                    corner: point(left, corner.y + within.y.pixels()),
                    size: size(within),
                }
            }
            What::Code { .. } => {
                let frame = Frame::new(&self.sheet);
                let left = corner.x + frame.border.pixels();
                Lies {
                    item,
                    corner: point(
                        shift.unwrap_or(left) + frame.beside.pixels(),
                        corner.y + frame.top().pixels(),
                    ),
                    size: size(item),
                }
            }
            _ => Lies {
                item,
                corner,
                size: size(item),
            },
        }
    }
}

fn size(item: &Item) -> Point<f32> {
    let width = match &item.what {
        What::Lines { lines, .. } => lines.width,
        What::Code { width, .. } => *width,
        _ => Unit::ZERO,
    };
    point(width.pixels(), item.height.pixels())
}

fn past(at: f32, from: f32, length: f32) -> f32 {
    (from - at).max(at - from - length).max(0.)
}

impl Runs for FlowRuns {
    fn count(&self) -> usize {
        self.page.runs.len()
    }

    fn text(&self, run: usize) -> SharedString {
        match &self.lies(run).item.what {
            What::Lines { lines, .. } => lines.shaped.text.text.clone(),
            What::Code { code, .. } => code.text.clone(),
            _ => SharedString::default(),
        }
    }

    fn place(&self, run: usize) -> Place {
        self.page.runs[run]
    }

    fn joint(&self, run: usize) -> Joint {
        self.lies(run).item.joint.clone()
    }

    fn nearest(&self, at: Point<f32>) -> Option<(usize, (f32, f32))> {
        // Blocks stand one under another, so the nearest run is in one the place is in, or in the
        // ones before and after it.
        let down = Unit::new(at.y);
        let blocks = self.page.between(down, down + Unit::whole(1));
        let within = blocks.start.saturating_sub(1) as u32..=blocks.end as u32;
        let first = self
            .page
            .runs
            .partition_point(|run| run.0 < *within.start());
        let last = self.page.runs.partition_point(|run| run.0 <= *within.end());
        let mut nearest: Option<(usize, (f32, f32))> = None;
        for run in first..last {
            let own = self.lies(run);
            let off = (
                past(at.y, own.corner.y, own.size.y),
                past(at.x, own.corner.x, own.size.x),
            );
            if nearest.is_none_or(|(_, least)| off < least) {
                nearest = Some((run, off));
            }
        }
        nearest
    }

    fn index_at(&self, run: usize, at: Point<f32>, window: &Window) -> usize {
        let own = self.lies(run);
        let (x, y) = (at.x - own.corner.x, at.y - own.corner.y);
        match &own.item.what {
            What::Lines { lines, .. } => {
                let down = Unit::new(y);
                let line = lines
                    .lines
                    .partition_point(|line| line.top + line.height <= down);
                let line = line.min(lines.lines.len().saturating_sub(1));
                let line = lines.lines.get(line);
                line.map_or(0, |line| lines.index_at(line, x))
            }
            What::Code { lines, .. } => {
                let high = Frame::new(&self.sheet).line.pixels();
                let line = (y / high).floor().max(0.) as usize;
                let line = line.min(lines.count() - 1);
                lines.index_at(line, x, &**window.text_system())
            }
            _ => 0,
        }
    }

    fn bounds(&self, run: usize, within: Range<usize>, window: &Window) -> Bounds<f32> {
        let own = self.lies(run);
        let (across, top, high) = match &own.item.what {
            What::Lines { lines, .. } => {
                let ended = |line: &Line| line.text.end <= within.start;
                let line = lines.lines.partition_point(ended);
                let last = lines.lines.len().saturating_sub(1);
                let Some(line) = lines.lines.get(line.min(last)) else {
                    return Bounds::new(own.corner, Size::default());
                };
                let across = lines.across(line, &within);
                (across, line.top.pixels(), line.height.pixels())
            }
            What::Code { lines, .. } => {
                let high = Frame::new(&self.sheet).line.pixels();
                let line = lines.line_of(within.start);
                let shaper = window.text_system();
                let end = within.end.min(lines.range(line).end);
                let place = |at: usize| lines.x_of(line, at, &**shaper);
                (place(within.start)..place(end), high * line as f32, high)
            }
            _ => (0.0..0.0, 0., 0.),
        };
        let corner = own.corner + point(across.start, top);
        let size = Size::new(across.end - across.start, high);
        Bounds::new(corner, size)
    }

    fn copied(&self, run: usize, within: Range<usize>) -> String {
        match &self.lies(run).item.what {
            What::Lines { lines, .. } => copied(lines, within),
            What::Code { code, .. } => code.text[within].to_owned(),
            _ => String::new(),
        }
    }
}

/// Some of a paragraph as it is copied: what is no text leaves nothing, but for a task's box.
pub fn copied(lines: &Paragraph, within: Range<usize>) -> String {
    let text = &lines.shaped.text.text;
    let object = |at: usize| {
        let part = lines.shaped.parts.iter().find(|part| part.text.start == at);
        part.and_then(|part| part.object)
    };
    let mut copied = String::with_capacity(within.len());
    for (at, c) in text[within.clone()].char_indices() {
        if c != OBJECT {
            copied.push(c);
            continue;
        }
        if let Some(Object::Checkbox(checked)) = object(within.start + at) {
            copied.push_str(if checked { "[x]" } else { "[ ]" });
        }
    }
    copied
}
