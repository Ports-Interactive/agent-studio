//! Where an alert its user pressed leads: to the chat it tells of, or to the run (`followNotification`
//! in src/routes/+page.svelte).
use crate::{
    chat, comparisons,
    model::{HasModel, Place},
    workflows,
};
use gpui_kit::{App, Global, SharedString, Subscription};

/// The last alert pressed whose chat is not here yet, as the workspace is read or its chat is still to
/// come from another computer.
struct Awaited {
    target: SharedString,
    _workspace: Subscription,
}

impl Global for Awaited {}

/// Goes to what the alert about `target` tells of, a chat or `workflow:` and a run, once it is here.
pub fn follow(target: String, cx: &mut App) {
    if cx.has_global::<Awaited>() {
        cx.remove_global::<Awaited>();
    }
    let target = SharedString::from(target);
    if leads_to(&target, cx) {
        return;
    }
    let workspace = cx.model().workspace.clone();
    let _workspace = cx.observe(&workspace, |_, cx| {
        let awaited = cx.try_global::<Awaited>();
        let Some(target) = awaited.map(|awaited| awaited.target.clone()) else {
            return;
        };
        if leads_to(&target, cx) {
            cx.remove_global::<Awaited>();
        }
    });
    cx.set_global(Awaited { target, _workspace });
}

/// Goes to what the alert tells of, where it is here.
fn leads_to(target: &SharedString, cx: &mut App) -> bool {
    let workspace = cx.model().workspace.clone();
    if !workspace.read(cx).is_ready() {
        return false;
    }
    if let Some(id) = target.strip_prefix("workflow:") {
        workflows::open(id, cx);
        return true;
    }
    // A run of a comparison is read beside the others.
    let shown = comparisons::listed_by(target, cx);
    if workspace.read(cx).row(&shown).is_none() {
        return false;
    }
    comparisons::show(&shown, cx);
    // What it tells of is at the chat's end.
    chat::forget_place(&shown, cx);
    let place = Place::Chat(shown);
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(place, cx));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    fn chat(id: &str) -> Value {
        json!({ "id": id, "title": id, "createdAt": "", "updatedAt": "",
            "settings": { "provider": "claude" }, "messages": [] })
    }

    fn shown(cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| cx.model().nav.read(cx).chat().map(ToString::to_string))
    }

    #[gpui_kit::test]
    fn an_alert_leads_to_its_chat_once_it_is_here(cx: &mut TestAppContext) {
        let chats = json!([chat("open"), chat("done")]);
        cx.update(|cx| {
            Model::stage(json!({ "conversations": chats }), 0, cx);
            // Pressed before the chats are read.
            follow("done".into(), cx);
        });
        cx.run_until_parked();
        assert_eq!(shown(cx).as_deref(), Some("done"));
        // One this computer has yet to be told of leaves what shows as it is.
        cx.update(|cx| follow("synced".into(), cx));
        cx.run_until_parked();
        assert_eq!(shown(cx).as_deref(), Some("done"));
        let add = |id: &str, cx: &mut TestAppContext| {
            let head = json!({ "id": id, "title": id, "createdAt": "", "updatedAt": "",
                "settings": { "provider": "claude" } });
            let workspace = cx.update(|cx| cx.model().workspace.clone());
            workspace.update(cx, |workspace, cx| {
                workspace.add_chat(head.as_object().unwrap().clone(), cx);
                cx.notify();
            });
            cx.run_until_parked();
        };
        add("another", cx);
        assert_eq!(shown(cx).as_deref(), Some("done"));
        add("synced", cx);
        assert_eq!(shown(cx).as_deref(), Some("synced"));
        // It led there once.
        cx.update(|cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Chat("open".into()), cx));
        });
        add("later", cx);
        assert_eq!(shown(cx).as_deref(), Some("open"));
    }
}
