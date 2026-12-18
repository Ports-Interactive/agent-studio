//! Desktop equivalents of the Agent Studio graphite tokens.
use super::*;
mod colors;
mod themes;
include!(concat!(env!("OUT_DIR"), "/icons.rs"));
pub const BG: u32 = 0x111113;
pub const NAV: u32 = 0x0c0c0e;
pub const SHEET: u32 = 0x161618;
pub const LAYER: u32 = 0x1c1c1f;
pub const FILL: u32 = 0x232327;
pub const OVERLAY: u32 = 0x1a1a1d;
pub const SUNKEN: u32 = 0x0c0c0d;
pub const LINE: u32 = 0x262629;
pub const STRONG: u32 = 0x353539;
pub const TXT: u32 = 0xececee;
pub const PROSE: u32 = 0xdadade;
pub const SUB: u32 = 0xb4b4bb;
pub const MUTED: u32 = 0x8b8b94;
pub const DIM: u32 = 0x707079;
pub const LIME: u32 = 0xc4e88c;
pub const GREEN: u32 = 0x7ed6a2;
pub const BLUE: u32 = 0x8ebdf5;
pub const PURPLE: u32 = 0xd2a6f2;
pub const ORANGE: u32 = 0xf2bd6b;
pub const DARK: u32 = 0x172107;
pub const ALERT: u32 = 0xe5484d;
pub const HOVER: u32 = 0xffffff0d;
pub const FAINT: u32 = 0xffffff14;
pub const ACCENTS: [u32; 4] = [LIME, BLUE, PURPLE, ORANGE];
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
        .size(px(sz))
        .flex_none()
        .text_color(rgb(tint))
}
pub fn mark(sz: f32, accent: u32) -> Div {
    div()
        .size(px(sz))
        .relative()
        .flex_none()
        .child(div().absolute().inset_0().child(icon("mark", sz, TXT)))
        .child(div().absolute().inset_0().child(icon("spot", sz, accent)))
}
pub fn face(i: usize, big: bool) -> Div {
    let sz = if big { 28. } else { 17. };
    let color = [GREEN, ORANGE, BLUE][i % 3];
    center()
        .size(px(sz))
        .rounded(px(if big { 8. } else { 5. }))
        .border_1()
        .border_color(rgba((color << 8) | 95))
        .bg(rgba((color << 8) | if big { 29 } else { 36 }))
        .flex_none()
        .child(if i == 1 {
            icon("claude", sz * 0.74, color).into_any_element()
        } else if i == 2 {
            icon("wand-sparkles", sz * 0.64, color).into_any_element()
        } else {
            div()
                .w(px(sz * 0.48))
                .h(px(sz * 0.56))
                .border(px(if big { 1.7 } else { 1.25 }))
                .border_color(rgb(if big { TXT } else { color }))
                .rounded(px(sz * 0.23))
                .into_any_element()
        })
}
pub fn label(t: impl Into<SharedString>, sz: f32, color: u32) -> Div {
    div()
        .text_size(px(sz))
        .line_height(px((sz * 1.48).round()))
        .text_color(rgb(color))
        .child(t.into())
}
pub fn title(t: impl Into<SharedString>, sz: f32, color: u32) -> Div {
    label(t, sz, color).font_weight(FontWeight::SEMIBOLD)
}
pub fn rule() -> Div {
    div().h(px(1.)).flex_none().w_full().bg(rgb(LINE))
}
pub fn divider() -> Div {
    div().w(px(1.)).h(px(17.)).bg(rgb(STRONG)).mx(px(6.))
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
            e.opacity(t)
        })
        .into_any_element()
}
pub fn init_fonts(cx: &mut App) {
    let _ = cx.text_system().add_fonts(vec![
        std::borrow::Cow::Borrowed(include_bytes!("../assets/geist.ttf")),
        std::borrow::Cow::Borrowed(include_bytes!("../assets/geist-mono.ttf")),
    ]);
    use gpui_kit::component::{Theme, ThemeMode};
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = SANS.into();
        theme.mono_font_family = MONO.into();
        theme.font_size = px(14.);
        theme.mono_font_size = px(12.5);
    });
}
pub fn rich(accent: u32, compact: bool) -> base::TextViewStyle {
    base::TextViewStyle::default()
        .with_dark(true)
        .with_foreground(rgb(PROSE).into())
        .with_muted_foreground(rgb(MUTED).into())
        .with_link(rgb(accent).into())
        .with_selection(rgba((accent << 8) | 75).into())
        .with_border(rgb(STRONG).into())
        .with_paragraph_gap(rems(0.75))
        .with_code_background(rgb(SUNKEN).into())
        .with_inline_code(HighlightStyle {
            background_color: Some(rgb(FILL).into()),
            color: Some(rgb(TXT).into()),
            ..Default::default()
        })
        .with_code_block(
            StyleRefinement::default()
                .bg(rgb(SUNKEN))
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(10.))
                .p(px(14.))
                .text_size(px(12.5))
                .font_family(MONO),
        )
        .with_table_head(
            StyleRefinement::default()
                .bg(rgb(LAYER))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .with_table_cell(
            StyleRefinement::default()
                .px(px(if compact { 6. } else { 13. }))
                .py(px(6.)),
        )
        .with_heading(|_| {
            StyleRefinement::default()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(18.))
                .text_color(rgb(TXT))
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
