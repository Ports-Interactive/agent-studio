//! What the viewer and the cards do as the reader clicks, steps and plays, over an app a test plays and
//! a browser that draws nothing.
mod aloud;
mod cards;
mod stepping;

use super::*;
use crate::{
    model::{Model as Held, staged::Staged},
    testing::{focused, keys, place, settle, shows_at_once, stage},
    ui::Measures,
    web::{Told, tests::Browsing},
};
use base64::Engine as _;
use gpui_kit::{
    Modifiers, MouseButton, MouseUpEvent, ParentElement, Pixels, Point, Styled, TestAppContext,
    VisualTestContext, div, point, prelude::*, px,
};
use serde_json::{Value, json};
use std::time::Duration;

const CHAT: &str = "00000000-0000-4000-8000-000000000001";
const OTHER: &str = "00000000-0000-4000-8000-000000000002";

/// A picture of one color, as the app answers it.
pub fn picture(width: u32, height: u32) -> Value {
    let mut file = std::io::Cursor::new(Vec::new());
    ::image::RgbImage::from_pixel(width, height, ::image::Rgb([40, 90, 160]))
        .write_to(&mut file, ::image::ImageFormat::Png)
        .unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(file.into_inner());
    json!({ "mediaType": "image/png", "data": data, "bytes": 10 })
}

fn file(index: u64, name: &str, kind: &str) -> Value {
    json!({ "index": index, "name": name, "mediaType": kind, "bytes": 2048 })
}

fn image(index: u64, name: &str) -> Value {
    let mut image = file(index, name, "image/png");
    image["width"] = 400.into();
    image["height"] = 200.into();
    image
}

fn group(id: &str, files: Vec<Value>) -> Value {
    json!({
        "id": id, "revision": 1, "runId": "run", "toolId": format!("call-{id}"), "files": files,
    })
}

fn reply(id: &str, text: &str, groups: Vec<Value>) -> Value {
    json!({
        "id": id, "role": "assistant", "status": "complete", "createdAt": "2026-12-22T10:00:00.000Z",
        "runId": "run", "blocks": [{ "type": "markdown", "text": text }], "laterSentFiles": groups,
        "settings": { "provider": "claude", "model": "opus", "reasoning": "", "instructions": "" },
    })
}

fn chat(id: &str, messages: Vec<Value>) -> Value {
    json!({
        "id": id, "title": "A chat", "messages": messages,
        "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
        "settings": { "provider": "claude", "model": "opus", "reasoning": "", "instructions": "" },
    })
}

/// The workspace's computers: this one, and another whose account is `far`.
fn fleet() -> Value {
    let computer = |id: &str| json!({ "id": id, "name": id });
    let place = |id: &str| json!({ "id": id, "computerId": id, "name": id, "platform": "windows" });
    let account = json!({ "id": "account", "name": "", "provider": "claude", "purpose": "work" });
    json!({
        "computers": [computer("here"), computer("there")],
        "environments": [place("here"), place("there")],
        "accounts": [account],
        "connections": [
            { "id": "far", "environmentId": "there", "accountId": "account", "profile": "existing" },
        ],
    })
}

/// A window with the files of a chat's replies, one under another, and what lies over it.
fn show(
    messages: Vec<Value>,
    cx: &mut TestAppContext,
) -> (Staged, Browsing, &mut VisualTestContext) {
    show_with(messages, |_| {}, cx)
}

/// An app with a chat of these messages, which its window goes to, and `answers` it has from the start.
fn begin(
    messages: Vec<Value>,
    answers: impl FnOnce(&Staged),
    cx: &mut TestAppContext,
) -> (Staged, Browsing) {
    let begun = cx.update(|cx| {
        let chats = [chat(CHAT, messages), chat(OTHER, Vec::new())];
        let workspace = json!({
            "version": 3, "conversations": chats, "fleet": fleet(),
            "installation": { "id": "here", "computerId": "here", "name": "here", "platform": "windows" },
        });
        let staged = Held::stage(workspace, 1_800_000_000_000, cx);
        staged.answers("read_tool_output_image", |_| Ok(picture(400, 200)));
        answers(&staged);
        shows_at_once(cx);
        (staged, Browsing::stand_in(cx))
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let nav = cx.model().nav.clone();
        let place = crate::model::Place::Chat(CHAT.into());
        nav.update(cx, |nav, cx| nav.go(place, cx));
    });
    begun
}

/// As `show`, with `answers` the app has before anything is drawn.
fn show_with(
    messages: Vec<Value>,
    answers: impl FnOnce(&Staged),
    cx: &mut TestAppContext,
) -> (Staged, Browsing, &mut VisualTestContext) {
    let (staged, browsing) = begin(messages, answers, cx);
    let chat = cx.update(|cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| workspace.hold(CHAT, cx).unwrap())
    });
    let (_, cx) = stage(cx, move |window, cx| {
        let of: Vec<Of> = chat
            .read(cx)
            .messages
            .iter()
            .map(|message| Of {
                chat: chat.clone(),
                chat_id: CHAT.into(),
                message: message.id.clone(),
                last: false,
                read_only: false,
            })
            .collect();
        let mut pieces = Vec::new();
        for of in &of {
            let ids: Vec<SharedString> = match of.read(cx) {
                Some(message) => message
                    .files()
                    .iter()
                    .map(|group| group.id.clone())
                    .collect(),
                None => Vec::new(),
            };
            for id in ids {
                pieces.extend(files(of, &id, cx));
            }
        }
        let cards: Vec<_> = pieces
            .iter()
            .map(|piece| (piece.draw)(window, cx))
            .collect();
        let cards = div().w(px(600.)).children(cards);
        over(crate::kit::page(cx).put(cards), cx).into_any_element()
    });
    settle(cx);
    (staged, browsing, cx)
}

/// `page` with what lies over the window.
fn over(page: crate::kit::El, cx: &App) -> crate::kit::El {
    let nav = cx.model().nav.read(cx);
    nav.over()
        .fold(page, |page, (_, view)| page.put(view.clone()))
}

/// The controls whose names begin and end so, whatever number stands between.
fn all(begin: &str, end: &str, cx: &mut VisualTestContext) -> Vec<String> {
    place("", cx);
    cx.update(|_, cx| {
        let names = cx.global::<Measures>().0.keys();
        let ours = names.filter(|name| name.starts_with(begin) && name.ends_with(end));
        ours.map(|name| name.to_string()).collect()
    })
}

fn named(begin: &str, end: &str, cx: &mut VisualTestContext) -> String {
    let mut found = all(begin, end, cx);
    assert_eq!(found.len(), 1, "{begin}…{end}: {found:?}");
    found.remove(0)
}

fn click(begin: &str, end: &str, cx: &mut VisualTestContext) {
    let name = named(begin, end, cx);
    crate::testing::click(&name, cx);
}

fn press_at(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_click(at, Modifiers::default());
    settle(cx);
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| cx.model().nav.read(cx).is_open("file-viewer"))
}

/// What the viewer shows, as its own state has it: the file's name, and where it stands.
fn shown(cx: &mut VisualTestContext) -> (String, Option<usize>, usize) {
    cx.update(|_, cx| {
        let nav = cx.model().nav.read(cx);
        let (_, view) = nav.over().last().expect("nothing lies over the window");
        let viewer = view.clone().downcast::<viewer::FileViewer>().unwrap();
        viewer.read(cx).state(cx)
    })
}

fn name(cx: &mut VisualTestContext) -> String {
    shown(cx).0
}

/// As `shown`, where a viewer is open.
pub fn viewer_shows(cx: &mut VisualTestContext) -> Option<(String, Option<usize>, usize)> {
    is_open(cx).then(|| shown(cx))
}

/// A chat whose replies show an image, a table, a file of no known kind, a document and a comparison.
fn everything() -> Vec<Value> {
    let sheet = "text/csv";
    vec![
        reply(
            "first",
            "<!-- files:b -->\n\nThen\n\n<!-- files:a -->",
            vec![
                group("a", vec![image(0, "after.png")]),
                group(
                    "b",
                    vec![
                        image(0, "before.png"),
                        file(0, "table.csv", sheet),
                        file(1, "later.usd", "model/usd"),
                    ],
                ),
            ],
        ),
        reply("second", "", {
            let mut compared = group("c", vec![image(0, "one.png"), image(1, "two.png")]);
            compared["compare"] = true.into();
            vec![
                group("d", vec![file(0, "notes.md", "text/markdown")]),
                compared,
            ]
        }),
    ]
}

fn answer_files(staged: &Staged) {
    staged.answers("read_tool_output_table", |_| {
        let row = |at: usize| json!([format!("cell {at}"), "1"]);
        Ok(json!({
            "sheets": [
                { "name": "First", "rows": 3, "columns": 2, "firstRow": 1 },
                { "name": "Second", "rows": 1, "columns": 2, "firstRow": 1 },
            ],
            "lengths": [6, 1],
            "rows": (0..3).map(row).collect::<Vec<_>>(),
        }))
    });
    staged.answers("read_tool_output_document", |_| {
        Ok(json!({ "text": "# Notes\n\nSome.", "bytes": 14, "complete": true }))
    });
}
