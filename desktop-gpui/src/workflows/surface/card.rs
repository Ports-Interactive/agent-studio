use super::*;
use crate::controls::command;
use gpui_kit::component::tooltip::Tooltip;

impl Surface {
    pub(super) fn card_view(
        &self,
        card: &Card,
        index: usize,
        visible: Rect,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        let zoom = self.view.zoom as f32;
        let u = |n: f32| px(n * zoom);
        let corner = |n: f32| radius(n) * (zoom / crate::appearance::zoom());
        let r = self.view.screen_rect(card.bounds());
        let id = SharedString::from(card.id.clone());
        let selected = self.selected.contains(&card.id);
        let focused = self.hovered.as_deref() == Some(&card.id);
        let hover = card.id.clone();
        let key = card.id.clone();
        let open = card.id.clone();
        let text = |text: String, n: f32, color: u32| {
            div()
                .text_size(u(n))
                .line_height(u(n * 1.32))
                .text_color(rgb(color))
                .min_w_0()
                .child(text)
        };
        let (badge, tint) = match card.kind.as_str() {
            "start" | "orchestrator" => (rgba(token_rgba("accent-soft")), p.accent_text),
            "agent" | "screen" | "task" => (rgba(token_rgba("info-soft")), p.blue),
            "ask" | "confirm" | "notify" => (rgba(token_rgba("warning-soft")), p.orange),
            _ => (rgb(p.layer), p.sub),
        };
        let border = if card.issue || card.state == State::Failed {
            "danger-border"
        } else if card.state == State::Attention {
            "warning-border"
        } else if selected || card.state == State::Running {
            "accent-border"
        } else {
            "border"
        };
        let title = if card.issue {
            &card.subtitle
        } else if card.unreached {
            "Not reached"
        } else {
            &card.status
        };
        let hint = title.to_owned();
        let mut tile = col()
            .absolute()
            .id((id.clone(), 0))
            .role(Role::Button)
            .aria_label(if title.is_empty() {
                card.title.clone()
            } else {
                format!("{} · {title}", card.title)
            })
            .aria_selected(selected)
            .tab_index(0)
            .left(px(r.at.x as f32))
            .top(px(r.at.y as f32))
            .w(px(r.size.x as f32))
            .h(px(r.size.y as f32))
            .border_1()
            .border_color(rgba(token_rgba(border)))
            .rounded(corner(14.))
            .bg(rgb(p.sheet))
            .px(u(12.))
            .py(u(10.))
            .shadow_sm()
            .cursor_pointer()
            .when(selected, |d| {
                d.shadow_md()
                    .border_color(rgba(token_rgba("accent-border")))
            })
            .when(card.unreached, |d| {
                d.opacity(if selected { 0.8 } else { 0.5 })
            })
            .hover(|d| d.border_color(rgba(token_rgba("border-hover"))))
            .focus_visible(|d| d.border_color(rgb(palette().accent_strong)))
            .on_hover(cx.listener(move |s, yes: &bool, _, cx| {
                if *yes {
                    s.hovered = Some(hover.clone());
                } else if s.hovered.as_ref() == Some(&hover) {
                    s.hovered = None;
                }
                cx.notify()
            }))
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| s.card_key(&key, e, w, cx)))
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                if matches!(e, ClickEvent::Keyboard(_)) {
                    s.select_one(&open, cx);
                    cx.stop_propagation();
                } else if let ClickEvent::Touch(tap) = e {
                    s.tapped(tap.position, w, cx);
                    cx.stop_propagation();
                }
                // GPUI dispatches a pointer click while mouse-up bubbles.
                // The parent canvas still needs that release to finish a
                // drag, open the inspector or complete a connection.
            }))
            .when(!hint.is_empty(), |d| {
                d.tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
            })
            .when(card.kind == "orchestrator", |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(corner(14.))
                        .opacity(0.4)
                        .bg(rgba(token_rgba("accent-soft"))),
                )
            })
            .child(
                row()
                    .w_full()
                    .min_w_0()
                    .gap(u(8.))
                    .h(u(24.))
                    .flex_none()
                    .child(
                        center()
                            .size(u(24.))
                            .flex_none()
                            .bg(badge)
                            .rounded(corner(7.))
                            .child(icon(glyph(&card.icon), 14., tint).size(u(14.))),
                    )
                    .child(
                        text(card.title.clone(), 13., p.txt)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .flex_1(),
                    )
                    .when(!card.count.is_empty(), |d| {
                        d.child(text(card.count.clone(), 12., p.muted))
                    })
                    .child(status_mark(card.state, u(14.), !cx.reduce_motion())),
            );
        if !card.subtitle.is_empty() {
            let subtitle = text(
                card.subtitle.clone(),
                12.,
                if card.issue { p.alert } else { p.muted },
            )
            .line_clamp(2)
            .line_height(u(16.))
            .flex_1();
            tile = tile.child(
                row()
                    .w_full()
                    .gap(u(5.))
                    .mt(u(6.))
                    .items_start()
                    .min_w_0()
                    .when(card.issue, |d| {
                        d.child(icon("circle-alert", 12., p.alert).size(u(12.)).mt(u(1.)))
                    })
                    .child(subtitle),
            );
        }
        let top = card.rows_top();
        if !card.rows.is_empty() {
            tile = tile.child(
                div()
                    .absolute()
                    .top(u((top + 3.) as f32))
                    .left(u(12.))
                    .right(u(12.))
                    .h(px(1.))
                    .bg(rgb(p.line)),
            );
            let first = ((visible.at.y - card.at.y - top - 10.) / 30.)
                .floor()
                .max(0.) as usize;
            let last =
                (((visible.bottom() - card.at.y - top) / 30.).ceil() as usize).min(card.rows.len());
            for (i, line) in card.rows.iter().enumerate().take(last).skip(first) {
                let mut item = row()
                    .absolute()
                    .left(u(12.))
                    .right(u(12.))
                    .top(u((top + 10. + 30. * i as f64) as f32))
                    .h(u(26.))
                    .gap(u(6.))
                    .min_w_0()
                    .child(center().size(u(12.)).flex_none().child(status_mark(
                        line.state,
                        u(12.),
                        !cx.reduce_motion(),
                    )))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                text(line.label.clone(), 12., p.txt)
                                    .line_height(u(14.))
                                    .truncate(),
                            )
                            .when(!line.detail.is_empty(), |d| {
                                d.child(
                                    text(line.detail.clone(), 11., p.muted)
                                        .line_height(u(13.))
                                        .truncate(),
                                )
                            }),
                    );
                if let Some(dest) = line.open.clone() {
                    let (icon_key, action) = if matches!(dest, Destination::Chat(_)) {
                        ("message-square", "Open the chat of")
                    } else {
                        ("square-arrow-out-up-right", "Open the run of")
                    };
                    item = item.child(
                        command(
                            (id.clone(), i + 1),
                            format!("{action} {}", line.label),
                            ButtonKind::Quiet,
                        )
                        .size(u(24.))
                        .flex_none()
                        .children(self.marks.link(index, i))
                        .child(icon(icon_key, 13., p.muted).size(u(13.)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(Action::Open(dest.clone()));
                            cx.stop_propagation()
                        })),
                    );
                }
                tile = tile.child(item);
            }
        } else if let Some(Destination::Chat(chat)) = card.open.clone() {
            tile = tile.child(
                row().mt(u(8.)).child(
                    command((id.clone(), 1), "Open chat", ButtonKind::Quiet)
                        .px(u(6.))
                        .h(u(22.))
                        .gap(u(5.))
                        .text_size(u(12.))
                        .child(icon("message-square", 13., p.muted).size(u(13.)))
                        .child("Open chat")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(Action::Open(Destination::Chat(chat.clone())));
                            cx.stop_propagation()
                        })),
                ),
            );
        }
        let handle = |d: Pos, tint: u32, active: bool| {
            center()
                .absolute()
                .left(u(d.x as f32 - 5.))
                .top(u(d.y as f32 - 5.))
                .size(u(10.))
                .rounded_full()
                .bg(rgb(p.sheet))
                .child(div().size(u(6.)).rounded_full().bg(rgb(if active {
                    p.accent_strong
                } else {
                    tint
                })))
        };
        if card.input {
            tile = tile.child(handle(
                card.incoming() - card.at,
                p.strong,
                self.link.is_some() && card.bounds().pad(12.).covers(self.pointer),
            ));
        }
        for &port in card.ports {
            let side = port == "error";
            if side && !card.error_used && !(self.editable && (focused || selected)) {
                continue;
            }
            let active = self
                .link
                .as_ref()
                .is_some_and(|start| start.node == card.id && start.port == port);
            let at = card.outgoing(port) - card.at;
            let tint = match port {
                "error" => p.alert,
                "true" | "each" => p.accent_strong,
                _ => p.strong,
            };
            tile = tile.child(handle(at, tint, active));
            let label = studio_workflow::port_label(port);
            if !label.is_empty() {
                let width = (label.chars().count() as f32 * 6.6 + 8.).max(30.);
                tile = tile.child(
                    center()
                        .absolute()
                        .left(u(at.x as f32 + if side { 8. } else { -width / 2. }))
                        .top(u(at.y as f32 + if side { -7. } else { 7. }))
                        .w(u(width))
                        .h(u(15.))
                        .rounded(corner(4.))
                        .bg(rgb(p.sheet))
                        .child(text(
                            label.to_owned(),
                            11.,
                            if side { p.alert } else { p.muted },
                        )),
                );
            }
        }
        tile
    }
}
