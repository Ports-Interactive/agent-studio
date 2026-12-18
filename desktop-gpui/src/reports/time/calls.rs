use super::*;
use crate::history::tool_icon;
use body::Display;

fn call_name(call: &TimedCall) -> Div {
    let p = palette();
    let mut text = call.title.clone();
    let run = |len: usize, mono: bool| TextRun {
        len,
        font: font(if mono { code_font() } else { interface_font() }),
        color: rgb(p.sub).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let mut runs = vec![run(text.len(), call.code)];
    if !call.code
        && let Some(detail) = call.detail.as_deref().filter(|s| !s.is_empty())
    {
        text.push(' ');
        text.push_str(detail);
        runs.push(run(1 + detail.len(), true));
    }
    div()
        .flex_1()
        .min_w_0()
        .line_clamp(3)
        .overflow_hidden()
        .text_size(ui_px(if call.code { 11. } else { 12. }))
        .line_height(ui_px(17.))
        .child(StyledText::new(text).with_runs(runs))
}

impl Reports {
    pub(super) fn calls(
        &self,
        r: &TimeReport,
        d: Display,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let paired =
            d.width >= text_px(680.) + px_of(14.) && !r.ran.is_empty() && !r.written.is_empty();
        let mut cards = div()
            .flex()
            .w_full()
            .gap(zoom_px(14.))
            .flex_none()
            .when(!paired, |d| d.flex_col());
        for (key, heading, glyph, list) in [
            ("ran", "Longest calls", "timer", &r.ran),
            ("written", "Longest to write", "pen-line", &r.written),
        ] {
            if list.is_empty() {
                continue;
            }
            let shown = &list[..self.shown(key, list.len(), 6)];
            let mut time = 0_f32;
            let mut count = 0_f32;
            let rows = shown
                .iter()
                .map(|c| {
                    let duration = format_reply_time(c.ms);
                    let tally = timed_call_count(c);
                    time = time.max(ui::text_width(&duration, 12., w));
                    count = count.max(ui::text_width(&tally, 11., w));
                    (c, duration, tally)
                })
                .collect::<Vec<_>>();
            let data = col()
                .w_full()
                .gap(zoom_px(6.))
                .children(
                    rows.into_iter()
                        .enumerate()
                        .map(|(i, (call, duration, tally))| {
                            let hint = call.hint.clone().unwrap_or_else(|| {
                                [Some(call.title.as_str()), call.detail.as_deref()]
                                    .into_iter()
                                    .flatten()
                                    .collect::<Vec<_>>()
                                    .join(" ")
                            });
                            let amount = label(duration, 12., p.txt)
                                .line_height(ui_px(17.))
                                .text_right()
                                .w(px(time + 1.))
                                .flex_none();
                            row()
                                .items_start()
                                .w_full()
                                .gap(zoom_px(8.))
                                .child(amount)
                                .child(
                                    div()
                                        .flex_none()
                                        .mt(ui_px(2.))
                                        .child(tool_icon(&call.icon, 13., p.muted)),
                                )
                                .child(ui::tip(("call", i), hint, call_name(call)))
                                .when(count > 0., |d| {
                                    d.child(
                                        ui::small(tally)
                                            .flex_none()
                                            .text_right()
                                            .w(px(count + 1.))
                                            .when(call.failed > 0, |t| {
                                                t.text_color(rgb(token("danger")))
                                            }),
                                    )
                                })
                        }),
                );
            let card = d
                .card(heading, glyph)
                .when(paired, |d| d.flex_1())
                .child(data)
                .children(self.more(key, list.len(), 6, cx));
            cards = cards.child(card);
        }
        cards
    }
}
