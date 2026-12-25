//! The chats a chat's agent started, as far as its toolbar tells of them. Their cards stand in the reply
//! that started them (story/started.rs).
use crate::{
    model::{HasModel, Message, Row, names},
    ui::ModelMark,
};
use gpui_kit::{App, SharedString};

/// How many chats the agent of `chat` started, which tells when a reply shows another.
pub fn count(chat: &str, cx: &App) -> usize {
    let rows = cx.model().workspace.read(cx).rows();
    let by = |row: &&Row| row.started_by.as_ref().is_some_and(|by| by.chat_id == chat);
    rows.filter(by).count()
}

/// What a chat uses, as its row in the sidebar marks it: its model, by its mark and its name, and its
/// account.
pub(super) fn uses(
    row: &Row,
    reply: Option<&Message>,
) -> (ModelMark, SharedString, Option<SharedString>) {
    let settings = reply
        .filter(|reply| reply.is_running())
        .and_then(|reply| reply.settings.as_deref())
        .unwrap_or(&row.settings);
    let name = match reply {
        Some(reply)
            if reply
                .settings
                .as_ref()
                .is_some_and(|own| own.model == settings.model) =>
        {
            names::reply_model_name(reply)
        }
        _ => names::model_name(&settings.model),
    };
    let mark = ModelMark::of(settings.provider, &name);
    (mark, name, settings.connection_id.clone())
}
