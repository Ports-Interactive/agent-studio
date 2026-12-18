use super::*;

pub fn fade(start: Instant, duration: f32, w: &mut Window, cx: &App) -> f32 {
    if cx.reduce_motion() {
        return 1.;
    }
    let fraction = (start.elapsed().as_secs_f32() * 1000. / duration).min(1.);
    if fraction < 1. {
        w.request_animation_frame()
    }
    1. - (1. - fraction).powi(3)
}

pub fn px_of(n: f32) -> f32 {
    f32::from(zoom_px(n))
}
pub fn text_px(n: f32) -> f32 {
    f32::from(ui_px(n))
}

pub fn text_width(value: &str, size: f32, w: &mut Window) -> f32 {
    if value.is_empty() {
        return 0.;
    }
    let run = TextRun {
        len: value.len(),
        font: font(interface_font()),
        color: rgb(palette().txt).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(
        w.text_system()
            .shape_line(value.to_owned().into(), ui_px(size), &[run], None)
            .width(),
    )
    .ceil()
}

pub fn card(phone: bool) -> Div {
    col()
        .flex_none()
        .min_w_0()
        .bg(rgb(palette().sheet))
        .rounded(radius(10.))
        .border_1()
        .border_color(rgba(token_rgba("border")))
        .px(zoom_px(if phone { 12. } else { 16. }))
        .pt(zoom_px(14.))
        .pb(zoom_px(16.))
}

pub fn heading(glyph: &str, name: impl Into<SharedString>) -> Div {
    let p = palette();
    row()
        .flex_none()
        .gap(zoom_px(7.))
        .child(icon(glyph, 14., p.muted))
        .child(
            title(name, 13., p.txt)
                .line_height(ui_px(18.))
                .whitespace_nowrap(),
        )
}

pub fn header(glyph: &str, name: impl Into<SharedString>) -> Div {
    row()
        .w_full()
        .min_h(ui_px(26.))
        .justify_between()
        .flex_wrap()
        .gap_x(zoom_px(10.))
        .gap_y(zoom_px(2.))
        .mb(zoom_px(6.))
        .child(heading(glyph, name))
}

pub fn small(text: impl Into<SharedString>) -> Div {
    label(text, 11., palette().muted).line_height(ui_px(15.))
}

pub fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}

pub fn toggles(group: &'static str) -> Stateful<Div> {
    row()
        .id(group)
        .role(Role::Group)
        .aria_label(group)
        .min_w_0()
        .flex_wrap()
        .gap(zoom_px(2.))
        .p(zoom_px(2.))
        .rounded(radius(8.))
        .bg(rgba(palette().hover))
}

pub fn toggle(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    on: bool,
    small: bool,
) -> Stateful<Div> {
    let p = palette();
    let text = text.into();
    command(id, text.clone(), ButtonKind::Quiet)
        .relative()
        .aria_toggled(toggled(on))
        .flex_none()
        .rounded(radius(6.))
        .text_size(ui_px(if small { 11. } else { 12. }))
        .line_height(ui_px(if small { 14. } else { 16. }))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(p.muted))
        .px(zoom_px(if small { 9. } else { 12. }))
        .py(zoom_px(if small { 3. } else { 5. }))
        .when(on, |d| d.text_color(rgb(p.txt)).shadow_sm().bg(rgb(p.fill)))
        .child(text)
}

pub fn more(id: impl Into<ElementId>, count: usize, open: bool) -> Stateful<Div> {
    let name = if open {
        "Show fewer".to_owned()
    } else {
        format!("Show all {count}")
    };
    command(id, name.clone(), ButtonKind::Secondary)
        .relative()
        .aria_expanded(open)
        .mt(zoom_px(10.))
        .px(zoom_px(10.))
        .py(zoom_px(5.))
        .text_size(ui_px(11.))
        .line_height(ui_px(15.))
        .rounded(radius(6.))
        .child(name)
}

pub fn dot(color: u32) -> Div {
    div()
        .flex_none()
        .size(zoom_px(10.))
        .rounded(zoom_px(3.))
        .bg(rgb(color))
}

pub fn track(height: f32) -> Div {
    div()
        .w_full()
        .min_w_0()
        .h(zoom_px(height))
        .bg(rgba(token_rgba("meter-track")))
        .rounded_r(zoom_px(height / 2.))
        .overflow_hidden()
}

pub fn bar(ratio: f64, color: u32, height: f32) -> Div {
    track(height).when(ratio > 0., |d| {
        d.child(
            div()
                .w(relative(ratio.clamp(0., 1.) as f32))
                .min_w(zoom_px(2.))
                .h_full()
                .rounded_r(zoom_px(height / 2.))
                .bg(rgb(color)),
        )
    })
}

pub fn scrolling(id: &'static str, handle: &ScrollHandle, body: impl IntoElement) -> Div {
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(
            div()
                .id(id)
                .size_full()
                .track_scroll(handle)
                .overflow_y_scroll()
                .child(body),
        )
        .child(base::Scrollbar::vertical(handle))
}

pub fn busy(cx: &App) -> Div {
    center()
        .w_full()
        .py(zoom_px(40.))
        .child(spinning(!cx.reduce_motion(), palette().muted))
}

pub fn tip(id: impl Into<ElementId>, label: impl Into<SharedString>, d: Div) -> Stateful<Div> {
    let label = label.into();
    d.id(id)
        .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
}
