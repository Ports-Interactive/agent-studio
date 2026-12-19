//! GPUI components and device preferences shared between desktop and web.
use super::*;
mod colors;
mod device;
mod editor;
mod fonts;
mod marks;
mod panel;
mod picker;
mod settings;
mod themes;
mod tokens;
pub use colors::mix_oklab;
#[cfg(not(target_family = "wasm"))]
pub(crate) use device::prepare_device;
pub(crate) use editor::Appearance;
pub(crate) use fonts::frame::{append_frame_fonts, frame_font_rules};
pub use marks::{MarkShape, account_color, has_model_print, model_mark, provider_mark};
pub(crate) use marks::{badge_width, welcome_mark};
pub(crate) use settings::MeterStyle;
pub use tokens::*;
include!(concat!(env!("OUT_DIR"), "/icons.rs"));
pub const SANS: &str = "Geist";
pub const MONO: &str = "Geist Mono";
pub fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn center() -> Div {
    row().justify_center()
}
pub fn fill_space() -> Div {
    div().flex_1().min_w_0()
}
pub fn icon(name: &str, sz: f32, tint: u32) -> Svg {
    svg()
        .data(embedded(name).unwrap_or_else(|| embedded("circle").unwrap()))
        .size(control_px(sz))
        .flex_none()
        .text_color(rgb(tint))
}
pub fn mark(sz: f32, accent: u32) -> Div {
    div()
        .size(control_px(sz))
        .relative()
        .flex_none()
        .child(
            div()
                .absolute()
                .inset_0()
                .child(icon("mark", sz, palette().txt)),
        )
        .child(div().absolute().inset_0().child(icon("spot", sz, accent)))
}
pub fn face(i: usize, big: bool) -> Div {
    let i = i % MODELS.len();
    model_mark(
        MODELS[i],
        ["codex", "claude", "gemini"][i],
        None,
        if big {
            MarkShape::Tile
        } else {
            MarkShape::Sidebar
        },
    )
}
// Keep adjacent marks still as durations and counts change.
pub(crate) fn tabular_digits() -> FontFeatures {
    static DIGITS: std::sync::LazyLock<FontFeatures> =
        std::sync::LazyLock::new(|| FontFeatures(std::sync::Arc::new([("tnum".into(), 1)].into())));
    DIGITS.clone()
}
pub fn label(t: impl Into<SharedString>, sz: f32, color: u32) -> Div {
    div()
        .text_size(ui_px(sz))
        .line_height(ui_px(sz * 1.48))
        .text_color(rgb(color))
        .child(t.into())
}
pub fn title(t: impl Into<SharedString>, sz: f32, color: u32) -> Div {
    label(t, sz, color).font_weight(FontWeight::SEMIBOLD)
}
/// Keep the two weights in one shaped line. Separate layout boxes round
/// their advances independently and leave a visible gap at 150% scale.
pub(crate) fn wordmark() -> Div {
    let p = palette();
    let size = ui_px(15.);
    let text = StyledText::new("agentstudio")
        .with_tracking(size * -0.022)
        .with_highlights([(
            0.."agent".len(),
            HighlightStyle {
                color: Some(rgb(p.txt).into()),
                font_weight: Some(FontWeight(650.)),
                ..Default::default()
            },
        )]);
    div()
        .font_family(SANS)
        .font_weight(FontWeight::NORMAL)
        .text_size(size)
        .line_height(size * 1.48)
        .text_color(rgb(p.muted))
        .child(text)
}

/// The fixed welcome headings use --tracking-tighter. Keep the
/// current interface font unless overridden.
pub(crate) fn tight_label(t: &'static str, sz: f32, color: u32) -> Div {
    let size = ui_px(sz);
    div()
        .text_size(size)
        .line_height(size * 1.48)
        .text_color(rgb(color))
        .child(StyledText::new(t).with_tracking(size * -0.022))
}
pub fn modal_actions() -> Div {
    row()
        .w_full()
        .flex_wrap()
        .gap(zoom_px(8.))
        .justify_end()
        .border_t_1()
        .border_color(rgba(token_rgba("border")))
        .pt(zoom_px(16.))
}
pub fn rule() -> Div {
    div().h(px(1.)).flex_none().w_full().bg(rgb(palette().line))
}
pub fn divider() -> Div {
    div()
        .w(px(1.))
        .h(control_px(17.))
        .bg(rgb(palette().strong))
        .mx(zoom_px(6.))
}
pub fn spinning(motion: bool, accent: u32) -> Svg {
    let s = icon("loader-circle", 15., accent);
    if motion {
        s.with_timed_transformation(TimedTransformation::rotation(
            Duration::from_millis(930),
            Transformation::default(),
        ))
    } else {
        s
    }
}
/// CSS ease, cubic-bezier(.25, .1, .25, 1).
pub(crate) fn css_ease(x: f32) -> f32 {
    let mut t = x.clamp(0., 1.);
    for _ in 0..5 {
        let dx = ((t - 0.75) * t + 0.75) * t - x;
        t = (t - dx / ((3. * t - 1.5) * t + 0.75)).clamp(0., 1.);
    }
    ((-1.7 * t + 2.4) * t + 0.3) * t
}
pub fn appear(
    el: impl IntoElement + 'static,
    id: impl Into<ElementId>,
    motion: bool,
) -> AnyElement {
    if !motion {
        return el.into_any_element();
    }
    div()
        .w_full()
        .child(el)
        .with_animation(id, Animation::new(Duration::from_millis(180)), |e, t| {
            e.opacity(css_ease(t))
        })
        .into_any_element()
}
pub fn init_fonts(cx: &mut App) {
    // DirectWrite supports the variable weight axis. GPUI Web selects the
    // closest loaded face by its metadata, so supply distinct weights.
    let faces: &[&'static [u8]] = &[
        #[cfg(not(target_family = "wasm"))]
        include_bytes!("../assets/geist.ttf"),
        #[cfg(not(target_family = "wasm"))]
        include_bytes!("../assets/geist-mono.ttf"),
        #[cfg(target_family = "wasm")]
        include_bytes!("../assets/weights/geist-latin-400-normal.ttf"),
        #[cfg(target_family = "wasm")]
        include_bytes!("../assets/weights/geist-latin-500-normal.ttf"),
        #[cfg(target_family = "wasm")]
        include_bytes!("../assets/weights/geist-latin-600-normal.ttf"),
        #[cfg(target_family = "wasm")]
        include_bytes!("../assets/weights/geist-latin-700-normal.ttf"),
        #[cfg(target_family = "wasm")]
        include_bytes!("../assets/weights/geist-mono-latin-400-normal.ttf"),
        #[cfg(target_family = "wasm")]
        include_bytes!("../assets/weights/geist-mono-latin-600-normal.ttf"),
        include_bytes!("../assets/weights/geist-latin-400-italic.ttf"),
        include_bytes!("../assets/weights/geist-mono-latin-400-italic.ttf"),
    ];
    let system = cx.text_system();
    if system
        .add_fonts(
            faces
                .iter()
                .copied()
                .map(std::borrow::Cow::Borrowed)
                .collect(),
        )
        .is_err()
    {
        eprintln!("Could not load Geist");
    }
}
pub fn rich(accent: u32, compact: bool) -> base::TextViewStyle {
    base::TextViewStyle::default()
        .with_dark(palette().dark)
        .with_foreground(rgb(palette().prose).into())
        .with_muted_foreground(rgb(palette().muted).into())
        .with_link(
            rgb(if accent == palette().accent {
                palette().accent_text
            } else {
                accent
            })
            .into(),
        )
        .with_selection(rgba(token_rgba("selection")).into())
        .with_border(rgb(palette().strong).into())
        .with_paragraph_gap(rems(0.75))
        .with_code_background(rgb(token("code-bg")).into())
        .with_inline_code(HighlightStyle {
            background_color: Some(rgba(token_rgba("code-inline-bg")).into()),
            color: Some(rgb(palette().txt).into()),
            ..Default::default()
        })
        .with_code_block(
            StyleRefinement::default()
                .bg(rgb(token("code-bg")))
                .border_1()
                .border_color(rgb(palette().line))
                .rounded(radius(10.))
                .p(zoom_px(14.))
                .text_size(code_px(12.5))
                .text_color(rgb(token("code-text")))
                .font_family(code_font())
                .font_features(code_features()),
        )
        .with_table_head(
            StyleRefinement::default()
                .bg(rgb(palette().layer))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .with_table_cell(
            StyleRefinement::default()
                .px(zoom_px(if compact { 6. } else { 13. }))
                .py(zoom_px(6.)),
        )
        .with_heading(|_| {
            StyleRefinement::default()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(chat_px(18.))
                .text_color(rgb(palette().txt))
        })
}
pub fn tint(a: u32, b: u32, mix: f32) -> Rgba {
    fn part(a: u32, b: u32, s: u32, t: f32) -> u32 {
        let lo = ((a >> s) & 255) as f32;
        let hi = ((b >> s) & 255) as f32;
        (lo + t * (hi - lo)).round() as u32
    }
    rgb((part(a, b, 16, mix) << 16) | (part(a, b, 8, mix) << 8) | part(a, b, 0, mix))
}
