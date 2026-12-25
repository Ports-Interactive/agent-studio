//! The cards of what opens beside a chat, over a chat that holds what they lead to.
use super::{NOW, at};
use agent_studio_native::{
    chat::{Of, Piece, collapsed},
    model::{HasModel, Model, Place},
    panels,
    ui::measured,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use serde_json::{Value, json};

const ACCOUNT: &str = "00000000-0000-4000-8000-0000000000aa";
const PAGE: &str = "00000000-0000-4000-8000-000000000001";

/// A chat for each of `replies`, by their ids, the first of which the window shows.
fn stage(replies: Vec<Value>, cx: &mut App) {
    let chats: Vec<Value> = replies
        .into_iter()
        .map(|reply| {
            json!({
                "id": reply["id"], "title": reply["id"], "messages": [reply],
                "settings": { "provider": "claude", "connectionId": "own" },
            })
        })
        .collect();
    let shown = chats[0]["id"].as_str().unwrap_or_default().to_owned();
    let workspace = json!({
        "installation": { "id": "here", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "here", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": ACCOUNT, "name": "Work", "provider": "claude",
                "purpose": "work" }],
            "connections": [{ "id": "own", "environmentId": "here", "accountId": ACCOUNT,
                "profile": "existing" }],
        },
        "accountColors": [{ "accountId": ACCOUNT, "color": "violet" }],
        "conversations": chats,
    });
    Model::stage(workspace, NOW, cx);
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Chat(shown.into()), cx));
    panels::begin(cx);
}

fn reply(id: &str, more: Value) -> Value {
    let mut reply = json!({
        "id": id, "role": "assistant", "status": "complete", "blocks": [],
        "createdAt": "2026-12-22T14:59:00.000Z",
    });
    let more = more.as_object().cloned().unwrap_or_default();
    reply.as_object_mut().unwrap().extend(more);
    reply
}

/// Stages the replies the cards are of.
pub fn open(cx: &mut App) {
    let page = |id: &str| {
        json!([{ "id": id, "revision": 1, "title": "Quarterly report",
            "url": format!("https://claude.ai/code/artifact/{PAGE}") }])
    };
    let text = "```html Named\n<p>It is a card already</p>\n```\n\n```svg\n<svg></svg>\n```";
    let made = |artifacts: Value| {
        json!({
            "blocks": [{ "type": "markdown", "text": text }],
            "artifacts": artifacts,
            "publishedArtifacts": page("report"),
            "screens": [{ "id": "builds", "revision": 1, "title": "Build status",
                "environmentId": "here" }],
        })
    };
    let shown = json!([{ "id": "dashboard", "revision": 1, "language": "html",
        "title": "Dashboard of the week", "source": "<h1>KPIs</h1>" }]);
    let replies = vec![reply("reply", made(shown)), reply("narrow", made(json!([])))];
    stage(replies, cx);
}

/// The cards of a reply, in a wide column and in a narrow one, and one that is still being written.
pub fn draw_cards(window: &mut Window, cx: &mut App) -> AnyElement {
    let mut column = |chat: &'static str, cx: &mut App| -> Vec<AnyElement> {
        let workspace = cx.model().workspace.clone();
        let held = workspace.update(cx, |workspace, cx| workspace.hold(chat, cx));
        let of = Of {
            chat: held.expect("the scene has it"),
            chat_id: chat.into(),
            message: chat.into(),
            last: true,
            read_only: false,
        };
        // Each is measured without the room it asks for.
        let named = |piece: Piece| {
            let Piece { key, draw, .. } = piece;
            Piece::new(key.clone(), 0, move |window, cx| {
                measured(key.clone(), draw(window, cx)).into_any_element()
            })
        };
        let placed = panels::card(&of, "dashboard", cx);
        let placed = placed.map(|piece| named(piece).margins(14., 14.));
        // The cards that follow an answer stand 16px beneath it.
        let follow = panels::pieces(&of, cx).into_iter();
        let follow = follow.map(|piece| named(piece).margins(16., 0.));
        let pieces = collapsed(placed.into_iter().chain(follow).collect());
        let pieces = pieces.into_iter();
        pieces.map(|piece| (piece.draw)(window, cx)).collect()
    };
    let wide = column("reply", cx);
    let narrow = column("narrow", cx);
    let source = "<p>\n".repeat(1203);
    let title = SharedString::from("Quarterly report");
    let writing = panels::writing_card(&title, &source, cx);
    div()
        .child(at(24., 24.).w(px(760.)).children(wide))
        .child(at(24., 240.).w(px(300.)).children(narrow))
        .child(
            at(24., 520.)
                .w(px(420.))
                .child(measured("writing", writing)),
        )
        .into_any_element()
}
