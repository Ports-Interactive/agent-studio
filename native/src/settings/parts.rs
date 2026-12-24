//! What the cards share: what they say, how they lay out what they set, and what they wait for.
use crate::{
    look::HasLook,
    model::{HasModel, Place, Told},
    ui::{TextStyles, card_text, measured},
};
use gpui_kit::{
    AnyElement, App, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use serde_json::{Map, Value, json};
use std::time::Duration;

/// A line a card says by itself as `role`, `apart` from what is above and below it.
fn told(role: Role, words: SharedString, color: Hsla, apart: f32, cx: &App) -> AnyElement {
    let kind = if role == Role::Alert {
        "alert"
    } else {
        "status"
    };
    let named = format!("{kind}: {words}");
    let line = card_text(words.clone(), cx)
        .my(px(apart))
        .id(kind)
        .role(role)
        .aria_label(words)
        .text_color(color);
    measured(named, line).into_any_element()
}

/// What went wrong.
pub(super) fn alert(error: impl Into<SharedString>, cx: &App) -> AnyElement {
    told(Role::Alert, error.into(), cx.look().danger, 6., cx)
}

/// What went wrong with a form, whose lines are apart by themselves.
pub(super) fn alert_in_form(error: impl Into<SharedString>, cx: &App) -> AnyElement {
    told(Role::Alert, error.into(), cx.look().danger, 0., cx)
}

/// What was done, or how something stands.
pub(super) fn status(said: impl Into<SharedString>, cx: &App) -> AnyElement {
    told(Role::Status, said.into(), cx.look().text_muted, 6., cx)
}

/// A paragraph of a card, which assistive technology reads as it stands there.
pub(super) fn paragraph(words: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let words = words.into();
    card_text(words.clone(), cx)
        .id(words.clone())
        .role(Role::Label)
        .aria_value(words)
}

/// A paragraph that stands out from the others, as what a card is about.
pub(super) fn state(said: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let color = cx.look().text;
    paragraph(said, cx).text_color(color).weight(500.)
}

/// `drawn`, the heading of a card's part called `says`, `level` deep: the card's own is at 2.
pub(super) fn heading(level: usize, says: impl Into<SharedString>, drawn: Div) -> Stateful<Div> {
    let says = says.into();
    drawn
        .id(SharedString::from(format!("heading {says}")))
        .role(Role::Heading)
        .aria_level(level)
        .aria_label(says)
}

/// What a card can do, side by side, `apart` below what it says.
pub(super) fn actions(apart: f32) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        .mt(px(apart))
}

/// A checkbox of a card in a line of its own. The room around it is the line's, and adds to that of
/// what is above it.
pub(super) fn checkbox_line(checkbox: impl IntoElement) -> Div {
    div().flex().pt(px(14.)).pb(px(2.)).child(checkbox)
}

/// A control under what it sets, `most` wide at most.
pub(super) fn field(
    label: impl Into<SharedString>,
    most: Option<Pixels>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    let look = cx.look();
    let field = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .min_w(px(0.))
        .sized(look.text_sm, &look)
        .text_color(look.text_secondary)
        .child(label.into())
        .child(control);
    match most {
        Some(most) => field.max_w(most),
        None => field,
    }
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

/// Has the card do `act` each `every` while Settings shows in a window that can be seen, and at once as
/// it shows again or its window comes to the front. Its page is kept while a chat shows, and looks after
/// nothing then.
pub fn looks_again<T: 'static>(
    every: Duration,
    act: fn(&mut T, &mut Context<T>),
    window: &mut Window,
    cx: &mut Context<T>,
) -> Task<()> {
    let shows = |cx: &App| *cx.model().nav.read(cx).place() == Place::Settings;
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
