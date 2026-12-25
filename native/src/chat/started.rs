//! The chats a chat's agent started, as far as its toolbar tells of them. Their cards stand in the reply
//! that started them (story/started.rs).
use crate::model::{HasModel, Row};
use gpui_kit::App;

/// How many chats the agent of `chat` started, which tells when a reply shows another.
pub fn count(chat: &str, cx: &App) -> usize {
    let rows = cx.model().workspace.read(cx).rows();
    let by = |row: &&Row| row.started_by.as_ref().is_some_and(|by| by.chat_id == chat);
    rows.filter(by).count()
}
