//! A page its reader closed comes back beside the chat as the reply changes it or makes another
//! (src/panels/reports.rs): alive, as it is now, and beside somebody who writes on, though it asks for the
//! keyboard as it loads. And one on claude.ai loads again where it shows as another chat publishes it.
use crate::{
    files::WINDOW,
    scenes::Staging,
    shot::Shot,
    window::{Key, Stage},
};
use agent_studio_native::{composer, panels};
use anyhow::{Result, ensure};
use gpui_kit::AsyncApp;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const RUN: &str = "opens";
const CHAT: &str = "00000000-0000-4000-8000-000000000be5";
/// How long a page may take to show.
const COMES: Duration = Duration::from_secs(20);

/// The chat a reply of the first has publish its page, and that reply.
const HELPS: &str = "helps";
const HELPER: &str = "00000000-0000-4000-8000-000000000be6";

/// Whose claude.ai session shows the page: the folder of its profile is named so, and each run of the
/// script has its own (native-web-smoke.mjs).
fn account() -> String {
    std::env::var("NATIVE_SITE_ACCOUNT").unwrap_or_else(|_| "native-web-qa".into())
}

/// Two chats whose replies run and have nothing to show yet.
fn workspace() -> Value {
    let created = "2026-12-22T14:00:00.000Z";
    let settings = json!({ "provider": "claude", "model": "opus", "reasoning": "",
        "instructions": "", "connectionId": "own" });
    let chat = |id: &str, title: &str, run: &str| {
        json!({
            "id": id, "title": title, "settings": settings, "createdAt": created,
            "updatedAt": created,
            "messages": [
                { "id": format!("{run}-asks"), "role": "user", "status": "complete",
                    "createdAt": created,
                    "blocks": [{ "type": "markdown", "text": "Paint it" }] },
                { "id": format!("{run}-paints"), "role": "assistant", "status": "running",
                    "createdAt": created, "settings": settings, "runId": run, "blocks": [] },
            ],
        })
    };
    let live = |id: &str, run: &str| json!({ "runId": run, "conversationId": id, "ended": false });
    let account = account();
    json!({
        "fleet": {
            "computers": [{ "id": "here", "name": "Desktop" }],
            "environments": [{ "id": "here", "computerId": "here", "name": "Desktop",
                "platform": "windows" }],
            "accounts": [{ "id": account, "name": "Work", "provider": "claude", "purpose": "work" }],
            "connections": [{ "id": "own", "environmentId": "here", "accountId": account,
                "profile": "existing" }],
        },
        "conversations": [chat(CHAT, "Opens again", RUN), chat(HELPER, "Publishes it", HELPS)],
        "answers": { "live_runs": [live(CHAT, RUN), live(HELPER, HELPS)] },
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

    fn color(self) -> &'static str {
        match self {
            Self::Purple => "rgb(190,40,200)",
            Self::Green => "rgb(40,190,90)",
        }
    }

    /// The page `id` at `version`, whose field wants the keyboard, and which a press covers with a box of the other
    /// color, that its own script closes with Escape and says so to nobody, as most do.
    fn page(self, id: &str, version: u64) -> Value {
        let (color, other) = match self {
            Self::Purple => (self.color(), Self::Green.color()),
            Self::Green => (self.color(), Self::Purple.color()),
        };
        let source = format!(
            "<!doctype html><title>Paint</title><style>html{{background:{color}}}</style>\
             <input autofocus><div id=box hidden style='position:fixed;inset:0;background:{other}'></div>\
             <script>document.querySelector('input').focus();\
             addEventListener('click', () => {{ box.hidden = false; }});\
             addEventListener('keydown', ({{ key }}) => {{ if (key === 'Escape') box.hidden = true; }});</script>"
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

/// The claude.ai page a reply publishes at `version`, `open` where it asks to be shown and `live` where
/// the page shows what is written to it by itself.
fn on_claude(version: u64, [open, live]: [bool; 2]) -> Value {
    let id = "00000000-0000-4000-8000-000000000be7";
    json!({ "kind": "publishedartifact", "open": open, "live": live, "publishedArtifact": {
        "id": id, "revision": version, "title": "Painted",
        "url": format!("https://claude.ai/code/artifact/{id}") } })
}

/// A page on claude.ai, which the script that runs this plays and paints with the other color each time
/// one loads. It counts them too: four are due.
pub async fn one_published_elsewhere_loads_again(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut shot = Shot::of("opens", WINDOW, scale);
    (shot.workspace, shot.place) = (Some(workspace()), Some(CHAT.into()));
    let stage = Stage::of_shot(&shot, scale, cx).await?;
    cx.update(panels::begin);
    stage.rest(500, cx).await;
    let staged = cx.update(|cx| cx.global::<Staging>().0.clone());
    staged.says(RUN, vec![on_claude(1, [true, false])]);
    shows(&stage, scale, Paint::Purple, cx).await?;
    // Another chat publishes it, and says what it may use.
    staged.says(HELPS, vec![on_claude(1, [true, false])]);
    shows(&stage, scale, Paint::Green, cx).await?;
    staged.says(HELPS, vec![on_claude(2, [false, false])]);
    shows(&stage, scale, Paint::Purple, cx).await?;
    // It shows what is written to it by itself, and so it stays.
    staged.says(HELPS, vec![on_claude(3, [true, true])]);
    stage.rest(1500, cx).await;
    shows(&stage, scale, Paint::Purple, cx).await?;
    // Its own chat's reply changes it.
    staged.says(RUN, vec![on_claude(2, [true, false])]);
    shows(&stage, scale, Paint::Green, cx).await?;
    say(
        "ok - a page on claude.ai loads again beside its chat as another chat publishes it, and says what it \
         may use, and stays while it shows what is written to it",
    );
    stage.close(cx).await;
    Ok(())
}

/// The purple page beside the chat goes to the whole window, and back by Escape: with the keyboard still beside the
/// page, and once somebody pressed in it, where the first closes what the page itself has open.
async fn as_large_as_the_window(stage: &Stage, scale: f32, cx: &mut AsyncApp) -> Result<()> {
    // Over the chat, where it lies only then.
    let middle = [WINDOW[0] / 3., WINDOW[1] / 2.];
    let at = middle.map(|at| (at * scale) as u32);
    let size = WINDOW.map(|length| (length * scale).round() as u32);
    // Waits until `paint` is there, or the chat again.
    let comes = async |paint: Option<Paint>, what: &str, cx: &AsyncApp| -> Result<()> {
        let began = Instant::now();
        loop {
            let picture = stage.picture(size, cx).await?;
            let there = picture.get_pixel(at[0], at[1]);
            let is_in = |paint: Paint| paint.is_in(there);
            let paints = [Paint::Purple, Paint::Green];
            if paint.map_or(!paints.into_iter().any(is_in), is_in) {
                return Ok(());
            }
            ensure!(began.elapsed() < COMES, "{what}: {there:?} shows");
            stage.rest(50, cx).await;
        }
    };
    for is_pressed in [false, true] {
        stage.click("page/large", cx).await?;
        comes(Some(Paint::Purple), "the page never came large", cx).await?;
        let mut what = "Escape leaves the page large";
        if is_pressed {
            stage.rest(300, cx).await;
            stage.click_at(middle, cx).await;
            comes(Some(Paint::Green), "a press in the page opens nothing", cx).await?;
            ensure!(!stage.has_keyboard(), "a press gives the page no keyboard");
            stage.key(Key::Escape, &[], cx).await;
            what = "Escape leaves what the page has open, or closes the page with it";
            comes(Some(Paint::Purple), what, cx).await?;
            stage.rest(300, cx).await;
            comes(Some(Paint::Purple), what, cx).await?;
            what = "Escape leaves the page large with the keyboard in it";
        }
        stage.key(Key::Escape, &[], cx).await;
        comes(None, what, cx).await?;
        shows(stage, scale, Paint::Purple, cx).await?;
    }
    Ok(())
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
    as_large_as_the_window(&stage, scale, cx).await?;
    say(
        "ok - a page opens as large as the window, and Escape has it in its place beside the chat again, wherever \
         the keyboard is",
    );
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
