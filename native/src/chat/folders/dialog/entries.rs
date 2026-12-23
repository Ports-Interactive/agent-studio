//! The list of the dialog: the folders of the one shown, and what is said where there are none.
use super::{DIMMED, FolderDialog, Line, plain::Plain};
use crate::{
    look::{HasLook, Tokens},
    motion::{EASE, fading, moving},
    ui::{
        DISABLED, Held, Hinted, TextStyles, Touchable, faded, icon, ringed, scroll_list,
        shows_focus, spoken,
    },
};
use gpui_kit::{
    AnyElement, Context, HighlightStyle, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, StyledText, Window, div, list, prelude::*,
    px,
};

impl FolderDialog {
    pub(super) fn entries(
        &self,
        look: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let shown =
            |share: bool, dimmed: f32, name: &'static str, over, window: &mut _, cx: &mut _| {
                let shown = if share { dimmed } else { 1. };
                moving(&"folders/list".into(), name, shown, over, EASE, window, cx)
            };
        let opens = self.loading.is_some() && self.listing.is_some();
        let dimmed = shown(opens, DIMMED, "dimmed", look.duration, window, cx);
        let rows = shown(
            self.busy(),
            DISABLED,
            "rows",
            look.duration_fast,
            window,
            cx,
        );
        let has_folders = self.first(&self.lines).is_some();
        let list = list(
            self.rows.clone(),
            cx.processor(move |this, at: usize, window, cx| this.line(at, rows, window, cx)),
        );
        let entries = scroll_list("folders/entries", &self.rows, list.size_full().p(px(4.)))
            .size_full()
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.surface_sunken);
        let whole = div()
            .id("folders/list")
            .role(Role::ListBox)
            .aria_label("Folders")
            .track_focus(&self.list.clone().tab_stop(has_folders))
            .on_key_down(cx.listener(Self::list_key))
            .flex_1()
            .min_h(px(140.))
            .overflow_hidden()
            .rounded(look.radius_lg)
            .child(entries);
        faded(whole, dimmed)
    }

    fn line(
        &mut self,
        at: usize,
        shown: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let state = |says: SharedString| {
            spoken("folders/says", says)
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(14.))
                .text_color(look.text_muted)
                .text_size(look.text_sm)
                .leading(look.leading_normal)
        };
        const LOADS: &str = "Loading folders…";
        match self.lines.get(at) {
            Some(Line::Folder(place)) => {
                let place = *place;
                faded(self.folder(at, place, window, cx), shown).into_any_element()
            }
            Some(Line::Jump(path)) => {
                let jump = self.jump(path.clone(), &look, cx);
                div().pb(px(4.)).child(jump).into_any_element()
            }
            Some(Line::Says(words)) => {
                let says = state(words.clone());
                says.child(words.clone()).into_any_element()
            }
            Some(Line::Loads) => state(LOADS.into())
                .child(icon("refresh-cw", 15.).color(look.text_muted).spins(true))
                .child(LOADS)
                .into_any_element(),
            None => div().into_any_element(),
        }
    }

    fn jump(&self, path: SharedString, look: &Tokens, cx: &Context<Self>) -> Plain {
        let words = SharedString::from(format!("Open {path}"));
        let named = HighlightStyle {
            color: Some(look.accent_text),
            font_weight: Some(gpui_kit::FontWeight(600.)),
            ..HighlightStyle::default()
        };
        let said =
            StyledText::new(words.clone()).with_highlights([("Open ".len()..words.len(), named)]);
        let (dashed, color) = (look.accent_border, look.text_secondary);
        Plain {
            name: words,
            hint: None,
            colors: [
                [look.accent_soft.opacity(0.), look.accent_soft],
                [look.text_secondary, look.text],
            ],
            radius: look.radius_md,
            lies: Box::new(move |button, look| {
                button
                    .w_full()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(8.))
                    .border_1()
                    .border_dashed()
                    .border_color(dashed)
                    .sized(look.text_sm, look)
                    .child(icon("folder-open", 15.).color(color))
                    .child(div().flex_1().min_w(px(0.)).child(said))
                    .child(icon("chevron-right", 14.).color(color))
            }),
            ..self.opens("jump", path, cx)
        }
    }

    fn folder(
        &self,
        at: usize,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entries = self.listing.as_ref().map(|listing| &listing.entries);
        let Some(entry) = entries.and_then(|entries| entries.get(place)) else {
            return div().into_any_element();
        };
        let look = cx.look();
        let id = SharedString::from(format!("folders/folder/{}", entry.path));
        let focus = if at == self.at {
            &self.list
        } else {
            &self.elsewhere
        };
        let held = Held::new(id, Some(focus), !self.busy(), window, cx);
        let on = shows_focus(focus, window);
        let lit = held.hovered() || on;
        let (background, color) = match lit {
            true => (look.hover, look.text),
            false if entry.hidden => (look.hover.opacity(0.), look.text_muted),
            false => (look.hover.opacity(0.), look.text_secondary),
        };
        let background = fading(&held.id, "background", background, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let (mark, marked) = match entry.repository {
            true => ("folder-git-2", look.accent_strong),
            false => ("folder", look.text_muted),
        };
        let badge = entry.repository.then(|| {
            div()
                .flex_none()
                .px(px(6.))
                .rounded_full()
                .border_1()
                .border_color(look.accent_border)
                .text_color(look.accent_text)
                .font_family(look.code.family.clone())
                .text_size(look.text_2xs)
                .line_height(look.text_px(16.))
                .child("git")
        });
        let says = match entry.repository {
            true => SharedString::from(format!("{} · Git repository", entry.path)),
            false => entry.path.clone(),
        };
        let first = self.first(&self.lines).unwrap_or(0);
        let path = entry.path.clone();
        let usable = !self.busy();
        let row = div()
            .id(held.id.clone())
            .role(Role::ListBoxOption)
            .aria_label(entry.name.clone())
            .aria_position_in_set(at + 1 - first)
            .aria_size_of_set(self.lines.len() - first)
            .when(at == self.at, |this| this.aria_active_descendant())
            .touches(&held.touch)
            .hint(says)
            .flex()
            .items_center()
            .w_full()
            .min_w(px(0.))
            .gap(px(10.))
            .px(px(10.))
            .py(px(7.))
            .rounded(look.radius_md)
            .bg(background)
            .text_color(color)
            .sized(look.text_base, &look)
            .map(|this| match usable {
                true => this.cursor_pointer(),
                false => this.cursor_not_allowed(),
            })
            .when(usable, |this| {
                this.on_click(cx.listener(move |this, _, window, cx| {
                    this.load(path.clone(), window, cx);
                }))
            })
            .child(icon(mark, 17.).color(marked))
            .child(div().flex_1().min_w(px(0.)).child(entry.name.clone()))
            .children(badge)
            .child(icon("chevron-right", 14.).color(look.text_faint));
        ringed(row, &held, look.radius_md).into_any_element()
    }
}
