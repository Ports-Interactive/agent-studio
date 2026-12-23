//! Lucide's icons at their default stroke, which grow with the controls they stand in.
use crate::look::HasLook;
use gpui_kit::{
    App, Hsla, IntoElement, Pixels, RenderOnce, SharedString, Styled, TimedTransformation,
    Transformation, Window, svg,
};
use std::time::Duration;

/// An icon at its usual size in pixels.
#[derive(Clone, IntoElement)]
pub struct Icon {
    name: SharedString,
    size: f32,
    color: Option<Hsla>,
    turned: f32,
    spins: bool,
    unscaled: bool,
}

pub fn icon(name: impl Into<SharedString>, size: f32) -> Icon {
    let name = name.into();
    debug_assert!(crate::assets::has_icon(&name), "there is no icon {name}");
    Icon {
        name,
        size,
        color: None,
        turned: 0.0,
        spins: false,
        unscaled: false,
    }
}

/// The icon a model chose for a project folder (FolderIcon.svelte), or the folder mark for one this
/// version does not know.
pub fn folder_icon(chosen: Option<&SharedString>, size: f32) -> Icon {
    let known = chosen.filter(|name| crate::assets::has_icon(name));
    icon(known.cloned().unwrap_or("folder".into()), size)
}

impl Icon {
    /// Draws it in `color`, or in the look's text color without one.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// Turns it by a share of a whole turn, about its middle.
    pub fn turned(mut self, turn: f32) -> Self {
        self.turned = turn;
        self
    }

    /// Turns it once a second while something is under way, as Spinner.svelte turns the icon it is
    /// given: the window does it at each frame without drawing anything again.
    pub fn spins(mut self, spins: bool) -> Self {
        self.spins = spins;
        self
    }

    /// Keeps its size whatever the interface text's.
    pub fn unscaled(mut self) -> Self {
        self.unscaled = true;
        self
    }

    /// How large it is drawn.
    pub fn drawn_size(&self, cx: &App) -> Pixels {
        let look = cx.look();
        if self.unscaled {
            gpui_kit::px(self.size)
        } else {
            look.control_px(self.size)
        }
    }
}

impl RenderOnce for Icon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.drawn_size(cx);
        let color = self.color.unwrap_or(cx.look().text);
        let drawn = svg()
            .path(format!("icons/{}.svg", self.name))
            .flex_none()
            .size(size)
            .text_color(color);
        if self.spins && !cx.reduce_motion() {
            let still = Transformation::default();
            let turn = TimedTransformation::rotation(Duration::from_secs(1), still);
            return drawn.with_timed_transformation(turn);
        }
        if self.turned == 0.0 {
            return drawn;
        }
        let angle = gpui_kit::radians(self.turned * std::f32::consts::TAU);
        drawn.with_transformation(Transformation::rotate(angle))
    }
}
