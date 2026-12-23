//! The buttons at the canvas's lower left that zoom it and fit its graph into view (@xyflow/svelte's
//! Controls, whose look is its base stylesheet's alone in 1.x).
use super::{Canvas, pen::shadows, view};
use crate::{
    look::HasLook,
    ui::{DISABLED, Held, Hinted, faded, hairline, ringed},
};
use gpui_kit::{
    App, Corners, Entity, IntoElement, ParentElement, RenderOnce, Role, Styled, Window, base,
    canvas as canvas_of, div, prelude::*, px, svg,
};

/// How far the canvas's tools stand from its edges.
pub const MARGIN: f32 = 15.0;
const SIDE: f32 = 26.0;

pub fn controls(canvas: &Entity<Canvas>, zoom: f64, cx: &App) -> impl IntoElement {
    let look = cx.look();
    let button = |name: &'static str, does: Does, disabled: bool| Control {
        name,
        does,
        disabled,
        canvas: canvas.clone(),
    };
    let (radius, cast) = (look.radius_md, look.shadow_sm.clone());
    let line = hairline(&look);
    div()
        .id("controls")
        .role(Role::Group)
        .aria_label("Control Panel")
        .absolute()
        .left(px(MARGIN) + line)
        .bottom(px(MARGIN) + line)
        .flex()
        .flex_col()
        .occlude()
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_md)
        // What it lies on shows through it, which its shadow must not darken.
        .child(
            canvas_of(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    shadows(bounds.dilate(line), Corners::all(radius), &cast, window);
                },
            )
            .absolute()
            .size_full(),
        )
        .child(button(
            "Zoom In",
            Does::Closer,
            zoom >= Canvas::most_zoom(cx),
        ))
        .child(button("Zoom Out", Does::Further, zoom <= view::MIN_ZOOM))
        .child(button("Fit View", Does::Fit, false))
}

#[derive(Clone, Copy)]
enum Does {
    Closer,
    Further,
    Fit,
}

#[derive(IntoElement)]
struct Control {
    name: &'static str,
    does: Does,
    disabled: bool,
    canvas: Entity<Canvas>,
}

impl RenderOnce for Control {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.name, None, !self.disabled, window, cx);
        // Each drawn as wide as the others, and as high as it is.
        let (mark, high) = match self.does {
            Does::Closer => ("zoom-in", 12.0),
            Does::Further => ("zoom-out", 12.0 * 5.0 / 32.0),
            Does::Fit => ("fit-view", 12.0 * 30.0 / 32.0),
        };
        let (does, canvas) = (self.does, self.canvas);
        let button = base::Button::new(self.name)
            .accessibility_label(self.name)
            .track_focus(&held.focus)
            .disabled(self.disabled)
            .flex()
            .items_center()
            .justify_center()
            .size(px(SIDE))
            .hint(self.name)
            .child(
                svg()
                    .path(format!("marks/{mark}.svg"))
                    .flex_none()
                    .w(px(12.0))
                    .h(px(high))
                    .text_color(look.text),
            );
        let button = match self.disabled {
            true => button.cursor_not_allowed(),
            false => button.cursor_pointer().on_click(move |_, _, cx| {
                canvas.update(cx, |canvas, cx| match does {
                    Does::Closer => canvas.zoom_by(1.2, cx),
                    Does::Further => canvas.zoom_by(1.0 / 1.2, cx),
                    Does::Fit => canvas.fit_all(cx),
                });
            }),
        };
        let shown = if self.disabled { DISABLED } else { 1.0 };
        faded(ringed(button, &held, px(0.)), shown)
    }
}
