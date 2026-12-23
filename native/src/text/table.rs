//! A table: how wide its columns are and how high its rows, as Chromium has them where borders
//! collapse, and what stands in its cells.
use super::{
    layout::{Fill, Layout, Margin, Place, Took, outer},
    style::{Ink, Set, Sheet},
    tree::{Block, Cell, LineKind, Table},
    unit::Unit,
};

/// A column is never narrower.
const LEAST: f32 = 90.;
/// The room around what stands in a cell, above and beside it.
const ROOM: (f32, f32) = (7., 12.);

/// The columns of a table.
pub struct Grid {
    columns: Vec<Unit>,
    line: Unit,
}

impl Grid {
    /// As wide as what stands in the cells asks for, or narrower where there is only `width`.
    pub fn new(table: &Table, set: &Set, width: Unit, layout: &mut Layout) -> Self {
        let sheet = layout.sheet;
        let line = sheet.border(1.);
        let beside = sheet.px(ROOM.1) * 2 + line;
        let least = sheet.px(LEAST);
        let count = table.rows.iter().map(Vec::len).max().unwrap_or_default();
        let mut columns = vec![(least, least); count];
        for row in &table.rows {
            for (cell, column) in row.iter().zip(&mut columns) {
                let (narrow, wide) = widths(cell, set, layout);
                column.0 = column.0.max(narrow + beside);
                column.1 = column.1.max(wide + beside);
            }
        }
        let sum = |of: fn(&(Unit, Unit)) -> Unit| columns.iter().map(of).sum::<Unit>();
        let (narrow, wide) = (sum(|column| column.0), sum(|column| column.1));
        let room = width - line;
        if room >= wide {
            return Self {
                columns: columns.into_iter().map(|column| column.1).collect(),
                line,
            };
        }
        // Each column gives the same share of what it could be wider, and the last what is over.
        let spare = (room - narrow).max(Unit::ZERO);
        let mut left = spare;
        let last = count.saturating_sub(1);
        let columns = columns.into_iter().enumerate().map(|(number, column)| {
            let mut more = spare.share(column.1 - column.0, wide - narrow).min(left);
            if number == last {
                more = left;
            }
            left -= more;
            column.0 + more
        });
        Self {
            columns: columns.collect(),
            line,
        }
    }

    pub fn width(&self) -> Unit {
        self.columns.iter().copied().sum::<Unit>() + self.line
    }
}

/// How a cell's text is set.
fn set_of(cell: &Cell, set: &Set) -> Set {
    if !cell.heads {
        return *set;
    }
    Set {
        weight: 600.,
        ink: Ink::Strong,
        ..*set
    }
}

/// The least and the most room what stands in a cell can take.
fn widths(cell: &Cell, set: &Set, layout: &mut Layout) -> (Unit, Unit) {
    let set = set_of(cell, set);
    if let [Block::Lines(LineKind::Bare, text)] = &cell.blocks[..] {
        let shaped = layout.shaped(text, &set);
        return (shaped.least(), shaped.most());
    }
    // HTML of the text's own may put anything into a cell.
    let (kept, joint) = (std::mem::take(&mut layout.items), layout.joint.clone());
    let mut wide = |width: Unit| {
        let place = Place {
            x: Unit::ZERO,
            y: Unit::ZERO,
            width,
            lists: 0,
        };
        layout.blocks(&cell.blocks, &set, place).right
    };
    let widths = (wide(Unit::ZERO), wide(Unit::MOST));
    (layout.items, layout.joint) = (kept, joint);
    widths
}

impl Layout<'_> {
    /// Lays the cells of a table out over its columns.
    pub fn grid(&mut self, table: &Table, grid: &Grid, set: &Set, place: Place) -> Took {
        let sheet: &Sheet = self.sheet;
        let line = grid.line;
        // A line stands half in each of the cells it is between.
        let half = line / 2;
        let (above, beside) = (sheet.px(ROOM.0) + half, sheet.px(ROOM.1) + half);
        let mut top = place.y + half;
        let mut lines = vec![top];
        let mut baseline = None;
        let mut widest = 0;
        for row in &table.rows {
            (self.joint.goes_on, self.joint.tabs) = (false, 0);
            // What stands in the cells is laid out from their tops, then moved to their middles.
            let before = self.items.len();
            let mut left = place.x + half;
            let mut cells = Vec::with_capacity(row.len());
            for (number, (cell, width)) in row.iter().zip(&grid.columns).enumerate() {
                // Copied, the cells of a row stand in one line, an empty one too.
                self.joint.tabs += u8::from(number > 0);
                self.joint.goes_on = self.items.len() > before;
                let set = set_of(cell, set);
                let [over, under] = outer(&cell.blocks, &set, sheet).map(Margin::whole);
                let within = Place {
                    x: left + beside,
                    y: top + above + over,
                    width: (*width - beside * 2).max(Unit::ZERO),
                    lists: 0,
                };
                let from = self.items.len();
                let took = self.blocks(&cell.blocks, &set, within);
                let height = over + took.height + under + above * 2;
                cells.push((from..self.items.len(), height, left, *width));
                left += *width;
            }
            let height = cells.iter().map(|cell| cell.1).max().unwrap_or_default();
            // Cells that stand in the middle of their row give it no line of letters to stand on: its
            // own is where the room for what they hold ends.
            baseline.get_or_insert(match row.is_empty() {
                true => top,
                false => top + height - above,
            });
            let mut heads = Vec::new();
            for (cell, (items, own, left, width)) in row.iter().zip(cells) {
                let down = (height - own) / 2;
                for item in &mut self.items[items] {
                    item.y += down;
                }
                if cell.heads {
                    heads.push((left, width));
                }
            }
            // Behind the text of the row.
            let text = self.items.split_off(before);
            for (left, width) in heads {
                self.fill([left, top], [width, height], Fill::Head);
            }
            self.items.extend(text);
            self.columns(row.len(), grid, place.x, [top, top + height]);
            top += height;
            widest = widest.max(row.len());
            lines.push(top);
        }
        // The lines across the table go over those between its columns.
        for (number, y) in lines.iter().enumerate() {
            let above = number.checked_sub(1).map(|row| table.rows[row].len());
            let below = table.rows.get(number).map(Vec::len);
            let count = above.unwrap_or(0).max(below.unwrap_or(0));
            let width = grid.columns.iter().take(count).copied().sum::<Unit>() + line;
            self.fill([place.x, *y - half], [width, line], Fill::Strong);
        }
        Took {
            height: top + half - place.y,
            right: place.x + grid.width(),
            baseline,
        }
    }

    /// The lines beside the cells of a row.
    fn columns(&mut self, count: usize, grid: &Grid, x: Unit, [top, bottom]: [Unit; 2]) {
        let half = grid.line / 2;
        let mut x = x;
        for number in 0..=count {
            let from = top + half;
            self.fill([x, from], [grid.line, bottom - half - from], Fill::Strong);
            if let Some(width) = grid.columns.get(number) {
                x += *width;
            }
        }
    }
}
