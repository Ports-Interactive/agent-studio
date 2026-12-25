//! Drawing what a view of a sheet shows: its cells, its header above them and the row numbers beside
//! them, on whole pixels of the display.
use super::{
    State,
    layout::{Cell, Layout, length},
};
use crate::{
    look::Tokens,
    viewers::{corners::hair, table::Table, tables},
};
use gpui_kit::{
    App, Bounds, ContentMask, Entity, Font, FontWeight, Hsla, Pixels, ShapedLine, SharedString,
    TextAlign, TextRun, Window, fill, point, px, size,
};
use std::{collections::HashMap, rc::Rc};

/// How much room a cell keeps at either side of its text.
const PADDING: f32 = 8.;

/// The text of the cells the last frame drew, as it was set, and what that went by.
#[derive(Default)]
pub(super) struct Lines {
    of: Option<(Rc<Tokens>, Rc<Vec<f32>>)>,
    held: HashMap<Cell, ShapedLine>,
}

/// One frame of a grid.
pub(super) struct Drawing<'a> {
    pub layout: &'a Layout,
    /// How far past the view is scrolled.
    pub past: [f64; 2],
    pub bounds: Bounds<Pixels>,
    pub preview: bool,
    pub look: Rc<Tokens>,
}

/// How a cell's text is set.
struct Set {
    font: Font,
    size: Pixels,
    color: Hsla,
}

impl Drawing<'_> {
    pub fn paint(
        &self,
        table: &Entity<Table>,
        state: &Entity<State>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (layout, look) = (self.layout, &self.look);
        let scale = f64::from(window.scale_factor());
        let exact = |at: Pixels| (length(at) * scale).round() / scale;
        let origin = point(exact(self.bounds.left()), exact(self.bounds.top()));
        let border = hair(window);
        let wide = length(self.bounds.size.width);
        let [across, down] = self.past;
        let rows = layout.in_view(self.past, self.bounds.size);
        let columns = tables::columns_in_view(across, wide, layout.gutter, &layout.offsets);
        let (gutter, row) = (px(layout.gutter as f32), px(layout.row as f32));
        let edge = self.bounds.origin;
        let beside = Bounds::from_corners(edge + point(gutter, px(0.)), self.bounds.bottom_right());
        let below = Bounds::from_corners(edge + point(px(0.), row), self.bounds.bottom_right());
        let chosen = state.read(cx).range();
        let lines = state.read(cx).lines.clone();
        let mut lines = lines.borrow_mut();
        let same = lines
            .of
            .as_ref()
            .is_some_and(|(of, widths)| Rc::ptr_eq(of, look) && *widths == layout.widths);
        if !same {
            lines.held.clear();
            lines.of = Some((look.clone(), layout.widths.clone()));
        }
        let mut before = std::mem::take(&mut lines.held);
        let text_size = if self.preview {
            look.text_xs
        } else {
            look.text_sm
        };
        let set = |weight: f32, size: Pixels, color: Hsla| Set {
            font: Font {
                features: look.interface.with(&[("tnum", 1)]),
                ..look.interface.font(FontWeight(weight))
            },
            size,
            color,
        };
        let (plain, bold) = (
            set(400., text_size, look.text),
            set(600., text_size, look.text),
        );
        let number = set(400., look.text_2xs, look.text_muted);
        let masked =
            |bounds: Bounds<Pixels>, window: &mut Window, draw: &mut dyn FnMut(&mut Window)| {
                window.with_content_mask(Some(ContentMask { bounds }), draw);
            };
        let text_of = |cell: Cell, cx: &App| {
            let text = table.read(cx).row(cell.0)?.get(cell.1)?;
            (!text.is_empty()).then(|| text.clone())
        };
        let mut cell = |cell: Cell, set: &Set, window: &mut Window, cx: &mut App| {
            let at = layout.place(cell, origin, self.past);
            let is_chosen = chosen
                .as_ref()
                .is_some_and(|(rows, columns)| rows.contains(&cell.0) && columns.contains(&cell.1));
            let drawn = snapped(at, window);
            if is_chosen {
                window.paint_quad(fill(drawn, look.selection));
            }
            bordered(drawn, look.border, look.border, window);
            let line = before.remove(&cell).or_else(|| {
                let text = text_of(cell, cx)?;
                Some(shaped(
                    &text,
                    set,
                    at.size.width - px(PADDING * 2.) - border,
                    window,
                ))
            });
            if let Some(line) = line {
                let right = cell.0 > 0 && tables::numeric(&line.text);
                written(&line, at, right, window, cx);
                lines.held.insert(cell, line);
            }
        };
        let over = Bounds::from_corners(
            point(beside.left(), below.top()),
            self.bounds.bottom_right(),
        );
        masked(over, window, &mut |window| {
            for row in rows.clone() {
                for column in columns.clone() {
                    cell((row, column), &plain, window, cx);
                }
            }
        });
        // Row numbers stay at the left as the sheet scrolls sideways.
        let numbered = |at: usize, top: f64, window: &mut Window, cx: &mut App| {
            let place = Bounds::new(point(edge.x, px(top as f32)), size(gutter, row));
            let drawn = snapped(place, window);
            window.paint_quad(fill(drawn, look.surface_2));
            bordered(drawn, look.border_strong, look.border, window);
            let text = SharedString::from((layout.first_row + at).to_string());
            let line = shaped(&text, &number, gutter, window);
            written(&line, place, true, window, cx);
        };
        masked(below, window, &mut |window| {
            for row in rows.clone() {
                numbered(row, origin.y + layout.row * row as f64 - down, window, cx);
            }
        });
        // The first row stays above the others as the sheet's header.
        let right = (layout.wide() - across).min(wide).max(layout.gutter);
        let head = Bounds::new(edge, size(px(right as f32), row));
        window.paint_quad(fill(head, look.surface_2));
        masked(beside, window, &mut |window| {
            for column in columns.clone() {
                cell((0, column), &bold, window, cx);
            }
        });
        numbered(0, origin.y, window, cx);
    }
}

/// A cell on whole pixels of the display, where the next one begins: an edge half-way between two of
/// them goes to the next, as on a page.
fn snapped(at: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
    let scale = f64::from(window.scale_factor());
    let snap = |at: Pixels| px(((length(at) * scale + 1e-3).round() / scale) as f32);
    Bounds::from_corners(at.origin.map(snap), at.bottom_right().map(snap))
}

/// `border-right` and `border-bottom` of a cell, which meet without lying over one another.
fn bordered(at: Bounds<Pixels>, right: Hsla, bottom: Hsla, window: &mut Window) {
    let hair = hair(window);
    let (far, low) = (at.right() - hair, at.bottom() - hair);
    let down = Bounds::from_corners(point(far, at.top()), at.bottom_right());
    let across = Bounds::from_corners(point(at.left(), low), point(far, at.bottom()));
    window.paint_quad(fill(down, right));
    window.paint_quad(fill(across, bottom));
}

/// The text of a cell in one line, cut short with an ellipsis where it has no room.
fn shaped(text: &SharedString, set: &Set, room: Pixels, window: &mut Window) -> ShapedLine {
    // Its first line alone has room, as `white-space: pre` in one row shows it.
    let first = text.lines().next().unwrap_or_default();
    let text = match first.len() == text.len() {
        true => text.clone(),
        false => SharedString::from(first.to_owned()),
    };
    let shape = |text: SharedString| {
        let run = TextRun {
            len: text.len(),
            font: set.font.clone(),
            color: set.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let texts = window.text_system();
        texts.shape_line(text, set.size, &[run], None)
    };
    let line = shape(text.clone());
    if line.width() <= room {
        return line;
    }
    let left = (room - shape("…".into()).width()).max(px(0.));
    let mut end = line.index_for_x(left).unwrap_or(text.len());
    loop {
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let cut = shape(format!("{}…", &text[..end]).into());
        // Letters may stand wider beside the ellipsis than beside what followed.
        if end == 0 || cut.width() <= room {
            return cut;
        }
        end -= 1;
    }
}

/// Writes a cell's text in the line its row has, which leaves out the border beneath it.
fn written(line: &ShapedLine, at: Bounds<Pixels>, right: bool, window: &mut Window, cx: &mut App) {
    let left = match right {
        true => at.right() - px(PADDING) - hair(window) - line.width(),
        false => at.left() + px(PADDING),
    };
    let height = at.size.height - px(1.);
    let from = point(left, at.top());
    let _ = line.paint(from, height, TextAlign::Left, None, window, cx);
}
