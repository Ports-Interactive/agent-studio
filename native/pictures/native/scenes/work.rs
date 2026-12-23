//! What replies did, in each state of theirs: the calls of one that runs, the Work history of those
//! that ended, and what calls returned, from the replies of ../../samples/work.json.
use super::{NOW, at};
use agent_studio_native::{
    chat::{Of, Piece, collapsed},
    model::{HasModel, Model},
    ui::measured,
    work,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use serde_json::{Value, json};

/// How wide what a reply shows is in a chat of the usual width.
const WIDE: f32 = 778.;

fn samples() -> Value {
    serde_json::from_str(include_str!("../../samples/work.json")).expect("the samples are JSON")
}

/// Puts a chat of its own behind each of these replies, whose results their computer has.
pub fn open(replies: &[&'static str], cx: &mut App) {
    let samples = samples();
    let chats: Vec<Value> = replies
        .iter()
        .map(|name| {
            let reply = samples["messages"][name].clone();
            json!({
                "id": name, "title": name, "messages": [reply],
                "settings": { "provider": "claude", "connectionId": "c1" },
                "location": { "computerId": "pc", "environmentId": "here",
                    "path": samples["folder"] },
            })
        })
        .collect();
    let workspace = json!({
        "installation": { "id": "here", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "here", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": "a", "name": "Claude", "provider": "claude",
                "purpose": "personal" }],
            "connections": [{ "id": "c1", "environmentId": "here", "accountId": "a",
                "profile": "existing" }],
        },
        // Signed in, so that a reply that failed can be asked for again.
        "accounts": { "statuses": { "c1": { "id": "claude", "installed": true, "auth": "ready" } } },
        "conversations": chats,
    });
    let staged = Model::stage(workspace, NOW, cx);
    staged.answers("read_tool_output", move |asked| {
        let tool = asked["toolId"].as_str().unwrap_or_default();
        let output = &samples["outputs"][tool];
        match output["error"].as_str() {
            Some(error) => Err(error.to_owned()),
            None => Ok(output.clone()),
        }
    });
}

/// The reply `name`, in the chat of the same name.
pub fn of(name: &'static str, cx: &mut App) -> Of {
    let workspace = cx.model().workspace.clone();
    let chat = workspace.update(cx, |workspace, cx| workspace.hold(name, cx));
    let chat = chat.expect("the scene has that chat");
    // The window's own chat page holds it: nothing else does here.
    std::mem::forget(chat.clone());
    Of {
        chat,
        chat_id: name.into(),
        message: name.into(),
        last: true,
        read_only: false,
    }
}

/// Pieces one under another, as the chat's column has them, each named for the picture.
pub fn column(pieces: Vec<Piece>, window: &mut Window, cx: &mut App) -> AnyElement {
    let drawn: Vec<AnyElement> = collapsed(pieces)
        .iter()
        .map(|piece| {
            let name: SharedString = piece.key.clone();
            measured(name, (piece.draw)(window, cx)).into_any_element()
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .w(px(WIDE))
        .children(drawn)
        .into_any_element()
}

/// The work of these replies, one under another from (30, 20).
pub fn draw(replies: &[&'static str], window: &mut Window, cx: &mut App) -> AnyElement {
    below(replies, 20., work::pieces, window, cx)
}

/// What stands under these replies, from `top`: off the places whose half pixels a browser rounds the
/// other way.
pub fn draw_footers(
    replies: &[&'static str],
    top: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let footer = |of: &Of, cx: &mut App| match work::compaction_row(of, cx) {
        Some(row) => vec![row],
        None => work::footer(of, cx),
    };
    below(replies, top, footer, window, cx)
}

fn below(
    replies: &[&'static str],
    top: f32,
    pieces: impl Fn(&Of, &mut App) -> Vec<Piece>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let drawn: Vec<AnyElement> = replies
        .iter()
        .map(|name| {
            let of = of(name, cx);
            let pieces = pieces(&of, cx);
            column(pieces, window, cx)
        })
        .collect();
    at(30., top)
        .w(px(WIDE))
        .flex()
        .flex_col()
        .children(drawn)
        .into_any_element()
}
