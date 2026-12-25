//! What becomes of a visual as its reply takes it along (src/work/timeline/places.rs): below the call
//! that drew it, then where a comment places it, and at last in the answer it is one page, with what its
//! reader did in it.
use crate::{files::WINDOW, scenes::Staging, shot::Shot, window::Stage};
use anyhow::{Result, ensure};
use gpui_kit::AsyncApp;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const RUN: &str = "carried";
const CHAT: &str = "00000000-0000-4000-8000-00000000ca11";
/// How long the page may take to come, or to do what it is asked to.
const COMES: Duration = Duration::from_secs(20);
/// The page: purple until a press turns it green, whatever the display makes of either.
const PAGE: &str = "<div id=\"block\" style=\"height:180px;background:rgb(190,40,200)\"></div>\
    <script>const block = document.getElementById('block');\
    block.onclick = () => (block.style.background = 'rgb(40,190,90)');</script>";

#[derive(Clone, Copy)]
enum Page {
    Fresh,
    Pressed,
}

impl Page {
    fn is_in(self, pixel: &image::Rgba<u8>) -> bool {
        let [red, green, blue, _] = pixel.0.map(i16::from);
        match self {
            Self::Fresh => red.min(blue) > green + 60,
            Self::Pressed => green > red.max(blue) + 50,
        }
    }
}

/// A chat whose reply runs and has nothing to show yet.
fn workspace() -> Value {
    let created = "2026-12-22T14:00:00.000Z";
    let settings = json!({ "provider": "claude", "model": "opus", "reasoning": "",
        "instructions": "" });
    json!({
        "conversations": [{
            "id": CHAT, "title": "Carried along", "settings": settings, "createdAt": created,
            "updatedAt": created,
            "messages": [
                { "id": "asks", "role": "user", "status": "complete", "createdAt": created,
                    "blocks": [{ "type": "markdown", "text": "Draw it" }] },
                { "id": "draws", "role": "assistant", "status": "running", "createdAt": created,
                    "settings": settings, "runId": RUN, "blocks": [] },
            ],
        }],
        "answers": { "live_runs": [{ "runId": RUN, "conversationId": CHAT, "ended": false }] },
    })
}

/// A call of the visualize tool, or of a command.
fn call(id: &str, status: &str) -> Value {
    let command = json!({ "name": "Run command", "operation": "command", "commandRun": true,
        "shell": "bash", "command": "npm test" });
    let own = match id {
        "draw" => json!({ "name": "mcp__agent_studio__visualize" }),
        _ => command,
    };
    let mut tool = json!({ "id": format!("claude:{id}"), "category": "tool", "status": status,
        "revision": if status == "running" { 1 } else { 2 } });
    let own = own.as_object().cloned().unwrap_or_default();
    tool.as_object_mut().expect("it is one").extend(own);
    json!({ "kind": "tool", "tool": tool })
}

/// What the app keeps of what a reply reported.
fn kept(event: &Value) -> Value {
    match event["kind"].as_str() {
        Some("tool") => {
            json!({ "type": "activity", "text": event["tool"]["name"], "tool": event["tool"] })
        }
        Some("progress") => json!({ "type": "activity", "text": event["text"],
            "progress": { "id": event["id"], "revision": event["revision"] } }),
        _ => json!({ "type": "markdown", "text": event["text"] }),
    }
}

/// Where the page begins in the window and how high it is, if it shows as `page`.
async fn found(stage: &Stage, scale: f32, page: Page, cx: &AsyncApp) -> Result<Option<[f32; 2]>> {
    let size = WINDOW.map(|length| (length * scale).round() as u32);
    let picture = stage.picture(size, cx).await?;
    let rows = picture.enumerate_rows();
    let rows = rows.filter(|(_, row)| {
        let own = row.clone().filter(|(.., pixel)| page.is_in(pixel));
        own.count() > 300
    });
    let rows: Vec<u32> = rows.map(|(at, _)| at).collect();
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Ok(None);
    };
    let place = [*first, last + 1 - first];
    Ok(Some(place.map(|length| length as f32 / scale)))
}

/// Waits until all of it shows as `page`, and answers where it begins.
async fn shows(stage: &Stage, scale: f32, page: Page, what: &str, cx: &AsyncApp) -> Result<f32> {
    let began = Instant::now();
    loop {
        match found(stage, scale, page, cx).await? {
            Some([top, height]) if height > 170. => return Ok(top),
            found => ensure!(began.elapsed() < COMES, "{what} never came: {found:?}"),
        }
        stage.rest(50, cx).await;
    }
}

pub async fn a_visual_is_carried_along(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut shot = Shot::of("carried", WINDOW, scale);
    (shot.workspace, shot.place) = (Some(workspace()), Some(CHAT.into()));
    let stage = Stage::of_shot(&shot, scale, cx).await?;
    stage.rest(500, cx).await;
    let staged = cx.update(|cx| cx.global::<Staging>().0.clone());
    let visual = json!({ "id": "block", "revision": 1, "title": "Block", "source": PAGE });
    let drew = json!({ "kind": "visualization", "visualization": visual });
    let begins = vec![call("draw", "running"), drew, call("draw", "complete")];
    staged.says(RUN, begins);
    let drawn = shows(&stage, scale, Page::Fresh, "the page", cx).await?;
    let within = [WINDOW[0] * 0.6, drawn + 90.];
    stage.click_at(within, cx).await;
    shows(&stage, scale, Page::Pressed, "what a press does", cx).await?;

    staged.says(RUN, vec![call("one", "complete"), call("two", "running")]);
    stage.rest(900, cx).await;
    let above = shows(&stage, scale, Page::Pressed, "the page above the work", cx).await?;
    ensure!(
        (above - drawn).abs() < 60.,
        "it went from {drawn} to {above} as the work went on"
    );

    let comment = json!({ "kind": "progress", "id": "says", "revision": 1,
        "text": "This is the block:\n\n<!-- visualize:block -->\n\nNext come its edges." });
    staged.says(RUN, vec![call("two", "complete"), comment.clone()]);
    stage.rest(900, cx).await;
    let placed = shows(&stage, scale, Page::Pressed, "the page in the comment", cx).await?;
    ensure!(
        placed > above + 20.,
        "the comment placed it at {placed}, and it was at {above}"
    );

    let answer = json!({ "kind": "text",
        "text": "The block, for good:\n\n<!-- visualize:block -->\n\nThat is all of it." });
    staged.says(RUN, vec![answer.clone()]);
    let [draw, one, two] = ["draw", "one", "two"].map(|id| call(id, "complete"));
    let blocks = [&draw, &one, &two, &comment, &answer].map(kept);
    staged.records(RUN, json!({ "blocks": blocks, "visualizations": [visual] }));
    staged.ends(RUN, "complete");
    stage.rest(900, cx).await;
    let answered = shows(&stage, scale, Page::Pressed, "the page in the answer", cx).await?;
    let anew = found(&stage, scale, Page::Fresh, cx).await?;
    ensure!(anew.is_none(), "it shows another time, at {anew:?}");
    say(&format!(
        "ok - a visual is one page from its call at {drawn:.0} to a comment at {placed:.0} and the \
         answer at {answered:.0}, with what its reader did in it"
    ));
    stage.close(cx).await;
    Ok(())
}
