use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Action {
    Heading,
    Divider,
    New,
    Rename,
    Ungroup,
    Move(Option<String>),
    Chat,
    Jobs,
    Delete,
}

#[derive(Clone)]
pub(super) struct Choice {
    pub action: Action,
    text: String,
    icon: &'static str,
    depth: usize,
    current: bool,
    disabled: bool,
}

impl Choice {
    fn new(action: Action, text: impl Into<String>, icon: &'static str) -> Self {
        let disabled = matches!(action, Action::Heading | Action::Divider);
        Self {
            action,
            text: text.into(),
            icon,
            depth: 0,
            current: false,
            disabled,
        }
    }
    fn divider() -> Self {
        Self::new(Action::Divider, "", "")
    }
}

pub(super) struct Menu {
    pub row: Row,
    at: Point<Pixels>,
    size: Size<Pixels>,
    focus: FocusHandle,
    pub items: Vec<Choice>,
    pub selected: usize,
    scroll: ScrollHandle,
}

impl Menu {
    pub fn valid(&self, model: &Controller) -> bool {
        model.shelf(&self.row.computer).is_some_and(|s| {
            s.computer.online
                && s.computer.owns(&self.row.environment)
                && match self.row.kind {
                    Kind::Screen => s
                        .screen(&self.row.id)
                        .is_some_and(|r| r.group == self.row.parent),
                    Kind::Group => s
                        .group(&self.row.id)
                        .is_some_and(|r| r.parent == self.row.parent),
                    _ => false,
                }
        })
    }
    pub fn choices(row: &Row, model: &Controller) -> Vec<Choice> {
        use self::Action::*;
        let Some(shelf) = model.shelf(&row.computer) else {
            return vec![];
        };
        let mut items = Vec::new();
        if shelf.available()
            && let Some(item) = row.item()
        {
            if row.kind == Kind::Group {
                items.extend([
                    Choice::new(New, "New group inside", "folder-plus"),
                    Choice::new(Rename, "Rename", "pencil"),
                    Choice::new(Ungroup, "Ungroup", "split"),
                    Choice::divider(),
                ]);
            }
            items.push(Choice::new(Heading, "Move to", ""));
            for dest in shelf.destinations(&item) {
                let icon = if dest.group.is_none() {
                    "laptop"
                } else {
                    "folder"
                };
                let mut c = Choice::new(Move(dest.group), dest.name, icon);
                c.current = dest.current;
                c.disabled = dest.current;
                c.depth = dest.depth;
                items.push(c);
            }
            if row.kind == Kind::Screen {
                items.push(Choice::divider());
                items.push(Choice::new(
                    New,
                    "New group with this screen",
                    "folder-plus",
                ));
            }
        }
        if row.kind == Kind::Screen
            && let Some(screen) = shelf.screen(&row.id)
        {
            if !items.is_empty() {
                items.push(Choice::divider());
            }
            if !screen.conversation_id.is_empty() {
                items.push(Choice::new(Chat, "Open chat", "message-square"));
            }
            let mut jobs = Choice::new(Jobs, "Jobs", "square-terminal");
            jobs.disabled = !row.online;
            let mut delete = Choice::new(Delete, "Delete screen", "trash");
            delete.disabled = !row.online || shelf.saving;
            items.extend([jobs, delete]);
        }
        items
    }

    pub fn next(items: &[Choice], index: usize, key: &str) -> Option<usize> {
        let n = items.len();
        if n == 0 {
            return None;
        }
        let mut next = match key {
            "home" => n - 1,
            "end" => 0,
            _ => index,
        };
        let later = matches!(key, "home" | "down");
        for _ in 0..n {
            next = if later {
                (next + 1) % n
            } else {
                (next + n - 1) % n
            };
            if !items[next].disabled {
                return Some(next);
            }
        }
        None
    }
}

impl Library {
    pub(super) fn show_menu(
        &mut self,
        row: Row,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal.is_some() || self.editor.is_some() || row.kind == Kind::Computer {
            return;
        }
        let items = Menu::choices(&row, &self.model);
        let Some(selected) = Menu::next(&items, 0, "home") else {
            return;
        };
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        self.cancel_drag();
        self.menu = Some(Menu {
            row,
            at,
            size: w.fully_visible_bounds().size,
            focus,
            items,
            selected,
            scroll: ScrollHandle::new(),
        });
        self.overlay_changed(cx);
        cx.notify();
    }
    fn dismiss_menu(&mut self, restore: bool, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.take()
            && restore
        {
            self.focus_next = Some(Key::row(&menu.row));
        }
        self.overlay_changed(cx);
        cx.notify();
    }

    fn menu_action(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.as_ref() else {
            return;
        };
        let Some(choice) = menu.items.get(index).filter(|c| !c.disabled) else {
            return;
        };
        let action = choice.action.clone();
        let r = menu.row.clone();
        self.menu = None;
        if let Some(focus) = self.rows.get(&Key::row(&r)) {
            focus.focus(w, cx);
        }
        match action {
            Action::New => self.add_group(r, w, cx),
            Action::Rename => self.rename(r, w, cx),
            Action::Ungroup => self.change(&r.computer, Edit::Ungroup { group: r.id }, cx),
            Action::Move(parent) => {
                if let Some(item) = r.item() {
                    self.change(&r.computer, Edit::Move { item, parent }, cx);
                }
            }
            Action::Chat => {
                if let Some(screen) = self.model.shelf(&r.computer).and_then(|s| s.screen(&r.id)) {
                    cx.emit(LibraryEvent::OpenChat(screen.conversation_id.clone()));
                }
            }
            Action::Jobs => self.show_jobs(&r.computer, &r.id, w, cx),
            Action::Delete => self.delete(&r.computer, &r.id, w, cx),
            Action::Heading | Action::Divider => {}
        }
        self.overlay_changed(cx);
        cx.notify();
    }

    pub(super) fn change(&mut self, computer: &str, edit: Edit, cx: &mut Context<Self>) {
        if let Err(message) = self.model.change(computer, edit) {
            cx.emit(LibraryEvent::Flash(message));
        }
        self.drain(true, cx);
    }

    fn menu_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let key = event.keystroke.key.as_str();
        match key {
            "escape" | "tab" => self.dismiss_menu(true, cx),
            "up" | "down" | "home" | "end" => {
                if let Some(next) = Menu::next(&menu.items, menu.selected, key) {
                    menu.selected = next;
                    menu.scroll.scroll_to_item(next);
                    cx.notify();
                }
            }
            "space" | "enter" => {
                let i = menu.selected;
                self.menu_action(i, w, cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn render_menu(&mut self, w: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let visible = w.fully_visible_bounds();
        if visible.size != menu.size {
            cx.defer_in(w, |s, _, cx| s.dismiss_menu(false, cx));
            return None;
        }
        let p = palette();
        let margin = zoom_px(8.);
        let width = ui_px(230.).min((visible.size.width - margin * 2.).max(px(1.)));
        let max_height = (visible.size.height - margin * 2.).max(px(1.));
        let normal = controls::button_height().max(ui_px(20.) + zoom_px(12.));
        let height = menu
            .items
            .iter()
            .fold(zoom_px(12.), |h, c| {
                h + match c.action {
                    Action::Heading => ui_px(17.) + zoom_px(10.),
                    Action::Divider => zoom_px(11.),
                    _ => normal,
                }
            })
            .min(max_height);
        let x = menu.at.x.clamp(
            visible.left() + margin,
            (visible.right() - margin - width).max(visible.left() + margin),
        );
        let y = menu.at.y.clamp(
            visible.top() + margin,
            (visible.bottom() - margin - height).max(visible.top() + margin),
        );
        let mut content = col()
            .id("screen-context")
            .role(Role::Menu)
            .aria_label(format!("Actions for {}", menu.row.title))
            .track_focus(&menu.focus)
            .track_scroll(&menu.scroll)
            .w(width)
            .max_h(max_height)
            .p(zoom_px(5.))
            .occlude()
            .bg(rgb(p.overlay))
            .rounded(radius(10.))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .shadow_lg()
            .overflow_y_scroll()
            .capture_key_down(cx.listener(Self::menu_key))
            .on_mouse_down_out(cx.listener(|s, _, _, cx| s.dismiss_menu(false, cx)));
        for (i, choice) in menu.items.iter().enumerate() {
            if choice.action == Action::Heading {
                content = content.child(
                    label(choice.text.clone(), 11.5, p.dim)
                        .font_weight(FontWeight::MEDIUM)
                        .px(zoom_px(9.))
                        .pt(zoom_px(6.))
                        .pb(zoom_px(4.))
                        .flex_none(),
                );
                continue;
            }
            if choice.action == Action::Divider {
                content = content.child(
                    div()
                        .mx(zoom_px(4.))
                        .my(zoom_px(5.))
                        .h(px(1.))
                        .flex_none()
                        .bg(rgb(p.line)),
                );
                continue;
            }
            let danger = choice.action == Action::Delete;
            let text = if danger {
                token("danger")
            } else if choice.current {
                p.sub
            } else {
                p.txt
            };
            let glyph = if danger { text } else { p.muted };
            let indent =
                (zoom_px(14.) * choice.depth as f32).min((width - ui_px(120.)).max(px(0.)));
            let button = command(("screen-action", i), choice.text.clone(), ButtonKind::Quiet)
                .role(Role::MenuItem)
                .tab_stop(false)
                .aria_selected(i == menu.selected)
                .w_full()
                .flex_none()
                .justify_start()
                .gap(zoom_px(9.))
                .min_h(normal)
                .pl(zoom_px(9.) + indent)
                .pr(zoom_px(9.))
                .relative()
                .children(self.marks.item("action", i))
                .when(i == menu.selected, |d| d.bg(rgba(p.active)))
                .when(matches!(choice.action, Action::Move(_)), |d| {
                    d.role(Role::MenuItemRadio).aria_toggled(if choice.current {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                })
                .child(icon(choice.icon, 15., glyph))
                .child(
                    label(choice.text.clone(), 13., text)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .when(choice.current, |d| {
                    d.child(icon("check", 14., p.accent_text))
                });
            content = content.child(if choice.disabled {
                button
                    .cursor_default()
                    .when(!choice.current, |d| d.opacity(0.5))
            } else {
                button
                    .on_hover(cx.listener(move |s, hover: &bool, _, cx| {
                        if *hover
                            && let Some(menu) = &mut s.menu
                            && menu.selected != i
                        {
                            menu.selected = i;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.menu_action(i, w, cx);
                        cx.stop_propagation();
                    }))
            });
        }
        let content = div()
            .relative()
            .w(width)
            .max_h(max_height)
            .child(content)
            .child(base::Scrollbar::vertical(&menu.scroll));
        Some(
            deferred(
                anchored()
                    .position(point(x, y))
                    .snap_to_window_with_margin(margin)
                    .child(appear(content, "screen-menu-fade", !cx.reduce_motion())),
            )
            .with_priority(5)
            .into_any_element(),
        )
    }
}
