//! The chat header and project browser are shared between the desktop and
//! Viewer. The workspace routes requests to the owning host. This controller
//! never opens a host path and never stores provider credentials.
mod actions;
mod agents;
mod browser;
mod glyphs;
mod icons;
mod location;
mod menus;
mod paths;
mod places;
mod preferences;
#[cfg(test)]
mod reference;
mod selection;
mod start;
use super::*;
use crate::controls::{self, ButtonKind, Opened};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
use studio_domain::Location;

// A deferred popup or a height-constrained dialog needs the animation on
// its measured element. An intervening div would lose the available height.
fn fade(panel: impl IntoElement + Styled + 'static, id: &'static str, motion: bool) -> AnyElement {
    if !motion {
        return panel.into_any_element();
    }
    panel
        .with_animation(id, Animation::new(Duration::from_millis(150)), |v, t| {
            v.opacity(t)
        })
        .into_any_element()
}

#[derive(Default)]
pub(super) struct Header {
    icons: icons::Icons,
    prefs: preferences::Preferences,
    menus: Option<menus::Menus>,
    dialog: Option<browser::Browser>,
    actions: actions::Overflow,
    pub(super) pending: Option<String>,
    agent_open: u64,
}
impl Header {
    fn opened(&self, cx: &App) -> bool {
        self.menus.as_ref().is_some_and(|m| m.open(cx))
            || self.dialog.as_ref().is_some_and(|d| d.open(cx))
    }
    pub(super) fn leave(&mut self, cx: &mut App) {
        self.pending = None;
        self.dialog = None;
        self.actions.hide();
        if let Some(m) = &self.menus {
            m.close(cx);
        }
    }
}
impl Studio {
    pub(super) fn setup_header(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.setup_project_preferences(w, cx);
        let state = self.ws_mut();
        state.writing.header.actions.setup(&state.active, cx);
        let ws = self.ws();
        if ws.page != Page::Chats {
            if ws.writing.header.opened(cx)
                || ws.writing.header.dialog.is_some()
                || ws.writing.header.actions.visible()
            {
                self.ws_mut().writing.header.leave(cx);
            }
            return;
        }
        if ws.writing.header.menus.is_none() {
            let menus = menus::Menus::new(ws, w, cx);
            self.ws_mut().writing.header.menus = Some(menus);
        }
        if self.ws().panel != Some(Panel::Folder) {
            self.ws_mut().writing.header.dialog = None;
        }
    }
    pub(super) fn header_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let header = &self.ws().writing.header;
        if header.opened(cx) {
            return true;
        }
        if self.ws().panel == Some(Panel::Folder) {
            return self.browser_key(key, w, cx);
        }
        if header.actions.visible() && key.key == "escape" {
            self.close_actions(w, cx);
            cx.stop_propagation();
            w.prevent_default();
            return true;
        }
        false
    }
    pub(in crate::workspace) fn chat_header(
        &self,
        space: f32,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if Self::short_keyboard(w) {
            return div();
        }
        let Some(menus) = &self.ws().writing.header.menus else {
            return div();
        };
        let p = palette();
        let phone = Self::composer_phone(w);
        let narrow = space <= f32::from(ui_px(650.));
        let pad = if narrow { 6. } else { 16. };
        let graph = self.ws().workflow_mode();
        let (left, right, gap) = if graph {
            if phone { (8., 6., 6.) } else { (14., 12., 6.) }
        } else {
            (pad, pad, 8.)
        };
        let (actions, width) = self.header_actions(space, phone, w, cx);
        let room =
            (space - width - f32::from(zoom_px(left + right + if graph { gap * 2. } else { gap })))
                .max(1.);
        let bar = row()
            .w_full()
            .flex_none()
            .when(graph, |d| {
                d.min_h(control_px(if phone { 56. } else { 48. }))
                    .py(zoom_px(6.))
            })
            .when(!graph, |d| d.h(control_px(if phone { 56. } else { 48. })))
            .pl(zoom_px(left))
            .pr(zoom_px(right))
            .gap(zoom_px(gap))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(menus.buttons(self, room, phone, w, cx))
            .child(fill_space())
            .child(actions);
        col()
            .w_full()
            .flex_none()
            .child(bar)
            .children(self.next_reply_line(cx))
    }
    pub(in crate::workspace) fn chat_welcome(&self, compact: bool) -> impl IntoElement + use<> {
        let ws = self.ws();
        let p = palette();
        let provider = ws.settings().provider;
        let (name, account) = ws.selected_agent_name();
        let flow = ws
            .fresh
            .extra
            .get("workflow")
            .filter(|_| ws.selected().is_none());
        let heading = match flow {
            Some(item) if item["id"].is_string() => "What should change?",
            Some(item) if item["mode"] == "mission" => "What’s the goal?",
            Some(_) => "What should it do?",
            None => "What’s on your mind?",
        };
        super::super::entrance::rise(
            col()
                .max_w_full()
                .px(zoom_px(12.))
                // Reserve the same end gutter as the desktop transcript.
                .when(cfg!(windows) && !compact, |d| d.pr(zoom_px(22.)))
                .items_center()
                .text_center()
                .when_some(ws.inspect.as_ref(), |d, p| {
                    d.relative().child(p.bounds("chat-welcome".into()))
                })
                .child(
                    welcome_mark(provider.id(), account)
                        .id("welcome-provider")
                        .aria_hidden(),
                )
                .child(
                    label(format!("A conversation with {name}"), 12., p.muted)
                        .font_weight(FontWeight::MEDIUM)
                        .mt(zoom_px(14.))
                        .max_w_full(),
                )
                .child(
                    tight_label(heading, if compact { 22. } else { 28. }, p.txt)
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(ui_px(if compact { 27.5 } else { 35. }))
                        .max_w_full()
                        .mt(zoom_px(8.))
                        .id("welcome-heading")
                        .role(Role::Heading)
                        .aria_label(heading)
                        .aria_level(1),
                ),
            ws.entrances.welcome.alpha,
        )
    }
}
