//! What a reply shows, as its pieces stand in the chat, and the viewer its files open in: the files of
//! ../../workspaces/files.json, some of them made by ../../shown.mjs.
use super::{NOW, Ready, at, web::samples};
use agent_studio_native::{
    chat::Of,
    client::Client,
    kit::page,
    model::{HasModel, Model, Place, staged::Staged},
    ui::measured,
    viewers,
    web::{self, Phase},
};
use base64::Engine as _;
use gpui_kit::{
    AnyElement, AnyView, App, Global, IntoElement, ParentElement, SharedString, Styled, Window, px,
};
use serde_json::{Value, json};

pub const CHAT: &str = "00000000-0000-4000-8000-000000000001";

/// The app a scene of a window plays, for who asks things of it.
pub struct Played(pub Staged);

impl Global for Played {}

/// The app that runs, whose own store the photo is read from.
pub struct Real(pub Client);

impl Global for Real {}

/// Whether the files of a scene show, which they do from its first frame unless this says otherwise.
pub struct Shows(pub bool);

impl Global for Shows {}

pub struct State {
    of: Of,
    group: SharedString,
    width: f32,
}

/// An image of the samples as a computer answers it.
fn image(name: &str) -> Result<Value, String> {
    let file = std::fs::read(samples().join(format!("{name}.png")));
    let file = file.map_err(|error| error.to_string())?;
    let data = base64::engine::general_purpose::STANDARD.encode(&file);
    Ok(json!({ "mediaType": "image/png", "data": data, "bytes": file.len() }))
}

/// What the computers answer of the files their calls kept.
pub fn answers(staged: &Staged) {
    staged.answers("read_tool_output_image", |asked| {
        let (tool, index) = (asked["toolId"].as_str().unwrap(), &asked["index"]);
        image(&format!("{tool}-{index}"))
    });
    let read = |name: &str| std::fs::read_to_string(samples().join(name)).unwrap();
    let table: Value = serde_json::from_str(&read("table.json")).unwrap();
    staged.answers("read_tool_output_table", move |asked| {
        let place = |name: &str| asked[name].as_u64().unwrap() as usize;
        let sheet = place("sheet");
        let rows = table["rows"][sheet].as_array().unwrap().iter();
        let rows: Vec<_> = rows.skip(place("start")).take(place("count")).collect();
        Ok(json!({ "sheets": table["sheets"], "lengths": table["lengths"][sheet], "rows": rows }))
    });
    let notes = read("notes.md");
    staged.answers("read_tool_output_document", move |_| {
        Ok(json!({ "text": notes, "bytes": notes.len(), "complete": true }))
    });
}

impl State {
    pub fn new(scene: &str, cx: &mut App) -> Self {
        let files: Value = serde_json::from_str(include_str!("../../workspaces/files.json"))
            .expect("the files are JSON");
        let text = format!("<!-- files:{scene} -->");
        let settings = json!({
            "provider": "claude", "model": "opus", "reasoning": "", "instructions": "",
        });
        let here =
            json!({ "id": "here", "computerId": "here", "name": "here", "platform": "windows" });
        let fleet = json!({
            "computers": [{ "id": "here", "name": "here" }], "environments": [here],
            "accounts": [], "connections": [],
        });
        let time = "2026-12-22T10:00:00.000Z";
        // What the app holds of a reply's files goes by its name, and the check of the photo comes
        // after other scenes in the same program.
        let name = if scene == "photo" { "photo" } else { "reply" };
        let reply = json!({
            "id": name, "role": "assistant", "status": "complete", "runId": "run",
            "createdAt": time, "blocks": [{ "type": "markdown", "text": text }],
            "laterSentFiles": [files[scene]], "settings": settings,
        });
        let chat = json!({
            "id": CHAT, "title": "Files", "messages": [reply], "settings": settings,
            "createdAt": time, "updatedAt": time,
        });
        let workspace = json!({
            "version": 3, "conversations": [chat], "fleet": fleet, "installation": here,
        });
        let staged = Model::stage(workspace, NOW, cx);
        answers(&staged);
        cx.set_global(Played(staged.clone()));
        let mut model = cx.model().clone();
        let real = cx.try_global::<Real>().filter(|_| scene == "photo");
        if let Some(real) = real.map(|real| real.0.clone()) {
            model.client = real;
            cx.set_global(model.clone());
        }
        let place = Place::Chat(CHAT.into());
        model.nav.update(cx, |nav, cx| nav.go(place, cx));
        let held = model.workspace;
        let chat = held.update(cx, |held, cx| held.hold(CHAT, cx).expect("it is staged"));
        if scene == "media" {
            cx.set_global(Ready(|cx| are_shown(3, cx)));
        }
        Self {
            of: Of {
                chat,
                chat_id: CHAT.into(),
                message: name.into(),
                last: true,
                read_only: false,
            },
            group: SharedString::from(scene.to_owned()),
            width: if scene == "media" { 480. } else { 672. },
        }
    }
}

/// Whether as many pages are on screen and all of them show.
fn are_shown(count: usize, cx: &App) -> bool {
    let phases = web::on_screen(cx);
    phases.len() >= count && phases.iter().all(|phase| *phase == Phase::Shown)
}

pub fn draw(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let hides = cx.try_global::<Shows>().is_some_and(|shows| !shows.0);
    let pieces = match hides {
        true => Vec::new(),
        false => viewers::files(&state.of, &state.group, cx),
    };
    let shown = pieces.iter().map(|piece| (piece.draw)(window, cx));
    let shown: Vec<_> = shown.collect();
    let over: Vec<AnyView> = {
        let nav = cx.model().nav.read(cx);
        nav.over().map(|(_, view)| view.clone()).collect()
    };
    let shown = measured("shown", at(24., 24.).w(px(state.width)).children(shown));
    // What opens over it is laid out by the window's sheets.
    let page = page(cx).put(shown);
    let page = over.into_iter().fold(page, |page, view| page.put(view));
    page.into_any_element()
}
