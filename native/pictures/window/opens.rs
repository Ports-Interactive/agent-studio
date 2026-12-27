//! A page its reader closed comes back beside the chat as the reply changes it or makes another
//! (src/panels/reports.rs): alive, as it is now, and beside somebody who writes on, though it asks for the
//! keyboard as it loads.
use crate::{files::WINDOW, scenes::Staging, shot::Shot, window::Stage};
use agent_studio_native::{composer, panels};
use anyhow::{Result, ensure};
use gpui_kit::AsyncApp;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const RUN: &str = "opens";
const CHAT: &str = "00000000-0000-4000-8000-000000000be5";
/// How long a page may take to show.
const COMES: Duration = Duration::from_secs(20);

/// A chat whose reply runs and has nothing to show yet.
fn workspace() -> Value {
    let created = "2026-12-22T14:00:00.000Z";
    let settings = json!({ "provider": "claude", "model": "opus", "reasoning": "",
        "instructions": "" });
    json!({
        "conversations": [{
            "id": CHAT, "title": "Opens again", "settings": settings, "createdAt": created,
            "updatedAt": created,
            "messages": [
                { "id": "asks", "role": "user", "status": "complete", "createdAt": created,
                    "blocks": [{ "type": "markdown", "text": "Paint it" }] },
                { "id": "paints", "role": "assistant", "status": "running", "createdAt": created,
                    "settings": settings, "runId": RUN, "blocks": [] },
            ],
        }],
        "answers": { "live_runs": [{ "runId": RUN, "conversationId": CHAT, "ended": false }] },
    })
}

/// What a page is painted with, whatever the display makes of either.
#[derive(Clone, Copy, Debug)]
enum Paint {
    Purple,
    Green,
}

impl Paint {
    fn is_in(self, pixel: &image::Rgba<u8>) -> bool {
        let [red, green, blue, _] = pixel.0.map(i16::from);
        match self {
            Self::Purple => red.min(blue) > green + 60,
            Self::Green => green > red.max(blue) + 50,
        }
    }

    /// The page `id` at `version`, whose field wants the keyboard.
    fn page(self, id: &str, version: u64) -> Value {
        let color = match self {
            Self::Purple => "rgb(190,40,200)",
            Self::Green => "rgb(40,190,90)",
        };
        let source = format!(
            "<!doctype html><title>Paint</title><style>html{{background:{color}}}</style>\
             <input autofocus><script>document.querySelector('input').focus()</script>"
        );
        json!({ "kind": "artifact", "artifact": { "id": id, "revision": version, "title": id,
            "language": "html", "source": source } })
    }
}

/// Waits until a page shows so beside the chat.
async fn shows(stage: &Stage, scale: f32, paint: Paint, cx: &mut AsyncApp) -> Result<()> {
    let began = Instant::now();
    let size = WINDOW.map(|length| (length * scale).round() as u32);
    loop {
        if let Some([x, y, wide, high]) = stage.places(cx).await?.get("page/in").copied() {
            let picture = stage.picture(size, cx).await?;
            let at = [x + wide / 2., y + high / 2.].map(|at| (at * scale) as u32);
            if paint.is_in(picture.get_pixel(at[0], at[1])) {
                return Ok(());
            }
        }
        ensure!(began.elapsed() < COMES, "the {paint:?} page never came");
    }
}

pub async fn a_closed_page_comes_back(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut shot = Shot::of("opens", WINDOW, scale);
    (shot.workspace, shot.place) = (Some(workspace()), Some(CHAT.into()));
    let stage = Stage::of_shot(&shot, scale, cx).await?;
    // The app has one window for its life, and what opens beside chats goes with that.
    cx.update(panels::begin);
    stage.rest(500, cx).await;
    let staged = cx.update(|cx| cx.global::<Staging>().0.clone());
    staged.says(RUN, vec![Paint::Purple.page("walls", 1)]);
    shows(&stage, scale, Paint::Purple, cx).await?;
    let mut written = String::new();
    for (paint, id, version) in [
        (Paint::Green, "walls", 2),
        (Paint::Purple, "doors", 1),
        (Paint::Green, "walls", 3),
        (Paint::Purple, "walls", 4),
    ] {
        stage.click("panel/close", cx).await?;
        stage.rest(300, cx).await;
        let closed = !stage.places(cx).await?.contains_key("panel");
        ensure!(closed, "its x leaves the panel open");
        stage.click("message", cx).await?;
        staged.says(RUN, vec![paint.page(id, version)]);
        let sentence = "Make the ceiling lighter. ";
        stage.write(sentence, cx).await;
        written += sentence;
        shows(&stage, scale, paint, cx).await?;
        let text = cx.update(|cx| composer::text(cx));
        ensure!(text == written, "{id} {version}: {text:?} was written");
        ensure!(stage.has_keyboard(), "{id} {version} took the keyboard");
    }
    say(
        "ok - a page its reader closed is back each time its reply changes it or makes another, and leaves \
         the keyboard to who writes",
    );
    stage.close(cx).await;
    Ok(())
}
