use super::*;

impl Studio {
    pub(in crate::workspace) fn template_dialog(
        &self,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let ws = self.ws();
        let Some(d) = &ws.writing.templates else {
            return div();
        };
        let p = palette();
        let busy = d.busy.is_some();
        let small = width <= f32::from(zoom_px(650.));
        let short = height < f32::from(zoom_px(430.));
        let side = zoom_px(if small { 16. } else { 24. });
        let gap = zoom_px(if short { 8. } else { 14. });
        let mut header = row().w_full().gap(zoom_px(6.)).flex_none();
        if d.mode != PageMode::Library {
            header = header.child(self.template_glyph(
                "template-back",
                "Back to templates",
                "arrow-left",
                cx,
                Self::back_to_library,
            ));
        }
        header = header
            .child(
                label(d.title(), if small { 16. } else { 18. }, p.txt)
                    .font_weight(FontWeight::MEDIUM)
                    .min_w_0()
                    .flex_1()
                    .truncate(),
            )
            .child(self.template_glyph(
                "close-panel",
                "Close input templates",
                "x",
                cx,
                Self::dismiss_panel,
            ));
        let mut body = col().w_full().flex_none().gap(gap);
        let mut footer = row()
            .w_full()
            .border_t_1()
            .border_color(rgb(p.line))
            .pt(zoom_px(if short { 8. } else { 16. }))
            .flex_wrap()
            .flex_none()
            .justify_end()
            .gap(zoom_px(8.));
        let error = d
            .error
            .as_deref()
            .or_else(|| d.pattern.as_ref().err().map(String::as_str));
        match d.mode {
            PageMode::Library => {
                let rows = template::library(ws.store.meta.list("inputTemplates"));
                let mut any = false;
                match rows {
                    Err(e) => body = body.child(label(e, 13., p.alert)),
                    Ok(items) if items.is_empty() => {
                        body = body.child(
                            col()
                                .w_full()
                                .gap(zoom_px(10.))
                                .items_center()
                                .py(zoom_px(36.))
                                .child(icon("file-text", 28., p.dim))
                                .child(label("No templates yet", 14., p.muted)),
                        )
                    }
                    Ok(items) => {
                        any = true;
                        let filter = d.query.read(cx).value().to_lowercase();
                        body = body.child(
                            self.template_input(
                                "template-search",
                                "Find a template",
                                Input::new(&d.query)
                                    .disabled(busy)
                                    .aria_label("Find a template"),
                            ),
                        );
                        let mut list = col().w_full().gap(zoom_px(8.));
                        let mut found = false;
                        for (i, t) in items
                            .into_iter()
                            .filter(|v| v.name.to_lowercase().contains(&filter))
                            .enumerate()
                        {
                            found = true;
                            let count = template::parse(&t.body)
                                .map(|v| v.names.len())
                                .unwrap_or_default();
                            let record = Arc::new(t);
                            let apply = record.clone();
                            let change = record.clone();
                            let use_item = self
                                .composer_button(
                                    format!("template-use-{i}"),
                                    format!("Use {}", record.name),
                                    cx,
                                    move |s, w, cx| {
                                        s.template_mode(Some((*apply).clone()), true, w, cx)
                                    },
                                )
                                .flex_1()
                                .min_w_0()
                                .px(zoom_px(10.))
                                .py(zoom_px(9.))
                                .gap(zoom_px(9.))
                                .justify_start()
                                .child(icon("file-text", 18., p.muted))
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(zoom_px(1.))
                                        .child(title(record.name.clone(), 13., p.txt).truncate())
                                        .child(label(format!("{count} inputs"), 12., p.muted)),
                                );
                            let edit = self.template_glyph(
                                format!("template-edit-{i}"),
                                format!("Edit {}", record.name),
                                "pencil",
                                cx,
                                move |s, w, cx| {
                                    s.template_mode(Some((*change).clone()), false, w, cx)
                                },
                            );
                            let remove = self.template_glyph(
                                format!("template-delete-{i}"),
                                format!("Delete {}", record.name),
                                "trash",
                                cx,
                                move |s, _, cx| {
                                    if let Some(d) = &mut s.ws_mut().writing.templates {
                                        d.removing = Some((*record).clone());
                                        d.error = None;
                                    }
                                    cx.notify();
                                },
                            );
                            list = list.child(
                                row()
                                    .w_full()
                                    .flex_none()
                                    .pr(zoom_px(4.))
                                    .rounded(radius(10.))
                                    .border_1()
                                    .border_color(rgb(p.line))
                                    .bg(rgb(p.sheet))
                                    .child(use_item)
                                    .child(edit)
                                    .child(remove),
                            );
                        }
                        if !found {
                            list =
                                list.child(label("No templates match your search.", 13., p.muted));
                        }
                        body = body.child(list);
                    }
                }
                if let Some(item) = &d.removing {
                    footer = footer.child(
                        col()
                            .w_full()
                            .flex_none()
                            .gap(zoom_px(8.))
                            .p(zoom_px(10.))
                            .rounded(radius(10.))
                            .border_1()
                            .border_color(rgb(p.line))
                            .child(label(format!("Delete “{}”?", item.name), 14., p.txt))
                            .child(
                                row()
                                    .w_full()
                                    .flex_wrap()
                                    .gap(zoom_px(6.))
                                    .justify_end()
                                    .child(self.template_button(
                                        "template-no",
                                        "Cancel deletion",
                                        ButtonKind::Secondary,
                                        true,
                                        cx,
                                        |s, _, cx| {
                                            if let Some(d) = &mut s.ws_mut().writing.templates {
                                                d.removing = None;
                                            }
                                            cx.notify();
                                        },
                                    ))
                                    .child(self.template_button(
                                        "template-yes",
                                        if busy {
                                            "Deleting…"
                                        } else {
                                            "Delete template"
                                        },
                                        ButtonKind::Danger,
                                        true,
                                        cx,
                                        Self::save_template,
                                    )),
                            ),
                    );
                } else {
                    footer = footer
                        .child(self.template_button(
                            "template-close",
                            "Close",
                            ButtonKind::Secondary,
                            true,
                            cx,
                            Self::dismiss_panel,
                        ))
                        .child(
                            self.template_button(
                                "template-new",
                                "New template",
                                ButtonKind::Primary,
                                true,
                                cx,
                                |s, w, cx| s.template_mode(None, false, w, cx),
                            )
                            .when(!any, |b| b.track_focus(&d.first)),
                        );
                }
            }
            PageMode::Edit => {
                body = body
                    .child(
                        self.template_input(
                            "template-name",
                            "Template name",
                            Input::new(&d.name)
                                .disabled(busy)
                                .aria_label("Template name"),
                        ),
                    )
                    .child(
                        self.template_input(
                            "template-body",
                            "Template text",
                            Textarea::new(&d.body)
                                .disabled(busy)
                                .aria_label("Template text"),
                        ),
                    )
                    .child(row().child(self.template_button(
                        "template-add",
                        "Add input field",
                        ButtonKind::Secondary,
                        true,
                        cx,
                        Self::add_template_field,
                    )));
                if let Ok(pattern) = &d.pattern
                    && !pattern.names.is_empty()
                {
                    body = body.child(row().w_full().flex_wrap().gap(zoom_px(6.)).children(
                        pattern.names.iter().map(|name| {
                            label(name.clone(), 12., p.sub)
                                .px(zoom_px(8.))
                                .py(zoom_px(4.))
                                .rounded(radius(7.))
                                .bg(rgb(p.fill))
                        }),
                    ));
                }
                footer = footer
                    .child(self.template_button(
                        "template-cancel",
                        "Cancel",
                        ButtonKind::Secondary,
                        true,
                        cx,
                        Self::back_to_library,
                    ))
                    .child(self.template_button(
                        "template-save",
                        if busy { "Saving…" } else { "Save template" },
                        ButtonKind::Primary,
                        d.pattern.is_ok(),
                        cx,
                        Self::save_template,
                    ));
            }
            PageMode::Fill => {
                if let Ok(pattern) = &d.pattern {
                    for (i, (name, field)) in pattern.names.iter().zip(&d.values).enumerate() {
                        body = body.child(
                            self.template_input(
                                &format!("template-field-{i}"),
                                name,
                                Textarea::new(field)
                                    .min_h(zoom_px(64.))
                                    .aria_label(name.clone()),
                            ),
                        );
                    }
                }
                if let Some(value) = d.result(cx) {
                    let preview = template::append(ws.drafts.text(&ws.key()), &value);
                    body = body.child(
                        col()
                            .w_full()
                            .flex_none()
                            .gap(zoom_px(8.))
                            .border_t_1()
                            .border_color(rgb(p.line))
                            .pt(zoom_px(14.))
                            .child(
                                label("Message preview", 11., p.muted)
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .rounded(radius(9.))
                                    .px(zoom_px(12.))
                                    .py(zoom_px(10.))
                                    .border_1()
                                    .border_color(rgb(p.line))
                                    .bg(rgba(token_rgba("hover")))
                                    .text_size(ui_px(13.))
                                    .line_height(ui_px(13. * 1.5))
                                    .text_color(rgb(p.txt))
                                    .max_h(zoom_px(220.))
                                    .id("template-preview")
                                    .overflow_y_scroll()
                                    .child(preview),
                            ),
                    );
                }
                footer = footer
                    .child(self.template_button(
                        "template-cancel",
                        "Cancel",
                        ButtonKind::Secondary,
                        true,
                        cx,
                        Self::back_to_library,
                    ))
                    .child(
                        self.template_button(
                            "template-insert",
                            "Insert into message",
                            ButtonKind::Primary,
                            d.valid(cx),
                            cx,
                            Self::insert_template,
                        )
                        .when(d.values.is_empty(), |b| b.track_focus(&d.first)),
                    );
            }
        }
        let panel = col()
            .id("template-window")
            .role(Role::Dialog)
            .aria_label(d.title())
            .relative()
            .occlude()
            .size_full()
            .overflow_hidden()
            .rounded(radius(16.))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .bg(rgb(p.overlay))
            .shadow_xl()
            .px(side)
            .py(zoom_px(if short {
                9.
            } else if small {
                16.
            } else {
                20.
            }))
            .gap(gap)
            .child(header)
            .child(
                col()
                    .id("template-list")
                    .mx(zoom_px(-6.))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&d.scroll)
                    // Keep the focus outline inside the scroll clip.
                    .px(zoom_px(6.))
                    .py(zoom_px(6.))
                    .child(body),
            )
            .when_some(error, |layer, message| {
                layer.child(label(message.to_owned(), 13., p.alert))
            })
            .child(footer);
        center()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(token_rgba("backdrop")))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("template-dismiss")
                    .on_click(cx.listener(|s, _, w, cx| s.dismiss_panel(w, cx))),
            )
            .child(
                div()
                    .w(
                        px((width - f32::from(zoom_px(if small { 24. } else { 32. }))).max(1.))
                            .min(ui_px(640.)),
                    )
                    .h(
                        px((height - f32::from(zoom_px(if small { 24. } else { 40. }))).max(1.))
                            .min(if small { px(height) } else { ui_px(740.) }),
                    )
                    .child(if self.motion {
                        panel
                            .with_animation(
                                "template-open",
                                Animation::new(Duration::from_millis(150)),
                                |v, t| v.opacity(t),
                            )
                            .into_any_element()
                    } else {
                        panel.into_any_element()
                    }),
            )
    }
    fn template_input(&self, id: &str, name: &str, field: impl IntoElement) -> Div {
        col()
            .w_full()
            .gap(zoom_px(6.))
            .flex_none()
            .child(label(name.to_owned(), 12., palette().sub).font_weight(FontWeight::MEDIUM))
            .child(
                div()
                    .w_full()
                    .relative()
                    .when_some(self.ws().inspect.as_ref(), |d, p| {
                        d.child(p.bounds(id.to_owned().into()))
                    })
                    .child(field),
            )
    }
    fn template_glyph(
        &self,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        icon_name: &'static str,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let name = name.into();
        let enabled = self
            .ws()
            .writing
            .templates
            .as_ref()
            .is_some_and(|d| d.busy.is_none());
        self.composer_button(id, name.clone(), cx, move |s, w, cx| {
            if enabled {
                run(s, w, cx);
            }
        })
        .size(controls::button_height())
        .flex_none()
        .child(icon(icon_name, 16., palette().sub))
        .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
        .when(!enabled, |button| {
            button
                .cursor_default()
                .opacity(0.48)
                .tab_stop(false)
                .aria_disabled(true)
        })
    }
    fn template_button(
        &self,
        id: &'static str,
        name: &'static str,
        kind: ButtonKind,
        valid: bool,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let enabled = valid
            && self
                .ws()
                .writing
                .templates
                .as_ref()
                .is_some_and(|d| d.busy.is_none());
        controls::text_button(id, name, kind)
            .relative()
            .when_some(self.ws().inspect.as_ref(), |d, p| {
                d.child(p.bounds(id.into()))
            })
            .when(!enabled, |button| {
                button
                    .cursor_default()
                    .opacity(0.48)
                    .tab_stop(false)
                    .aria_disabled(true)
            })
            .when(enabled, |button| {
                button.on_click(cx.listener(move |s, _, w, cx| {
                    if s.ws().panel == Some(Panel::Templates) {
                        run(s, w, cx);
                    }
                    cx.stop_propagation();
                }))
            })
    }
}
