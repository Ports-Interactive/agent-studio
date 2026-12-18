use super::*;

fn spacer() -> Div {
    div().flex_1().min_w_0()
}
impl Contexts {
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => {
                if !self.shared.as_ref().is_some_and(|dialog| dialog.saving) {
                    self.close(w, cx)
                }
            }
            "tab" => {
                let backwards = event.keystroke.modifiers.shift;
                let advance = if backwards {
                    Window::focus_prev
                } else {
                    Window::focus_next
                };
                advance(w, cx);
                if !self.focus.contains_focused(w, cx) {
                    let end = if backwards { &self.end } else { &self.focus };
                    end.focus(w, cx);
                    advance(w, cx);
                    if !self.focus.contains_focused(w, cx) {
                        self.close_button.focus(w, cx)
                    }
                }
            }
            "left" | "right" | "home" | "end"
                if self.state.visible && self.tabs.iter().any(|h| h.is_focused(w)) =>
            {
                let index = self.state.tab as usize;
                let count = Tab::ALL.len();
                let next = match key {
                    "left" => (index + count - 1) % count,
                    "right" => (index + 1) % count,
                    "home" => 0,
                    _ => count - 1,
                };
                self.switch(Tab::ALL[next], w, cx)
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
    fn header(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let selected = &self.state.selection;
        let (name, caption, close) = if let Some(dialog) = &self.shared {
            (
                "Shared context",
                format!(
                    "{} · {}",
                    dialog.state.provider.name(),
                    dialog.state.account
                ),
                "Close shared context",
            )
        } else {
            (
                "Model context",
                format!(
                    "{} · {}",
                    selected.settings.provider.name(),
                    selected.model_name
                ),
                "Close model context",
            )
        };
        let dismiss = command("context-close", close, ButtonKind::Quiet)
            .size(control_px(if touch_controls() { 38. } else { 32. }))
            .flex_none()
            .track_focus(&self.close_button)
            .child(icon("x", 20., p.muted));
        row()
            .w_full()
            .gap(zoom_px(14.))
            .mb(zoom_px(12.))
            .flex_none()
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(zoom_px(2.))
                    .child(muted(caption).truncate())
                    .child(title(name, 18., p.txt).line_height(ui_px(23.))),
            )
            .child(self.bind(
                dismiss,
                "close",
                !self.shared.as_ref().is_some_and(|d| d.saving),
                cx,
                Self::close,
            ))
    }
    fn footer(&self, cx: &Context<Self>) -> Option<Div> {
        let row = row()
            .flex_none()
            .w_full()
            .gap(zoom_px(8.))
            .border_t_1()
            .border_color(rgba(token_rgba("border")))
            .pt(zoom_px(14.))
            .mt(zoom_px(14.));
        if let Some(dialog) = &self.shared {
            return Some(
                row.child(spacer())
                    .child(self.button("cancel", "Cancel", !dialog.saving, cx, Self::close))
                    .child(self.bind(
                        text_button(
                            "context-save",
                            if dialog.saving { "Saving…" } else { "Save" },
                            ButtonKind::Primary,
                        ),
                        "save",
                        !dialog.saving,
                        cx,
                        |s, _, cx| s.save_shared(cx),
                    )),
            );
        }
        let row = if self.state.tab == Tab::Native {
            row.child(spacer())
        } else {
            let scan = self.peek()?;
            let suffix = if self.loading() {
                " · Updating…"
            } else if !self.state.error.is_empty() {
                " · Showing last saved result"
            } else {
                ""
            };
            row.child(
                muted(format!(
                    "Checked {}{suffix}",
                    self.checked_time(scan.checked_at)
                ))
                .flex_1(),
            )
        };
        Some(row.child(self.button("done", "Done", true, cx, Self::close)))
    }
    fn shared_body(&self, dialog: &SharedDialog) -> Div {
        let mut body = col().gap(zoom_px(15.)).w_full().min_w_0();
        for (i, (row, picker)) in dialog.state.rows().iter().zip(&dialog.pickers).enumerate() {
            let label = if dialog.pickers.len() > 1 {
                format!("{} · Shared context source", row.environment)
            } else {
                "Shared context source".to_owned()
            };
            let item = col()
                .w_full()
                .min_w_0()
                .gap(zoom_px(6.))
                .flex_none()
                .child(
                    crate::appearance::label(label, 13., palette().sub)
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(
                    div()
                        .relative()
                        .w_full()
                        .children(self.at(&format!("source-{i}")))
                        .child(picker.clone()),
                )
                .when(row.existing && row.selected().is_empty(), |d| {
                    d.child(muted(
                        "Saving creates a separate profile and opens its sign-in.",
                    ))
                });
            body = body.child(item);
        }
        body.children(error(&dialog.error))
    }
    fn scrolling(&self, body: Div) -> Div {
        col()
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .relative()
            .child(
                div()
                    .id("context-scroll")
                    .relative()
                    .size_full()
                    .min_h_0()
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .children(self.at("scroll"))
                    .child(body),
            )
            .child(base::Scrollbar::vertical(&self.scroll))
    }
    pub(super) fn single_scroll(&self, w: &Window) -> bool {
        let size = w.fully_visible_bounds().size;
        let h = f32::from(size.height).min(f32::from(ui_px(800.).max(zoom_px(800.))));
        size.width <= zoom_px(700.) || size.height <= zoom_px(700.) || self.note_height > h * 0.55
    }
    fn measured(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let previous = self.note_height;
        let weak = cx.entity().downgrade();
        canvas(
            move |bounds, w, _| {
                let height = f32::from(bounds.size.height);
                if height > 0. && (height - previous).abs() > 0.5 {
                    w.on_next_frame(move |_, cx| {
                        let _ = weak.update(cx, |s, cx| {
                            s.note_height = height;
                            cx.notify()
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
    fn tabs(&self, w: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let width = w.fully_visible_bounds().size.width;
        let tiny = width <= zoom_px(360.);
        let narrow = width <= zoom_px(700.);
        let mut tabs = row()
            .id("context-categories")
            .role(Role::TabList)
            .aria_label("Context categories")
            .w_full()
            .min_w_0()
            .mt(zoom_px(16.))
            .flex_none()
            .flex_wrap()
            .gap(zoom_px(if narrow { 0. } else { 2. }))
            .border_b_1()
            .border_color(rgba(token_rgba("border")));
        let counts = self.peek().map(|scan| {
            let mut counts = [0usize; 6];
            for e in &scan.entries {
                counts[e.kind as usize] += 1;
            }
            counts
        });
        for tab in Tab::ALL {
            let i = tab as usize;
            let active = self.state.tab == tab;
            let color = if active { p.txt } else { p.muted };
            let mut item = command(("context-tab", i), tab.title(), ButtonKind::Quiet)
                .role(Role::Tab)
                .tab_stop(active)
                .track_focus(&self.tabs[i])
                .aria_selected(active)
                .rounded(px(0.))
                .text_size(ui_px(if tiny { 12. } else { 13. }))
                .line_height(ui_px(19.))
                .font_weight(FontWeight::MEDIUM)
                .px(zoom_px(if tiny {
                    4.
                } else if narrow {
                    8.
                } else {
                    10.
                }))
                .pt(zoom_px(9.))
                .pb(zoom_px(10.))
                .gap(zoom_px(if tiny { 4. } else { 6. }))
                .mb(-px(1.))
                .border_b_2()
                .border_color(if active {
                    Hsla::from(rgb(p.accent_strong))
                } else {
                    transparent_black()
                })
                .text_color(rgb(color))
                .child(icon(tab.icon(), 15., color))
                .child(tab.title());
            if let Some(kind) = tab.kind() {
                let n =
                    counts.map_or_else(|| "—".into(), |counts| counts[kind as usize].to_string());
                item = item.child(
                    center()
                        .min_w(ui_px(18.))
                        .rounded_full()
                        .bg(rgba(p.hover))
                        .px(zoom_px(5.))
                        .flex_none()
                        .child(label(n, 11., p.muted).line_height(ui_px(16.))),
                );
            }
            tabs = tabs.child(
                self.bind(item, &format!("tab-{i}"), true, cx, move |s, w, cx| {
                    s.switch(tab, w, cx)
                }),
            );
        }
        tabs
    }
    fn find(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let refresh = command("context-reload", "Refresh model context", ButtonKind::Quiet)
            .size(control_px(if touch_controls() { 40. } else { 32. }))
            .flex_none()
            .child(if self.loading() {
                spinning(!cx.reduce_motion(), p.muted)
            } else {
                icon("refresh-cw", 15., p.muted)
            })
            .tooltip(|w, cx| Tooltip::new("Refresh model context").build(w, cx));
        row()
            .w_full()
            .min_w_0()
            .gap(zoom_px(8.))
            .mt(zoom_px(14.))
            .mb(zoom_px(4.))
            .flex_none()
            .child(icon("search", 15., p.muted))
            .child(self.field(Field::Find, false, cx))
            .child(
                self.bind(refresh, "refresh", !self.loading(), cx, |s, _, cx| {
                    s.refresh(cx)
                }),
            )
    }
    fn body(&self, w: &Window, cx: &Context<Self>) -> Div {
        if let Some(shared) = &self.shared {
            return self.scrolling(self.shared_body(shared));
        }
        let native = self.state.tab == Tab::Native;
        let mut head = col()
            .relative()
            .flex_none()
            .w_full()
            .min_w_0()
            .child(self.measured(cx))
            .child(self.location())
            .children(self.warning_card(cx))
            .children(self.conversation_instructions(cx))
            .child(self.tabs(w, cx));
        if !native {
            head = head.child(self.find(cx)).children(error(&self.state.error));
        }
        if !self.copy_error.is_empty() {
            head = head.child(div().children(error(&self.copy_error)))
        }
        let content = match self.state.tab {
            Tab::Native => self.native_prompt(cx),
            Tab::Plugins => self.plugins(cx),
            Tab::Mcps => self.servers(cx),
            _ => self.entries(cx),
        }
        .flex_none()
        .pr(zoom_px(8.));
        let notes = if native { None } else { self.notes() };
        if self.single_scroll(w) {
            self.scrolling(
                col()
                    .w_full()
                    .min_w_0()
                    .child(head)
                    .child(content)
                    .children(notes),
            )
        } else {
            col()
                .flex_1()
                .min_h_0()
                .w_full()
                .min_w_0()
                .child(head)
                .child(self.scrolling(content))
                .children(notes)
        }
    }
}
impl Render for Contexts {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open() {
            return div().into_any_element();
        }
        let p = palette();
        let size = w.fully_visible_bounds().size;
        let narrow = size.width <= zoom_px(700.);
        let small = size.width <= zoom_px(520.);
        let inset = zoom_px(if small { 12. } else { 20. });
        let width = (size.width - inset * 2.).max(px(1.));
        let height = (size.height - inset * 2.).max(px(1.));
        let wide = |n| ui_px(n).max(zoom_px(n));
        let max_width = if self.shared.is_some() {
            wide(486.)
        } else {
            wide(840.)
        };
        let max_height = self
            .shared
            .as_ref()
            .map_or(wide(800.), |d| wide(180. + d.pickers.len() as f32 * 112.));
        let name = if self.shared.is_some() {
            "Shared context"
        } else {
            "Model context"
        };
        let dialog = col()
            .id("context-dialog")
            .role(Role::Dialog)
            .aria_label(name)
            .occlude()
            .tab_group()
            .relative()
            .w(width.min(max_width))
            .h(height.min(max_height))
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .pt(zoom_px(if narrow { 18. } else { 22. }))
            .px(zoom_px(if narrow { 18. } else { 24. }))
            .pb(zoom_px(if narrow { 18. } else { 20. }))
            .bg(rgb(p.overlay))
            .rounded(radius(16.))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .shadow_lg()
            .font_family(interface_font())
            .text_color(rgb(p.sub))
            .text_size(ui_px(13.))
            .line_height(ui_px(19.))
            .track_focus(&self.focus)
            .tab_index(0)
            .tab_stop(false)
            .on_key_down(cx.listener(Self::key))
            .children(self.at("dialog"))
            .child(self.header(cx))
            .child(self.body(w, cx))
            .children(self.footer(cx))
            .child(
                div()
                    .id("context-end")
                    .absolute()
                    .size(px(0.))
                    .track_focus(&self.end)
                    .tab_index(0)
                    .tab_stop(false),
            );
        let t = if cx.reduce_motion() {
            1.
        } else {
            (self.opened.elapsed().as_secs_f32() / 0.15).min(1.)
        };
        if t < 1. {
            w.request_animation_frame()
        }
        center()
            .id("context-backdrop")
            .occlude()
            .size_full()
            .relative()
            .opacity(1. - (1. - t).powi(3))
            .bg(rgba(token_rgba("backdrop")))
            .child(dialog)
            .into_any_element()
    }
}
