use super::*;

impl Revisions {
    fn actions(
        &self,
        cancel: &'static str,
        primary: &'static str,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Div {
        let close = text_button("dismiss-revision", cancel, ButtonKind::Secondary)
            .relative()
            .children(self.marks.at("cancel"));
        let main = text_button("confirm-revision", primary, ButtonKind::Primary)
            .relative()
            .children(self.marks.at("confirm"));
        buttons()
            .child(if self.dialog.as_ref().is_some_and(Dialog::can_close) {
                close.on_click(cx.listener(|s, _, _, cx| {
                    s.dismiss(cx);
                }))
            } else {
                disabled(close)
            })
            .child(if enabled {
                main.on_click(cx.listener(|s, _, _, cx| s.confirm(cx)))
            } else {
                disabled(main)
            })
    }

    fn rewind_body(&self, d: &Rewind, cx: &Context<Self>) -> AnyElement {
        let p = palette();
        let count = d
            .options
            .iter()
            .find(|v| v.id == d.selected)
            .map_or(0, |v| v.count);
        col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(18.))
            .child(
                col()
                    .relative()
                    .w_full()
                    .min_w_0()
                    .gap(zoom_px(7.))
                    .child(label("Rewind to message", 13., p.sub).font_weight(FontWeight::MEDIUM))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .min_w_0()
                            .child(self.picker.clone())
                            .children(self.marks.at("messages")),
                    ),
            )
            .child(
                label(
                    if count == 0 {
                        "No messages to rewind.".to_string()
                    } else {
                        format!(
                            "{count} {} will be set aside. Files stay unchanged.",
                            if count == 1 { "message" } else { "messages" }
                        )
                    },
                    14.,
                    p.muted,
                )
                .id("rewind-count")
                .role(Role::Status),
            )
            .when_some(d.error.as_ref(), |v, e| {
                v.child(error_banner(std::iter::once(e.as_str())))
            })
            .child(self.actions(
                "Cancel",
                if d.busy { "Rewinding…" } else { "Rewind" },
                !d.busy && count > 0,
                cx,
            ))
            .into_any_element()
    }

    fn files_body(&self, d: &FileDialog, cx: &Context<Self>) -> AnyElement {
        let p = palette();
        let (primary, enabled) = match d.pending {
            Some(FileAction::Check) => ("Undo edits", false),
            Some(FileAction::Apply) => ("Restoring…", false),
            Some(FileAction::Save) => ("Saving…", false),
            None if d.undone => ("Save status", true),
            None if d.files.is_empty() => ("Check again", true),
            None => ("Undo edits", true),
        };
        let mut body = col().w_full().min_w_0().gap(zoom_px(18.)).child(label(
            "Created files are removed. Shell commands and external actions cannot be undone.",
            14.,
            p.muted,
        ));
        if d.pending == Some(FileAction::Check) {
            body = body.child(
                row()
                    .id("undo-check")
                    .role(Role::Status)
                    .gap(zoom_px(8.))
                    .child(spinning(!cx.reduce_motion(), p.muted))
                    .child(
                        label("Checking files on the execution computer…", 14., p.muted)
                            .min_w_0()
                            .flex_1(),
                    ),
            );
        }
        if !d.files.is_empty() {
            let h = (ui_px(21.) * d.files.len() as f32 + zoom_px(16.)).min(ui_px(220.));
            let rows = list(
                self.paths.clone(),
                cx.processor(|s, i: usize, _, _| {
                    let Some(Dialog::Files(dialog)) = &s.dialog else {
                        return div().into_any_element();
                    };
                    let Some(path) = dialog.files.get(i) else {
                        return div().into_any_element();
                    };
                    label(path.clone(), 13., palette().txt)
                        .font_family(code_font())
                        .w_full()
                        .min_w_0()
                        .py(zoom_px(1.))
                        .px(zoom_px(12.))
                        .into_any_element()
                }),
            )
            .size_full();
            body = body.child(
                div()
                    .id("undo-paths")
                    .relative()
                    .role(Role::List)
                    .aria_label("Files to restore")
                    .h(h)
                    .w_full()
                    .py(zoom_px(7.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded(radius(8.))
                    .bg(rgb(p.sheet))
                    .overflow_hidden()
                    .child(rows)
                    .child(base::Scrollbar::vertical(&self.paths)),
            );
        }
        if d.undone {
            body = body.child(
                label("These edits have been undone.", 14., p.sub)
                    .id("already-undone")
                    .role(Role::Status),
            );
        }
        body.when_some(d.error.as_ref(), |v, e| {
            v.child(error_banner(std::iter::once(e.as_str())))
        })
        .child(self.actions(
            if d.undone { "Close" } else { "Cancel" },
            primary,
            enabled,
            cx,
        ))
        .into_any_element()
    }

    fn modal(&self, w: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let dialog = self.dialog.as_ref()?;
        let p = palette();
        let visible = w.fully_visible_bounds();
        let (width, height) = (visible.size.width, visible.size.height);
        let wide = matches!(dialog, Dialog::Imports(_));
        let compact = width < ui_px(520.) || height < ui_px(455.);
        let edge = zoom_px(if compact { 8. } else { 16. });
        let room = (height - zoom_px(if compact { 16. } else { 48. })).max(px(1.));
        let room = if wide { room.min(ui_px(720.)) } else { room };
        let span = (width - edge * 2.)
            .min(ui_px(if wide { 940. } else { 560. }))
            .max(px(1.));
        let title_text = dialog.title();
        let close = glyph_button(
            "close-revision",
            format!("Close {}", title_text.to_lowercase()),
            "x",
        )
        .relative()
        .children(self.marks.at("close"));
        let content = match dialog {
            Dialog::Imports(d) => self.import_body(d, span, room, cx),
            Dialog::Rewind(d) => self.rewind_body(d, cx),
            Dialog::Files(d) => self.files_body(d, cx),
        };
        let panel = col()
            .id("revision-dialog")
            .relative()
            .role(Role::Dialog)
            .aria_label(title_text)
            .occlude()
            .tab_group()
            .track_focus(&self.focus)
            .tab_stop(false)
            .bg(rgb(p.overlay))
            .rounded(radius(16.))
            .border_1()
            .border_color(rgb(p.strong))
            .shadow_lg()
            .w(span)
            .max_h(room)
            .when(wide, |d| d.h(room))
            .px(zoom_px(if compact { 12. } else { 24. }))
            .py(zoom_px(if compact { 12. } else { 22. }))
            .gap(zoom_px(if compact { 10. } else { 18. }))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    s.dismiss(cx);
                    w.prevent_default();
                    cx.stop_propagation();
                } else if e.keystroke.key == "enter"
                    && s.focus.is_focused(w)
                    && !matches!(s.dialog, Some(Dialog::Imports(_)))
                {
                    s.confirm(cx);
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(
                row()
                    .w_full()
                    .flex_none()
                    .gap(zoom_px(12.))
                    .child(title(title_text, 18., p.txt).min_w_0().flex_1())
                    .child(if dialog.can_close() {
                        close.on_click(cx.listener(|s, _, _, cx| {
                            s.dismiss(cx);
                        }))
                    } else {
                        disabled(close)
                    }),
            )
            .child(
                col()
                    .id("revision-body")
                    .w_full()
                    .min_h_0()
                    .min_w_0()
                    .when(wide, |d| d.flex_1())
                    .overflow_y_scroll()
                    .child(content),
            );
        let backdrop = div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(token_rgba("backdrop")))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    s.dismiss(cx);
                    cx.stop_propagation();
                }),
            );
        let overlay = center().w(width).h(height).child(backdrop).child(panel);
        Some(
            deferred(anchored().position(visible.origin).child(appear(
                overlay,
                "revision-overlay",
                !cx.reduce_motion(),
            )))
            // Shared ChoicePicker popups paint at priority 2.
            .with_priority(1)
            .into_any_element(),
        )
    }
}

impl Render for Revisions {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.pending_focus) {
            if self.visible() {
                self.restore = w.focused(cx);
                self.focus.focus(w, cx);
                if matches!(self.dialog, Some(Dialog::Imports(_))) && !touch_controls() {
                    self.search.update(cx, |s, cx| s.focus(w, cx));
                }
            } else if let Some(handle) = self.restore.take() {
                handle.focus(w, cx);
            }
        }
        div().absolute().w_0().h_0().children(self.modal(w, cx))
    }
}

pub(super) fn buttons() -> Div {
    row()
        .w_full()
        .gap(zoom_px(8.))
        .flex_none()
        .flex_wrap()
        .justify_end()
        .border_t_1()
        .border_color(rgb(palette().line))
        .pt(zoom_px(16.))
}

pub(super) fn error_banner<'a>(errors: impl Iterator<Item = &'a str>) -> Stateful<Div> {
    col()
        .id("revision-errors")
        .role(Role::Alert)
        .w_full()
        .min_w_0()
        .gap(zoom_px(4.))
        .max_h(ui_px(120.))
        .overflow_y_scroll()
        .px(zoom_px(12.))
        .py(zoom_px(9.))
        .rounded(radius(8.))
        .bg(rgba(token_rgba("danger-soft")))
        .border_1()
        .border_color(rgba(token_rgba("danger-border")))
        .children(errors.map(|e| {
            label(e.to_owned(), 13., token("danger"))
                .flex_none()
                .w_full()
        }))
}
