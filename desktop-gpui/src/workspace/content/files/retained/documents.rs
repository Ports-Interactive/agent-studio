use super::*;

fn format(kind: &str) -> &str {
    match kind {
        "text/markdown" => "Markdown",
        "text/csv" => "CSV",
        "text/tab-separated-values" => "TSV",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "XLSX",
        "application/vnd.ms-excel.sheet.macroEnabled.12" => "XLSM",
        _ => kind,
    }
}

impl Studio {
    pub(in crate::workspace::content::files) fn page_preview(
        &self,
        tile: Tile,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let previews = self.ws().content.previews.clone();
        let key = Item::new(&tile);
        let slot = tile.slot;
        let id = tile.source.control(slot);
        let status = previews.borrow();
        let old_height = status.heights.get(&key).copied().unwrap_or(zoom_px(60.));
        let mut detail = format(&key.kind).to_owned();
        let mut ready = false;
        let content = match status.slots.get(&key) {
            Some(State::Document(text)) => {
                ready = true;
                // This inert beginning has no external links, remote images or
                // console commands. Interactions belong to the expanded page.
                let source = tile.source.clone();
                col()
                    .relative()
                    .w_full()
                    .min_w_0()
                    .min_h(zoom_px(60.))
                    .max_h(zoom_px(280.))
                    .bg(rgb(p.bg))
                    .rounded(radius(4.))
                    .overflow_hidden()
                    .pt(zoom_px(12.))
                    .px(zoom_px(16.))
                    .child(
                        crate::prose::offline(
                            format!("head-{id}"),
                            text.clone(),
                            false,
                            self.chat_size,
                        )
                        .flex_none(),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(zoom_px(64.))
                            .max_h_full()
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(rgb(p.bg).alpha(0.), 0.),
                                linear_color_stop(rgb(p.bg), 1.),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .occlude()
                            .cursor_pointer()
                            .id(format!("read-{id}"))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                cx.stop_propagation();
                                source.open(s, slot, w, cx);
                            })),
                    )
            }
            Some(State::Table(table, scroll)) => {
                ready = true;
                detail.push_str(" · ");
                detail.push_str(&table.detail);
                let source = tile.source.clone();
                div().w_full().min_w_0().child(
                    table
                        .draw(&id, scroll)
                        .id(format!("read-{id}"))
                        .cursor_pointer()
                        .on_click(cx.listener(move |s, _, w, cx| {
                            cx.stop_propagation();
                            source.open(s, slot, w, cx);
                        })),
                )
            }
            Some(State::Failed(error)) => {
                let retry = key.clone();
                row()
                    .gap(zoom_px(6.))
                    .justify_center()
                    .min_h(old_height)
                    .w_full()
                    .min_w_0()
                    .px(zoom_px(6.))
                    .child(label(error.to_owned(), 11., p.orange).min_w_0())
                    .child(
                        self.action(format!("retry-{id}"), "Retry", cx, move |s, _, _| {
                            s.ws().content.previews.borrow_mut().slots.remove(&retry);
                        })
                        .flex_none()
                        .h(control_px(if touch_controls() { 36. } else { 28. }))
                        .px(zoom_px(6.))
                        .gap(zoom_px(4.))
                        .child(icon("rotate-ccw", 13., p.sub))
                        .child(label("Retry", 11., p.sub)),
                    )
            }
            _ => row()
                .w_full()
                .h(old_height)
                .justify_center()
                .child(spinning(self.motion, p.muted)),
        };
        drop(status);
        detail.push_str(" · ");
        detail.push_str(&crate::history::file_size(tile.file.bytes));
        let glyph = if key.preview == Kind::Document {
            "file-text"
        } else {
            "sheet"
        };
        let source = tile.source;
        let name = tile.file.name;
        let bar = row()
            .w_full()
            .min_w_0()
            .gap(zoom_px(4.))
            .child(icon(glyph, 13., p.muted))
            .child(
                label(name.clone(), 10., p.muted)
                    .min_w_0()
                    .truncate()
                    .max_w(ui_px(320.)),
            )
            .child(fill_space())
            .child(label(detail, 10., p.muted).min_w_0().truncate())
            .child(
                self.action(id.clone(), format!("Expand {name}"), cx, move |s, w, cx| {
                    source.open(s, slot, w, cx)
                })
                .h(control_px(if touch_controls() { 36. } else { 22. }))
                .px(zoom_px(if touch_controls() { 12. } else { 6. }))
                .child(icon("maximize-2", 13., p.muted)),
            );
        div().w_full().min_w_0().child(
            col()
                .id(format!("card-{id}"))
                .w_full()
                .min_w_0()
                .gap(zoom_px(4.))
                .p(zoom_px(4.))
                .rounded(radius(6.))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.sheet))
                .hover(|d| d.border_color(rgba(token_rgba("border-hover"))))
                .child(content.relative().child(watch(key, previews, ready)))
                .child(bar),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Arrival, Kind};
    use serde_json::json;
    #[test]
    fn a_document_head_keeps_the_whole_size_and_accepts_only_typed_records() {
        let record = json!({"text":"# Header","bytes":74000,"complete":false});
        assert!(
            matches!(Arrival::decode(Kind::Document,"text/markdown",74000,record.clone()),Ok(Arrival::Document(s)) if s=="# Header")
        );
        assert!(Arrival::decode(Kind::Document, "text/markdown", 7, record).is_err());
        assert!(
            Arrival::decode(
                Kind::Document,
                "text/markdown",
                1,
                json!({"text":1,"bytes":1,"complete":true})
            )
            .is_err()
        );
    }
}
