//! What a reply shows, as its pieces stand in the chat, and the viewer its files open in: the files of
//! ../../workspaces/files.json, made by ../../shown.mjs.
use super::{NOW, Ready, at, web::samples};
use agent_studio_native::{
    chat::{Of, collapsed},
    client::Client,
    model::{HasModel, Image, Model, Place, staged::Staged},
    ui::measured,
    viewers,
    web::{self, Phase},
};
use base64::Engine as _;
use gpui_kit::{
    AnyElement, AnyView, App, Global, IntoElement, ParentElement, SharedString, Styled, Window,
    div, prelude::*, px,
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
    groups: Vec<SharedString>,
    width: f32,
}

/// The groups a scene shows, those in one list placed right after one another.
fn sets(scene: &str) -> &'static [&'static [&'static str]] {
    match scene {
        "images" => &[&["lone"], &["gallery"], &["icon"], &["before", "after"]],
        "files" => &[&["table"], &["document"], &["unknown"]],
        "compared" => &[&["pair"], &["four"]],
        "broken" => &[&["broken"], &["brokenPair"]],
        "reading" => &[&["table"], &["document"], &["pair"]],
        "far" => &[&["far"]],
        "photo" => &[&["photo"]],
        "viewer" => &[&["lone"], &["table"], &["document"], &["pair"]],
        "visual" => &[],
        _ => &[&["media"]],
    }
}

/// An image of the samples as a computer answers it.
fn image(name: &str) -> Result<Value, String> {
    let file = std::fs::read(samples().join(format!("{name}.png")));
    let file = file.map_err(|error| error.to_string())?;
    let data = base64::engine::general_purpose::STANDARD.encode(&file);
    Ok(json!({ "mediaType": "image/png", "data": data, "bytes": file.len() }))
}

/// Refuses what the computer no longer keeps.
fn kept(asked: &Value) -> Result<(), String> {
    match asked["toolId"].as_str().unwrap().starts_with("broken") {
        true => Err("This result is no longer kept on this computer.".into()),
        false => Ok(()),
    }
}

/// What the computers answer of the files their calls kept.
pub fn answers(staged: &Staged) {
    staged.answers("read_tool_output_image", |asked| {
        kept(asked)?;
        let (tool, index) = (asked["toolId"].as_str().unwrap(), &asked["index"]);
        image(&format!("{tool}-{index}"))
    });
    // Another computer's model comes as that computer's pictures of it.
    staged.answers("ask_computer", |asked| match asked["method"].as_str() {
        Some("toolOutputModelViews") => {
            let views = (0..8).map(|at| image(&format!("four-{}", at % 4)));
            let views = views.collect::<Result<Vec<_>, _>>()?;
            Ok(json!({ "views": views }))
        }
        _ => Err("It is too large for the way.".into()),
    });
    let read = |name: &str| std::fs::read_to_string(samples().join(name)).unwrap();
    let table: Value = serde_json::from_str(&read("table.json")).unwrap();
    staged.answers("read_tool_output_table", move |asked| {
        kept(asked)?;
        let place = |name: &str| asked[name].as_u64().unwrap() as usize;
        let sheet = place("sheet");
        let rows = table["rows"][sheet].as_array().unwrap().iter();
        let rows: Vec<_> = rows.skip(place("start")).take(place("count")).collect();
        Ok(json!({ "sheets": table["sheets"], "lengths": table["lengths"][sheet], "rows": rows }))
    });
    let notes = read("notes.md");
    staged.answers("read_tool_output_document", move |asked| {
        kept(asked)?;
        Ok(json!({ "text": notes, "bytes": notes.len(), "complete": true }))
    });
}

impl State {
    pub fn new(scene: &str, cx: &mut App) -> Self {
        let files: Value = serde_json::from_str(include_str!("../../workspaces/files.json"))
            .expect("the files are JSON");
        let sets = sets(scene);
        let marks = sets.iter().map(|set| {
            let marks = set.iter().map(|name| format!("<!-- files:{name} -->"));
            marks.collect::<Vec<_>>().join("\n")
        });
        let text = marks.collect::<Vec<_>>().join("\n\nThen\n\n");
        let groups: Vec<&str> = sets.iter().flat_map(|set| set.iter().copied()).collect();
        let shown: Vec<_> = groups.iter().map(|name| files[*name].clone()).collect();
        let mut settings = json!({
            "provider": "claude", "model": "opus", "reasoning": "", "instructions": "",
        });
        if scene == "far" {
            settings["connectionId"] = "far".into();
        }
        let computer = |id: &str| json!({ "id": id, "name": id });
        let place =
            |id: &str| json!({ "id": id, "computerId": id, "name": id, "platform": "windows" });
        let fleet = json!({
            "computers": [computer("here"), computer("there")],
            "environments": [place("here"), place("there")],
            "accounts": [
                { "id": "account", "name": "Work", "provider": "claude", "purpose": "work" },
            ],
            "connections": [
                {
                    "id": "far", "environmentId": "there", "accountId": "account",
                    "profile": "existing",
                },
            ],
        });
        let time = "2026-12-22T10:00:00.000Z";
        // What the app holds of a reply's files goes by its name, and the check of the photo comes
        // after other scenes in the same program.
        let name = if scene == "photo" { "photo" } else { "reply" };
        let reply = json!({
            "id": name, "role": "assistant", "status": "complete", "runId": "run",
            "createdAt": time, "blocks": [{ "type": "markdown", "text": text }],
            "laterSentFiles": shown, "settings": settings,
            "visualizations": match scene {
                "visual" => vec![json!({
                    "id": "visual", "revision": 1, "title": "Replies",
                    "source": std::fs::read_to_string(samples().join("visual.html")).unwrap(),
                })],
                _ => Vec::new(),
            },
        });
        let chat = json!({
            "id": CHAT, "title": "Files", "messages": [reply], "settings": settings,
            "createdAt": time, "updatedAt": time,
        });
        let workspace = json!({
            "version": 3, "conversations": [chat], "fleet": fleet, "installation": place("here"),
        });
        let staged = Model::stage(workspace, NOW, cx);
        answers(&staged);
        cx.set_global(Played(staged.clone()));
        if scene == "reading" {
            for kind in ["image", "table", "document"] {
                staged.holds(&format!("read_tool_output_{kind}"));
            }
        }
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
        match scene {
            "media" => cx.set_global(Ready(|cx| are_shown(3, cx))),
            "visual" => cx.set_global(Ready(|cx| are_shown(1, cx))),
            _ => {}
        }
        Self {
            of: Of {
                chat,
                chat_id: CHAT.into(),
                message: name.into(),
                last: true,
                read_only: false,
            },
            groups: groups.into_iter().map(SharedString::from).collect(),
            width: match scene {
                "media" | "far" => 480.,
                _ => 672.,
            },
        }
    }
}

/// Whether as many pages are on screen and all of them show.
fn are_shown(count: usize, cx: &App) -> bool {
    let phases = web::on_screen(cx);
    phases.len() >= count && phases.iter().all(|phase| *phase == Phase::Shown)
}

/// A visual at its marker in the answer.
pub fn draw_visual(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let piece = viewers::visual(&state.of, "visual", cx).expect("the reply has it");
    let pieces = collapsed(vec![piece]);
    let shown = (pieces[0].draw)(window, cx);
    let shown = at(24., 24.).w(px(360.)).child(measured("visual", shown));
    div().size_full().child(shown).into_any_element()
}

pub fn draw(state: &State, window: &mut Window, cx: &mut App) -> AnyElement {
    let hides = cx.try_global::<Shows>().is_some_and(|shows| !shows.0);
    let groups = state.groups.iter().filter(|_| !hides);
    let pieces: Vec<_> = groups
        .flat_map(|id| viewers::files(&state.of, id, cx))
        .collect();
    let pieces = collapsed(pieces);
    let shown = pieces.iter().map(|piece| (piece.draw)(window, cx));
    let shown: Vec<_> = shown.collect();
    let over: Vec<AnyView> = {
        let nav = cx.model().nav.read(cx);
        nav.over().map(|(_, view)| view.clone()).collect()
    };
    div()
        .size_full()
        .child(measured(
            "shown",
            at(24., 24.).w(px(state.width)).children(shown),
        ))
        .when(!over.is_empty(), |this| this.children(over))
        .into_any_element()
}

/// The images of a message of the user's, one of which no computer has any more.
pub fn draw_attached(state: &State, cx: &mut App) -> AnyElement {
    let images = ["pair-0", "gallery-1", "icon-0", "missing"].map(|name| {
        // Those that are there carry their bytes, which the staged app has no other way to answer.
        let data = image(name)
            .ok()
            .and_then(|read| read["data"].as_str().map(str::to_owned));
        Image {
            id: name.into(),
            name: format!("{name}.png").into(),
            media_type: "image/png".into(),
            hash: data.is_none().then(|| name.into()),
            data: data.map(Into::into),
            ..Image::default()
        }
    });
    let shown = viewers::attached(&state.of, &images, cx);
    let over: Vec<AnyView> = {
        let nav = cx.model().nav.read(cx);
        nav.over().map(|(_, view)| view.clone()).collect()
    };
    div()
        .size_full()
        .child(at(24., 24.).w(px(560.)).children(shown))
        .children(over)
        .into_any_element()
}
