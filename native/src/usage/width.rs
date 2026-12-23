//! CSS's `repeat(auto-fit, …)`: as many equal columns as fit, and none of them empty.
use gpui_kit::{AnyElement, Div, ParentElement, Pixels, Styled, div, px};

/// How many columns at least `least` wide fit in `width`, `gap` apart, for `count` things.
pub fn fits(width: Pixels, least: Pixels, gap: Pixels, count: usize) -> usize {
    // A rounding of the last bit takes no column away.
    let columns = ((width + gap + px(0.001)) / (least + gap)).floor() as usize;
    columns.clamp(1, count.max(1))
}

/// `children` in as many columns as fit, `across` apart and `down` one from another.
pub fn columns(
    width: Pixels,
    least: Pixels,
    [across, down]: [Pixels; 2],
    children: Vec<AnyElement>,
) -> Div {
    let count = fits(width, least, across, children.len());
    div()
        .grid()
        .grid_cols(count as u16)
        .gap_x(across)
        .gap_y(down)
        .children(children)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_columns_fit_as_a_browser_makes() {
        let fit = |width: f32, count| fits(px(width), px(160.), px(8.), count);
        assert_eq!(fit(700., 9), 4);
        assert_eq!(fit(664., 9), 4, "exactly");
        assert_eq!(fit(663., 9), 3);
        assert_eq!(fit(700., 2), 2, "none stays empty");
        assert_eq!(fit(100., 5), 1);
        assert_eq!(fit(700., 0), 1);
    }
}
