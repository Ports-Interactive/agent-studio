//! The colors an account can have, one of which is chosen.
use crate::{
    kit::{El, css, el},
    look::HasLook,
    model::account_colors::PALETTE,
    ui::account_color,
};
use gpui_kit::{App, FocusHandle, InteractiveElement as _, KeyDownEvent, SharedString, Window};
use std::rc::Rc;

/// A color as its hint names it: Blue (`accountColorLabel`).
fn label(name: &str) -> String {
    let (first, rest) = name.split_at(1);
    format!("{}{rest}", first.to_uppercase())
}

/// Takes the color of this name.
type Choose = Rc<dyn Fn(&'static str, &mut Window, &mut App)>;

/// The colors, each with its place for the keyboard: Tab comes to the one that is chosen, from which the
/// arrows, Home and End choose others.
pub struct Swatches(Rc<[FocusHandle]>);

impl Swatches {
    pub fn new(cx: &mut App) -> Self {
        Self(PALETTE.iter().map(|_| cx.focus_handle()).collect())
    }

    /// The colors with `chosen` among them, by its name.
    pub fn draw(
        &self,
        chosen: &str,
        busy: bool,
        choose: impl Fn(&'static str, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> El {
        swatches(self.0.clone(), chosen, busy, Rc::new(choose), cx)
    }
}

fn swatches(places: Rc<[FocusHandle]>, chosen: &str, busy: bool, choose: Choose, cx: &App) -> El {
    let look = cx.look();
    let at = PALETTE.iter().position(|name| *name == chosen).unwrap_or(0);
    let colors = PALETTE
        .into_iter()
        .zip(places.iter())
        .enumerate()
        .map(|(own, (name, place))| {
            let choose = choose.clone();
            let is_chosen = name == chosen;
            el("button")
                .focused_by(&place.clone().tab_stop(own == at && !busy))
                .key(SharedString::from(format!("color/{name}")))
                .role("radio")
                .title(label(name))
                .ticked(is_chosen)
                .pressed(is_chosen)
                .disabled(busy)
                .style(format!(
                    "background:{}",
                    css(account_color(Some(name), &look))
                ))
                .press(move |_, window, cx| choose(name, window, cx))
        });
    let colors: Vec<El> = colors.collect();
    let keys = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
        let last = PALETTE.len() - 1;
        let to = match event.keystroke.key.as_str() {
            "left" | "up" => at.checked_sub(1).unwrap_or(last),
            "right" | "down" => {
                if at == last {
                    0
                } else {
                    at + 1
                }
            }
            "home" => 0,
            "end" => last,
            _ => return,
        };
        cx.stop_propagation();
        if !busy {
            places[to].focus(window, cx);
            choose(PALETTE[to], window, cx);
        }
    };
    el("div.dots")
        .role("radiogroup")
        .says("Color")
        .children(colors)
        .on_key_down(keys)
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
