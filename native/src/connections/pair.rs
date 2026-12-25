//! Set up sync: the address of the user's relay and the key of their workspace on it. The app keeps the
//! key with the system's own secrets; here it is only typed.
use super::forms::{named, open_dialog, text_state, trouble};
use crate::{
    kit::{self, cancel, dialog, go},
    model::HasModel,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, Render, SharedString,
    Window, base::input::InputState,
};

const NAME: &str = "pair";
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
            let key = text_state("", "", Self::pair, window, cx);
            key.update(cx, |key, cx| key.set_masked(true, window, cx));
            Self {
                url: text_state("", "https://", Self::pair, window, cx),
                key,
                busy: false,
                error: None,
            }
        });
        open_dialog(NAME, dialog, window, cx);
    }

    fn typed(field: &Entity<InputState>, cx: &App) -> String {
        field.read(cx).value().trim().to_owned()
    }

    fn pair(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (url, key) = (Self::typed(&self.url, cx), Self::typed(&self.key, cx));
        let url = url.strip_suffix('/').unwrap_or(&url);
        let is_address = url.starts_with("https://") || url.starts_with("http://");
        self.error = match (is_address, key.chars().count()) {
            (false, _) => Some("Enter the relay’s address, such as https://relay.example.".into()),
            (_, 0) => Some("Enter the key of the workspace.".into()),
            (_, long) if long < SHORTEST => {
                Some(format!("The key of a workspace has at least {SHORTEST} characters.").into())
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
                    Ok(()) => kit::shut_dialog(NAME, cx),
                    Err(error) => form.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for PairDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| kit::shut_dialog(NAME, cx);
        let empty = [&self.url, &self.key]
            .iter()
            .any(|own| Self::typed(own, cx).is_empty());
        let own = cx.weak_entity();
        let pair = go(if self.busy { "Pairs…" } else { "Pair" })
            .key("pair/submit")
            .disabled(self.busy || empty)
            .press(move |_, window, cx| {
                let _ = own.update(cx, |form, cx| form.pair(window, cx));
            });
        dialog(NAME, "Set up sync")
            .size("small")
            .busy(self.busy)
            .on_close(close)
            .first(&self.url.focus_handle(cx))
            .child(named("Address of your relay", "relay-url", &self.url))
            .child(named("Key of the workspace", "relay-key", &self.key))
            .children(self.error.as_ref().map(trouble))
            .foot(cancel("Cancel", close).disabled(self.busy))
            .foot(pair)
            .draw(window, cx)
    }
}
