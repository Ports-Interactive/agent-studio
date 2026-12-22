//! The window's shell over chats no app stands behind.
use agent_studio_native::{
    chats::{Chats, Row, State},
    shell::{Place, Shell},
};
use gpui_kit::{App, AppContext as _, Entity};

pub fn open(cx: &mut App) -> Entity<Shell> {
    let titles = [
        "Fix the flaky relay test",
        "Plan the release",
        "Why the badge counts twice",
    ];
    let rows = (0..60).map(|index| Row {
        id: format!("chat-{index}").into(),
        title: format!("{} {}", titles[index % 3], index + 1).into(),
        archived: index % 4 == 3,
        updated_at: format!("{:03}", 999 - index),
        state: State::Idle,
    });
    let chats = Chats::of(rows.collect());
    let chats = cx.new(|_| chats);
    cx.new(|cx| Shell::new(Place::Nothing, chats, cx))
}
