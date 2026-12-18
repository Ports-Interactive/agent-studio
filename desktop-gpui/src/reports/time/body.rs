use super::*;

#[derive(Clone, Copy)]
pub(super) struct Display {
    pub width: f32,
    pub phone: bool,
    pub progress: f32,
}
impl Display {
    pub fn card(&self, name: &'static str, glyph: &str) -> Stateful<Div> {
        self.surface(name)
            .child(ui::heading(glyph, name).mb(zoom_px(10.)))
    }
    pub fn surface(&self, name: &'static str) -> Stateful<Div> {
        ui::card(false)
            .id(name)
            .role(Role::Group)
            .aria_label(name)
            .w_full()
            .pb(zoom_px(14.))
    }
    pub fn makeup(
        &self,
        key: &'static str,
        index: usize,
        parts: &[FamilyTime],
        scale: f32,
        tall: bool,
    ) -> Stateful<Div> {
        let label = if parts.is_empty() {
            "Not recorded".into()
        } else {
            makeup_text(parts)
        };
        let total = parts.iter().map(|p| p.ms as f64).sum::<f64>().max(1.);
        let segments = row()
            .w(relative((scale * self.progress).clamp(0., 1.)))
            .min_w(zoom_px(3.))
            .h_full()
            .gap(zoom_px(2.))
            .children(parts.iter().enumerate().map(|(j, f)| {
                let hint = format!(
                    "{} · {} · {}",
                    f.name,
                    format_reply_time(f.ms),
                    time_share(f.share)
                );
                let part = div()
                    .w(relative((f.ms as f64 / total) as f32))
                    .min_w(zoom_px(2.))
                    .h_full()
                    .bg(rgb(color(f.family)))
                    .rounded(zoom_px(2.))
                    .when(j == 0, |d| d.rounded_l(zoom_px(8.)))
                    .when(j + 1 == parts.len(), |d| d.rounded_r(zoom_px(8.)));
                ui::tip(("time-part", j), hint, part)
            }));
        div()
            .id((key, index))
            .role(Role::Image)
            .aria_label(label)
            .bg(rgba(token_rgba("meter-track")))
            .w_full()
            .h(zoom_px(if tall { 12. } else { 6. }))
            .rounded_full()
            .overflow_hidden()
            .child(segments)
    }
    fn summary(&self, r: &TimeReport, whole: bool) -> Stateful<Div> {
        let p = palette();
        let mut details = Vec::new();
        if whole {
            details.push(format!(
                "{} {}",
                r.replies,
                if r.replies == 1 { "reply" } else { "replies" }
            ))
        }
        if r.requests > 0 {
            details.push(requests_text(r))
        }
        if whole && r.missing > 0 {
            details.push(format!("{} without time", r.missing))
        }
        let total = row()
            .w_full()
            .flex_wrap()
            .items_baseline()
            .gap_x(zoom_px(12.))
            .gap_y(zoom_px(4.))
            .child(title(format_reply_time(r.ms), 28., p.txt).line_height(ui_px(35.)))
            .child(label(details.join(" · "), 12., p.muted));
        let section = col()
            .id("time-total")
            .role(Role::Group)
            .aria_label("Total")
            .gap(zoom_px(12.))
            .flex_none()
            .w_full()
            .child(total);
        if r.families.is_empty() {
            return section.child(label(
                if whole {
                    "Not recorded for this chat."
                } else {
                    "Not recorded for this response."
                },
                12.,
                p.muted,
            ));
        }
        let gap = px_of(8.);
        let n = (((self.width + gap) / (text_px(150.) + gap)).floor() as usize)
            .max(1)
            .min(r.families.len());
        let width = ((self.width + gap) / n as f32 - gap - 0.1).max(1.);
        section
            .child(self.makeup("family-bar", 0, &r.families, 1., true))
            .child(
                row()
                    .w_full()
                    .gap(px(gap))
                    .items_stretch()
                    .flex_wrap()
                    .children(r.families.iter().map(|f| {
                        col()
                            .relative()
                            .w(px(width))
                            .flex_none()
                            .min_w_0()
                            .rounded(radius(8.))
                            .border_1()
                            .border_color(rgba(token_rgba("border")))
                            .bg(rgb(p.sheet))
                            .overflow_hidden()
                            .py(zoom_px(9.))
                            .pl(zoom_px(14.))
                            .pr(zoom_px(12.))
                            .gap(zoom_px(2.))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .bottom_0()
                                    .w(zoom_px(3.))
                                    .bg(rgb(color(f.family))),
                            )
                            .child(ui::small(f.name.clone()))
                            .child(
                                row()
                                    .items_baseline()
                                    .flex_wrap()
                                    .gap_x(zoom_px(8.))
                                    .gap_y(zoom_px(2.))
                                    .child(
                                        title(format_reply_time(f.ms), 16., p.txt)
                                            .line_height(ui_px(20.)),
                                    )
                                    .child(
                                        label(time_share(f.share), 12., p.muted)
                                            .line_height(ui_px(16.)),
                                    ),
                            )
                    })),
            )
    }
}

impl Reports {
    pub(super) fn time_body(
        &self,
        r: &TimeReport,
        width: f32,
        phone: bool,
        progress: f32,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let d = Display {
            width,
            phone,
            progress,
        };
        let whole = self.time.scope.is_none();
        let mut body = col()
            .w_full()
            .flex_none()
            .gap(zoom_px(14.))
            .pt(zoom_px(if phone { 14. } else { 18. }))
            .px(zoom_px(if phone { 16. } else { 24. }))
            .pb(zoom_px(if phone { 20. } else { 24. }))
            .opacity((progress * 1.4).min(1.))
            .child(d.summary(r, whole));
        if let Some(slices) = &r.timeline
            && !slices.is_empty()
        {
            body = body.child(self.timeline(r, slices, d, cx));
        }
        body = body.children(self.time_rows(r, d, w, cx));
        if !r.ran.is_empty() || !r.written.is_empty() {
            body = body.child(self.calls(r, d, w, cx))
        }
        body
    }
}
