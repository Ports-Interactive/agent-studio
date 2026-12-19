use super::*;

impl Capacity {
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" => self.close(w, cx),
            "tab" => {
                let reverse = e.keystroke.modifiers.shift;
                let advance = if reverse {
                    Window::focus_prev
                } else {
                    Window::focus_next
                };
                advance(w, cx);
                if !self.focus.contains_focused(w, cx) {
                    if reverse {
                        self.end.focus(w, cx)
                    } else {
                        self.focus.focus(w, cx)
                    }
                    advance(w, cx);
                    if !self.focus.contains_focused(w, cx) {
                        self.close.focus(w, cx)
                    }
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation()
    }
    fn countdown_body(&self, wide: Pixels, small: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let state = self.state.watch().state;
        let stop =
            text_button("pc-cancel", "Cancel", ButtonKind::Secondary).track_focus(&self.close);
        let now = text_button("pc-now", "Shut down now", ButtonKind::Danger);
        let cancel = if state.can_cancel() {
            self.bind(stop, "cancel", cx, |s, w, cx| s.close(w, cx))
        } else {
            unavailable(stop)
        };
        let finish = if matches!(state, State::Counting { .. }) {
            self.bind(now, "now", cx, |s, w, cx| {
                s.state.finish_now();
                s.flush(w, cx, true)
            })
        } else {
            unavailable(now)
        };
        col()
            .w(wide)
            .p(zoom_px(if small { 18. } else { 24. }))
            .gap(zoom_px(10.))
            .child(
                row()
                    .gap(zoom_px(10.))
                    .child(icon("power", 18., token("danger")))
                    .child(title(
                        state.title(self.state.watch().now).unwrap_or_default(),
                        18.,
                        p.txt,
                    )),
            )
            .child(label(
                "All chats finished. Unsaved work in other apps will be lost.",
                13.,
                p.sub,
            ))
            .child(
                row()
                    .mt(zoom_px(12.))
                    .pt(zoom_px(16.))
                    .border_t_1()
                    .border_color(rgba(token_rgba("border")))
                    .flex_wrap()
                    .gap(zoom_px(8.))
                    .justify_end()
                    .child(cancel)
                    .child(finish),
            )
    }
    fn page(&self, page: Page, wide: Pixels, high: Pixels, cx: &Context<Self>) -> Div {
        let p = palette();
        let small = wide < ui_px(630.);
        let name = if page == Page::Resources {
            "Resources"
        } else {
            "Reservations"
        };
        let button = command(
            "close-capacity",
            format!("Close {}", name.to_lowercase()),
            ButtonKind::Quiet,
        )
        .track_focus(&self.close)
        .size(control_px(32.))
        .child(icon("x", 20., p.sub));
        let header = row()
            .w_full()
            .flex_none()
            .gap(zoom_px(10.))
            .pt(zoom_px(if small { 14. } else { 18. }))
            .pb(zoom_px(if small { 10. } else { 12. }))
            .pl(zoom_px(if small { 16. } else { 24. }))
            .pr(zoom_px(if small { 12. } else { 20. }))
            .border_b_1()
            .border_color(rgba(token_rgba("border")))
            .child(title(name, 18., p.txt))
            .child(fill_space())
            .child(self.bind(button, "close", cx, |s, w, cx| s.close(w, cx)));
        let content = match page {
            Page::Reservations => self.reservations(wide, cx),
            Page::Resources => self.resources(wide, cx),
            Page::Settings => settings(&cx.entity(), cx).unwrap_or_else(div),
        };
        let body = col()
            .w_full()
            .min_w_0()
            .px(zoom_px(if small { 16. } else { 24. }))
            .pt(zoom_px(if small { 14. } else { 18. }))
            .pb(zoom_px(if small { 20. } else { 24. }))
            .gap(zoom_px(if page == Page::Resources { 18. } else { 14. }))
            .child(content);
        let scroller = col()
            .relative()
            .flex_shrink(1.)
            .min_h_0()
            .w_full()
            .child(
                div()
                    .id("capacity-scroll")
                    .w_full()
                    .min_h_0()
                    .flex_shrink(1.)
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(base::Scrollbar::vertical(&self.scroll));
        col()
            .w(wide)
            .max_h(high)
            .min_h_0()
            .overflow_hidden()
            .child(header)
            .children(self.stepper(cx))
            .child(scroller)
    }
}

impl Render for Capacity {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open() {
            return div().into_any_element();
        }
        let size = w.fully_visible_bounds().size;
        let limit = |n| zoom_px(n).max(ui_px(n));
        let wide = (size.width - zoom_px(32.)).max(px(1.));
        let high = (size.height * 0.92).min(limit(960.));
        let (name, content) = if self.countdown {
            (
                "Shut down when chats finish",
                self.countdown_body(wide.min(limit(420.)), size.width <= zoom_px(600.), cx),
            )
        } else {
            let page = self.state.page().unwrap_or(Page::Reservations);
            let width = wide.min(limit(if page == Page::Settings { 460. } else { 880. }));
            (
                if page == Page::Resources {
                    "Resources"
                } else {
                    "Reservations"
                },
                self.page(page, width, high, cx),
            )
        };
        let dialog = content
            .id("pc-dialog")
            .role(if self.countdown {
                Role::AlertDialog
            } else {
                Role::Dialog
            })
            .aria_label(name)
            .occlude()
            .tab_group()
            .relative()
            .min_w_0()
            .bg(rgb(palette().overlay))
            .rounded(radius(16.))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .shadow_xl()
            .font_family(interface_font())
            .text_color(rgb(palette().sub))
            .text_size(ui_px(12.))
            .line_height(ui_px(17.))
            .track_focus(&self.focus)
            .tab_index(0)
            .tab_stop(false)
            .on_key_down(cx.listener(Self::key))
            .on_click(|_, _, cx| cx.stop_propagation())
            .children(self.at("dialog"))
            .child(
                div()
                    .id("pc-end")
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
            .id("pc-backdrop")
            .occlude()
            .size_full()
            .relative()
            .opacity(1. - (1. - t).powi(3))
            .bg(rgba(token_rgba("backdrop")))
            .when(!self.countdown, |d| {
                d.on_click(cx.listener(|s, _, w, cx| s.close(w, cx)))
            })
            .child(dialog)
            .into_any_element()
    }
}
