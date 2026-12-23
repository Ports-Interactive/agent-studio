//! What a window recalls of each chat it showed (src/lib/chat-recall.ts): an answer begun, what was
//! opened beside the chat and how far it was read, so that a chat shown again looks as it was left.
//! Each part of a chat keeps its own under a scope that names it there, such as a request's id. It
//! stays in the window's memory alone, never saved, synced or exported, and goes with the chat.
use super::{HasModel, Told};
use gpui_kit::{AnyEntity, App, AppContext as _, Context, Entity, Global, SharedString};
use std::collections::HashMap;

#[derive(Default)]
struct Recall {
    chats: HashMap<SharedString, HashMap<SharedString, AnyEntity>>,
}

impl Global for Recall {}

/// What `scope` keeps of the chat `chat`, which `begins` makes the first time.
pub fn recall<T: 'static>(
    chat: &SharedString,
    scope: impl Into<SharedString>,
    cx: &mut App,
    begins: impl FnOnce(&mut Context<T>) -> T,
) -> Entity<T> {
    let scope = scope.into();
    if let Some(kept) = recalled(chat, &scope, cx) {
        return kept;
    }
    if !cx.has_global::<Recall>() {
        cx.set_global(Recall::default());
        let workspace = cx.model().workspace.clone();
        cx.subscribe(&workspace, |_, told, cx| {
            if let Told::Removed(chats) = told {
                let recall = cx.global_mut::<Recall>();
                recall.chats.retain(|chat, _| !chats.contains(chat));
            }
        })
        .detach();
    }
    let kept = cx.new(begins);
    let chats = &mut cx.global_mut::<Recall>().chats;
    let scopes = chats.entry(chat.clone()).or_default();
    scopes.insert(scope, kept.clone().into_any());
    kept
}

/// What `scope` keeps of the chat `chat`, if it keeps anything.
pub fn recalled<T: 'static>(chat: &str, scope: &str, cx: &App) -> Option<Entity<T>> {
    let recall = cx.try_global::<Recall>()?;
    let kept = recall.chats.get(chat)?.get(scope)?;
    kept.clone().downcast().ok()
}

/// Lets go of what `scope` keeps of the chat `chat`.
pub fn forget(chat: &str, scope: &str, cx: &mut App) {
    if cx.has_global::<Recall>()
        && let Some(scopes) = cx.global_mut::<Recall>().chats.get_mut(chat)
    {
        scopes.remove(scope);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use gpui_kit::TestAppContext;
    use serde_json::json;

    #[gpui_kit::test]
    fn each_part_of_a_chat_keeps_its_own_until_the_chat_goes(cx: &mut TestAppContext) {
        let chats = json!({ "conversations": [
            { "id": "a", "title": "A", "messages": [], "settings": { "provider": "claude" } },
            { "id": "b", "title": "B", "messages": [], "settings": { "provider": "claude" } },
        ] });
        cx.update(|cx| Model::stage(chats, 0, cx));
        cx.update(|cx| {
            let (a, b) = (SharedString::from("a"), SharedString::from("b"));
            let first = recall(&a, "answer", cx, |_| 1);
            first.update(cx, |kept, _| *kept = 2);
            assert_eq!(*recall(&a, "answer", cx, |_| 1).read(cx), 2);
            assert_eq!(*recall(&a, "another", cx, |_| 1).read(cx), 1);
            assert_eq!(*recall(&b, "answer", cx, |_| 1).read(cx), 1);
            forget("a", "another", cx);
            assert!(recalled::<i32>("a", "another", cx).is_none());
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| workspace.remove_chats(&[a], cx));
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(recalled::<i32>("a", "answer", cx).is_none());
            assert!(recalled::<i32>("b", "answer", cx).is_some());
        });
    }
}
