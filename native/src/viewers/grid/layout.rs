//! Where the rows and columns of a sheet lie, and how far it was scrolled.
use crate::{
    look::Tokens,
    viewers::{table::Table, tables},
};
use gpui_kit::{Bounds, Pixels, Point, Size, base::ScrollbarHandle, point, px, size};
use std::{cell::RefCell, ops::Range, rc::Rc};

/// How high a row is.
const ROW: f32 = 31.;
/// How many of the first rows tell how wide the columns are, where nothing else does.
const SAMPLE: usize = 64;

/// How far a sheet was scrolled, which its scrollbars, the wheel and the keys move.
#[derive(Clone, Default)]
pub(super) struct Scrolled(pub(super) Rc<RefCell<Place>>);

#[derive(Default)]
pub(super) struct Place {
    pub view: Bounds<Pixels>,
    pub content: [f64; 2],
    pub past: [f64; 2],
}

pub(super) fn length(of: Pixels) -> f64 {
    f64::from(of.as_f32())
}

impl Place {
    fn most(&self) -> [f64; 2] {
        let shown = [self.view.size.width, self.view.size.height].map(length);
        [0, 1].map(|axis| (self.content[axis] - shown[axis]).max(0.))
    }

    pub fn go(&mut self, past: [f64; 2]) {
        let most = self.most();
        self.past = [0, 1].map(|axis: usize| past[axis].clamp(0., most[axis]));
    }
}

impl ScrollbarHandle for Scrolled {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.borrow().view
    }

    fn offset(&self) -> Point<Pixels> {
        let [across, down] = self.0.borrow().past;
        point(px(-across as f32), px(-down as f32))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let past = [offset.x, offset.y].map(|at| -length(at));
        self.0.borrow_mut().go(past);
    }

    fn content_size(&self) -> Size<Pixels> {
        let [width, height] = self.0.borrow().content;
        size(px(width as f32), px(height as f32))
    }
}

/// A cell, by its row, the header being the first, and its column.
pub(super) type Cell = (usize, usize);

/// How a sheet is laid out: what each frame draws from.
pub(super) struct Layout {
    pub rows: usize,
    pub columns: usize,
    pub first_row: usize,
    /// How high a row is, and where each column starts after the row numbers.
    pub row: f64,
    pub widths: Rc<Vec<f32>>,
    pub offsets: Vec<f64>,
    pub gutter: f64,
}

impl Layout {
    pub fn of(table: &Table, look: &Tokens) -> Option<Self> {
        let sheet = table.shown()?;
        let read: Vec<Vec<String>> = match table.lengths() {
            [] => (0..sheet.rows.min(SAMPLE))
                .filter_map(|at| table.row(at))
                .map(|cells| cells.iter().map(ToString::to_string).collect())
                .collect(),
            _ => Vec::new(),
        };
        let scale = look.text_scale;
        let widths = tables::column_widths(&read, sheet.columns, table.lengths(), scale);
        let mut offsets = vec![0.];
        for width in &widths {
            offsets.push(offsets.last().copied().unwrap_or(0.) + f64::from(*width));
        }
        let first_row = sheet.first_row.max(1);
        let digits = (first_row + sheet.rows).to_string().len();
        Some(Self {
            rows: sheet.rows,
            columns: sheet.columns,
            first_row,
            row: f64::from((ROW * look.control_scale).round()),
            widths: Rc::new(widths),
            offsets,
            gutter: f64::from((digits as f32 * 7.5 * scale + 18.).max(36.)),
        })
    }

    /// The same, whose columns share what they leave of a room so `wide`.
    pub fn over(self: &Rc<Self>, wide: f64) -> Rc<Self> {
        let own = self.wide() - self.gutter;
        let room = wide - self.gutter;
        if own <= 0. || room <= own {
            return self.clone();
        }
        let grown = room / own;
        let widths = self
            .widths
            .iter()
            .map(|wide| (f64::from(*wide) * grown) as f32);
        Rc::new(Self {
            widths: Rc::new(widths.collect()),
            offsets: self.offsets.iter().map(|at| at * grown).collect(),
            ..**self
        })
    }

    pub fn wide(&self) -> f64 {
        self.gutter + self.offsets.last().copied().unwrap_or(0.)
    }

    pub fn high(&self) -> f64 {
        self.row * self.rows.max(1) as f64
    }

    /// The rows below the header a view of this size shows, by their places in the sheet.
    pub fn in_view(&self, past: [f64; 2], view: Size<Pixels>) -> Range<usize> {
        let shown = length(view.height) - self.row;
        let body = self.rows.max(1) - 1;
        let rows = tables::rows_in_view(past[1], shown, self.row, body);
        rows.first + 1..rows.last + 1
    }

    /// The cell at a place of the view, which `past` scrolled past.
    pub fn cell_at(&self, at: Point<f64>, past: [f64; 2]) -> Option<Cell> {
        if self.rows == 0 || self.columns == 0 {
            return None;
        }
        let row = match at.y < self.row {
            true => 0,
            false => 1 + ((at.y - self.row + past[1]) / self.row).max(0.) as usize,
        };
        let along = at.x.max(self.gutter) - self.gutter + past[0];
        let ends = &self.offsets[1..];
        let column = ends.partition_point(|end| *end <= along);
        Some((row.min(self.rows - 1), column.min(self.columns - 1)))
    }

    /// Where a cell lies in a view that begins at `origin`.
    pub fn place(&self, (row, column): Cell, origin: Point<f64>, past: [f64; 2]) -> Bounds<Pixels> {
        let across = |edge: usize| origin.x + self.gutter + self.offsets[edge] - past[0];
        let top = match row {
            0 => origin.y,
            row => origin.y + self.row * row as f64 - past[1],
        };
        let corner = |x: f64, y: f64| point(px(x as f32), px(y as f32));
        Bounds::from_corners(
            corner(across(column), top),
            corner(across(column + 1), top + self.row),
        )
    }
}
