//! Set up workspace sync: the address of the user's relay and the key of their workspace on it. The
//! app keeps the key with the system's own secrets; here it is only typed.
use super::forms::{close_dialog, form, open_dialog, text_row, text_state};
use crate::{
    model::HasModel,
    ui::{Button, Kind, dialog, dialog_actions, dialog_error, icon, measured},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    Window, base::input::InputState,
};

/// Where a relay on this computer answers.
const HERE: &str = "http://127.0.0.1:4317";
/// The shortest key a relay gives out.
const SHORTEST: usize = 32;

pub struct PairDialog {
    url: Entity<InputState>,
    key: Entity<InputState>,
    busy: bool,
    error: Option<SharedString>,
}

impl PairDialog {
    pub fn open(window: &mut Window, cx: &mut App) {
        let dialog = cx.new(|cx| {
            let key = text_state("", Self::pair, window, cx);
            key.update(cx, |key, cx| key.set_masked(true, window, cx));
            Self {
                url: text_state(HERE, Self::pair, window, cx),
                key,
                busy: false,
                error: None,
            }
        });
        open_dialog(dialog, cx);
    }

    fn pair(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let typed = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let (url, key) = (typed(&self.url), typed(&self.key));
        let url = url.strip_suffix('/').unwrap_or(&url);
        let named = url.starts_with("https://") || url.starts_with("http://");
        self.error = match (named, key.chars().count()) {
            (false, _) => Some("Enter the relay’s address, such as https://relay.example.".into()),
            (_, 0) => Some("Enter the private workspace key.".into()),
            (_, long) if long < SHORTEST => {
                Some(format!("A private workspace key has at least {SHORTEST} characters.").into())
            }
            _ => None,
        };
        cx.notify();
        if self.error.is_some() {
            return;
        }
        self.busy = true;
        let link = cx.model().link.clone();
        let paired = link.update(cx, |link, cx| link.connect(url, &key, cx));
        cx.spawn(async move |form, cx| {
            let paired = paired.await;
            let _ = form.update(cx, |form, cx| {
                form.busy = false;
                match paired {
                    Ok(()) => close_dialog(cx),
                    Err(error) => form.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for PairDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let url = text_row("relay-url", "Relay URL", "Relay URL", &self.url, false, cx);
        let name = "Private workspace key";
        let key = text_row("relay-key", name, "Relay pairing key", &self.key, false, cx);
        let cancel = Button::new("pair/cancel", "Cancel")
            .disabled(self.busy)
            .on_click(|_, _, cx| close_dialog(cx));
        let pair = Button::new("pair/submit", "Pair & sync")
            .kind(Kind::Primary)
            .trailing(icon("link", 15.))
            .disabled(self.busy)
            .on_click(cx.listener(|form, _, window, cx| form.pair(window, cx)));
        let rows = form()
            .child(url)
            .child(key)
            .child(dialog_actions(cx).child(cancel).child(pair));
        dialog("pair", "Set up workspace sync")
            .busy(self.busy)
            .on_close(|_, cx| close_dialog(cx))
            .children(self.error.clone().map(|error| dialog_error(error, cx)))
            .child(measured("pair/form", rows))
    }
}
