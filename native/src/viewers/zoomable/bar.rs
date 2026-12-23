//! The controls that float at the foot of a picture opened large.
use super::Zoomable;
use crate::{
    look::HasLook,
    motion::fading,
    ui::{Held, Hinted, TextStyles, Touchable, icon, part, ringed, spoken},
    viewers::{card::Figures, glass::glass, zoom},
};
use gpui_kit::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Styled, Window, base, prelude::*,
    px,
};

/// What a control of the bar below a picture does to it.
type Change = fn(&mut Zoomable, &mut Context<Zoomable>);

/// A round control of the bar below a picture.
struct Control {
    name: &'static str,
    /// An icon, or the word in its place.
    glyph: Result<&'static str, &'static str>,
    /// Its name shows under the pointer, where the icon does not say it.
    hint: bool,
    disabled: bool,
    change: Change,
}

impl Control {
    fn draw(self, of: &Entity<Zoomable>, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let id = part(&"zoom-bar".into(), self.name);
        let held = Held::new(id, None, !self.disabled, window, cx);
        let over = look.viewer_control_hover;
        let (color, background) = match held.hovered() {
            true => (look.viewer_text, over),
            false => (look.viewer_text_muted, over.opacity(0.)),
        };
        let color = fading(&held.id, "color", color, window, cx);
        let background = fading(&held.id, "background", background, window, cx);
        let side = look.control_px(30.);
        let (of, change) = (of.clone(), self.change);
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .disabled(self.disabled)
            .touches(&held.touch)
            .accessibility_label(self.name)
            .flex()
            .items_center()
            .justify_center()
            .min_w(side)
            .h(side)
            .px(px(8.))
            .rounded_full()
            .bg(background)
            .text_color(color)
            .figures(&look)
            .sized(look.text_xs, &look)
            .map(|this| match self.disabled {
                true => this.opacity(0.45),
                false => this.cursor_pointer(),
            })
            .when(self.hint, |this| this.hint(self.name))
            .on_click(move |_, _, cx| of.update(cx, change))
            .map(|this| match self.glyph {
                Ok(glyph) => this.child(icon(glyph, 15.).color(color)),
                Err(word) => this.child(word),
            });
        ringed(button, &held, side / 2.).into_any_element()
    }
}

/// The bar of the picture `of`.
pub fn zoom_bar(of: &Entity<Zoomable>, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let look = cx.look();
    let this = of.read(cx);
    let (ready, scale, fitted) = (this.is_ready(), this.view.scale, this.fitted);
    let (least, most) = this.zoom.limits(this.image, this.stage);
    let control = |name, glyph, hint, disabled: bool, change| Control {
        name,
        glyph,
        hint,
        disabled: !ready || disabled,
        change,
    };
    let least = scale <= least * 1.001;
    let most = scale >= most / 1.001;
    let own = (scale - 1.).abs() < 1e-3;
    let out = control("Zoom out", Ok("zoom-out"), false, least, |this, cx| {
        this.zoom_by(0.8, cx);
    });
    let into = control("Zoom in", Ok("zoom-in"), false, most, |this, cx| {
        this.zoom_by(1.25, cx);
    });
    let fit = control("Fit to window", Ok("shrink"), true, fitted, Zoomable::fit);
    let own = control("Actual size", Err("1:1"), true, own, Zoomable::own_size);
    let share = zoom::label(scale);
    let level = spoken("zoom-level", share.clone())
        .min_w(look.text_xs * 4.)
        .text_center()
        .hint("Zoom, as a share of the image's own pixels")
        .child(share);
    let out = out.draw(of, window, cx);
    let after = [into, fit, own].map(|control| control.draw(of, window, cx));
    glass("zoom-bar", look.radius_full, cx)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(2.))
        .p(px(4.))
        .text_color(look.viewer_text_muted)
        .figures(&look)
        .sized(look.text_xs, &look)
        .child(out)
        .child(level)
        .children(after)
}
