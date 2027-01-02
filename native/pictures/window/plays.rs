//! How soon a video of a chat moves once it is pressed, in the window as the app has it: on its play
//! button, on its picture, where its reader scrolls back to it, and before it is there. What counts is
//! what the window shows, from the press on.
use crate::{
    files::{WINDOW, differ, part},
    scenes::web::{RUN, samples},
    shot::Shot,
    window::{HOLDS, Stage},
};
use agent_studio_core::tool_output;
use agent_studio_native::web::{self, Phase};
use anyhow::{Context as _, Result, bail, ensure};
use gpui_kit::{App, AsyncApp, Window};
use image::RgbaImage;
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const CHAT: &str = "00000000-0000-4000-8000-000000000001";
const TOOL: &str = "films";
/// More than have a view at once, so that the last one loses its own as its reader goes to the first.
const FILMS: usize = 9;
/// Over the films, and not over the panel that opens beside them.
pub const OVER: [f32; 2] = [WINDOW[0] * 0.6, 300.];
/// How soon a video moves, with the time the button is held. 1.x's browser takes 300 ms more on the
/// picture, where it waits for a second press.
const PLAYS: Duration = Duration::from_millis(250);
/// How soon one that is pressed as its chat opens does.
const OPENS: Duration = Duration::from_millis(1500);
/// The best of so many counts: whatever else the computer does makes the others late.
const TRIES: usize = 3;
const LONGEST: Duration = Duration::from_secs(4);
/// More than a few frames of a film take.
const FRAMES: Duration = Duration::from_millis(150);
/// How many times in a row it changes before it moves.
const GOES_ON: usize = 5;
/// Less than the ring of a browser that loads turns.
const RING: Duration = Duration::from_millis(600);
/// What lies in the middle of the last film.
const MIDDLE: [f32; 4] = [600., 180., 240., 200.];
/// Where the browser's own player has its play button, from the left and from below: WebKit has one that goes back
/// before it.
const BUTTON: [f32; 2] = if cfg!(target_os = "macos") {
    [60., 28.]
} else {
    [32., 36.]
};
/// How many pixels a frame of the film changes at least, and a spinner does not.
const MOVES: usize = 1500;

/// Keeps the films as the call that showed them left them (the core's `tool_output`).
pub fn keep(data: &Path) -> Result<()> {
    let folder = data.join("tool-output").join(RUN);
    let folder = folder.join(tool_output::key(TOOL));
    std::fs::create_dir_all(&folder)?;
    let mut others = Vec::new();
    for at in 0..FILMS {
        let file = format!("file-{at}.webm");
        let bytes = std::fs::copy(samples().join("film.webm"), folder.join(&file))?;
        others.push(json!({ "file": file, "mediaType": "video/webm", "bytes": bytes }));
    }
    let meta = json!({ "version": 2, "toolId": TOOL, "others": others });
    std::fs::write(folder.join("meta.json"), meta.to_string())?;
    Ok(())
}

/// A chat whose every reply shows a film.
fn workspace() -> Value {
    let time = "2026-12-22T10:00:00.000Z";
    let settings = json!({
        "provider": "claude", "model": "opus", "reasoning": "", "instructions": "",
    });
    let messages = (0..FILMS).flat_map(|at| {
        let asks = json!({
            "id": format!("asks-{at}"), "role": "user", "status": "complete", "createdAt": time,
            "blocks": [{ "type": "markdown", "text": "Another one" }],
        });
        let file = json!({
            "index": at, "name": format!("film {at}.webm"), "mediaType": "video/webm",
            "bytes": 400_000, "width": 744, "height": 420,
        });
        let shows = json!({
            "id": format!("shows-{at}"), "role": "assistant", "status": "complete", "runId": RUN,
            "createdAt": time, "settings": settings,
            "blocks": [{ "type": "markdown", "text": "Here it is." }],
            "laterSentFiles": [{
                "id": "film", "revision": 1, "runId": RUN, "toolId": TOOL, "files": [file],
            }],
        });
        [asks, shows]
    });
    let messages: Vec<Value> = messages.collect();
    json!({
        "version": 3,
        "conversations": [{
            "id": CHAT, "title": "Films", "settings": settings, "messages": messages,
            "createdAt": time, "updatedAt": time,
        }],
    })
}

/// Where the last film's picture is, without its controls, and where its play button.
struct Film {
    picture: [f32; 4],
    button: [f32; 2],
}

impl Film {
    async fn last(stage: &Stage, cx: &mut AsyncApp) -> Result<Self> {
        let places = stage.places(cx).await?;
        let last = format!("video-picture/{RUN}/{TOOL}/2/{}", FILMS - 1);
        let place = places.get(&last).context("the last film does not show")?;
        let [x, y, width, height] = *place;
        ensure!(
            y > 0. && y + height < WINDOW[1],
            "it lies at {y}, {height} high"
        );
        Ok(Self {
            picture: [x + 20., y + 20., width - 40., height - 110.],
            button: [x + BUTTON[0], y + height - BUTTON[1]],
        })
    }

    fn middle(&self) -> [f32; 2] {
        let [x, y, width, height] = self.picture;
        [x + width / 2., y + height / 2.]
    }
}

/// Presses at `at` as soon as nothing moves there, and answers how long after it the film does.
async fn moves_after(
    stage: &Stage,
    scale: f32,
    film: &Film,
    at: [f32; 2],
    cx: &mut AsyncApp,
) -> Result<Duration> {
    let mut last = part(stage, scale, film.picture, cx).await?;
    loop {
        let now = part(stage, scale, film.picture, cx).await?;
        if differ(&last, &now, 24) < MOVES {
            break;
        }
        last = now;
    }
    stage.press(at, cx);
    moves(stage, scale, film, last, cx).await
}

/// How long from now the film moves, which looked like `last`, or `LONGEST` where its page does not come in that time,
/// or its pictures come too seldom to tell, as on a computer that is busy.
async fn moves(
    stage: &Stage,
    scale: f32,
    film: &Film,
    mut last: RgbaImage,
    cx: &mut AsyncApp,
) -> Result<Duration> {
    let pressed = Instant::now();
    // Its room and its first picture may come only now: what moves goes on moving.
    let mut moved: Vec<Duration> = Vec::new();
    let mut there = None;
    loop {
        let shown = pressed.elapsed();
        if there.is_none() && stage.update(cx, all_show)? {
            there = Some(shown);
        }
        match there {
            Some(there) if shown - there >= LONGEST => {
                // Each by its own word: whether it plays, and the second it is at.
                let films = stage.update(cx, |_, cx| web::films(cx))?;
                ensure!(
                    films.iter().any(|(plays, _)| *plays),
                    "it never moved, though its page was there after {there:?}: {films:?}"
                );
                eprintln!("it plays, and its pictures came too seldom to tell: {films:?}");
                return Ok(LONGEST);
            }
            None if shown >= LONGEST => {
                eprintln!("its page was not there after {shown:?}");
                return Ok(LONGEST);
            }
            _ => {}
        }
        let now = part(stage, scale, film.picture, cx).await?;
        if differ(&last, &now, 24) > MOVES {
            moved.push(shown);
            if moved.len() == GOES_ON {
                return Ok(moved[0]);
            }
            last = now;
        } else if moved.last().is_some_and(|last| shown - *last > FRAMES) {
            moved.clear();
        }
    }
}

/// Every page on screen shows.
fn all_show(_: &mut Window, cx: &mut App) -> bool {
    let phases = web::on_screen(cx);
    !phases.is_empty() && phases.iter().all(|phase| *phase == Phase::Shown)
}

/// The window on the films, with a view that waits in it as the app has one.
pub async fn open(scale: f32, cx: &mut AsyncApp) -> Result<Stage> {
    let shot = Shot {
        workspace: Some(workspace()),
        place: Some(CHAT.into()),
        ..Shot::of("films", WINDOW, scale)
    };
    let stage = Stage::of_shot(&shot, scale, cx).await?;
    stage.update(cx, |window, cx| {
        web::wait_in(Some(window.window_handle()), cx);
    })?;
    Ok(stage)
}

pub async fn videos_play_at_once(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    let stage = open(scale, cx).await?;
    let came = stage.until("the last film", cx, all_show).await?;
    // The ring of a browser that loads would turn over the picture for a second. The display may show
    // the picture itself a moment after its page tells of it.
    let looks = Instant::now();
    loop {
        let stands = part(&stage, scale, MIDDLE, cx).await?;
        stage.rest(150, cx).await;
        let turns = differ(&stands, &part(&stage, scale, MIDDLE, cx).await?, 24);
        if turns < 20 {
            break;
        }
        ensure!(
            looks.elapsed() < RING,
            "something turns over it: {turns} pixels"
        );
    }
    say(&format!(
        "ok - a chat's first video shows within {} ms, and stands still",
        came.as_millis()
    ));
    stage.rest(1200, cx).await;

    let film = Film::last(&stage, cx).await?;
    for (what, at) in [("play button", film.button), ("picture", film.middle())] {
        let mut best = LONGEST;
        for _ in 0..TRIES {
            stage.point_at(at, cx).await;
            stage.rest(500, cx).await;
            best = best.min(moves_after(&stage, scale, &film, at, cx).await?);
            stage.rest(300, cx).await;
            stage.press(at, cx);
            stage.rest(900, cx).await;
        }
        ensure!(
            best <= PLAYS,
            "a press on the {what} moves it after {best:?}"
        );
        say(&format!(
            "ok - a press on the {what} moves a video within {} ms, {} of them held",
            best.as_millis(),
            HOLDS.as_millis()
        ));
    }

    // Past every other one, each of which stands on screen for a while, and back in one go.
    let mut best = LONGEST;
    for _ in 0..TRIES {
        for _ in 0..FILMS * 2 {
            stage.wheel(OVER, -3);
            stage.rest(500, cx).await;
        }
        stage.wheel(OVER, 200);
        let still = |_: &mut Window, cx: &mut App| web::on_screen(cx).contains(&Phase::Closed);
        stage.until("the last film's still", cx, still).await?;
        best = best.min(moves_after(&stage, scale, &film, film.middle(), cx).await?);
        stage.press(film.middle(), cx);
        stage.rest(600, cx).await;
    }
    ensure!(
        best <= PLAYS,
        "one scrolled back to moves {best:?} after the press"
    );
    say(&format!(
        "ok - and one whose view another had does as soon as the scroll back to it ends, within {} ms",
        best.as_millis()
    ));
    stage.close(cx).await;

    let took = pressed_early(&film, None, scale, cx).await?;
    say(&format!(
        "ok - one pressed before it is there plays once it is, {} ms after the press",
        took.as_millis()
    ));
    let stage = open(scale, cx).await?;
    let composer = stage.middle("composer", cx).await?;
    stage.close(cx).await;
    let took = pressed_early(&film, Some(composer), scale, cx).await?;
    say(&format!(
        "ok - and leaves the keyboard in the composer its reader pressed next, {} ms after that",
        took.as_millis()
    ));
    Ok(())
}

/// How soon the film moves that is pressed as its chat opens, before it is there, at the best of so many tries. The
/// keyboard goes with the press, and stays `then` where the reader presses next.
async fn pressed_early(
    film: &Film,
    then: Option<[f32; 2]>,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<Duration> {
    let mut best = LONGEST;
    for _ in 0..TRIES {
        let stage = open(scale, cx).await?;
        let comes = |_: &mut Window, cx: &mut App| !web::on_screen(cx).is_empty();
        stage.until("the last film's room", cx, comes).await?;
        let empty = part(&stage, scale, film.picture, cx).await?;
        stage.press(film.middle(), cx);
        if let Some(then) = then {
            stage.rest(HOLDS.as_millis() as u64 + 10, cx).await;
            stage.press(then, cx);
        }
        ensure!(!stage.update(cx, all_show)?, "it was there at once");
        let took = moves(&stage, scale, film, empty, cx).await?;
        if took < LONGEST {
            stage.rest(300, cx).await;
            ensure!(
                stage.has_keyboard() == then.is_some(),
                "the keyboard is not where its reader pressed last"
            );
        }
        stage.close(cx).await;
        best = best.min(took);
        if best <= OPENS {
            return Ok(best);
        }
    }
    bail!("pressed before it was there it moves after {best:?}")
}
