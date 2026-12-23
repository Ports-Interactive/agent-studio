//! A grid with as many columns as there is room for, all as wide: CSS's
//! `repeat(auto-fit, minmax(min(…, 100%), 1fr))`, which GPUI's grids have no word for.
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window,
    canvas, div, px,
};

#[derive(IntoElement)]
pub struct FitGrid {
    id: ElementId,
    least: Pixels,
    gaps: [Pixels; 2],
    guess: Pixels,
    children: Vec<(AnyElement, bool)>,
}

/// A grid whose columns are at least `least` wide, `gaps` between its rows and its columns. `guess` is
/// how wide it is expected to be, which it shows by until it was laid out once.
pub fn fit_grid(
    id: impl Into<ElementId>,
    least: Pixels,
    gaps: [Pixels; 2],
    guess: Pixels,
) -> FitGrid {
    FitGrid {
        id: id.into(),
        least,
        gaps,
        guess,
        children: Vec::new(),
    }
}

impl FitGrid {
    /// Adds what takes a row of its own.
    pub fn wide(mut self, child: impl IntoElement) -> Self {
        self.children.push((child.into_any_element(), true));
        self
    }
}

impl ParentElement for FitGrid {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        let elements = elements.into_iter();
        self.children
            .extend(elements.map(|element| (element, false)));
    }
}

/// How many columns `width` holds. Those nothing stands in go, unless something takes a whole row,
/// which stands in all of them.
fn columns(width: Pixels, least: Pixels, gap: Pixels, count: usize, has_wide: bool) -> usize {
    let fit = ((width + gap + px(0.01)) / (least + gap)).floor().max(1.) as usize;
    if has_wide { fit } else { fit.min(count.max(1)) }
}

impl RenderOnce for FitGrid {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = window.use_keyed_state((self.id, "width"), cx, |_, _| self.guess);
        let width = *kept.read(cx);
        let [row, column] = self.gaps;
        let has_wide = self.children.iter().any(|(_, wide)| *wide);
        let count = self.children.len();
        let columns = columns(width, self.least.min(width), column, count, has_wide);
        let notes = canvas(
            move |bounds, window, cx| {
                let now = bounds.size.width;
                if (now - *kept.read(cx)).abs() > px(0.5) {
                    window.defer(cx, move |_, cx| {
                        kept.update(cx, |width, cx| {
                            *width = now;
                            cx.notify();
                        })
                    });
                }
            },
            |_, _, _, _| {},
        );
        div()
            .relative()
            .grid()
            .grid_cols(columns as u16)
            .gap_x(column)
            .gap_y(row)
            .child(notes.absolute().inset_0())
            .children(self.children.into_iter().map(|(child, wide)| {
                let cell = div().min_w(px(0.)).flex().flex_col().child(child);
                if wide { cell.col_span_full() } else { cell }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_columns_as_fit_and_no_more_than_are_filled() {
        let columns = |width: f32, count: usize, wide: bool| {
            columns(px(width), px(170.), px(16.), count, wide)
        };
        assert_eq!(columns(728., 9, false), 4);
        assert_eq!(columns(727., 9, false), 3);
        assert_eq!(columns(728., 2, false), 2);
        assert_eq!(columns(728., 2, true), 4);
        assert_eq!(columns(90., 2, false), 1);
    }
}
