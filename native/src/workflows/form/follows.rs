//! The text of a field and the value it stands for: what is typed is told at once, and a value that
//! becomes another, by the user elsewhere, an agent or another device, shows in the field.
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, SharedString, Subscription, Window,
    base::input::{InputBaseState, InputEvent, InputModeKind},
};
use std::rc::Rc;

/// Takes the text of a field.
pub type Takes = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// Who hears of a field: of each change as it is typed, of what it holds as the user is done with it,
/// that the keyboard came to it, and that Enter was pressed in it.
#[derive(Clone, Default)]
pub struct Hears {
    pub typed: Option<Takes>,
    pub left: Option<Takes>,
    pub entered: Option<Act>,
    pub sent: Option<Act>,
}

/// What a field keeps from frame to frame.
struct Kept<M: InputModeKind> {
    text: Entity<InputBaseState<M>>,
    /// The value it was given last, and what it says while it is empty.
    given: SharedString,
    placeholder: SharedString,
    /// What it held as the keyboard came to it.
    before: SharedString,
    hears: Hears,
    _heard: Subscription,
}

/// The text of the field `id`, which shows `value`. What is typed stays as it was typed until the
/// value becomes another. `make` makes it as the field first shows.
pub fn follows<M: InputModeKind + 'static>(
    id: &ElementId,
    value: &SharedString,
    placeholder: &SharedString,
    hears: Hears,
    make: impl FnOnce(&mut Window, &mut Context<InputBaseState<M>>) -> InputBaseState<M> + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputBaseState<M>> {
    let (first, says) = (value.clone(), placeholder.clone());
    let kept = window.use_keyed_state((id.clone(), "text"), cx, move |window, cx| {
        let text = cx.new(|cx| {
            let mut text = make(window, cx);
            text.set_value(first.clone(), window, cx);
            text.set_placeholder(says.clone(), window, cx);
            text
        });
        let heard = cx.subscribe_in(&text, window, Kept::<M>::hear);
        Kept {
            text,
            given: first.clone(),
            placeholder: says,
            before: first,
            hears: Hears::default(),
            _heard: heard,
        }
    });
    let text = kept.read(cx).text.clone();
    let (changed, says) = kept.update(cx, |kept, _| {
        kept.hears = hears;
        let changed = kept.given != *value;
        let says = kept.placeholder != *placeholder;
        kept.given = value.clone();
        kept.placeholder = placeholder.clone();
        (changed, says)
    });
    if changed && text.read(cx).value() != *value {
        let value = value.clone();
        text.update(cx, |text, cx| text.set_value(value, window, cx));
    }
    if says {
        let placeholder = placeholder.clone();
        text.update(cx, |text, cx| text.set_placeholder(placeholder, window, cx));
    }
    text
}

impl<M: InputModeKind + 'static> Kept<M> {
    fn hear(
        &mut self,
        text: &Entity<InputBaseState<M>>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = text.read(cx).value();
        match event {
            InputEvent::Change => {
                if let Some(typed) = self.hears.typed.clone() {
                    typed(&now, window, cx);
                }
            }
            InputEvent::Focus => {
                self.before = now;
                if let Some(entered) = self.hears.entered.clone() {
                    entered(window, cx);
                }
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                if now != self.before
                    && let Some(left) = self.hears.left.clone()
                {
                    self.before = now.clone();
                    left(&now, window, cx);
                }
                if let InputEvent::PressEnter { .. } = event
                    && let Some(sent) = self.hears.sent.clone()
                {
                    sent(window, cx);
                }
            }
        }
    }
}
