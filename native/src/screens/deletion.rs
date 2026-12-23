//! Asks whether to delete a screen (ScreenView.svelte's dialog), which goes from the computer that
//! keeps it with all it holds there.
use super::{
    calls,
    page::{self, ScreenPage},
    shelves::Shelves,
};
use crate::{
    look::HasLook,
    model::HasModel,
    ui::{Button, Kind, dialog, dialog_actions, dialog_error, dialog_text},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, HighlightStyle, IntoElement, ParentElement,
    Render, Role, SharedString, Styled, StyledText, WeakEntity, Window, div, prelude::*, px,
};
use serde_json::{Value, json};

pub struct Deletion {
    page: WeakEntity<ScreenPage>,
    environment: SharedString,
    id: SharedString,
    title: SharedString,
    computer: SharedString,
    deleting: bool,
    error: Option<SharedString>,
}

impl Deletion {
    pub const ID: &'static str = "delete-screen";

    /// What lies over the window while it asks about the screen `id`.
    pub fn over(id: &str) -> SharedString {
        format!("{}/{id}", Self::ID).into()
    }

    pub fn new(
        page: WeakEntity<ScreenPage>,
        environment: &SharedString,
        [id, title, computer]: [SharedString; 3],
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|_| Self {
            page,
            environment: environment.clone(),
            id,
            title,
            computer,
            deleting: false,
            error: None,
        })
    }

    fn close(&self, cx: &mut App) {
        let (nav, over) = (cx.model().nav.clone(), Self::over(&self.id));
        nav.update(cx, |nav, cx| nav.close(&over, cx));
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        (self.deleting, self.error) = (true, None);
        let request = json!({ "op": "delete", "id": self.id });
        let asked = calls::ask::<Value>(&self.environment, request, cx);
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            let _ = this.update(cx, |this, cx| {
                this.deleting = false;
                match answer {
                    Ok(_) => {
                        this.close(cx);
                        let shelves = Shelves::of(cx);
                        shelves.update(cx, |shelves, cx| shelves.removed(&this.id, cx));
                        let _ = this.page.update(cx, |page, cx| page.shut(cx));
                        page::close(&this.id, cx);
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Deletion {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let name = HighlightStyle {
            color: Some(look.text),
            font_weight: Some(FontWeight(600.)),
            ..HighlightStyle::default()
        };
        let before = "Delete ".len();
        let named = before..before + self.title.len();
        let said = SharedString::from(format!("Delete {} from {}?", self.title, self.computer));
        let asks = StyledText::new(said.clone()).with_highlights([(named, name)]);
        let (this, deletes) = (
            cx.weak_entity(),
            cx.listener(|this, _, _, cx| this.delete(cx)),
        );
        let cancels = this.clone();
        let close = |this: &WeakEntity<Self>, cx: &mut App| {
            if let Some(this) = this.upgrade() {
                this.update(cx, |this, cx| this.close(cx));
            }
        };
        let says = if self.deleting {
            "Deleting…"
        } else {
            "Delete screen"
        };
        let asks = dialog_text(cx)
            .id("asks")
            .role(Role::Paragraph)
            .aria_label(said)
            .child(asks);
        let content = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(asks)
            .children(self.error.clone().map(|error| dialog_error(error, cx)))
            .child(
                dialog_actions(cx)
                    .child(
                        Button::new("delete-screen/cancel", "Cancel")
                            .disabled(self.deleting)
                            .on_click(move |_, _, cx| close(&cancels, cx)),
                    )
                    .child(
                        Button::new("delete-screen/delete", says)
                            .kind(Kind::Danger)
                            .disabled(self.deleting)
                            .on_click(move |event, window, cx| deletes(event, window, cx)),
                    ),
            );
        dialog(Self::ID, "Delete screen")
            .busy(self.deleting)
            .on_close(move |_, cx| close(&this, cx))
            .child(content)
    }
}
