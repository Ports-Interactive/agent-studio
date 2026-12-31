//! What the parts of Settings share: what they say, and what they wait for.
use crate::{
    kit::{self, El, el},
    model::{HasModel, Place, Told},
};
use gpui_kit::{App, Context, SharedString, Task, Window};
use serde_json::{Map, Value, json};
use std::time::Duration;

/// A part of a page of Settings: its lines one under another.
pub(super) fn section(name: &'static str) -> El {
    el("div.sections").key(name)
}

/// What went wrong.
pub(super) fn alert(error: impl Into<SharedString>) -> El {
    let error = error.into();
    kit::danger(error.clone()).key(SharedString::from(format!("alert: {error}")))
}

/// Has a card do `then` as the workspace's settings change, and not as its chats do, which is all the
/// time.
pub(super) fn follow_settings<T: 'static>(
    cx: &mut Context<T>,
    then: impl Fn(&mut T, &mut Context<T>) + 'static,
) {
    let workspace = cx.model().workspace.clone();
    cx.subscribe(&workspace, move |card, _, told, cx| {
        if matches!(told, Told::Settings | Told::Opened) {
            then(card, cx);
        }
    })
    .detach();
}

/// Whether Settings shows: its page is kept while another place does, and asks for nothing then.
pub fn shows(cx: &App) -> bool {
    *cx.model().nav.read(cx).place() == Place::Settings
}

/// Has the card do `act` each `every` while Settings shows in a window that can be seen, and at once as
/// it shows again or its window comes to the front. Its page is kept while a chat shows, and looks after
/// nothing then.
pub fn looks_again<T: 'static>(
    every: Duration,
    act: fn(&mut T, &mut Context<T>),
    window: &mut Window,
    cx: &mut Context<T>,
) -> Task<()> {
    let (nav, mut shown) = (cx.model().nav.clone(), shows(cx));
    cx.observe(&nav, move |card, _, cx| {
        let was = std::mem::replace(&mut shown, shows(cx));
        if shown && !was {
            act(card, cx);
        }
    })
    .detach();
    cx.observe_window_activation(window, move |card, window, cx| {
        if window.is_window_active() && shows(cx) {
            act(card, cx);
        }
    })
    .detach();
    cx.spawn_in(window, async move |card, cx| {
        loop {
            cx.background_executor().timer(every).await;
            let looked = card.update_in(cx, |card, window, cx| {
                if window.is_visible() && shows(cx) {
                    act(card, cx);
                }
            });
            if looked.is_err() {
                break;
            }
        }
    })
}

/// Waits for `work` and hands the card what it came to.
pub(super) fn then<T: 'static, R: 'static>(
    cx: &mut Context<T>,
    work: impl Future<Output = R> + 'static,
    take: impl FnOnce(&mut T, R, &mut Context<T>) + 'static,
) {
    cx.spawn(async move |card, cx| {
        let came = work.await;
        let _ = card.update(cx, |card, cx| {
            take(card, came, cx);
            cx.notify();
        });
    })
    .detach();
}

/// As `then`, for what a card is made with: the page shows once it came.
pub(super) fn first<T: 'static, R: 'static>(
    cx: &mut Context<T>,
    work: impl Future<Output = R> + 'static,
    take: impl FnOnce(&mut T, R, &mut Context<T>) + 'static,
) {
    let nav = cx.model().nav.clone();
    let awaited = nav.update(cx, |nav, _| nav.awaits_first());
    cx.spawn(async move |card, cx| {
        let came = work.await;
        let _ = card.update(cx, |card, cx| {
            take(card, came, cx);
            cx.notify();
        });
        nav.update(cx, |nav, cx| nav.arrived(awaited, cx));
    })
    .detach();
}

/// As `then`, for what a card does in its window.
pub(super) fn then_in<T: 'static, R: 'static>(
    window: &Window,
    cx: &mut Context<T>,
    work: impl Future<Output = R> + 'static,
    take: impl FnOnce(&mut T, R, &mut Window, &mut Context<T>) + 'static,
) {
    cx.spawn_in(window, async move |card, cx| {
        let came = work.await;
        let _ = card.update_in(cx, |card, window, cx| {
            take(card, came, window, cx);
            cx.notify();
        });
    })
    .detach();
}

/// A setting of the workspace: where it is kept, and what it is, or none to leave it out.
pub(super) type Kept = (&'static [&'static str], Option<Value>);

/// What the workspace keeps at `path` as it is saved.
fn kept(raw: &Map<String, Value>, path: &[&str]) -> Option<Value> {
    let (first, rest) = path.split_first()?;
    let value = raw.get(*first)?;
    if rest.is_empty() {
        return Some(value.clone());
    }
    kept(value.as_object()?, rest)
}

fn put(raw: &mut Map<String, Value>, path: &[&str], value: Option<Value>) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    if !rest.is_empty() {
        let within = raw.entry(*first).or_insert_with(|| json!({}));
        if let Some(within) = within.as_object_mut() {
            put(within, rest, value);
        }
        return;
    }
    match value {
        Some(value) => raw.insert((*first).to_owned(), value),
        None => raw.remove(*first),
    };
}

/// Keeps `settings` in the workspace, and answers whether the app saved them. What it could not save
/// is taken back, so that a card shows what is saved.
pub(super) fn keep(settings: Vec<Kept>, cx: &mut App) -> Task<Result<(), ()>> {
    let workspace = cx.model().workspace.clone();
    let before: Vec<Kept> = {
        let raw = workspace.read(cx).settings().raw();
        let before = settings.iter().map(|(path, _)| (*path, kept(raw, path)));
        before.collect()
    };
    let saved = workspace.update(cx, |workspace, cx| {
        workspace.change_settings(
            |raw| {
                for (path, value) in settings {
                    put(raw, path, value);
                }
            },
            cx,
        );
        workspace.saved()
    });
    cx.spawn(async move |cx| {
        saved.await;
        workspace.update(cx, |workspace, cx| {
            if workspace.trouble.is_none() {
                return Ok(());
            }
            workspace.change_settings(
                |raw| {
                    for (path, value) in before {
                        put(raw, path, value);
                    }
                },
                cx,
            );
            Err(())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_put_where_it_is_kept_and_taken_out_again() {
        let mut raw = Map::new();
        put(&mut raw, &["preferences", "idle"], Some(json!(5)));
        put(&mut raw, &["note"], Some(json!("a")));
        assert_eq!(kept(&raw, &["preferences", "idle"]), Some(json!(5)));
        assert_eq!(kept(&raw, &["preferences", "other"]), None);
        put(&mut raw, &["preferences", "idle"], None);
        put(&mut raw, &["note"], None);
        assert_eq!(Value::Object(raw), json!({ "preferences": {} }));
    }
}
