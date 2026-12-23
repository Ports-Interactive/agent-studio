//! Import theme of Settings → Appearance: a theme pasted as the text another device copied.
use super::Appearance;
use crate::{
    look::{self, HasLook, appearance::Preference, themes::Theme},
    model::new_id,
    settings::parts::alert_in_form,
    ui::{Button, Kind, icon, icon_baseline, in_line, text_area},
};
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Styled, Window,
    base::input::{InputEvent, TextareaState},
    div,
    prelude::*,
    px,
};

pub(super) struct Import {
    open: bool,
    /// What was pasted, which stays when the form is put away.
    text: Entity<TextareaState>,
    refused: bool,
    opens: FocusHandle,
}

impl Import {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Appearance>) -> Self {
        let text = cx.new(|cx| TextareaState::new(window, cx).placeholder("Paste a copied theme"));
        cx.subscribe(&text, |card: &mut Appearance, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                card.import.refused = false;
                cx.notify();
            }
        })
        .detach();
        Self {
            open: false,
            text,
            refused: false,
            opens: cx.focus_handle(),
        }
    }
}

impl Appearance {
    fn open_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.import.open = true;
        self.import.refused = false;
        self.import.text.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn cancel_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.import.open = false;
        self.import.opens.focus(window, cx);
        cx.notify();
    }

    /// Adds the theme pasted and shows it at once, in its own appearance.
    fn import_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.import.text.read(cx).value();
        let pasted = Theme::from_text(&text, new_id().to_string());
        self.import.refused = pasted.is_none();
        cx.notify();
        let Some(theme) = pasted else {
            return;
        };
        self.import.open = false;
        self.import
            .text
            .update(cx, |text, cx| text.set_value("", window, cx));
        let mode = theme.mode;
        look::change(cx, true, |settings| settings.add_theme(theme));
        if look::preference(cx) != Preference::System {
            look::prefer(Preference::read(Some(mode.name())), cx);
        }
        self.focus_theme(mode, window, cx);
    }

    pub(super) fn import(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        if !self.import.open {
            let below = px(3.) + icon_baseline(14., look.text_sm, &look);
            let open = Button::new("import-theme", "Import theme")
                .kind(Kind::Text)
                .leading(icon("import", 14.))
                .track_focus(&self.import.opens)
                .on_click(cx.listener(|card, _, window, cx| card.open_import(window, cx)));
            return in_line(open, below, cx).pt(px(14.)).into_any_element();
        }
        let empty = self.import.text.read(cx).value().trim().is_empty();
        let put_away = cx.listener(|card, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                card.cancel_import(window, cx);
                cx.stop_propagation();
            }
        });
        let import = Button::new("add-theme", "Import")
            .kind(Kind::Primary)
            .disabled(empty)
            .on_click(cx.listener(|card, _, window, cx| card.import_theme(window, cx)));
        let cancel = Button::new("cancel-import", "Cancel")
            .on_click(cx.listener(|card, _, window, cx| card.cancel_import(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .mt(px(14.))
            .capture_key_down(put_away)
            .child(
                div().font(look.code.font(FontWeight(400.))).child(
                    text_area("import-text", "Theme to import", &self.import.text)
                        .rows(5)
                        .size(look.text_sm)
                        .invalid(self.import.refused),
                ),
            )
            .when(self.import.refused, |this| {
                this.child(alert_in_form("This is not a theme.", cx))
            })
            .child(div().flex().gap(px(8.)).child(import).child(cancel))
            .into_any_element()
    }
}
