use super::*;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(super) struct Key {
    computer: String,
    item: Option<(bool, String)>,
}

impl Key {
    pub fn computer(computer: &str) -> Self {
        Self {
            computer: computer.into(),
            item: None,
        }
    }
    pub fn item(computer: &str, item: Option<&Item>) -> Self {
        Self {
            computer: computer.into(),
            item: item.map(|i| (matches!(i, Item::Screen(_)), i.id().into())),
        }
    }
    pub fn row(row: &Row) -> Self {
        Self::item(&row.computer, row.item().as_ref())
    }
    fn matches(&self, row: &Row) -> bool {
        self.computer == row.computer
            && match &self.item {
                Some((screen, id)) => {
                    id == &row.id && row.kind == if *screen { Kind::Screen } else { Kind::Group }
                }
                None => row.kind == Kind::Computer,
            }
    }
}

pub(super) enum Line {
    Item(Row),
    Editor(usize),
    Error(usize, String),
    Note(String),
}
impl Line {
    pub fn row(&self) -> Option<&Row> {
        match self {
            Self::Item(r) => Some(r),
            _ => None,
        }
    }
}

pub(super) fn height() -> Pixels {
    control_px(if touch_controls() { 44. } else { 31. }).max(ui_px(21.) + zoom_px(8.))
}

fn indent(depth: usize, width: Pixels) -> Pixels {
    (zoom_px(16.) * depth.saturating_sub(1) as f32).min((width - ui_px(142.)).max(px(0.)))
}

impl Library {
    pub(super) fn filtered(&mut self, value: SharedString, cx: &mut Context<Self>) {
        if self.search == value {
            return;
        }
        self.search = value;
        self.scroll = UniformListScrollHandle::new();
        self.menu = None;
        self.cancel_drag();
        self.overlay_changed(cx);
        self.rebuild(cx);
    }

    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {
        let exists = |computer: &str| {
            self.model
                .shelf(computer)
                .is_some_and(|s| s.computer.online)
        };
        if let Some((c, _)) = &self.opening
            && !exists(c)
        {
            self.opening = None;
        }
        if self.editor.as_ref().is_some_and(|e| !e.valid(&self.model)) {
            self.editor = None;
            self.focus_name = false;
        }
        if self.menu.as_ref().is_some_and(|m| !m.valid(&self.model)) {
            self.menu = None;
        }
        if let Some(Dialog::Delete(remove)) = &mut self.modal
            && !exists(&remove.computer)
        {
            remove.error = Some("This computer is offline.".into());
            remove.busy = false;
        }
        if let Some(drag) = &self.drag
            && !exists(&drag.origin.computer)
        {
            self.cancel_drag();
        }
        self.overlay_changed(cx);
    }

    pub(super) fn rebuild(&mut self, cx: &mut Context<Self>) {
        let mut lines = Vec::new();
        let mut editing = None;
        let rows = self.model.tree(&self.search);
        let keys = if self.rows.is_empty() {
            HashSet::new()
        } else {
            rows.iter().map(Key::row).collect()
        };
        self.rows.retain(|k, _| keys.contains(k));
        let empty = rows.iter().all(|r| r.kind == Kind::Computer && !r.folded);
        for r in rows {
            let editor = self.editor.as_ref().filter(|e| e.anchor(&r));
            let depth = r.depth + usize::from(!editor.is_some_and(|e| e.rename()));
            let host = (r.kind == Kind::Computer)
                .then(|| self.model.shelf(&r.computer))
                .flatten();
            if !editor.is_some_and(|e| e.rename()) {
                lines.push(Line::Item(r));
            }
            if let Some(editor) = editor {
                editing = Some(lines.len());
                lines.push(Line::Editor(depth));
                if let Some(error) = editor.error.clone() {
                    lines.push(Line::Error(depth, error));
                }
            } else if let Some(host) = host
                && !host.listed
                && !host.loading
                && let Some(error) = host.error.clone()
            {
                lines.push(Line::Error(1, error));
            }
        }
        if empty && editing.is_none() {
            let status = if self.model.shelves().iter().any(|s| s.loading && !s.listed) {
                "Loading…"
            } else if !self.search.trim().is_empty() {
                "No matches"
            } else {
                "No screens"
            };
            lines.push(Line::Note(status.into()));
        }
        self.tree = lines;
        if let Some(index) = editing.filter(|_| self.focus_name) {
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
        if let Some(key) = &self.focus_next
            && let Some(i) = self.index(key)
        {
            self.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    pub(super) fn note_running(&mut self) {
        let Some(jobs) = self.model.jobs() else {
            return;
        };
        if let Some(r) = self.tree.iter_mut().find_map(|line| match line {
            Line::Item(r)
                if r.kind == Kind::Screen && r.computer == jobs.computer && r.id == jobs.screen =>
            {
                Some(r)
            }
            _ => None,
        }) {
            r.running = jobs.running();
        }
    }

    pub(super) fn index(&self, key: &Key) -> Option<usize> {
        self.tree
            .iter()
            .position(|line| line.row().is_some_and(|r| key.matches(r)))
    }

    fn target(&mut self, key: &Key, cx: &App) -> FocusHandle {
        self.rows
            .entry(key.clone())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    fn settle_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal.is_some() || self.menu.is_some() {
            return;
        }
        // Never let a delayed save or focus restoration steal a new click.
        // This matters on a phone when the software keyboard resizes the view.
        let previous = w.focused(cx);
        if self.focus_name && self.tree.iter().any(|line| matches!(line, Line::Editor(_))) {
            self.focus_name = false;
            let field = self.name.clone();
            cx.on_next_frame(w, move |s, w, cx| {
                if s.visible
                    && s.menu.is_none()
                    && s.modal.is_none()
                    && w.focused(cx)
                        .is_none_or(|focused| Some(focused) == previous)
                    && s.editor.as_ref().is_some_and(|e| !e.busy)
                {
                    field.update(cx, |q, cx| q.focus(w, cx));
                }
            });
        } else if let Some(key) = self.focus_next.take()
            && self.index(&key).is_some()
        {
            let target = self.target(&key, cx);
            cx.on_next_frame(w, move |s, w, cx| {
                if s.visible
                    && s.menu.is_none()
                    && s.modal.is_none()
                    && w.focused(cx)
                        .is_none_or(|focused| Some(focused) == previous)
                    && s.editor.is_none()
                    && s.index(&key).is_some()
                {
                    target.focus(w, cx);
                }
            });
        }
    }

    fn activate(&mut self, row: &Row, cx: &mut Context<Self>) {
        if row.kind == Kind::Screen {
            self.open(&row.computer, &row.id, cx);
        } else {
            self.model.toggle(
                &row.computer,
                (row.kind == Kind::Group).then_some(row.id.as_str()),
            );
            self.save_folds(cx);
            self.rebuild(cx);
        }
    }

    fn navigate(
        &mut self,
        key: &Key,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(i) = self.index(key) else { return };
        let Some(row) = self.tree[i].row().cloned() else {
            return;
        };
        let k = event.keystroke.key.as_str();
        let next = match k {
            "contextmenu" | "menu" | "f10" if k != "f10" || event.keystroke.modifiers.shift => {
                let scroll = self.scroll.0.borrow().base_handle.clone();
                let pos = scroll.bounds().origin
                    + point(zoom_px(12.), scroll.offset().y + height() * (i + 1) as f32);
                self.show_menu(row, pos, w, cx);
                None
            }
            "f2" if row.kind == Kind::Group => {
                self.rename(row, w, cx);
                None
            }
            "delete" if row.kind == Kind::Screen => {
                self.delete(&row.computer, &row.id, w, cx);
                None
            }
            "up" => self.tree[..i].iter().rev().find_map(Line::row),
            "down" => self.tree[i + 1..].iter().find_map(Line::row),
            "home" => self.tree.iter().find_map(Line::row),
            "end" => self.tree.iter().rev().find_map(Line::row),
            "left" if row.kind == Kind::Screen || row.folded => self.tree[..i]
                .iter()
                .rev()
                .filter_map(Line::row)
                .find(|r| r.depth < row.depth),
            "right" if row.kind != Kind::Screen && !row.folded => self
                .tree
                .get(i + 1)
                .and_then(Line::row)
                .filter(|r| r.depth > row.depth),
            "left" | "right" if row.kind != Kind::Screen => {
                self.activate(&row, cx);
                None
            }
            _ => return,
        };
        if let Some(row) = next {
            let target = Key::row(row);
            if let Some(index) = self.index(&target) {
                self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
                self.focus_next = Some(target);
                cx.notify();
            }
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn search_bar(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        row()
            .relative()
            .w_full()
            .min_h(controls::button_height())
            .flex_none()
            .gap(zoom_px(6.))
            .px(zoom_px(9.))
            .bg(rgba(token_rgba("input-bg")))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(8.))
            .in_focus(|d| d.border_color(rgb(p.accent_strong)))
            .children(self.marks.at("search"))
            .child(icon("search", 14., p.muted))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.query)
                        .appearance(false)
                        .bordered(false)
                        .with_size(ControlSize::Size(ui_px(13.) / 0.875))
                        .aria_label("Search screens"),
                ),
            )
            .when(!self.search.is_empty(), |d| {
                d.child(
                    glyph_button("clear-screen-search", "Clear search", "x").on_click(cx.listener(
                        |s, _, w, cx| {
                            s.set_query("", w, cx);
                            s.focus(w, cx);
                        },
                    )),
                )
            })
    }

    fn heading(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let loading = self.model.shelves().iter().any(|s| s.loading);
        row()
            .w_full()
            .flex_none()
            .gap(zoom_px(6.))
            .child(icon("layout-dashboard", 17., p.sub))
            .child(title("Screens", 16., p.txt).flex_1())
            .when(loading, |d| d.child(spinning(!cx.reduce_motion(), p.muted)))
            .child(
                glyph_button("refresh-screens", "Refresh screens", "refresh-cw")
                    .children(self.marks.at("refresh"))
                    .on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
            )
            .child(
                glyph_button("close-screens", "Close", "x")
                    .children(self.marks.at("close"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(LibraryEvent::Close))),
            )
    }

    fn render_line(&mut self, index: usize, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        let width = self.scroll.0.borrow().base_handle.bounds().size.width;
        match &self.tree[index] {
            Line::Item(r) => self
                .render_row(index, r.clone(), width, w, cx)
                .into_any_element(),
            Line::Editor(depth) => self.name_field(indent(*depth, width)).into_any_element(),
            Line::Error(depth, error) => {
                let hint = error.clone();
                row()
                    .h(height())
                    .w_full()
                    .min_w_0()
                    .pl(indent(*depth, width) + zoom_px(6.))
                    .gap(zoom_px(5.))
                    .id(("screen-row-error", index))
                    .role(Role::Alert)
                    .aria_label(error.clone())
                    .child(icon("circle-alert", 13., token("danger")))
                    .child(
                        label(error.clone(), 12., token("danger"))
                            .truncate()
                            .min_w_0()
                            .flex_1(),
                    )
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .into_any_element()
            }
            Line::Note(text) => center()
                .h(height())
                .w_full()
                .gap(zoom_px(6.))
                .child(label(text.clone(), 13., palette().muted))
                .into_any_element(),
        }
    }

    fn render_row(
        &mut self,
        index: usize,
        r: Row,
        width: Pixels,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        let key = Key::row(&r);
        let target = self.target(&key, cx);
        let focused = target.is_focused(w);
        let screen = r.kind == Kind::Screen;
        let host = r.kind == Kind::Computer;
        let opening = screen
            && self
                .opening
                .as_ref()
                .is_some_and(|(c, id)| c == &r.computer && id == &r.id);
        let current = screen
            && self
                .current
                .as_ref()
                .is_some_and(|(c, id)| c == &r.computer && id == &r.id);
        let tint = if current {
            p.txt
        } else if host {
            p.dim
        } else {
            p.sub
        };
        let glyph = match r.kind {
            Kind::Computer => "laptop",
            Kind::Group if r.folded => "folder",
            Kind::Group => "folder-open",
            Kind::Screen => "layout-dashboard",
        };
        let name = if r.running > 0 {
            format!("{}, {} running", r.title, r.running)
        } else {
            r.title.clone()
        };
        let group = SharedString::from(format!("screen-section-{index}"));
        let reveal = r.folded || focused || touch_controls();
        let usable = r.online && self.model.shelf(&r.computer).is_some_and(|s| !s.saving);
        let hint = self.hint(&r);
        let shown = indent(r.depth, width);
        let mut body = command(("screen-item", index), name, ButtonKind::Quiet)
            .relative()
            .track_focus(&target)
            .role(Role::TreeItem)
            .aria_level(r.depth + 1)
            .aria_selected(current)
            .when(!screen, |d| d.aria_expanded(!r.folded))
            .children(self.marks.item("row", index))
            .flex_1()
            .h_full()
            .justify_start()
            .min_w_0()
            .pl(zoom_px(if host { 8. } else { 10. }))
            .pr(zoom_px(6.))
            .gap(zoom_px(if host { 7. } else { 6. }))
            .when(current, |d| {
                d.bg(rgba(token_rgba("selected"))).child(
                    div()
                        .absolute()
                        .left_0()
                        .w(zoom_px(3.))
                        .h(control_px(16.))
                        .rounded_full()
                        .bg(rgb(p.accent_strong)),
                )
            })
            .child(icon(
                glyph,
                13.,
                if current {
                    p.sub
                } else if host {
                    p.dim
                } else {
                    p.muted
                },
            ))
            .child(
                label(r.title.clone(), if host { 11.5 } else { 13. }, tint)
                    .when(!screen || current, |d| d.font_weight(FontWeight::MEDIUM))
                    .min_w_0()
                    .truncate()
                    .flex_1(),
            )
            .when(host && !r.online, |d| {
                d.child(
                    label("Offline", 10.5, p.orange)
                        .flex_none()
                        .px(zoom_px(6.))
                        .rounded_full()
                        .bg(rgba(token_rgba("warning-soft"))),
                )
            })
            .when(r.running > 0 || opening, |d| {
                d.child(spinning(!cx.reduce_motion(), p.accent_text).size(control_px(12.)))
            })
            .when(!screen, |d| {
                d.child(
                    center()
                        .when(!reveal, |d| {
                            d.opacity(0.).group_hover(group.clone(), |d| d.opacity(1.))
                        })
                        .child(icon(
                            if r.folded {
                                "chevron-right"
                            } else {
                                "chevron-down"
                            },
                            12.,
                            p.dim,
                        )),
                )
            })
            .on_key_down(cx.listener(move |s, event, w, cx| s.navigate(&key, event, w, cx)))
            .when(
                !touch_controls() && !self.overlay_visible() && self.drag.is_none(),
                |d| d.tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx)),
            );
        let pressed = r.clone();
        let clicked = r.clone();
        let aux = r.clone();
        body = body
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e, w, cx| s.press(&pressed, e, w, cx)),
            )
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                if s.consume_click && matches!(e, ClickEvent::Mouse(_)) {
                    s.consume_click = false;
                    return;
                }
                if e.is_secondary() {
                    s.show_menu(clicked.clone(), e.position(), w, cx);
                } else if e.standard_click() {
                    s.activate(&clicked, cx);
                }
                cx.stop_propagation();
            }))
            .on_aux_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                if e.is_secondary() {
                    s.show_menu(aux.clone(), e.position(), w, cx);
                    cx.stop_propagation();
                }
            }));
        let mut line = row()
            .id(("screen-row", index))
            .relative()
            .group(group.clone())
            .w_full()
            .h(height())
            .pl(shown)
            .gap(zoom_px(2.))
            .pb(zoom_px(1.))
            .when(self.is_dragging(&r), |d| d.opacity(0.35))
            .when(self.is_destination(&r), |d| {
                d.bg(rgba(token_rgba("accent-soft")))
                    .rounded(radius(7.))
                    .border_1()
                    .border_color(rgba(token_rgba("accent-border")))
            })
            .child(body);
        if !screen && r.groupable {
            let name = format!("New group {} {}", if host { "on" } else { "in" }, r.title);
            let button = self
                .row_button(("screen-add-group", index), name, "folder-plus")
                .size(control_px(if touch_controls() { 42. } else { 26. }))
                .relative()
                .children(self.marks.item("add", index))
                .when(!reveal, |d| {
                    d.opacity(0.)
                        .group_hover(group, |d| d.opacity(1.))
                        .focus_visible(|d| d.opacity(1.))
                });
            return line.child(if usable {
                button.on_click(cx.listener(move |s, _, w, cx| s.add_group(r.clone(), w, cx)))
            } else {
                inactive(button)
            });
        }
        if screen && !self.compact {
            let jobs = r.clone();
            let button = self
                .row_button(("screen-jobs", index), "Jobs", "square-terminal")
                .relative()
                .children(self.marks.item("jobs", index));
            line = line.child(if r.online {
                button.on_click(
                    cx.listener(move |s, _, w, cx| s.show_jobs(&jobs.computer, &jobs.id, w, cx)),
                )
            } else {
                inactive(button)
            });
            let button = self
                .row_button(("screen-more", index), "Screen actions", "ellipsis")
                .relative()
                .children(self.marks.item("more", index));
            line = line.child(
                button.on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                    s.show_menu(r.clone(), e.position(), w, cx)
                })),
            );
        }
        line
    }

    fn row_button(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        glyph: &str,
    ) -> Stateful<Div> {
        if !self.overlay_visible() && self.drag.is_none() {
            return glyph_button(id, name, glyph);
        }
        // A pending hover timer survives a click until the pointer moves.
        // Remove its tooltip while a popup or a drag covers this action.
        command(id, name, ButtonKind::Quiet)
            .tab_stop(false)
            .size(controls::button_height())
            .flex_none()
            .child(icon(glyph, 15., palette().sub))
    }

    fn hint(&self, r: &Row) -> String {
        let Some(shelf) = self.model.shelf(&r.computer) else {
            return r.title.clone();
        };
        if r.kind == Kind::Group {
            return shelf
                .path(Some(&r.id))
                .iter()
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>()
                .join(" › ");
        }
        if r.kind == Kind::Screen
            && let Some(s) = shelf.screen(&r.id)
        {
            let mut parts = vec![s.title.as_str(), s.description.as_str(), s.folder_name()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            if r.running > 0 {
                parts.push_str(&format!(" · {} running", r.running))
            }
            return parts;
        }
        r.title.clone()
    }
}

impl Render for Library {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }
        if self.layer {
            return div().children(self.render_dialog(w, cx)).into_any_element();
        }
        self.settle_focus(w, cx);
        let rows = uniform_list(
            "screen-list",
            self.tree.len(),
            cx.processor(|s, range: Range<usize>, w, cx| {
                range.map(|i| s.render_line(i, w, cx)).collect()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let pane = div()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .id("screen-tree")
            .role(Role::Tree)
            .aria_label("Screens")
            .child(rows)
            .child(base::Scrollbar::vertical(&self.scroll))
            .child(self.gestures(cx));
        let mut body = col()
            .id("screen-library")
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .font_family(interface_font())
            .text_color(rgb(palette().txt))
            .gap(zoom_px(10.))
            .when(!self.embedded, |d| {
                d.px(zoom_px(if self.compact { 10. } else { 18. }))
            })
            .when(!self.compact, |d| {
                d.py(zoom_px(14.)).child(self.heading(cx))
            })
            .when(!self.embedded, |d| d.child(self.search_bar(cx)))
            .child(pane)
            .capture_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key != "escape" || s.overlay_visible() {
                    return;
                }
                if s.drag.is_some() {
                    s.cancel_drag();
                    cx.notify();
                } else if s.editor.is_some() {
                    s.cancel_name(cx);
                } else if !s.search.is_empty() {
                    s.set_query("", w, cx);
                } else if !s.compact {
                    cx.emit(LibraryEvent::Close);
                } else {
                    return;
                }
                w.prevent_default();
                cx.stop_propagation();
            }));
        if let Some(overlay) = self.render_drag(w) {
            body = body.child(overlay);
        }
        if let Some(menu) = self.render_menu(w, cx) {
            body = body.child(menu);
        }
        if let Some(dialog) = self.render_dialog(w, cx) {
            body = body.child(dialog);
        }
        body.into_any_element()
    }
}
