//! Conversation and reorder popovers retain the workspace actions, including
//! the identity and revision checks of the corresponding destructive dialogs.
//! Rebuild the key map with the visible controls, so an update cannot invoke
//! a stale action under the keyboard cursor.
use super::*;
use std::{cell::RefCell, rc::Rc};

type Invoke = Rc<dyn Fn(&mut Studio, &mut Window, &mut Context<Studio>)>;

#[derive(Default)]
pub(super) struct Menu {
    anchor: Point<Pixels>,
    actions: RefCell<Vec<(String, Invoke)>>,
    selected: Option<String>,
    pub(super) return_to_row: bool,
    keyboard: bool,
    scroll: ScrollHandle,
}
impl Menu {
    fn index(&self) -> Option<usize> {
        let rows = self.actions.borrow();
        if let Some(key) = &self.selected {
            rows.iter().position(|(id, _)| id == key)
        } else {
            (!rows.is_empty()).then_some(0)
        }
    }
}

fn next(key: &str, current: Option<usize>, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match key {
        "home" => 0,
        "end" => count - 1,
        "down" => current.map_or(0, |i| (i + 1) % count),
        "up" => current.map_or(count - 1, |i| (i + count - 1) % count),
        _ => return None,
    })
}

impl Studio {
    pub(in crate::workspace) fn nav_menu_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(&self.ws().panel, Some(Panel::Order(_) | Panel::Chat(_))) {
            return false;
        }
        let key = k.key.as_str();
        let menu = &mut self.ws_mut().nav.menu;
        let current = menu.index();
        let count = menu.actions.borrow().len();
        if matches!(key, "escape" | "tab") {
            let origin = match &self.ws().panel {
                Some(Panel::Chat(id)) => Some(id.clone()),
                _ => None,
            };
            self.dismiss_panel(w, cx);
            if !origin.is_some_and(|id| self.restore_menu_row(&id, w, cx)) {
                self.ws().nav.focus.focus(w, cx);
            }
        } else if let Some(index) = next(key, current, count) {
            menu.selected = Some(menu.actions.borrow()[index].0.clone());
            menu.keyboard = true;
            menu.scroll.scroll_to_item(index);
        } else if matches!(key, "enter" | "space") {
            let run =
                current.and_then(|i| menu.actions.borrow().get(i).map(|(_, run)| run.clone()));
            if let Some(run) = run {
                run(self, w, cx);
            }
        } else {
            // The menu owns its focus. Keep conversation shortcuts out of the popover.
            return true;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(in crate::workspace) fn nav_menu_actions(&self) {
        self.ws().nav.menu.actions.borrow_mut().clear();
    }

    pub(in crate::workspace) fn nav_menu_item(
        &self,
        id: String,
        text: SharedString,
        glyph: &'static str,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let p = palette();
        let menu = &self.ws().nav.menu;
        let mut entries = menu.actions.borrow_mut();
        let selected = menu.keyboard
            && menu
                .selected
                .as_ref()
                .map_or(entries.is_empty(), |key| key == &id);
        let run: Invoke = Rc::new(run);
        let danger = matches!(id.as_str(), "delete" | "discard");
        let glyph = match (id.as_str(), text.as_ref()) {
            ("pins", "Unpin") => "pin-off",
            ("snoozes", _) => "alarm-clock",
            _ => glyph,
        };
        let tip = match (id.as_str(), text.as_ref()) {
            ("snoozes", "Snooze") => Some("Until the app restarts"),
            ("fork-conversation", _) => Some("Start a separate chat from the finished replies"),
            _ => None,
        };
        let shown = if id == "delete" {
            SharedString::from("Delete conversation")
        } else {
            text
        };
        let fg = if danger { p.alert } else { p.txt };
        entries.push((id.clone(), run.clone()));
        self.action_base(id, shown.clone(), cx, move |s, w, cx| run(s, w, cx))
            .hover(move |d| {
                d.bg(if danger {
                    rgba(token_rgba("danger-soft"))
                } else {
                    rgba(p.active)
                })
            })
            .role(Role::MenuItem)
            .when(selected, |b| b.aria_active_descendant())
            .tab_stop(false)
            .when_some(tip, |b, tip| {
                b.tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
            })
            .w_full()
            .min_h(control_px(if touch_controls() { 44. } else { 32. }))
            .py(zoom_px(6.))
            .px(zoom_px(9.))
            .gap(zoom_px(9.))
            .rounded(radius(6.))
            .when(selected, |d| {
                d.bg(if danger {
                    rgba(token_rgba("danger-soft"))
                } else {
                    rgba(p.active)
                })
            })
            .when(!glyph.is_empty(), |d| {
                d.child(icon(glyph, 15., if danger { fg } else { p.muted }))
            })
            .child(label(shown, 13., fg).flex_1().min_w_0())
    }
}

impl Studio {
    /// The pointer supplies a real client position. For keyboard invocations
    /// use the corresponding virtualized row, adjusted by current scrolling.
    pub(super) fn open_nav_menu(
        &mut self,
        panel: Panel,
        index: usize,
        at: Option<Point<Pixels>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keyboard = at.is_none() && self.ws().nav.keyboard;
        let pos = at.unwrap_or_else(|| {
            let scroll = &self.ws().nav.scroll[self.history as usize];
            let bounds = scroll.bounds();
            let list = self.ws().navigation_rows(self.history, cx);
            let layout = list.layout(w);
            let y = layout
                .slots
                .get(index)
                .map_or(px(0.), |slot| slot.top + slot.height * 0.75);
            point(
                bounds.left() + zoom_px(42.),
                bounds.top() + scroll.offset().y + y,
            )
        });
        self.nav_cursor(index, keyboard);
        self.ws_mut().nav.menu = Menu {
            anchor: pos,
            keyboard,
            ..Default::default()
        };
        self.show_panel(panel, w, cx);
    }

    pub(in crate::workspace) fn nav_menu(
        &self,
        name: &'static str,
        content: Div,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let margin = zoom_px(8.);
        let menu = &self.ws().nav.menu;
        let anchor = menu.anchor;
        let card = col()
            .id("chat-menu")
            .role(Role::Menu)
            .aria_label(name)
            .occlude()
            .w((px(width) - margin * 2.).max(px(1.)).min(ui_px(210.)))
            .max_h((px(height) - margin * 2.).max(px(1.)))
            .bg(rgb(p.overlay))
            .rounded(radius(10.))
            .border_1()
            .border_color(rgb(p.strong))
            .shadow_lg()
            .p(zoom_px(5.))
            .overflow_hidden()
            .child(
                col()
                    .id("panel-scroll")
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&menu.scroll)
                    .child(content),
            );
        let panel = if self.motion {
            card.with_animation(
                "nav-pop",
                Animation::new(Duration::from_millis(150)),
                |d, t| d.opacity(t),
            )
            .into_any_element()
        } else {
            card.into_any_element()
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                div()
                    .id("dismiss-panel")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|s, _, w, cx| s.dismiss_panel(w, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|s, _, w, cx| s.dismiss_panel(w, cx)),
                    ),
            )
            .child(
                anchored()
                    .position(anchor)
                    .snap_to_window_with_margin(margin)
                    .child(panel),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::next;
    use std::prelude::v1::test;
    #[test]
    fn context_menu_wraps_and_never_activates_a_missing_item() {
        assert_eq!(next("end", None, 0), None);
        assert_eq!(next("up", Some(0), 3), Some(2));
        assert_eq!(next("down", Some(2), 3), Some(0));
        assert_eq!(next("home", Some(2), 3), Some(0));
        assert_eq!(next("end", Some(0), 3), Some(2));
        assert_eq!(next("enter", None, 3), None);
    }
}
