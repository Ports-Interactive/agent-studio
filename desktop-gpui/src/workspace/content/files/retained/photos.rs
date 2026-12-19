use super::*;
impl Studio {
    pub(in crate::workspace::content::files) fn single_picture(
        &self,
        tile: &Tile,
        cx: &Context<Self>,
    ) -> Div {
        let dimensions = tile
            .file
            .width
            .zip(tile.file.height)
            .filter(|(w, h)| *w > 0 && *h > 0)
            .or_else(|| {
                match self
                    .ws()
                    .content
                    .previews
                    .borrow()
                    .slots
                    .get(&Item::new(tile))
                {
                    Some(State::Pixelated(stamps)) => Some(stamps.size),
                    Some(State::Ready((_, size))) => Some(*size),
                    _ => None,
                }
            });
        let (w, h) = dimensions.unwrap_or((160, 120));
        let aspect = w as f32 / h as f32;
        let width = if w < 64 && h < 64 { 64. } else { w as f32 };
        let p = palette();
        let width = zoom_px(width.min(320. * aspect));
        let frame_width = width.max(ui_px(84.)) + zoom_px(10.);
        let card = col()
            .id(format!("figure-{}", tile.source.control(tile.slot)))
            .w_full()
            .max_w(frame_width)
            .min_w_0()
            .gap(zoom_px(4.))
            .p(zoom_px(4.))
            .items_start()
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(6.))
            .bg(rgb(p.sheet))
            .hover(|d| d.border_color(rgba(token_rgba("border-hover"))))
            .child(
                div()
                    .w_full()
                    .max_w(width)
                    .child(self.inline_picture(tile, aspect, false, cx)),
            )
            .child(
                label(tile.label(), 10., p.muted)
                    .w_full()
                    .line_height(ui_px(15.)),
            );
        div().w_full().min_w_0().child(card)
    }

    pub(in crate::workspace::content::files) fn inline_picture(
        &self,
        tile: &Tile,
        aspect: f32,
        gallery: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let previews = self.ws().content.previews.clone();
        let key = Item::new(tile);
        let source = tile.source.clone();
        let slot = tile.slot;
        let name = format!("{} · {}", tile.file.name, tile.label());
        let contents = match previews.borrow().slots.get(&key) {
            Some(State::Pixelated(stamps)) => stamps.clone().draw().into_any_element(),
            Some(State::Ready((pic, _))) => img(pic.clone())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .rounded(radius(4.))
                .with_fallback(|| icon("circle-alert", 18., palette().orange).into_any_element())
                .into_any_element(),
            Some(State::Failed(error)) => {
                let problem = error.clone();
                let retry = key.clone();
                self.action(
                    format!("retry-{}", source.control(slot)),
                    "Retry",
                    cx,
                    move |s, _, _| {
                        s.ws().content.previews.borrow_mut().slots.remove(&retry);
                    },
                )
                .min_w_0()
                .gap(zoom_px(4.))
                .p(zoom_px(4.))
                .child(icon("rotate-ccw", 14., p.sub))
                .child(label("Retry", 11., p.sub).min_w_0().truncate())
                .tooltip(move |w, cx| Tooltip::new(problem.clone()).build(w, cx))
                .into_any_element()
            }
            _ => spinning(self.motion, p.muted).into_any_element(),
        };
        let button = self
            .action_base(
                source.control(slot),
                format!("Open image {name}"),
                cx,
                move |s, w, cx| source.open(s, slot, w, cx),
            )
            .absolute()
            .inset_0()
            .overflow_hidden()
            .items_center()
            .justify_center()
            .rounded(radius(4.))
            .when(gallery, |d| d.bg(rgba(p.hover)))
            .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius(4.))
                    .overflow_hidden()
                    .bg(checkerboard(rgba(p.hover), 8. * zoom()))
                    .child(contents),
            )
            .when(gallery, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(radius(4.))
                        .border_1()
                        .border_color(transparent_black())
                        .hover(|d| d.border_color(rgba(token_rgba("border-hover")))),
                )
            });
        div()
            .w_full()
            .min_w_0()
            .flex_none()
            .aspect_ratio(aspect)
            .relative()
            .child(button)
            .child(watch(key, previews, false))
    }
}
