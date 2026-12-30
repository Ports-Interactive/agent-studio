//! A photo of 24 megapixels, read from this computer's own store as the app reads it: how long it
//! takes to show in the chat, in the viewer and at its own pixels, and how long the window's thread
//! leaves anything else that is asked of it waiting meanwhile.
use crate::{
    scenes::{
        viewers::{CHAT, Shows},
        web::RUN,
    },
    window::{Key, Stage},
};
use agent_studio_core::tool_output;
use agent_studio_native::viewers::{
    self,
    picture::{Kept, Source, known},
};
use anyhow::{Result, bail, ensure};
use futures::{
    StreamExt as _,
    channel::{mpsc, oneshot},
};
use gpui_kit::{App, AsyncApp};
use image::{ImageEncoder as _, Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use moxcms::ColorProfile;
use serde_json::json;
use std::{
    cell::Cell,
    path::Path,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const WINDOW: [f32; 2] = [1200., 860.];
const WIDE: u32 = 6000;
const HIGH: u32 = 4000;
/// The call that kept it, and what shows it: its group (../workspaces/files.json) and its reply.
const TOOL: &str = "photo";
/// In how many frames the graphics take the tiles of a whole window.
const FRAMES: usize = 5;
/// The key that shows a picture at its own pixels.
const OWN_SIZE: Key = Key::One;
/// How long the window's thread may leave something waiting on a computer that also does other work.
const MAY_WAIT: Duration = Duration::from_millis(50);

/// Keeps the photo as the call that showed it left it: a slope of colors with the grain of a camera's
/// picture, and in the middle lines a pixel wide, which only its own pixels can show.
pub fn keep(data: &Path) -> Result<()> {
    let image = RgbImage::from_fn(WIDE, HIGH, |x, y| {
        let grain =
            (x.wrapping_mul(0x9e37_79b9) ^ y.wrapping_mul(0x85eb_ca6b)).wrapping_mul(0xc2b2_ae35);
        let grain = (grain >> 27) as u8;
        let line = match (WIDE / 3..WIDE * 2 / 3).contains(&x) && x % 2 == 0 {
            true => 60,
            false => 0,
        };
        let slope = |at: u32, of: u32| (at * 150 / of) as u8;
        Rgb([slope(x, WIDE), 60, slope(y, HIGH)].map(|color| color + grain + line))
    });
    let mut file = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut file, 90);
    encoder.set_icc_profile(ColorProfile::new_display_p3().encode()?)?;
    encoder.encode_image(&image)?;
    let folder = data.join("tool-output").join(RUN);
    let folder = folder.join(tool_output::key(TOOL));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("image-0.jpg"), &file)?;
    let meta = json!({
        "version": 2,
        "toolId": TOOL,
        "images": [{
            "file": "image-0.jpg", "mediaType": "image/jpeg", "bytes": file.len(),
            "width": WIDE, "height": HIGH,
        }],
    });
    std::fs::write(folder.join("meta.json"), meta.to_string())?;
    Ok(())
}

/// The photo as the window holds it, once something showed it.
fn photo(cx: &App) -> Option<&Kept> {
    let source = Source::Kept {
        run: RUN.into(),
        tool: TOOL.into(),
        index: 0,
        connection: None,
    };
    known(&source, cx).map(|kept| kept.read(cx))
}

/// Whether it was read as fine as what shows it needs, which is no coarser than the half `finest`.
fn is_read(photo: &Kept, finest: usize) -> bool {
    photo.is_enough() && photo.picture().is_some_and(|read| read.first() <= finest)
}

/// How long something asked of the window's thread waited at most until `work` was done, and what
/// that answers.
async fn watched<R>(work: impl Future<Output = R>, cx: &AsyncApp) -> (R, Duration) {
    let (asks, mut asked) = mpsc::unbounded();
    let done = Arc::new(AtomicBool::new(false));
    let ends = done.clone();
    let asking = std::thread::spawn(move || {
        while !ends.load(Ordering::Relaxed) {
            let _ = asks.unbounded_send(Instant::now());
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    let longest = Rc::new(Cell::new(Duration::ZERO));
    let most = longest.clone();
    let answers = cx.spawn(async move |_| {
        while let Some(since) = asked.next().await {
            most.set(most.get().max(Instant::elapsed(&since)));
        }
    });
    let result = work.await;
    done.store(true, Ordering::Relaxed);
    let _ = asking.join();
    answers.await;
    (result, longest.get())
}

/// Waits until all of the photo shows, as fine as the half `finest`.
async fn shows(stage: &Stage, finest: usize, cx: &mut AsyncApp) -> Result<Duration> {
    let began = Instant::now();
    let there = move |_: &mut _, cx: &mut App| {
        photo(cx).is_some_and(|photo| photo.error().is_some() || is_read(photo, finest))
    };
    stage.until("the photo", cx, there).await?;
    if let Some(error) = cx.update(|cx| photo(cx)?.error().cloned()) {
        bail!("the photo could not be read: {error}");
    }
    for _ in 0..FRAMES {
        let (drawn, next) = oneshot::channel();
        stage.update(cx, |window, _| {
            window.on_next_frame(move |_, _| {
                let _ = drawn.send(());
            });
            window.refresh();
        })?;
        next.await?;
    }
    Ok(began.elapsed())
}

pub async fn a_photo_shows(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    cx.update(|cx| cx.set_global(Shows(false)));
    let stage = Stage::open("photo", WINDOW, scale, cx).await?;
    stage.rest(500, cx).await;
    let (_, idle) = watched(stage.rest(1000, cx), cx).await;
    let here = cx.clone();

    cx.update(|cx| {
        cx.set_global(Shows(true));
        cx.refresh_windows();
    });
    // A sixteenth of it for the chat, half of it for the window, and all of its own pixels.
    let (small, waited) = watched(shows(&stage, 4, cx), &here).await;
    let small = small?;
    let mut longest = waited;

    cx.update(|cx| viewers::open_file(&CHAT.into(), &TOOL.into(), &TOOL.into(), 0, cx));
    // Or a quarter, where all of it takes fewer pixels than that has, as in the smaller windows on a Mac.
    let half = if scale < 1.45 { 2 } else { 1 };
    let (large, waited) = watched(shows(&stage, half, cx), &here).await;
    let large = large?;
    longest = longest.max(waited);
    let even = contrast(&stage, scale, cx).await?;
    ensure!(even < 10, "it shows lines too fine for its size: {even}");

    let own = async {
        let shown = shows(&stage, 0, cx);
        futures::join!(stage.key(OWN_SIZE, &[], &here), shown).1
    };
    let (own, waited) = watched(own, &here).await;
    let own = own?;
    longest = longest.max(waited);
    let lines = contrast(&stage, scale, cx).await?;
    ensure!(lines > 20, "its own pixels do not show: lines of {lines}");

    stage.close(cx).await;
    let ms = |took: Duration| took.as_millis();
    say(&format!(
        "ok - a photo of 24 megapixels shows in the chat after {} ms, in the viewer after {} and at \
         its own pixels after {}; the window's thread left nothing waiting over {} ms, and {} at rest",
        ms(small),
        ms(large),
        ms(own),
        ms(longest),
        ms(idle),
    ));
    ensure!(
        longest < MAY_WAIT,
        "the window waited for a photo: {longest:?}"
    );
    Ok(())
}

/// How far apart the pixels beside one another are in the middle of the window, on average.
async fn contrast(stage: &Stage, scale: f32, cx: &AsyncApp) -> Result<u32> {
    let size = WINDOW.map(|length| (length * scale).round() as u32);
    let picture = stage.picture(size, cx).await?;
    let (x, y) = (size[0] / 2 - 50, size[1] / 2);
    let apart = (0..100).map(|at| {
        let [one, next] = [at, at + 1].map(|at| picture.get_pixel(x + at, y).0[1]);
        u32::from(one.abs_diff(next))
    });
    Ok(apart.sum::<u32>() / 100)
}
