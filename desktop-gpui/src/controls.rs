//! GPUI controls shared by the desktop and PWA. Callers own their data and
//! actions. A Picker holds its input, filtered indices and focus across renders.
use super::*;

mod availability;
mod model;
pub(crate) mod pan;
mod picker;
mod picker_fade;
mod press;
mod search;
pub(crate) use availability::unavailable;
pub use model::Choice;
pub use picker::{FooterPressed, Opened, Picked, Picker};
pub(crate) use picker_fade::PickerFade;
pub(crate) use press::{press_icon, toggle_icon};
pub(crate) use search::{clear_search_button, sidebar_search};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
    #[default]
    Quiet,
    QuietBorder,
    Primary,
    Secondary,
    MutedSecondary,
    Danger,
}

/// Shape short interface labels in the selected face and scale. Reuse GPUI's
/// text system so layout decisions match the text drawn on each platform.
pub(crate) fn text_width(text: &str, size: f32, w: &Window) -> f32 {
    text_width_at_weight(text, size, FontWeight::NORMAL, w)
}

pub(crate) fn text_width_at_weight(text: &str, size: f32, weight: FontWeight, w: &Window) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight,
            ..font(interface_font())
        },
        color: rgb(palette().txt).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(
        w.text_system()
            .shape_line(text.to_owned().into(), ui_px(size), &[run], None)
            .width(),
    )
    .ceil()
}

pub fn button_height() -> Pixels {
    control_px(if touch_controls() { 44. } else { 32. })
}

pub(crate) fn focus_ring(style: StyleRefinement) -> StyleRefinement {
    // An inset shadow follows the corners without changing layout. GPUI
    // paints an outer shadow behind the whole control, which would flood
    // transparent buttons with the ring color and obscure their labels.
    style.shadow(vec![BoxShadow {
        color: rgba(token_rgba("focus-ring")).into(),
        offset: Point::default(),
        blur_radius: px(0.),
        spread_radius: zoom_px(2.),
        inset: true,
    }])
}

pub(crate) fn button_base(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
) -> Stateful<Div> {
    center()
        .id(id)
        .role(Role::Button)
        .aria_label(name)
        .tab_index(0)
        .min_w_0()
        .cursor_pointer()
        .rounded(radius(7.))
        .font_family(interface_font())
        .text_size(ui_px(13.))
        .line_height(ui_px(19.))
        .text_color(rgb(palette().sub))
        .focus_visible(focus_ring)
}

/// An unpadded surface with accessible name, keyboard activation, focus and
/// pointer states. The caller supplies content and a click listener.
pub fn command(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    kind: ButtonKind,
) -> Stateful<Div> {
    let p = palette();
    let common = button_base(id, name);
    match kind {
        ButtonKind::Quiet | ButtonKind::QuietBorder => common
            .hover(move |s| {
                let s = s.bg(rgba(palette().hover)).text_color(rgb(palette().txt));
                if kind == ButtonKind::QuietBorder {
                    s.border_color(rgba(token_rgba("border-hover")))
                } else {
                    s
                }
            })
            .active(|s| s.bg(rgba(palette().active))),
        ButtonKind::Secondary | ButtonKind::MutedSecondary => common
            .text_color(rgb(if kind == ButtonKind::MutedSecondary {
                p.sub
            } else {
                p.txt
            }))
            .font_weight(FontWeight::MEDIUM)
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .bg(rgb(p.layer))
            .hover(move |s| {
                let s = s
                    .bg(rgb(palette().fill))
                    .border_color(rgba(token_rgba("border-hover")));
                if kind == ButtonKind::MutedSecondary {
                    s.text_color(rgb(palette().txt))
                } else {
                    s
                }
            })
            .active(|s| s.bg(rgb(palette().sheet))),
        ButtonKind::Primary => common
            .text_color(rgb(p.accent_fg))
            .font_weight(FontWeight::SEMIBOLD)
            .bg(rgb(p.accent))
            .hover(|s| s.bg(rgb(token("accent-hover"))))
            .active(|s| s.bg(rgb(palette().accent_strong))),
        ButtonKind::Danger => common
            .text_color(rgb(token("on-solid")))
            .font_weight(FontWeight::SEMIBOLD)
            .bg(rgb(token("danger-solid")))
            .hover(|s| s.opacity(0.92))
            .active(|s| s.opacity(0.8)),
    }
}

/// A named icon-only control. The same name is used for the tooltip.
pub fn glyph_button(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    glyph: &str,
) -> Stateful<Div> {
    let label = name.into();
    command(id, label.clone(), ButtonKind::Quiet)
        .size(button_height())
        .flex_none()
        .child(press_icon(glyph, 15., palette().sub))
        .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
}

/// A text button measured with the active interface scale.
pub fn text_button(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    kind: ButtonKind,
) -> Stateful<Div> {
    let name = name.into();
    command(id, name.clone(), kind)
        .active_text_scale(0.97)
        .min_h(button_height())
        .px(zoom_px(12.))
        .gap(zoom_px(6.))
        .child(name)
}
