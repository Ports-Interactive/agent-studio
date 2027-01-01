//! What the files a reply shows do in a real window: whose the wheel over a 3D model is, the same page
//! of it in the chat and in the viewer, a sound that plays from the window's own button, and pictures
//! of a model drawn for a device that could not read it.
use crate::{
    scenes::{
        viewers::Played,
        web::{RUN, TOOL},
    },
    window::{Key, Stage},
};
use agent_studio_native::{model::HasModel, viewers};
use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use gpui_kit::AsyncApp;
use image::RgbaImage;
use serde_json::json;
use std::time::{Duration, Instant};

pub const WINDOW: [f32; 2] = [1200., 860.];
/// How long the model may take to come.
const LOADS: Duration = Duration::from_secs(30);
/// What the model shows in its card, within the line around a card its reader works with.
const CARD: [f32; 4] = [30., 30., 408., 214.];
/// The middle of that, and a place where nothing answers.
const MODEL: [f32; 2] = [234., 137.];
const NOWHERE: [f32; 2] = [1000., 500.];

/// A part of what the window shows, in its own pixels.
pub async fn part(stage: &Stage, scale: f32, place: [f32; 4], cx: &AsyncApp) -> Result<RgbaImage> {
    let size = WINDOW.map(|length| (length * scale).round() as u32);
    let whole = stage.picture(size, cx).await?;
    let [x, y, width, height] = place.map(|length| (length * scale).round() as u32);
    Ok(image::imageops::crop_imm(&whole, x, y, width, height).to_image())
}

/// How many pixels of two pictures differ by more than `shades` of 256.
pub fn differ(one: &RgbaImage, other: &RgbaImage, shades: u8) -> usize {
    let pairs = one.pixels().zip(other.pixels());
    let far = |(one, other): &(&image::Rgba<u8>, &image::Rgba<u8>)| {
        (0..3).any(|channel| one.0[channel].abs_diff(other.0[channel]) > shades)
    };
    pairs.filter(far).count()
}

/// How many places of four by four pixels of two pictures differ by more than an edge does that lies a
/// pixel further. The frames a model is drawn in at another size take the last glide of its camera to
/// its very end, which is less than that.
fn moved(one: &RgbaImage, other: &RgbaImage) -> usize {
    let [one, other] = [one, other].map(|picture| {
        image::imageops::thumbnail(picture, picture.width() / 4, picture.height() / 4)
    });
    differ(&one, &other, 64)
}

pub async fn files_work(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    let stage = Stage::open("media", WINDOW, scale, cx).await?;
    stage.shown(cx).await?;
    a_model_takes_the_wheel_while_it_is_worked_with(&stage, say, scale, cx).await?;
    it_goes_to_the_viewer_as_it_is(&stage, say, scale, cx).await?;
    a_sound_plays(&stage, say, scale, cx).await?;
    a_model_is_drawn_for_a_device(&stage, say, cx).await?;
    stage.close(cx).await;
    Ok(())
}

async fn a_model_takes_the_wheel_while_it_is_worked_with(
    stage: &Stage,
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let turn = async |cx: &mut AsyncApp| {
        stage.point_at(MODEL, cx).await;
        stage.wheel(MODEL, -3);
        // Longer than one movement of the wheel lasts.
        stage.rest(900, cx).await;
        part(stage, scale, CARD, cx).await
    };
    // Its page loads it after that shows itself, and a slow computer takes seconds for it.
    let began = Instant::now();
    let before = loop {
        let shown = part(stage, scale, CARD, cx).await?;
        if shown.pixels().filter(|pixel| pixel.0[0] > 120).count() > 2000 {
            stage.rest(900, cx).await;
            break part(stage, scale, CARD, cx).await?;
        }
        ensure!(began.elapsed() < LOADS, "the model never came");
        stage.rest(100, cx).await;
    };
    ensure!(
        differ(&before, &turn(cx).await?, 12) == 0,
        "a wheel over a model in the chat is the chat's"
    );
    stage.click_at(MODEL, cx).await;
    stage.rest(300, cx).await;
    let closer = turn(cx).await?;
    ensure!(
        moved(&before, &closer) > 200,
        "a model that was pressed zooms"
    );
    stage.click_at(NOWHERE, cx).await;
    stage.rest(300, cx).await;
    ensure!(
        differ(&closer, &turn(cx).await?, 12) == 0,
        "a press elsewhere gives the wheel back to the chat"
    );
    say(
        "ok - the wheel zooms a model while the reader works with it, and scrolls the chat otherwise",
    );
    Ok(())
}

async fn it_goes_to_the_viewer_as_it_is(
    stage: &Stage,
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let before = part(stage, scale, CARD, cx).await?;
    let expand = format!("model-bar/{RUN}/{TOOL}/1/0/expand");
    stage.click(&expand, cx).await?;
    let is_open =
        |cx: &mut AsyncApp| cx.update(|cx| cx.model().nav.read(cx).is_open("file-viewer"));
    ensure!(is_open(cx), "it did not open");
    stage.rest(700, cx).await;
    let middle = [600., 420.];
    let large = [middle[0] - 200., middle[1] - 200., 400., 400.];
    let shown = part(stage, scale, large, cx).await?;
    let bright = shown.pixels().filter(|pixel| pixel.0[0] > 120).count();
    ensure!(bright > 5000, "the model does not show in the viewer");
    // From within its page, which has the keyboard then.
    stage.click_at(middle, cx).await;
    stage.rest(300, cx).await;
    stage.key(Key::Escape, &[], cx).await;
    stage.rest(700, cx).await;
    ensure!(!is_open(cx), "Escape in its page does not close the viewer");
    let after = part(stage, scale, CARD, cx).await?;
    let places = moved(&before, &after);
    ensure!(places == 0, "it came back otherwise in {places} places");
    say(
        "ok - a model goes to the viewer and back as the reader left it, and Escape in its page closes that",
    );
    Ok(())
}

async fn a_sound_plays(
    stage: &Stage,
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let play = format!("sound/{RUN}/{TOOL}/2/1/play");
    let track = format!("sound/{RUN}/{TOOL}/2/1/mute");
    let places = stage.places(cx).await?;
    let [x, y, ..] = *places.get(&track).context("there is no sound")?;
    let line = [84., y, x - 150., 26.];
    // How much of the wave was heard: what is as green as the button before it.
    let filled = async |cx: &mut AsyncApp| -> Result<usize> {
        let shown = part(stage, scale, line, cx).await?;
        let green = |pixel: &&image::Rgba<u8>| pixel.0[1] > 180 && pixel.0[2] < 180;
        Ok(shown.pixels().filter(green).count())
    };
    let before = filled(cx).await?;
    stage.click(&play, cx).await?;
    stage.rest(1500, cx).await;
    let early = filled(cx).await?;
    stage.rest(1500, cx).await;
    let late = filled(cx).await?;
    ensure!(
        before < early && early < late,
        "its wave goes {before}, {early}, {late}"
    );
    stage.click(&play, cx).await?;
    stage.rest(400, cx).await;
    let paused = filled(cx).await?;
    stage.rest(1200, cx).await;
    ensure!(filled(cx).await? == paused, "it goes on after it paused");
    say("ok - a sound plays from the window's own button, without a press in its page, and pauses");
    Ok(())
}

async fn a_model_is_drawn_for_a_device(
    stage: &Stage,
    say: &impl Fn(&str),
    cx: &mut AsyncApp,
) -> Result<()> {
    let began = Instant::now();
    let staged = cx.update(|cx| {
        let staged = cx.global::<Played>().0.clone();
        staged.answers("read_tool_output_model_views", |_| {
            Ok(json!({ "format": "glb", "bytes": 1, "views": [] }))
        });
        for name in ["answer_drawing", "store_tool_output_model_views"] {
            staged.answers(name, |_| Ok(json!(null)));
        }
        viewers::answer_devices(cx);
        let asked = json!({ "id": "asked", "runId": RUN, "toolId": TOOL, "index": 0 });
        let client = cx.model().client.clone();
        client.tell("studio-draw-model", &asked, cx);
        staged
    });
    let answers = staged.clone();
    stage
        .until("the model's pictures", cx, move |_, _| {
            answers.asked("answer_drawing").len() > 1
        })
        .await?;
    let answer = staged.asked("answer_drawing").pop().unwrap_or_default();
    let views = answer["views"]["views"].as_array().cloned();
    let views = views.with_context(|| format!("it was not drawn: {answer}"))?;
    ensure!(views.len() == 8, "{} pictures", views.len());
    let mut shows = 0;
    for view in &views {
        let data = view["data"].as_str().unwrap_or_default();
        let file = base64::engine::general_purpose::STANDARD.decode(data)?;
        let picture = image::load_from_memory(&file)?.to_rgba8();
        ensure!(
            picture.dimensions() == (1600, 1600),
            "a picture of another size"
        );
        let drawn = picture.pixels().filter(|pixel| pixel.0[3] > 200).count();
        shows += usize::from(drawn > 50_000);
    }
    // The sample is a triangle, of which nothing shows from behind.
    ensure!(shows >= 4, "{shows} of the pictures show the model");
    let kept = staged.asked("store_tool_output_model_views").len();
    ensure!(kept == 1, "they were kept {kept} times");
    say(&format!(
        "ok - eight pictures of a model were drawn for a device, and kept, in {} ms",
        began.elapsed().as_millis()
    ));
    Ok(())
}
