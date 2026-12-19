use super::*;

pub(super) enum Dialog {
    Jobs,
    Delete(Remove),
}

pub(super) struct Remove {
    pub computer: String,
    pub screen: String,
    pub busy: bool,
    pub error: Option<String>,
    title: String,
    host: String,
    environment: String,
}

impl Remove {
    fn allowed(&self, model: &Controller) -> bool {
        model.shelf(&self.computer).is_some_and(|s| {
            s.computer.online
                && !s.saving
                && s.screen(&self.screen).is_some_and(|page| {
                    page.environment_id == self.environment && page.title == self.title
                })
        })
    }
}

impl Library {
    fn present(&mut self, dialog: Dialog, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_drag();
        self.menu = None;
        self.focus_next = None;
        self.focus_name = false;
        if self.modal.is_none() {
            self.back = w.focused(cx);
        }
        self.modal_focus.focus(w, cx);
        self.modal = Some(dialog);
        self.job_scroll = ListState::new(0, ListAlignment::Top, px(160.));
        self.output.clear();
        self.pending.retain(|_, p| *p != Purpose::Jobs);
        self.drain(false, cx);
    }

    /// Reads the selected host's current jobs without starting or stopping a job.
    pub fn show_jobs(
        &mut self,
        computer: &str,
        screen: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.modal, Some(Dialog::Delete(_))) {
            return;
        }
        if let Err(message) = self.model.show_jobs(computer, screen) {
            cx.emit(LibraryEvent::Flash(message));
            return;
        }
        self.present(Dialog::Jobs, w, cx);
    }

    /// Present a confirmation for this exact page and execution environment.
    pub fn delete(&mut self, computer: &str, screen: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            return;
        }
        let Some(host) = self.model.shelf(computer).filter(|s| s.computer.online) else {
            cx.emit(LibraryEvent::Flash("This computer is offline.".into()));
            return;
        };
        let Some(page) = host.screen(screen) else {
            cx.emit(LibraryEvent::Flash(
                "This screen is no longer on this computer.".into(),
            ));
            return;
        };
        let remove = Remove {
            computer: computer.into(),
            screen: screen.into(),
            busy: false,
            error: None,
            title: page.title.clone(),
            host: host.computer.name.clone(),
            environment: page.environment_id.clone(),
        };
        self.present(Dialog::Delete(remove), w, cx);
    }

    fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Delete(remove)) = &mut self.modal else {
            return;
        };
        if remove.busy || !remove.allowed(&self.model) {
            return;
        }
        let edit = Edit::Delete {
            screen: remove.screen.clone(),
        };
        match self.model.change(&remove.computer, edit) {
            Ok(()) => {
                remove.busy = true;
                remove.error = None;
                self.drain(true, cx);
            }
            Err(message) => {
                remove.error = Some(message);
                cx.notify();
            }
        }
    }

    pub fn close_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(&self.modal,Some(Dialog::Delete(r)) if r.busy) {
            return;
        }
        if self.modal.take().is_none() {
            return;
        }
        self.model.close_jobs();
        self.pending.retain(|_, p| *p != Purpose::Jobs);
        if let Some(back) = self.back.take() {
            back.focus(w, cx);
        }
        self.drain(false, cx);
    }

    pub(super) fn sync_dialog(&mut self, cx: &mut Context<Self>) {
        if matches!(self.modal, Some(Dialog::Jobs)) && self.model.jobs().is_none() {
            self.modal = None;
            self.back = None;
        }
        self.output.update(&mut self.model);
        let count = self.model.jobs().map_or(0, |j| j.jobs.len());
        if count != self.job_scroll.item_count() {
            let top = self.job_scroll.logical_scroll_top();
            self.job_scroll.reset(count);
            if top.item_ix < count {
                self.job_scroll.scroll_to(top);
            }
        }
        // Only tick while a visible duration actually moves. The controller
        // schedules its own output waits independently of this display clock.
        let ticking = self.visible
            && !self.suspended
            && self
                .model
                .jobs()
                .is_some_and(|j| j.online && j.jobs.iter().any(Job::running));
        if !ticking {
            self.clock = None;
        } else if self.clock.is_none() {
            self.clock = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = weak.update(cx, |s, cx| {
                    s.clock = None;
                    s.sync_dialog(cx);
                    cx.notify();
                });
            }));
        }
    }

    fn select_job(&mut self, id: &str, cx: &mut Context<Self>) {
        if self
            .model
            .jobs()
            .is_some_and(|j| j.selected.as_deref() == Some(id) && j.output_error.is_none())
        {
            return;
        }
        match self.model.select_job(id) {
            Ok(()) => {
                self.output.clear();
                self.drain(false, cx);
            }
            Err(message) => cx.emit(LibraryEvent::Flash(message)),
        }
    }

    fn job_row(&self, i: usize, cx: &Context<Self>) -> AnyElement {
        let Some(jobs) = self.model.jobs() else {
            return div().into_any_element();
        };
        let Some(job) = jobs.jobs.get(i) else {
            return div().into_any_element();
        };
        let id = job.id.clone();
        let selected = jobs.selected.as_ref() == Some(&id);
        let p = palette();
        let args = job.arguments();
        let tone = if job.running() {
            p.accent_text
        } else if job.failed() {
            token("danger")
        } else {
            p.muted
        };
        let mut state = format!("{} · {}", job.outcome(), job.duration(millis()));
        if let Some(place) = &job.place
            && !place.is_empty()
        {
            state.push_str(" · ");
            state.push_str(place);
        }
        let hint = [job.label.clone(), args.clone(), state.clone()]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let action = command(("screen-job", i), hint.clone(), ButtonKind::Quiet)
            .relative()
            .aria_selected(selected)
            .w_full()
            .min_w_0()
            .flex_col()
            .items_start()
            .gap(zoom_px(2.))
            .py(zoom_px(8.))
            .px(zoom_px(10.))
            .rounded(radius(10.))
            .border_1()
            .border_color(transparent_black())
            .when(selected, |d| {
                d.bg(rgba(token_rgba("selected"))).border_color(rgb(p.line))
            })
            .children(self.marks.item("job", i))
            .child(
                label(job.label.clone(), 13., p.txt)
                    .w_full()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM),
            )
            .when(!args.is_empty(), |d| {
                d.child(
                    label(args, 11.5, p.muted)
                        .font_family(code_font())
                        .w_full()
                        .truncate(),
                )
            })
            .child(
                row()
                    .w_full()
                    .gap(zoom_px(5.))
                    .when(job.running(), |d| {
                        d.child(spinning(!cx.reduce_motion(), tone).size(control_px(12.)))
                    })
                    .child(label(state, 11.5, tone).min_w_0().flex_1().truncate()),
            )
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx));
        let action = if jobs.online {
            action.on_click(cx.listener(move |s, _, _, cx| s.select_job(&id, cx)))
        } else {
            inactive(action)
        };
        div()
            .w_full()
            .pb(zoom_px(3.))
            .child(action)
            .into_any_element()
    }

    fn job_tools(&self, job: &Job, enabled: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let id = job.id.clone();
        let stamp = job.started_at.clone();
        let running = job.running();
        let (name, glyph, key) = if running {
            ("Stop", "square", "stop")
        } else {
            ("Remove", "trash", "forget")
        };
        let action = command("screen-job-action", name, ButtonKind::Secondary)
            .min_h(controls::button_height())
            .gap(zoom_px(6.))
            .px(zoom_px(12.))
            .flex_none()
            .children(self.marks.at(key))
            .child(icon(glyph, 13., p.txt))
            .child(name);
        let action = if enabled {
            action.on_click(cx.listener(move |s, _, _, cx| {
                let result = if running {
                    s.model.stop(&id)
                } else {
                    s.model.forget(&id)
                };
                if let Err(e) = result {
                    cx.emit(LibraryEvent::Flash(e));
                }
                s.drain(false, cx);
            }))
        } else {
            inactive(action)
        };
        row()
            .w_full()
            .flex_none()
            .gap(zoom_px(8.))
            .child(
                label(self.output.started.clone(), 12.5, p.muted)
                    .id("screen-job-started")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .tooltip(move |w, cx| Tooltip::new(stamp.clone()).build(w, cx)),
            )
            .child(
                glyph_button("copy-screen-output", "Copy output", "copy")
                    .children(self.marks.at("copy"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let Some(jobs) = s.model.jobs() {
                            crate::clipboard::write(&jobs.output.text(), cx, |_, copied, cx| {
                                cx.emit(LibraryEvent::Copied(copied));
                            });
                        }
                    })),
            )
            .child(action)
    }

    fn jobs_body(&self, width: Pixels, height: Pixels, cx: &Context<Self>) -> Div {
        let mut body = col().w_full().flex_1().min_h_0().gap(zoom_px(12.));
        let Some(panel) = self.model.jobs() else {
            return body;
        };
        if let Some(error) = panel.list_error.as_ref() {
            body = body.child(error_banner("screen-list-error", error, height));
        } else if !panel.online {
            body = body.child(error_banner(
                "screen-offline",
                "This computer is offline.",
                height,
            ));
        }
        if panel.jobs.is_empty() {
            if panel.listed || panel.list_error.is_none() {
                body = body.child(label(
                    if panel.listed {
                        "No jobs"
                    } else {
                        "Loading…"
                    },
                    13.,
                    palette().sub,
                ));
            }
            return body;
        }
        let stacked = width <= ui_px(700.) && height > ui_px(275.);
        let list = list(
            self.job_scroll.clone(),
            cx.processor(|s, i, _, cx| s.job_row(i, cx)),
        )
        .size_full();
        let choices = div()
            .id("screen-job-choices")
            .role(Role::List)
            .aria_label("Jobs of this screen")
            .relative()
            .min_h_0()
            .overflow_hidden()
            .when(stacked, |d| d.w_full().h(relative(0.30)).min_h(ui_px(120.)))
            .when(!stacked, |d| d.h_full().w(ui_px(280.).min(width * 0.4)))
            .child(list)
            .child(base::Scrollbar::vertical(&self.job_scroll));
        let mut output = col()
            .id("screen-job-view")
            .aria_label("Output")
            .min_h_0()
            .min_w_0()
            .gap(zoom_px(8.))
            .flex_1();
        if let Some(job) = panel.shown() {
            output = output.child(self.job_tools(job, panel.online && !panel.busy, cx));
            if let Some(error) = &job.error {
                output = output.child(error_banner("screen-job-error", error, height));
            }
            if let Some(error) = &panel.output_error {
                output = output.child(error_banner("screen-output-error", error, height));
            }
            output = output.child(self.output.draw(cx).children(self.marks.at("log")));
        }
        body.child(
            div()
                .flex()
                .flex_1()
                .w_full()
                .min_h_0()
                .gap(zoom_px(14.))
                .when(stacked, |d| d.flex_col())
                .child(choices)
                .child(output),
        )
    }

    fn delete_body(&self, remove: &Remove, height: Pixels, cx: &Context<Self>) -> Div {
        let cancel = text_button("cancel-screen-delete", "Cancel", ButtonKind::Secondary)
            .children(self.marks.at("cancel"));
        let delete = text_button("confirm-screen-delete", "Delete", ButtonKind::Danger)
            .children(self.marks.at("delete"));
        let mut body = col().gap(zoom_px(12.)).min_h_0().w_full();
        let allowed = remove.allowed(&self.model);
        let mut info = col()
            .id("screen-delete-info")
            .overflow_y_scroll()
            .max_h((height - ui_px(164.)).max(ui_px(36.)))
            .gap(zoom_px(10.))
            .child(label(
                format!("Delete {} from {}?", remove.title, remove.host),
                13.,
                palette().txt,
            ));
        if let Some(message) = &remove.error {
            info = info.child(error_banner("screen-remove-error", message, height));
        } else if !allowed && !remove.busy {
            info = info.child(error_banner(
                "screen-change-error",
                "This screen changed. Reopen the confirmation.",
                height,
            ));
        }
        body = body.child(info);
        body.child(
            row()
                .justify_end()
                .flex_none()
                .gap(zoom_px(8.))
                .child(if remove.busy {
                    inactive(cancel)
                } else {
                    cancel.on_click(cx.listener(|s, _, w, cx| s.close_dialog(w, cx)))
                })
                .child(if remove.busy || !allowed {
                    inactive(delete)
                } else {
                    delete.on_click(cx.listener(|s, _, _, cx| s.confirm_delete(cx)))
                }),
        )
    }

    pub(super) fn render_dialog(&self, w: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.modal.as_ref()?;
        let (heading, wide, busy) = match dialog {
            Dialog::Jobs => ("Jobs", true, false),
            Dialog::Delete(r) => ("Delete screen", false, r.busy),
        };
        let p = palette();
        let visible = w.fully_visible_bounds();
        let width = visible.size.width;
        let height = visible.size.height;
        let small = width < ui_px(500.) || height < ui_px(460.);
        let edge = zoom_px(if small { 8. } else { 16. });
        let h_edge = if small { edge } else { zoom_px(24.) };
        let close = glyph_button(
            "close-screen-dialog",
            format!("Close {}", heading.to_lowercase()),
            "x",
        )
        .children(self.marks.at("close-dialog"));
        let max_height = (height - h_edge * 2.).min(ui_px(720.)).max(px(1.));
        let frame = col()
            .id("screen-dialog")
            .role(Role::Dialog)
            .aria_label(heading)
            .occlude()
            .tab_group()
            .track_focus(&self.modal_focus)
            .tab_stop(false)
            .bg(rgb(p.overlay))
            .rounded(radius(16.))
            .border_1()
            .border_color(rgb(p.strong))
            .shadow_lg()
            .w((width - edge * 2.)
                .min(ui_px(if wide { 940. } else { 560. }))
                .max(px(1.)))
            .max_h(max_height)
            .when(wide, |d| d.h(max_height))
            .px(zoom_px(if small { 12. } else { 24. }))
            .py(zoom_px(if small { 10. } else { 22. }))
            .gap(zoom_px(if small { 10. } else { 18. }))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    s.close_dialog(w, cx);
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(
                row()
                    .flex_none()
                    .gap(zoom_px(16.))
                    .w_full()
                    .child(title(heading, 16., p.txt).min_w_0().flex_1().truncate())
                    .child(if busy {
                        inactive(close)
                    } else {
                        close.on_click(cx.listener(|s, _, w, cx| s.close_dialog(w, cx)))
                    }),
            )
            .child(match dialog {
                Dialog::Jobs => self.jobs_body(width, max_height, cx),
                Dialog::Delete(r) => self.delete_body(r, max_height, cx),
            });
        let backdrop = div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(token_rgba("backdrop")))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.close_dialog(w, cx);
                    cx.stop_propagation();
                }),
            );
        let overlay = center().w(width).h(height).child(backdrop).child(frame);
        Some(
            deferred(anchored().position(visible.origin).child(appear(
                overlay,
                "screen-dialog-fade",
                !cx.reduce_motion(),
            )))
            .with_priority(4)
            .into_any_element(),
        )
    }
}

fn error_banner(id: &'static str, text: &str, height: Pixels) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Alert)
        .max_h(height * 0.15)
        .overflow_y_scroll()
        .w_full()
        .px(zoom_px(10.))
        .py(zoom_px(8.))
        .rounded(radius(8.))
        .bg(rgba(token_rgba("danger-soft")))
        .border_1()
        .border_color(rgba(token_rgba("danger-border")))
        .child(label(text.to_owned(), 13., token("danger")))
}
