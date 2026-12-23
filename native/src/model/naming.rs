//! What a new chat's agent chooses for it from its first message: its name, then the icon of its
//! folder where that has none yet (`nameConversation` and `chooseFolderIcon` in
//! src/routes/+page.svelte). Until it is named a chat goes by that message's first words, and keeps
//! them where naming it fails.
use super::{ChatSettings, HasModel, Location, accounts::UsageKey, folder_icons};
use crate::format;
use gpui_kit::{App, AsyncApp, Global, SharedString, Task};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};

/// How long a computer that chooses for other chats now is left alone, and how often it is asked: it
/// takes two at a time.
const WAIT: Duration = Duration::from_secs(3);
const TIMES: usize = 40;
/// How much of a message its name is made of, and how much of it a folder's icon.
const READ: usize = 2000;
const READ_FOR_ICON: usize = 1000;

/// Names the new chat `id` after its first message `text`, then has its folder's icon chosen where
/// that has none: a new chat asks for one thing at a time beside its reply.
pub fn begin(id: &SharedString, text: &str, cx: &mut App) {
    let row = cx.model().workspace.read(cx).row(id);
    let folder = row.and_then(|row| row.project());
    let (named, id, text) = (name(id, text, cx), id.clone(), text.to_owned());
    cx.spawn(async move |cx| {
        named.await;
        cx.update(|cx| choose_icon(&id, folder, &text, cx));
    })
    .detach();
}

#[derive(Deserialize)]
struct Title {
    title: SharedString,
    provider: SharedString,
    model: SharedString,
}

#[derive(Deserialize)]
struct Icon {
    icon: SharedString,
    provider: SharedString,
    model: SharedString,
}

/// Whether the chat `id` still waits for its name, going by `words` meanwhile.
fn is_unnamed(id: &str, words: &str, cx: &App) -> bool {
    let row = cx.model().workspace.read(cx).row(id);
    row.is_some_and(|row| row.title_status.as_deref() == Some("pending") && row.title == *words)
}

fn settle(id: &str, words: &str, fields: Value, cx: &mut App) {
    if !is_unnamed(id, words, cx) {
        return;
    }
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        workspace.change_chat(
            id,
            |raw| raw.extend(fields.as_object().cloned().unwrap()),
            cx,
        );
    });
}

/// Asks the computer of `settings`' account, again while it is busy with others and `wanted` says so.
async fn ask<T: serde::de::DeserializeOwned + Send + 'static>(
    call: &str,
    arguments: Value,
    settings: &ChatSettings,
    wanted: impl Fn(&App) -> bool,
    cx: &mut AsyncApp,
) -> Option<T> {
    for _ in 0..TIMES {
        let asked = cx.update(|cx| {
            let model = cx.model();
            let connection = settings.connection_id.as_deref();
            let host = model.workspace.read(cx).host_of(connection);
            model.client.at::<T>(&host, call, arguments.clone())
        });
        match asked.await {
            Ok(answer) => return Some(answer),
            Err(error) if error.contains("is already busy") => {}
            Err(_) => return None,
        }
        cx.background_executor().timer(WAIT).await;
        if !cx.update(|cx| wanted(cx)) {
            return None;
        }
    }
    None
}

/// Has the agent of the new chat `id` name it after its first message `text`. Ends once it is named,
/// or keeps the first words it goes by.
pub fn name(id: &SharedString, text: &str, cx: &mut App) -> Task<()> {
    let Some(row) = cx.model().workspace.read(cx).row(id) else {
        return Task::ready(());
    };
    let (words, settings) = (row.title.clone(), row.settings.clone());
    let text = match text {
        "" => "A conversation about attached images",
        text => text,
    };
    let arguments = json!({
        "conversationId": id, "provider": settings.provider.id(),
        "firstMessage": text.chars().take(READ).collect::<String>(),
        "connectionId": settings.connection_id,
    });
    let id = id.clone();
    cx.spawn(async move |cx| {
        let still = |cx: &App| is_unnamed(&id, &words, cx);
        let named = ask::<Title>("generate_title", arguments, &settings, still, cx).await;
        let named = named.filter(|named| !named.title.trim().is_empty());
        cx.update(|cx| match named {
            Some(named) => {
                let source = json!({ "provider": named.provider, "model": named.model });
                let fields = json!({ "title": named.title, "titleStatus": "generated",
                    "titleSource": source });
                settle(&id, &words, fields, cx);
                // Naming it used the account.
                let accounts = cx.model().accounts.clone();
                let key = UsageKey::of(&settings);
                accounts.update(cx, |accounts, cx| accounts.read_usage(&key, true, cx));
            }
            None => settle(&id, &words, json!({ "titleStatus": "fallback" }), cx),
        });
    })
}

/// The folders an icon was asked for, by the names every device tells them by: a choice that failed
/// is made again only after the next start.
#[derive(Default)]
struct Asked(HashSet<String>);

impl Global for Asked {}

/// Whether the folder that goes by `key` has an icon.
fn has_icon(key: &str, cx: &App) -> bool {
    let settings = cx.model().workspace.read(cx).settings();
    let mut icons = settings.folder_icons.iter();
    icons.any(|icon| folder_icons::key(&icon.environment_id, &icon.path) == key)
}

/// Has the agent of the new chat `id` choose the icon of its project folder `folder` from its first
/// message, unless the folder has one or was asked one for.
pub fn choose_icon(id: &SharedString, folder: Option<Location>, text: &str, cx: &mut App) {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let row = workspace.row(id).zip(folder.filter(Location::has_folder));
    let Some((row, folder)) = row else { return };
    let settings = row.settings.clone();
    let (environment, path) = (&folder.environment_id, &folder.path);
    let key = folder_icons::key(environment, path);
    if has_icon(&key, cx) || !cx.default_global::<Asked>().0.insert(key.clone()) {
        return;
    }
    let arguments = json!({
        "conversationId": id, "provider": settings.provider.id(), "folder": folder_icons::context(path),
        "firstMessage": text.chars().take(READ_FOR_ICON).collect::<String>(),
        "connectionId": settings.connection_id,
    });
    cx.spawn(async move |cx| {
        // Another device may choose one meanwhile.
        let still = |cx: &App| !has_icon(&key, cx);
        let chosen = ask::<Icon>("generate_folder_icon", arguments, &settings, still, cx).await;
        cx.update(|cx| {
            let Some(chosen) = chosen.filter(|_| still(cx)) else {
                return;
            };
            let icon = json!({
                "environmentId": folder.environment_id, "path": folder.path, "icon": chosen.icon,
                "source": { "provider": chosen.provider, "model": chosen.model },
                "chosenAt": format::iso(format::now()),
            });
            model.workspace.update(cx, |workspace, cx| {
                workspace.change_settings(|raw| folder_icons::put(raw, icon), cx);
            });
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use gpui_kit::TestAppContext;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    #[gpui_kit::test]
    fn a_new_chat_and_its_folder_are_named_once_a_busy_computer_can(cx: &mut TestAppContext) {
        let chat = |id: &str, title: &str| {
            json!({ "id": id, "title": title, "titleStatus": "pending", "messages": [],
                "settings": { "provider": "claude", "model": "opus" },
                "location": { "computerId": "pc", "environmentId": "win", "path": "C:\\atlas" } })
        };
        let workspace = json!({ "conversations": [chat("a", "Fix the"), chat("b", "Look at")] });
        let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
        let asked = Arc::new(AtomicUsize::new(0));
        staged.answers("generate_title", move |given| {
            if given["conversationId"] == "b" {
                return Err("No title returned".into());
            }
            match asked.fetch_add(1, Ordering::Relaxed) {
                0 => Err("Title generation is already busy".into()),
                _ => Ok(json!({ "title": "Fixing the parser", "provider": "claude",
                    "model": "haiku" })),
            }
        });
        let icon = json!({ "icon": "compass", "provider": "claude", "model": "haiku" });
        staged.answers("generate_folder_icon", move |_| Ok(icon.clone()));
        cx.update(|cx| {
            begin(&"a".into(), "Fix the parser", cx);
            begin(&"b".into(), "", cx);
        });
        cx.run_until_parked();
        cx.executor().advance_clock(WAIT);
        cx.run_until_parked();
        assert_eq!(staged.asked("generate_title").len(), 3);
        // Both work in one folder, which is asked for once.
        let asked = staged.asked("generate_folder_icon");
        assert_eq!((asked.len(), &asked[0]["folder"]), (1, &json!("atlas")));
        cx.update(|cx| {
            let workspace = cx.model().workspace.read(cx);
            let named = |id: &str| {
                let row = workspace.row(id).unwrap();
                (row.title.to_string(), row.title_status.clone().unwrap())
            };
            assert_eq!(named("a"), ("Fixing the parser".into(), "generated".into()));
            assert_eq!(named("b"), ("Look at".into(), "fallback".into()));
            assert_eq!(workspace.settings().folder_icons[0].icon, "compass");
        });
    }
}
