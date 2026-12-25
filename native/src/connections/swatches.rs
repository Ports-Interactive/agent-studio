//! The colors an account can have, one of which is chosen.
use crate::{
    kit::{El, css, el},
    look::HasLook,
    model::account_colors::PALETTE,
    ui::account_color,
};
use gpui_kit::{App, SharedString, Window};
use std::rc::Rc;

/// A color as its hint names it: Blue (`accountColorLabel`).
fn label(name: &str) -> String {
    let (first, rest) = name.split_at(1);
    format!("{}{rest}", first.to_uppercase())
}

/// The colors with `chosen` among them, by its name.
pub fn swatches(
    chosen: &str,
    busy: bool,
    choose: impl Fn(&'static str, &mut Window, &mut App) + 'static,
    cx: &App,
) -> El {
    let (look, choose) = (cx.look(), Rc::new(choose));
    let colors = PALETTE.into_iter().map(|name| {
        let choose = choose.clone();
        let is_chosen = name == chosen;
        el("button")
            .key(SharedString::from(format!("color/{name}")))
            .role("radio")
            .title(label(name))
            .ticked(is_chosen)
            .pressed(is_chosen)
            .disabled(busy)
            .style(format!("background:{}", css(account_color(Some(name), &look))))
            .press(move |_, window, cx| choose(name, window, cx))
    });
    el("div.dots").role("radiogroup").says("Color").children(colors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_named_as_their_hints_have_them() {
        assert_eq!(label("blue"), "Blue");
        assert_eq!(label("gray"), "Gray");
    }
}
