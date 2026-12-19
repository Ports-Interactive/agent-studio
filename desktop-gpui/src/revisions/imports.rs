use super::*;

impl Revisions {
    pub(super) fn sync_accounts(&self, cx: &mut Context<Self>) {
        let Some(Dialog::Imports(d)) = &self.dialog else {
            return;
        };
        let options = d
            .catalog
            .filters(&d.fleet)
            .into_iter()
            .map(|row| {
                let option = Choice::new(row.id, row.label).detail(row.detail);
                if let Some(provider) = row.provider {
                    option.mark(provider.id())
                } else {
                    option
                }
            })
            .collect();
        self.account.update(cx, |picker, cx| {
            picker.set_options(options, d.catalog.active_filter(), cx);
            picker.set_disabled(d.catalog.is_empty(), cx);
        });
    }

    fn toggle_device(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Imports(d)) = &mut self.dialog else {
            return;
        };
        if !d.can_device || d.catalog.busy() || d.catalog.loading() {
            return;
        }
        // A selection, search or account filter from the private profile
        // cannot leak across the source boundary in either direction.
        d.device = !d.device;
        d.catalog = Catalog::default();
        self.account.update(cx, |p, cx| p.dismiss(cx));
        self.search
            .update(cx, |s, cx| s.set_value(String::new(), w, cx));
        self.reload(cx);
    }

    fn toggle_studio(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Imports(d)) = &mut self.dialog else {
            return;
        };
        d.catalog.toggle_studio();
        d.scroll.reset(d.catalog.visible().len());
        self.sync_accounts(cx);
        cx.notify();
    }
    fn toggle_visible(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Imports(d)) = &mut self.dialog else {
            return;
        };
        d.catalog.choose_visible();
        cx.notify();
    }

    fn toolbar(&self, d: &Import, width: Pixels, cx: &Context<Self>) -> Div {
        let p = palette();
        let narrow = width < ui_px(650.);
        let tiny = width < ui_px(430.);
        let search = row()
            .relative()
            .min_w_0()
            .flex_1()
            .min_h(controls::button_height())
            .gap(zoom_px(6.))
            .px(zoom_px(9.))
            .bg(rgba(token_rgba("input-bg")))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(8.))
            .in_focus(|e| e.border_color(rgb(p.accent_strong)))
            .children(self.marks.at("search"))
            .child(icon("search", 15., p.muted))
            .child(
                div().min_w_0().flex_1().child(
                    Input::new(&self.search)
                        .appearance(false)
                        .bordered(false)
                        .with_size(ControlSize::Size(ui_px(13.) / 0.875))
                        .aria_label("Search chats"),
                ),
            );
        let account = div()
            .relative()
            .min_w_0()
            .when(!tiny, |e| e.w(ui_px(if narrow { 160. } else { 240. })))
            .when(tiny, |e| e.w_full())
            .child(self.account.clone())
            .children(self.marks.at("account"));
        let reload = glyph_button("read-history", "Read the chats again", "refresh-cw")
            .relative()
            .children(self.marks.at("refresh"));
        let inactive = d.catalog.busy() || d.catalog.loading();
        let mut options = row().min_w_0().gap(zoom_px(8.)).flex_wrap().child(
            check(
                "studio-chats",
                "Show chats Agent Studio started",
                d.catalog.studio(),
                false,
            )
            .relative()
            .min_w_0()
            .children(self.marks.at("studio"))
            .on_click(cx.listener(|s, _, _, cx| s.toggle_studio(cx))),
        );
        if d.can_device {
            let device = check(
                "device-history",
                "Read terminal and Claude Desktop history",
                d.device,
                false,
            )
            .relative()
            .min_w_0()
            .children(self.marks.at("device"));
            options = options.child(if inactive {
                disabled(device)
            } else {
                device.on_click(cx.listener(|s, _, w, cx| s.toggle_device(w, cx)))
            });
        }
        let status = row()
            .min_w_0()
            .justify_between()
            .gap(zoom_px(6.))
            .child(options)
            .child(if inactive {
                disabled(reload)
            } else {
                reload.on_click(cx.listener(|s, _, _, cx| s.reload(cx)))
            });
        let group = if tiny {
            col()
                .w_full()
                .gap(zoom_px(8.))
                .child(search.w_full().flex_none())
                .child(account)
        } else {
            row()
                .gap(zoom_px(10.))
                .flex_1()
                .min_w_0()
                .child(search)
                .child(account)
        };
        if d.can_device || width < ui_px(808.) {
            col()
                .w_full()
                .gap(zoom_px(6.))
                .flex_none()
                .child(group.flex_none().w_full())
                .child(status.w_full())
        } else {
            row()
                .w_full()
                .gap(zoom_px(10.))
                .flex_none()
                .child(group)
                .child(status)
        }
    }

    fn list_head(&self, d: &Import, cx: &Context<Self>) -> Div {
        let c = &d.catalog;
        let (chosen, total) = c.selection();
        let all = check(
            "import-all",
            "Select all shown",
            total > 0 && chosen == total,
            chosen > 0 && chosen != total,
        )
        .relative()
        .children(self.marks.at("all"));
        let status = if c.loading() {
            let n = c.reading();
            if n == 0 {
                "Reading chats on this computer…".to_owned()
            } else {
                format!(
                    "Reading chats on this computer ({n} {} left)…",
                    if n == 1 { "place" } else { "places" }
                )
            }
        } else {
            count(c.visible().len())
        };
        row()
            .w_full()
            .min_w_0()
            .gap(zoom_px(8.))
            .px(zoom_px(8.))
            .justify_between()
            .flex_none()
            .flex_wrap()
            .child(if c.busy() || total == 0 {
                disabled(all)
            } else {
                all.on_click(cx.listener(|s, _, _, cx| s.toggle_visible(cx)))
            })
            .child(
                row()
                    .id("import-count")
                    .role(Role::Status)
                    .gap(zoom_px(6.))
                    .min_w_0()
                    .when(c.loading(), |e| {
                        e.child(spinning(!cx.reduce_motion(), palette().muted))
                    })
                    .child(label(status, 13., palette().muted).min_w_0()),
            )
    }

    fn import_row(&self, i: usize, compact: bool, cx: &Context<Self>) -> AnyElement {
        let Some(Dialog::Imports(d)) = &self.dialog else {
            return div().into_any_element();
        };
        let c = &d.catalog;
        let Some(index) = c.visible().get(i).copied() else {
            return div().into_any_element();
        };
        let Some(entry) = c.row(index) else {
            return div().into_any_element();
        };
        let p = palette();
        let existing = c.conversation(entry).map(str::to_owned);
        let chat = &entry.chat;
        let selected = c.chosen(entry);
        let check = command(
            ("import-check", index),
            format!("Import {}", chat.title),
            ButtonKind::Quiet,
        )
        .role(Role::CheckBox)
        .aria_toggled(toggled(selected, false))
        .relative()
        .flex_none()
        .size(if touch_controls() {
            controls::button_height()
        } else {
            control_px(23.)
        })
        .child(checkmark(selected, false))
        .children(self.marks.item("item", i));
        let marker = if !c.busy() && c.selectable(entry) {
            let key = chat.session.clone();
            check.on_click(cx.listener(move |s, _, _, cx| {
                if let Some(Dialog::Imports(d)) = &mut s.dialog
                    && d.catalog
                        .row(index)
                        .is_some_and(|item| item.chat.session == key)
                {
                    d.catalog.toggle(index);
                    cx.notify();
                }
            }))
        } else {
            disabled(check)
        };
        let mut details = vec![
            folder_name(&chat.path).to_owned(),
            chat.origin.label(entry.provider).to_owned(),
        ];
        if c.active_filter() == "all" {
            details.push(entry.account_label(&d.fleet));
        }
        if let Some(model) = &chat.model {
            details.push(studio_usage::format_model_name(model));
        }
        if chat.archived {
            details.push("Archived".to_owned());
        }
        let preview = chat.preview.clone();
        let folder = chat.path.clone();
        let mut info = col()
            .gap(zoom_px(3.))
            .flex_1()
            .min_w_0()
            .child(
                label(chat.title.clone(), 14., p.txt)
                    .font_weight(FontWeight::MEDIUM)
                    .w_full()
                    .truncate()
                    .id(("import-title", index))
                    .when(!preview.is_empty(), |e| {
                        e.tooltip(move |w, cx| Tooltip::new(preview.clone()).build(w, cx))
                    }),
            )
            .child(
                label(details.join("  ·  "), 13., p.muted)
                    .w_full()
                    .id(("import-detail", index))
                    .when(!folder.is_empty(), |e| {
                        e.tooltip(move |w, cx| Tooltip::new(folder.clone()).build(w, cx))
                    }),
            );
        if let Some(warning) = &chat.unavailable
            && existing.is_none()
        {
            let text = if chat.location.is_some() {
                format!("{warning} It can still be imported to read.")
            } else {
                warning.clone()
            };
            info = info.child(
                row()
                    .gap(zoom_px(5.))
                    .w_full()
                    .items_start()
                    .child(icon("triangle-alert", 12., token("warning")).mt(zoom_px(3.)))
                    .child(label(text, 13., token("warning")).min_w_0().flex_1()),
            );
        }
        let when = label(
            entry.time.map_or_else(String::new, |ms| (d.day)(ms)),
            13.,
            p.muted,
        )
        .flex_none()
        .whitespace_nowrap();
        let pending = c.busy();
        let done = existing.is_some();
        let action = existing.map(|chat_id| {
            let open = text_button(("open-imported", index), "Open", ButtonKind::Quiet)
                .relative()
                .children(self.marks.item("open", i));
            row()
                .gap(zoom_px(6.))
                .flex_none()
                .flex_wrap()
                .child(label(
                    if c.imported(entry) {
                        "Imported"
                    } else {
                        "In Agent Studio"
                    },
                    13.,
                    p.sub,
                ))
                .child(if pending {
                    disabled(open)
                } else {
                    open.on_click(cx.listener(move |s, _, _, cx| {
                        if s.dialog.as_ref().is_some_and(Dialog::can_close) {
                            s.close(cx);
                            cx.emit(RevisionEvent::Open(chat_id.clone()));
                        }
                    }))
                })
        });
        let base = row()
            .id(("import-row", index))
            .role(Role::ListItem)
            .w_full()
            .min_w_0()
            .px(zoom_px(if compact { 5. } else { 10. }))
            .py(zoom_px(8.))
            .gap(zoom_px(if compact { 6. } else { 10. }))
            .rounded(radius(8.))
            .when(done, |e| e.opacity(0.72))
            .hover(|e| e.bg(rgba(token_rgba("hover"))))
            .child(marker)
            .child(provider_mark(entry.provider.id(), None, 28.));
        if compact {
            base.child(info.child(when).children(action))
                .into_any_element()
        } else {
            base.child(info)
                .child(when)
                .children(action)
                .into_any_element()
        }
    }

    fn import_actions(&self, d: &Import, cx: &Context<Self>) -> Div {
        let c = &d.catalog;
        let progress = c.progress();
        let summary = if c.busy() {
            String::new()
        } else {
            progress.summary()
        };
        let main = if c.busy() {
            format!(
                "Importing {} of {}…",
                (progress.done + 1).min(progress.total),
                progress.total
            )
        } else {
            format!("Import {}", count(c.selected()))
        };
        let import = text_button("import-chats", main, ButtonKind::Primary)
            .relative()
            .children(self.marks.at("confirm"));
        let cancel = if c.busy() {
            let stop = text_button(
                "stop-import",
                if progress.stopping {
                    "Stopping…"
                } else {
                    "Stop after this chat"
                },
                ButtonKind::Secondary,
            )
            .relative()
            .children(self.marks.at("stop"));
            if progress.stopping {
                disabled(stop)
            } else {
                stop.on_click(cx.listener(|s, _, _, cx| {
                    if let Some(Dialog::Imports(d)) = &mut s.dialog {
                        d.catalog.stop_after_current();
                        cx.notify();
                    }
                }))
            }
        } else {
            text_button("dismiss-import", "Close", ButtonKind::Secondary)
                .relative()
                .children(self.marks.at("cancel"))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.dismiss(cx);
                }))
        };
        modal::buttons()
            .when(!summary.is_empty(), |e| {
                e.child(
                    label(summary, 13., palette().sub)
                        .id("import-summary")
                        .role(Role::Status)
                        .min_w(ui_px(140.))
                        .flex_1(),
                )
            })
            .child(cancel)
            .child(if c.busy() || c.loading() || c.selected() == 0 {
                disabled(import)
            } else {
                import.on_click(cx.listener(|s, _, _, cx| s.confirm(cx)))
            })
    }

    pub(super) fn import_body(
        &self,
        d: &Import,
        width: Pixels,
        room: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let c = &d.catalog;
        let compact = width < ui_px(650.);
        let p = palette();
        let panel = div()
            .id("import-list")
            .relative()
            .role(Role::List)
            .aria_label("Chats to import")
            .w_full()
            .min_h(ui_px(120.))
            .flex_1()
            .p(zoom_px(4.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(12.))
            .bg(rgb(p.sunken));
        let panel = if c.visible().is_empty() {
            panel.when(!c.loading(), |e| {
                e.child(
                    label(
                        if c.is_empty() {
                            "No chats found on this computer."
                        } else {
                            "No chats match."
                        },
                        14.,
                        p.muted,
                    )
                    .text_center()
                    .w_full()
                    .py(zoom_px(28.)),
                )
            })
        } else {
            let items = list(
                d.scroll.clone(),
                cx.processor(move |s, i, _, cx| s.import_row(i, compact, cx)),
            )
            .size_full();
            panel
                .child(items)
                .child(base::Scrollbar::vertical(&d.scroll))
        };
        let minimum = if width < ui_px(430.) {
            420.
        } else if d.can_device || width < ui_px(808.) {
            355.
        } else {
            300.
        };
        let mut body = col()
            .w_full()
            .min_w_0()
            .min_h(ui_px(minimum))
            .flex_1()
            .gap(zoom_px(if room < ui_px(500.) { 8. } else { 12. }))
            .child(self.toolbar(d, width, cx))
            .child(self.list_head(d, cx))
            .child(panel);
        if c.truncated() {
            body = body.child(label("Some places returned a partial list.", 13., p.muted));
        }
        if c.failures().next().is_some() {
            body = body.child(modal::error_banner(c.failures()));
        }
        body.child(self.import_actions(d, cx)).into_any_element()
    }
}

fn count(n: usize) -> String {
    format!("{n} {}", if n == 1 { "chat" } else { "chats" })
}

fn folder_name(path: &str) -> &str {
    path.rsplit(['\\', '/'])
        .find(|s| !s.is_empty())
        .unwrap_or("No folder")
}

fn toggled(on: bool, mixed: bool) -> Toggled {
    if mixed {
        Toggled::Mixed
    } else if on {
        Toggled::True
    } else {
        Toggled::False
    }
}
fn checkmark(on: bool, mixed: bool) -> Div {
    let p = palette();
    center()
        .size(control_px(16.))
        .rounded(radius(4.))
        .border_1()
        .flex_none()
        .border_color(rgb(if on || mixed { p.accent_strong } else { p.dim }))
        .when(on || mixed, |e| {
            e.bg(rgb(p.accent)).child(if mixed {
                div()
                    .w(control_px(9.))
                    .h(control_px(2.))
                    .bg(rgb(p.accent_fg))
                    .into_any_element()
            } else {
                icon("check", 13., p.accent_fg).into_any_element()
            })
        })
}
fn check(id: &'static str, name: &'static str, on: bool, mixed: bool) -> Stateful<Div> {
    command(id, name, ButtonKind::Quiet)
        .role(Role::CheckBox)
        .aria_toggled(toggled(on, mixed))
        .justify_start()
        .gap(zoom_px(8.))
        .min_h(controls::button_height())
        .px(zoom_px(4.))
        .child(checkmark(on, mixed))
        .child(label(name, 13., palette().sub).min_w_0())
}

#[cfg(test)]
mod tests {
    use super::{Toggled, folder_name, toggled};
    #[test]
    fn folder_names_follow_the_execution_platform_and_selection_reports_partial_rows() {
        assert_eq!(folder_name("C:\\office\\papers\\"), "papers");
        assert_eq!(folder_name("/home/one/project/"), "project");
        assert_eq!(folder_name(""), "No folder");
        assert_eq!(toggled(false, true), Toggled::Mixed);
        assert_eq!(toggled(false, false), Toggled::False);
        assert_eq!(toggled(true, false), Toggled::True);
    }
}
