//! A button that has the app do something which takes a moment, as another computer does: it is held from the press on
//! until that is done, so that the press shows at once.
use super::{El, tell};
use gpui_kit::{App, AppContext as _, Entity, Global, SharedString, Task, Window};
use std::{collections::HashSet, future::Future};

/// What was asked and is not done yet, by what its button is known by.
struct Asked(Entity<HashSet<SharedString>>);

impl Global for Asked {}

pub(super) fn init(cx: &mut App) {
    let asked = cx.new(|_| HashSet::new());
    cx.set_global(Asked(asked));
}

/// `own` does `ask` as it is pressed, and is held until that is done, wherever the same `id` stands.
pub fn asks(
    own: El,
    id: impl Into<SharedString>,
    cx: &App,
    ask: impl Fn(&mut Window, &mut App) -> Task<()> + 'static,
) -> El {
    let (id, asked) = (id.into(), cx.global::<Asked>().0.clone());
    let waits = asked.read(cx).contains(&id);
    let own = if waits { own.disabled(true) } else { own };
    own.press(move |_, window, cx| {
        let holds = |asked: &Entity<HashSet<SharedString>>,
                     waits: bool,
                     id: &SharedString,
                     cx: &mut App| {
            asked.update(cx, |asked, cx| {
                match waits {
                    true => _ = asked.insert(id.clone()),
                    false => _ = asked.remove(id),
                }
                cx.notify();
            });
        };
        holds(&asked, true, &id, cx);
        let (done, asked, id) = (ask(window, cx), asked.clone(), id.clone());
        cx.spawn(async move |cx| {
            done.await;
            cx.update(|cx| holds(&asked, false, &id, cx));
        })
        .detach();
    })
}

/// Tells what went wrong with `asked`, where something does.
pub fn told<T: 'static>(
    asked: impl Future<Output = Result<T, String>> + 'static,
    cx: &App,
) -> Task<()> {
    cx.spawn(async move |cx| {
        if let Err(error) = asked.await {
            cx.update(|cx| tell(error, cx));
        }
    })
}
