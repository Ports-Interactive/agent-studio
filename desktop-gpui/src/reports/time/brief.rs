//! The expanded footer shows one reply's work before the token receipt.
//! The full report and this summary use the same attribution and colors.
use super::*;
use studio_usage::ReplyBreakdown;

pub(crate) fn reply_breakdown(report: &ReplyBreakdown, compact: bool, open: Stateful<Div>) -> Div {
    let p = palette();
    let mut total = format_reply_time(report.elapsed);
    if let Some(requests) = &report.requests {
        total.push_str(" · ");
        total.push_str(requests);
    }
    let controls = row()
        .w_full()
        .min_w_0()
        .gap(zoom_px(8.))
        .pl(zoom_px(12.))
        .pr(zoom_px(8.))
        .py(zoom_px(6.))
        .border_b_1()
        .border_color(rgb(p.line))
        .child(label(total, 11., p.muted).min_w_0().flex_1())
        .child(
            open.min_h(control_px(26.))
                .gap(zoom_px(6.))
                .px(zoom_px(10.))
                .border_1()
                .border_color(rgba(token_rgba("border-strong")))
                .bg(rgb(token("surface-2")))
                .child(icon("chart-no-axes-gantt", 13., p.txt))
                .child(label("Open report", 11., p.txt).font_weight(FontWeight::MEDIUM)),
        );
    let mut parts = col()
        .w_full()
        .min_w_0()
        .gap(zoom_px(6.))
        .px(zoom_px(12.))
        .pt(zoom_px(10.))
        .pb(zoom_px(12.));
    if !report.detailed {
        parts = parts.child(label("Not recorded for this response.", 11., p.muted));
    }
    for (index, part) in report.parts.iter().enumerate() {
        let bar = || ui::bar(part.share, color(part.family), 6.).rounded_full();
        let amount = format_reply_time(part.ms);
        let share = time_share(part.share);
        let description = format!("{} · {} · {}", part.name, amount, share);
        let name = label(part.name.clone(), 12., p.txt).min_w_0();
        let mut line = row()
            .w_full()
            .min_w_0()
            .gap(zoom_px(if compact { 6. } else { 12. }));
        let mut item = col().w_full().min_w_0().gap(zoom_px(4.));
        if compact {
            line = line.child(name.flex_1());
        } else {
            line = line
                .child(name.w(relative(0.34)))
                .child(div().min_w(zoom_px(32.)).flex_1().child(bar()));
        }
        line = line
            .child(
                label(amount, 12., p.txt)
                    .when(!compact, |d| d.w(ui_px(82.)))
                    .flex_none()
                    .text_right(),
            )
            .child(
                label(share, 12., p.muted)
                    .w(ui_px(44.))
                    .text_right()
                    .flex_none(),
            );
        item = item.child(line).when(compact, |d| d.child(bar()));
        let item = item
            .id(("duration-part", index))
            .role(Role::Label)
            .aria_label(description)
            .when_some(part.kind.hint(), |d, hint| {
                d.tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
            });
        parts = parts.child(item);
    }
    col()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .border_1()
        .border_color(rgb(p.line))
        .rounded(radius(10.))
        .bg(rgb(p.sheet))
        .child(controls)
        .child(
            parts
                .id("time-breakdown")
                .role(Role::Group)
                .aria_label("Time by what the agent waited on"),
        )
}
