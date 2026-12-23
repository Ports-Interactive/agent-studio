//! A browser's own radio button and checkbox in the look's accent, as Chromium draws them on a page
//! that gives them no look of its own (`accent-color`): in 1.x the choices of a question and of an
//! MCP server's form. What they stand in is the control; this is the mark alone.
use super::Held;
use crate::look::{
    HasLook,
    colors::{Rgb, WHITE, contrast},
};
use gpui_kit::{App, Hsla, IntoElement, ParentElement, RenderOnce, Styled, Window, div, px, svg};

/// What it lies on where the page is dark.
const DARK: Rgb = Rgb::new(59., 59., 59.);
/// How far the accent stands out from it, before Chromium takes the other of the two.
const TOLD_APART: f64 = 3.;
/// How much lighter or darker the accent is under the pointer, as a share of all lightness.
const SHIFT: f32 = 0.11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// One of several that can be chosen.
    Radio,
    /// One that is chosen by itself.
    Check,
}

/// How the pointer touches the control, and whether it can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Rest,
    Hovered,
    Pressed,
    Disabled,
}

#[derive(IntoElement)]
pub struct TickMark {
    kind: Tick,
    checked: bool,
    state: State,
    small: bool,
}

impl TickMark {
    /// As a browser draws a checkbox that a page gives no size: 13 pixels, whatever the interface's
    /// text.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
}

/// The mark of the control `held`, 16 pixels at the interface's usual size.
pub fn tick(kind: Tick, checked: bool, held: &Held, disabled: bool) -> TickMark {
    let state = match () {
        () if disabled => State::Disabled,
        () if held.pressed() => State::Pressed,
        () if held.hovered() => State::Hovered,
        () => State::Rest,
    };
    TickMark {
        kind,
        checked,
        state,
        small: false,
    }
}

/// The colors of a mark: what it lies on, its line, and what says that it is chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ink {
    ground: Hsla,
    line: Hsla,
    chosen: Hsla,
}

/// A gray of `value`, `opacity` of it.
fn gray(value: f64, opacity: f32) -> Hsla {
    Hsla::from(Rgb::new(value, value, value)).opacity(opacity)
}

fn ink(accent: Hsla, dark: bool, checked: bool, state: State) -> Ink {
    let own = Rgb::from(accent);
    // A mark in an accent hard to tell from its ground lies on the other one.
    let grounds = [(DARK, true), (WHITE, false)];
    let apart = |dark: bool| contrast(own, if dark { DARK } else { WHITE });
    let dark = match checked && apart(dark) < TOLD_APART {
        true => grounds
            .into_iter()
            .max_by(|one, other| apart(one.1).total_cmp(&apart(other.1)))
            .is_some_and(|(_, dark)| dark),
        false => dark,
    };
    let line = match (dark, state) {
        (true, State::Rest) => gray(133., 1.),
        (true, State::Hovered) => gray(172., 1.),
        (true, State::Pressed) => gray(110., 1.),
        (true, State::Disabled) => gray(97., 1.),
        (false, State::Rest) => gray(118., 1.),
        (false, State::Hovered) => gray(79., 1.),
        (false, State::Pressed) => gray(141., 1.),
        (false, State::Disabled) => gray(118., 0.3),
    };
    let lighter = |by: f32| Hsla {
        l: (accent.l + by).clamp(0., 1.),
        a: 1.,
        ..accent
    };
    let shift = if dark { SHIFT } else { -SHIFT };
    let chosen = match state {
        State::Rest => lighter(0.),
        State::Hovered => lighter(shift),
        State::Pressed => lighter(-shift),
        State::Disabled if dark => gray(97., 1.),
        State::Disabled => gray(203., 1.),
    };
    Ink {
        ground: if dark { DARK } else { WHITE }.into(),
        line,
        chosen,
    }
}

impl RenderOnce for TickMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let ink = ink(look.accent, look.is_dark(), self.checked, self.state);
        let side = match self.small {
            true => px(13.),
            false => look.control_px(16.),
        };
        // Its line is a pixel wide at either size.
        let small = if self.small { "-small" } else { "" };
        let drawn = |name: &'static str, color: Hsla| {
            let mark = svg().path(format!("marks/{name}{small}.svg")).size(side);
            div().absolute().inset_0().child(mark.text_color(color))
        };
        let whole = div().relative().flex_none().size(side);
        match (self.kind, self.checked) {
            (Tick::Radio, checked) => {
                let line = if checked { ink.chosen } else { ink.line };
                whole
                    .child(div().absolute().inset_0().rounded_full().bg(ink.ground))
                    .child(drawn("radio-ring", line))
                    .children(checked.then(|| drawn("radio-dot", ink.chosen)))
            }
            (Tick::Check, false) => whole
                .child(drawn("checkbox-ground", ink.ground))
                .child(drawn("checkbox-ring", ink.line)),
            // The ground shows through its rounded corners, as it does in a browser's.
            (Tick::Check, true) => whole
                .child(drawn("checkbox-ground", ink.ground))
                .child(drawn("checkbox-box", ink.chosen))
                .child(drawn("checkbox-check", ink.ground)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(color: Hsla) -> String {
        Rgb::from(color).hex()
    }

    fn accent(text: &str) -> Hsla {
        Rgb::parse(text).unwrap().into()
    }

    /// As Edge draws them, read from native/pictures' questions.
    #[test]
    fn a_mark_has_the_colors_chromium_gives_it() {
        let own = |text: &str, dark, state| {
            let ink = ink(accent(text), dark, true, state);
            (hex(ink.ground), hex(ink.chosen))
        };
        let is = |ground: &str, chosen: &str| (ground.to_owned(), chosen.to_owned());
        assert_eq!(own("#c4e88c", true, State::Rest), is("#3b3b3b", "#c4e88c"));
        assert_eq!(
            own("#c4e88c", true, State::Hovered),
            is("#3b3b3b", "#dcf1bb")
        );
        // The pale accent of the light look lies on the dark ground all the same.
        assert_eq!(own("#bde37c", false, State::Rest), is("#3b3b3b", "#bde37c"));
        assert_eq!(
            own("#bde37c", false, State::Hovered),
            is("#3b3b3b", "#d4edaa")
        );
        // A deep one on white, and darker under the pointer.
        let (ground, chosen) = own("#2764c9", false, State::Hovered);
        assert_eq!(ground, "#ffffff");
        assert!(accent(&chosen).l < accent("#2764c9").l);
    }
}
