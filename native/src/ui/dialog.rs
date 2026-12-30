//! What the dialogs of the window share: which is on top, and who has the keyboard in it.
use crate::web;
use agent_studio_markup::stays_out_of_view;
use gpui_kit::{App, Context, ElementId, FocusHandle, Global, Window};

/// The dialogs open now by their places for the keyboard, the last over the others.
#[derive(Default)]
struct Open(Vec<(ElementId, FocusHandle)>);

impl Global for Open {}

/// What an open dialog keeps: its place for the keyboard, and what in it had it last.
struct Shown {
    focus: FocusHandle,
    last: Option<FocusHandle>,
    /// Something in it had the keyboard as it was drawn.
    held: bool,
}

/// Whether a dialog lies over all others that are open, and its place for the keyboard.
pub(crate) struct Standing {
    pub focus: FocusHandle,
    pub topmost: bool,
}

/// How the dialog `id` stands, with the keyboard where `first` says as it opens.
pub(crate) fn stands_with(
    id: &ElementId,
    first: Option<&FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) -> Standing {
    let kept = window.use_keyed_state((id.clone(), "shown"), cx, |window, cx| {
        Shown::new(id, first, window, cx)
    });
    let focus = kept.read(cx).focus.clone();
    let topmost = cx
        .global::<Open>()
        .0
        .last()
        .is_some_and(|(last, _)| last == id);
    let now = window.focused(cx);
    if focus.contains_focused(window, cx) {
        kept.update(cx, |kept, _| (kept.last, kept.held) = (now, true));
    } else if topmost && kept.read(cx).held && now == kept.read(cx).last {
        // What had the keyboard in it is gone, as a button that was pressed can be: the dialog has it
        // then, so that Escape still closes it.
        focus.focus(window, cx);
    }
    Standing { focus, topmost }
}

/// Whether a dialog lies over the part of the window that has the keyboard with `focus`: one is open that
/// does not hold it.
pub fn is_covered(focus: &FocusHandle, window: &Window, cx: &App) -> bool {
    let last = cx.try_global::<Open>().and_then(|open| open.0.last());
    last.is_some_and(|(_, dialog)| !dialog.contains(focus, window))
}

impl Shown {
    /// Takes the keyboard as the dialog opens, and gives it back to what had it once the dialog is
    /// gone, unless something else took it meanwhile.
    fn new(
        id: &ElementId,
        first: Option<&FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let before = window.focused(cx);
        let first = first.unwrap_or(&focus).clone();
        first.focus(window, cx);
        cx.default_global::<Open>()
            .0
            .push((id.clone(), focus.clone()));
        let id = id.clone();
        cx.on_release_in(window, move |this, window, cx| {
            cx.global_mut::<Open>().0.retain(|(open, _)| *open != id);
            let now = window.focused(cx);
            if (now.is_none() || now == this.last)
                && let Some(before) = &before
            {
                // What lies behind the dialog is as its reader left it, and stays so.
                stays_out_of_view(before, window, cx);
                before.focus(window, cx);
            }
            web::look_behind(window, cx);
        })
        .detach();
        Self {
            last: Some(first),
            focus,
            held: false,
        }
    }
}
