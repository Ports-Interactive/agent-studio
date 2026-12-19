use super::*;

pub(in crate::workspace) struct Navigator {
    pub(in crate::workspace) focus: FocusHandle,
    pub(super) drawer: gesture::Drawer,
    pub(in crate::workspace) mode: FocusHandle,
    pub(super) tab: FocusHandle,
    pub(super) row_focus: follow::RowFocus,
    pub(super) scroll: [base::VirtualListScrollHandle; 2],
    pub(super) index: usize,
    pub(super) keyboard: bool,
    pub(super) clock: std::cell::Cell<Option<u64>>,
    pub(super) alarm: std::cell::RefCell<Option<gpui_kit::Task<()>>>,
    pub(super) drag: Option<drag::Drag>,
    pub(super) landing: Option<drag::Landing>,
    pub(super) eat_release: bool,
    pub(super) menu: menu::Menu,
    pub(super) search: search::Search,
    pub(super) replies: activity::Replies,
}
impl Navigator {
    pub(in crate::workspace) fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            drawer: gesture::Drawer::new(cx),
            mode: cx.focus_handle().tab_stop(true),
            tab: cx.focus_handle().tab_stop(true),
            row_focus: follow::RowFocus::new(cx),
            scroll: std::array::from_fn(|_| base::VirtualListScrollHandle::new()),
            index: 0,
            keyboard: false,
            clock: Default::default(),
            alarm: Default::default(),
            drag: None,
            landing: None,
            eat_release: false,
            menu: Default::default(),
            search: Default::default(),
            replies: Default::default(),
        }
    }
}
impl Studio {
    pub(in crate::workspace) fn nav_report(&self, w: &Window) -> Value {
        let nav = &self.ws().nav;
        json!({"drawer":nav.drawer.report(w),"focused":nav.focus.is_focused(w),"index":nav.index,"keyboard":nav.keyboard,"pressed":nav.drag.is_some(),"landing":nav.landing(),"draftLayout":self.ws().drafts.navigation_revision(),"history":self.history,"searching":nav.search.pending(),"motion":self.look.sidebar_motion()})
    }
    pub(super) fn toggle_section(&mut self, key: &str, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        if !ws.closed_groups.remove(key) {
            ws.closed_groups.insert(key.to_string());
        }
        ws.nav_index.clear();
        cx.notify();
    }
    pub(super) fn navigation_tab(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if e.keystroke.modifiers.modified() || self.ws().panel.is_some() {
            return;
        }
        let count = if self.ws().shelf_view().is_some() {
            3
        } else {
            2
        };
        let current = if self.ws().shelf_tab().is_some() {
            2
        } else {
            self.history as usize
        };
        let next = match e.keystroke.key.as_str() {
            "left" => (current + count - 1) % count,
            "right" => (current + 1) % count,
            "home" => 0,
            "end" => count - 1,
            "down" if current < 2 => {
                let entries = self.ws().navigation_rows(self.history, cx);
                let index = entries
                    .rows
                    .iter()
                    .position(|e| !matches!(e, Entry::Heading(_)));
                // Keep the panel reachable during search and with no rows.
                // Its status announces which section needs attention.
                self.nav_cursor(index.unwrap_or_default(), index.is_some());
                self.ws().nav.focus.focus(w, cx);
                cx.stop_propagation();
                w.prevent_default();
                cx.notify();
                return;
            }
            _ => return,
        };
        if next == 2 {
            self.open_shelf(w, cx)
        } else {
            self.leave_shelf(cx);
            self.history = next == 1;
            self.nav_cursor(0, false);
        }
        self.ws().nav.tab.focus(w, cx);
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
    pub(super) fn row_key(
        &mut self,
        index: usize,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let k = &e.keystroke;
        if !k.modifiers.platform
            && !k.modifiers.control
            && matches!(
                k.key.as_str(),
                "up" | "down" | "left" | "right" | "home" | "end" | "contextmenu" | "f10"
            )
        {
            self.ws().nav.focus.focus(w, cx);
            self.nav_cursor(index, true);
            self.navigation_key(e, w, cx);
            if matches!(self.ws().panel, Some(Panel::Chat(_))) {
                self.ws_mut().nav.menu.return_to_row = true;
            }
        }
    }
    pub(super) fn navigation_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let k = &e.keystroke;
        if !self.ws().nav.focus.is_focused(w)
            || k.modifiers.platform
            || k.modifiers.control
            || self.ws().panel.is_some()
        {
            return;
        }
        let list = self.ws().navigation_rows(self.history, cx);
        if list.rows.is_empty() {
            return;
        }
        let current = self.ws().nav.index.min(list.rows.len() - 1);
        let row = &list.rows[current];
        let mut next = current;
        match k.key.as_str() {
            "up" | "down" if k.modifiers.alt && !k.modifiers.shift => {
                self.move_row(current, if k.key == "up" { -1 } else { 1 }, true, w, cx);
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            "up" => next = next.saturating_sub(1),
            "down" => next = (next + 1).min(list.rows.len() - 1),
            "home" => next = 0,
            "end" => next = list.rows.len() - 1,
            "left" | "right" if matches!(row, Entry::Group { .. }) => {
                if self.ws().closed_groups.contains(row.id()) == (k.key == "right") {
                    self.toggle_section(row.id(), cx)
                }
            }
            "enter" | "space" => match row {
                Entry::Group { .. } => self.toggle_section(row.id(), cx),
                Entry::Workflow(id) => self.open_run_row(id, w, cx),
                Entry::Heading(_) => {}
                _ => self.open_navigation_entry(row, w, cx),
            },
            "f10" | "contextmenu"
                if (k.key != "f10" || k.modifiers.shift)
                    && matches!(row, Entry::Group { .. })
                    && self.nav_moves(row.id(), cx).is_some() =>
            {
                self.open_nav_menu(Panel::Order(row.id().into()), current, None, w, cx)
            }
            "f10" | "contextmenu"
                if (k.key != "f10" || k.modifiers.shift)
                    && matches!(row, Entry::Conversation { .. } | Entry::Scratch(_)) =>
            {
                self.open_nav_menu(Panel::Chat(row.id().into()), current, None, w, cx)
            }
            _ => return,
        }
        if matches!(list.rows.get(next), Some(Entry::Heading(_))) {
            next = if next < current && next > 0 {
                next - 1
            } else {
                (next + 1).min(list.rows.len() - 1)
            };
        }
        self.nav_cursor(next, true);
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
    pub(super) fn nav_cursor(&mut self, index: usize, keyboard: bool) {
        let history = self.history;
        let nav = &mut self.ws_mut().nav;
        nav.index = index;
        nav.keyboard = keyboard;
        if keyboard {
            nav.scroll[history as usize].scroll_to_item(index, ScrollStrategy::Nearest)
        }
    }
    pub(super) fn move_row(
        &mut self,
        index: usize,
        step: isize,
        keyboard: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if !ws.query.is_empty() {
            return;
        }
        let list = ws.navigation_rows(self.history, cx);
        let Some(row) = list.rows.get(index) else {
            return;
        };
        let Some((space, scope, id)) = row.movement() else {
            return;
        };
        let peers = list
            .rows
            .iter()
            .filter_map(|e| e.movement())
            .filter(|(s, p, _)| *s == space && *p == scope)
            .map(|(_, _, id)| id.to_owned())
            .collect::<Vec<_>>();
        let Some(at) = peers.iter().position(|key| key == id) else {
            return;
        };
        let to = at.saturating_add_signed(step).min(peers.len() - 1);
        if self
            .ws_mut()
            .store
            .sidebar_move(space, &peers, id, to, millis())
        {
            let next = self.ws().navigation_rows(self.history, cx);
            if let Some(idx) = next
                .rows
                .iter()
                .position(|e| e.movement() == Some((space, scope, id)))
            {
                self.nav_cursor(idx, keyboard);
                if keyboard {
                    self.ws().nav.focus.focus(w, cx)
                }
            }
            self.flush(w, cx);
            cx.notify()
        }
    }
}
