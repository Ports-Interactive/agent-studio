//! Ending one background command, Monitor or sub-agent of a chat alone, while its reply and whatever
//! else it started go on.
use crate::{
    kit,
    model::{HasModel, Provider},
};
use gpui_kit::{App, SharedString, Task};
use serde::de::IgnoredAny;

/// Whether the CLI of `chat` ends one task alone when it is asked to: Claude Code does.
pub fn can_end(chat: &str, cx: &App) -> bool {
    let row = cx.model().workspace.read(cx).row(chat);
    row.is_some_and(|row| row.settings.provider == Provider::Claude)
}

/// Has the CLI of `chat` end what the call `id` of it started, and tells where it did not.
pub fn end(chat: &SharedString, id: &SharedString, cx: &mut App) {
    let ending = ends(chat, id, cx);
    cx.spawn(async move |cx| {
        if let Err(error) = ending.await {
            cx.update(|cx| kit::tell(error, cx));
        }
    })
    .detach();
}

/// The same, for who tells what came of it. Its reply and the lists of what goes on hear of it as of any other
/// end.
pub fn ends(chat: &SharedString, id: &SharedString, cx: &mut App) -> Task<Result<(), String>> {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let connection = workspace
        .row(chat)
        .and_then(|row| row.settings.connection_id.clone());
    let host = workspace.host_of(connection.as_deref());
    let asked = serde_json::json!({
        "conversationId": chat, "connectionId": connection, "id": id,
    });
    let asked = model
        .client
        .at::<IgnoredAny>(&host, "stop_background_work", asked);
    cx.spawn(async move |_| asked.await.map(drop))
}
