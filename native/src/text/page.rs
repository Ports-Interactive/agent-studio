//! The blocks of a text laid out one under another, as its element draws them.
use super::{
    chosen::Place,
    document::Part,
    layout::{Laid, Margin, Notes, What, margins},
    shaper::Shaper,
    style::Sheet,
    unit::Unit,
};
use std::{ops::Range, rc::Rc};

/// Blocks laid out for one width, each with where it begins.
pub struct Page {
    pub blocks: Vec<(Unit, Rc<Laid>)>,
    /// Where each run of text stands: its block, its item there, and its item within that.
    pub runs: Vec<Place>,
    pub height: Unit,
    /// How far to the right anything in it reaches.
    pub right: Unit,
}

impl Page {
    pub fn new(
        parts: &[Rc<Part>],
        sheet: &Rc<Sheet>,
        width: Unit,
        shaper: &dyn Shaper,
        notes: &Notes,
    ) -> Self {
        let set = sheet.plain();
        let mut page = Self {
            runs: Vec::new(),
            blocks: Vec::with_capacity(parts.len()),
            height: Unit::ZERO,
            right: Unit::ZERO,
        };
        let mut before: Option<Unit> = None;
        for part in parts {
            let [above, below] = margins(&part.block, &set, sheet).map(Margin::whole);
            let laid = part.laid(sheet, width, shaper, notes);
            if laid.items.is_empty() {
                // Margins with nothing between them fall together.
                before = before.map(|before| before.max(above).max(below));
            } else {
                page.height += before.map_or(Unit::ZERO, |before| before.max(above));
                before = Some(below);
            }
            page.right = page.right.max(laid.right);
            let top = page.height;
            page.height += laid.height;
            page.blocks.push((top, laid));
        }
        page.runs = runs(&page.blocks);
        page
    }

    /// The items of a text laid out before, from its corner.
    pub fn of(laid: &Rc<Laid>) -> Self {
        let blocks = vec![(Unit::ZERO, laid.clone())];
        Self {
            runs: runs(&blocks),
            blocks,
            height: laid.height,
            right: laid.right,
        }
    }

    /// The blocks with anything between two heights.
    pub fn between(&self, top: Unit, bottom: Unit) -> Range<usize> {
        let blocks = &self.blocks;
        let first = blocks.partition_point(|(own, laid)| *own + laid.height <= top);
        let last = blocks.partition_point(|(own, _)| *own < bottom);
        first..last.max(first)
    }
}

fn runs(blocks: &[(Unit, Rc<Laid>)]) -> Vec<Place> {
    let mut runs = Vec::new();
    for (block, (_, laid)) in blocks.iter().enumerate() {
        for (number, item) in laid.items.iter().enumerate() {
            let place = |within: usize| (block as u32, number as u32, within as u32);
            match &item.what {
                What::Lines { .. } | What::Code { .. } => runs.push(place(0)),
                What::Wide { laid, .. } => {
                    let within = laid.items.iter().enumerate();
                    let text = within.filter(|(_, item)| matches!(item.what, What::Lines { .. }));
                    runs.extend(text.map(|(within, _)| place(within)));
                }
                _ => {}
            }
        }
    }
    runs
}

/// The room above and beneath the blocks `within` a text of `parts`. The first and the last of a
/// text lose their own margin (`.prose > :first-child`), and the room between two blocks that are
/// drawn apart stands above the second.
pub fn around(parts: &[Rc<Part>], within: &Range<usize>, sheet: &Sheet) -> (Unit, Unit) {
    let set = sheet.plain();
    let margin = |part: Option<&Rc<Part>>, end: usize| {
        part.map_or(Margin::default(), |part| {
            margins(&part.block, &set, sheet)[end]
        })
    };
    let first = margin(parts.get(within.start), 0);
    let above = match within.start.checked_sub(1) {
        None => first.within,
        Some(before) => first.whole().max(margin(parts.get(before), 1).whole()),
    };
    let below = match within.end == parts.len() {
        true => margin(parts.last(), 1).within,
        false => Unit::ZERO,
    };
    (above, below)
}
