//! A message of the chat as pieces of its column: the day it begins, then what its kind shows
//! (story/).
use super::{Of, Piece, days::day_at, story};
use crate::{
    format::Millis,
    look::Tokens,
    model::{HasModel, Role},
    ui::account_color,
};
use gpui_kit::{App, Hsla};

/// The pieces of the message `of`, which is the chat's at `at`. Its days are named from `today`, and
/// left out without it.
pub fn pieces(of: &Of, at: usize, today: Option<Millis>, cx: &mut App) -> Vec<Piece> {
    let chat = of.chat.read(cx);
    let Some(message) = chat.messages.get(at) else {
        return Vec::new();
    };
    let day = today.and_then(|today| day_at(&chat.messages, at, today));
    let (role, compact) = (message.role, message.compact);
    let mut column = story::column();
    column.extend(day.map(|day| story::day(of, day)));
    match role {
        Role::Assistant if compact => column.extend(story::compact(of, cx)),
        Role::Assistant => column.extend(story::reply(of, at, cx)),
        Role::User => match story::others(of, cx) {
            Some(other) => column.extend(other),
            None => column.extend(story::mine(of, cx)),
        },
    }
    column.pieces([at > 0, !of.last])
}

/// The color of the account `connection` signs in to.
pub fn color_of(connection: &str, look: &Tokens, cx: &App) -> Hsla {
    let settings = cx.model().workspace.read(cx).settings();
    let account = settings.fleet.account_of(connection).map(|it| &it.id);
    let color = account.and_then(|id| {
        let mut colors = settings.account_colors.iter();
        colors.find(|color| color.account_id == *id)
    });
    account_color(color.map(|color| color.color.as_ref()), look)
}
