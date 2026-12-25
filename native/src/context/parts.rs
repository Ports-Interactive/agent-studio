//! What the lists of what an agent is given are drawn with.
use crate::{
    kit::{Child, El, Press, el},
    model::HasModel,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, SharedString, Window,
    base::input::{InputEvent, InputState},
};

/// A quiet line of words.
pub fn quiet(text: impl Into<SharedString>) -> El {
    el("p.none").child(text.into())
}

/// Says what went wrong.
pub fn trouble(error: SharedString) -> El {
    el("p.error").role("alert").says(error.clone()).child(error)
}

/// A name with a few more words under it.
pub fn named(name: impl Into<SharedString>, under: impl Into<SharedString>) -> El {
    let under: SharedString = under.into();
    let small = (!under.is_empty()).then(|| el("small").child(under));
    el("span.name")
        .child(el("span").child(name.into()))
        .children(small)
}

/// A field under its label.
pub fn labelled(label: &'static str, field: impl Into<Child>) -> El {
    el("label.f").child(el("span").child(label)).child(field)
}

/// A field to type a line in, whose Enter does `enter` as a form's does.
pub fn entered<V: 'static>(
    example: &'static str,
    enter: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Entity<InputState> {
    let field = cx.new(|cx| InputState::new(window, cx).placeholder(example));
    cx.subscribe_in(&field, window, move |view, _, event, window, cx| {
        if matches!(event, InputEvent::PressEnter { .. }) {
            enter(view, window, cx);
        }
    })
    .detach();
    cx.observe(&field, |_, _, cx| cx.notify()).detach();
    field
}

/// What an element's press asks of the view that draws it.
pub trait Pressed<V> {
    fn pressed(
        &self,
        act: impl Fn(&mut V, &mut Context<V>) + 'static,
    ) -> impl Fn(&Press<'_>, &mut Window, &mut App) + 'static;
}

impl<V: 'static> Pressed<V> for Context<'_, V> {
    fn pressed(
        &self,
        act: impl Fn(&mut V, &mut Context<V>) + 'static,
    ) -> impl Fn(&Press<'_>, &mut Window, &mut App) + 'static {
        let view = self.weak_entity();
        move |_, _, cx| {
            let _ = view.update(cx, |view, cx| act(view, cx));
        }
    }
}

/// Opens `url` in the user's browser, or answers that it could not.
pub fn open_link(url: &str, cx: &App) -> bool {
    let core = cx.model().client.core();
    core.is_some_and(|core| core.open_url(url))
}
