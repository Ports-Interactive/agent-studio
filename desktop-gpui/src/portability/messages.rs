use super::*;

impl Transcript {
    pub(super) fn message(
        &self,
        i: usize,
        span: f32,
        compact: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(msg) = self.rows().get(i) else {
            return div().into_any_element();
        };
        let id = format!(
            "offline-{}-{}-{}-{i}",
            self.identity, self.place.index, self.place.removed
        );
        let p = palette();
        let mut body = col()
            .w(px(span))
            .min_w_0()
            .py(zoom_px(12.))
            .gap(zoom_px(7.));
        let user = msg.role == Author::User;
        let name = msg
            .author
            .as_deref()
            .or(msg.model.as_deref())
            .unwrap_or(if user { "You" } else { "Assistant" });
        let mut line = row()
            .w_full()
            .min_w_0()
            .flex_wrap()
            .when(user, |line| line.justify_end())
            .gap(zoom_px(8.))
            .child(title(name.to_owned(), 13., p.txt).min_w_0().truncate());
        if let Some(when) = msg.created_at.as_deref().and_then(studio_domain::timestamp) {
            line = line.child(
                label((self.timestamp)(when), 11., p.muted)
                    .min_w_0()
                    .truncate(),
            );
        }
        let status = match msg.status {
            Status::Running => Some(("Partial reply", p.orange)),
            Status::Cancelled => Some(("Stopped", p.muted)),
            Status::Error => Some(("Error", p.alert)),
            Status::Unknown => Some(("Unknown status", p.muted)),
            Status::Complete => None,
        };
        if let Some((text, color)) = status {
            line = line.child(label(text, 12., color));
        }
        if !msg.text.is_empty() {
            line = line
                .when(!user, |line| line.child(fill_space()))
                .child(prose::copy_button(
                    format!("copy-{id}").into(),
                    "Copy message",
                    msg.text.clone().into(),
                    w,
                    cx,
                ));
        }
        body = body.child(line);
        if !msg.pictures.is_empty() {
            let mut strip = row()
                .w_full()
                .flex_wrap()
                .gap(zoom_px(6.))
                .when(user, |v| v.justify_end());
            for (j, picture) in msg.pictures.iter().enumerate() {
                let key = (self.place, i, j);
                let Some(image) = self.data.pictures.get(&key) else {
                    strip = strip.child(
                        row()
                            .min_w_0()
                            .gap(zoom_px(5.))
                            .child(icon("circle-alert", 14., p.orange))
                            .child(
                                label(format!("{} unavailable", picture.name), 12., p.muted)
                                    .min_w_0()
                                    .truncate(),
                            ),
                    );
                    continue;
                };
                let thumb = command(
                    format!("image-{id}-{j}"),
                    format!("Preview {}", picture.name),
                    ButtonKind::Secondary,
                )
                .relative()
                .children(self.mark(&format!("image-{i}-{j}")))
                .size(control_px(90.))
                .overflow_hidden()
                .child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(|| {
                            icon("circle-alert", 18., palette().orange).into_any_element()
                        }),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.preview = Some(key);
                    s.focus.focus(w, cx);
                    cx.notify();
                }));
                strip = strip.child(thumb);
            }
            body = body.child(strip);
        }
        if !msg.text.is_empty() {
            if user {
                body = body.child(
                    row().w_full().justify_end().child(
                        div()
                            .bg(rgb(token("bubble-bg")))
                            .text_color(rgb(token("bubble-text")))
                            .font_family(chat_font())
                            .border_1()
                            .border_color(rgba(token_rgba("bubble-border")))
                            .rounded(radius(18.))
                            .rounded_br(radius(6.))
                            .px(zoom_px(15.))
                            .py(zoom_px(10.))
                            .text_size(chat_px(14.))
                            .line_height(chat_px(14. * (line_spacing() - 0.1)))
                            .max_w(relative(0.88))
                            .child(
                                SelectableText::new(id, msg.text.clone())
                                    .document_order(i as u64)
                                    .selection_color(rgba(token_rgba("selection")).into()),
                            ),
                    ),
                );
            } else {
                body = body.child(prose::offline(
                    id,
                    msg.text.clone(),
                    compact,
                    f32::from(chat_px(14.)),
                ));
            }
        } else if msg.pictures.is_empty() && msg.error.is_none() {
            body = body.child(label("No recorded text.", 13., p.muted));
        }
        if let Some(error) = msg.error.as_ref() {
            body = body.child(label(error.clone(), 13., p.alert));
        }
        let mut details = vec![];
        if msg.activities > 0 {
            details.push(match msg.activities {
                1 => "1 activity".into(),
                n => format!("{n} activities"),
            });
        }
        if msg.reasoning > 0 {
            details.push(match msg.reasoning {
                1 => "1 reasoning block".into(),
                n => format!("{n} reasoning blocks"),
            });
        }
        if let Some(duration) = msg.duration_ms {
            details.push(format!("{:.1}s", duration / 1000.));
        }
        if !details.is_empty() {
            body = body.child(label(details.join(" · "), 11., p.muted));
        }
        center().w_full().child(body).into_any_element()
    }

    pub(super) fn preview_image(&self, key: ImageKey, cx: &Context<Self>) -> Div {
        let p = palette();
        let (_, i, j) = key;
        let picture = &self.rows()[i].pictures[j];
        col()
            .w_full()
            .h_full()
            .gap(zoom_px(8.))
            .child(
                row()
                    .w_full()
                    .gap(zoom_px(10.))
                    .child(
                        title(picture.name.clone(), 14., p.txt)
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                    )
                    .child(
                        glyph_button("close-image", "Close image", "x")
                            .relative()
                            .children(self.mark("back"))
                            .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                    ),
            )
            .child(
                div().w_full().min_h_0().flex_1().child(
                    img(self.data.pictures[&key].clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .with_fallback(|| {
                            label("Image unavailable", 13., palette().muted).into_any_element()
                        }),
                ),
            )
    }
}
