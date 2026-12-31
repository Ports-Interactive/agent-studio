//! A sound a reply shows, played (src/lib/audio-player.svelte.ts): one player for its card in the
//! chat and its view in the viewer, so that opening or closing that neither stops nor restarts it. A
//! page plays it, and the window draws its controls. One sound plays at a time.
use super::{shelf::Kept, shown, video::played_as};
use crate::{
    client::Host,
    format,
    look::HasLook,
    web::{Content, Lent, PageEvent, Phase, Source, WebPage, file_address},
};
use gpui_kit::{App, Context, Entity, Global, SharedString, Task, WeakEntity, Window, px, size};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// The sound playing now, which another one stops by starting.
#[derive(Default)]
struct Playing(Option<WeakEntity<Sound>>);

impl Global for Playing {}

pub struct Sound {
    pub kept: Kept,
    page: Option<Entity<WebPage>>,
    /// Another computer's file, for as long as the page may read it.
    lent: Option<Lent>,
    /// It is read whole from another computer, which waits for the reader to play it.
    reading: bool,
    /// Its page opened, and has said nothing yet of how it stands.
    opens: bool,
    playing: bool,
    /// The reader asked for it, and it is not there yet.
    wanted: bool,
    /// Where it was in seconds, when that was told.
    time: f64,
    told: Instant,
    /// Its length in seconds, once known: a recording streamed without one has none.
    length: Option<f64>,
    muted: bool,
    error: Option<SharedString>,
    /// The pointer is over its play button.
    pointed: bool,
    /// Draws it again once its position shows as another.
    moves: Option<Task<()>>,
}

impl Sound {
    pub fn new(kept: Kept, cx: &mut Context<Self>) -> Self {
        Self {
            kept,
            page: None,
            lent: None,
            reading: false,
            opens: false,
            playing: false,
            wanted: false,
            time: 0.,
            told: cx.background_executor().now(),
            length: None,
            muted: false,
            error: None,
            pointed: false,
            moves: None,
        }
    }

    pub fn name(&self) -> &SharedString {
        &self.kept.file.name
    }

    pub fn detail(&self) -> SharedString {
        let file = &self.kept.file;
        let format = shown::format_name(&file.media_type).to_owned();
        let length = self.length.map(super::media_time::text);
        let parts = [Some(format), length, Some(format::bytes(file.bytes))];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        parts.join(", ").into()
    }

    pub fn page(&self) -> Option<&Entity<WebPage>> {
        self.page.as_ref()
    }

    /// Whether it plays, or will once it is there.
    pub fn plays(&self) -> bool {
        self.playing || self.wanted
    }

    pub fn is_reading(&self) -> bool {
        self.reading
    }

    pub fn length(&self) -> Option<f64> {
        self.length
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Where it is, in seconds. Its page tells that a few times a second, between which it goes on.
    pub fn time(&self, now: Instant) -> f64 {
        let passed = match self.playing {
            true => now.saturating_duration_since(self.told).as_secs_f64(),
            false => 0.,
        };
        let time = self.time + passed;
        self.length.map_or(time, |length| time.min(length))
    }

    fn is_here(&self, cx: &App) -> bool {
        self.kept.host(cx) == Host::Here
    }

    /// Its card came near the screen, where one on this computer tells its length before it plays.
    pub fn near(&mut self, cx: &mut Context<Self>) {
        if self.page.is_none() && self.error.is_none() && self.is_here(cx) {
            let id = &self.kept.id;
            let address = file_address(&id.run, id.index as usize, &id.tool);
            self.open(address, cx);
        }
    }

    pub fn is_on_screen(&self, cx: &App) -> bool {
        let page = self.page.as_ref();
        page.is_some_and(|page| page.read(cx).is_on_screen())
    }

    /// Its reader is near: it plays at once when they come to it. Answers whether it does, unless it is
    /// on screen by now.
    pub fn get_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.near(cx);
        let Some(page) = self.page.clone() else {
            return false;
        };
        let (dot, under) = (size(px(1.), px(1.)), cx.look().bg);
        page.update(cx, |page, cx| page.get_ready(dot, under, window, cx))
    }

    /// The pointer came to its play button, or left it.
    pub fn point(&mut self, over: bool, cx: &App) {
        if !std::mem::replace(&mut self.pointed, over) && over {
            self.send(json!({ "type": "near" }), cx);
        }
    }

    fn open(&mut self, url: String, cx: &mut Context<Self>) {
        let content = Content::Audio {
            name: self.name().to_string(),
            url,
            time: self.time,
            ended: false,
        };
        let page = WebPage::new(Source::App(content), cx);
        cx.subscribe(&page, |sound, _, event: &PageEvent, cx| {
            if let PageEvent::Status(said) = event {
                sound.hear(said, cx);
            }
        })
        .detach();
        cx.observe(&page, |sound, page, cx| {
            match page.read(cx).phase() {
                Phase::Opening => sound.opens = true,
                Phase::Failed(reason) => {
                    sound.error = Some(reason.clone());
                    sound.wanted = false;
                }
                _ => {}
            }
            cx.notify();
        })
        .detach();
        self.page = Some(page);
    }

    fn hear(&mut self, said: &Value, cx: &mut Context<Self>) {
        if said["type"] != "media" {
            return;
        }
        self.time = said["time"].as_f64().unwrap_or(self.time);
        self.told = cx.background_executor().now();
        self.length = said["length"].as_f64().filter(|length| *length > 0.);
        if let Some(error) = said["error"].as_str() {
            self.error = Some(error.to_owned().into());
            self.wanted = false;
        }
        if std::mem::take(&mut self.opens) {
            // A page that opens again plays from where it was, as loud as it was.
            if self.muted {
                self.send(json!({ "type": "muted", "muted": true }), cx);
            }
            if self.wanted {
                self.send(json!({ "type": "playing", "playing": true }), cx);
            }
        } else {
            self.muted = said["muted"] == true;
        }
        let plays = said["playing"] == true;
        if plays {
            self.wanted = false;
        }
        if self.playing && !plays && !self.wanted {
            self.rests(cx);
        }
        self.playing = plays;
        cx.notify();
    }

    fn send(&self, message: Value, cx: &App) {
        if let Some(page) = &self.page {
            page.read(cx).send(&message);
        }
    }

    /// It no longer is the one that plays.
    fn rests(&self, cx: &mut Context<Self>) {
        let own = cx.weak_entity();
        let playing = cx.default_global::<Playing>();
        if playing.0.as_ref() == Some(&own) {
            playing.0 = None;
        }
    }

    /// Plays or pauses it.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        match self.plays() {
            true => self.pause(cx),
            false => self.play(cx),
        }
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        let own = cx.weak_entity();
        let before = cx.default_global::<Playing>().0.replace(own.clone());
        if let Some(before) = before.filter(|before| *before != own)
            && let Some(before) = before.upgrade()
        {
            before.update(cx, |before, cx| before.pause(cx));
            cx.default_global::<Playing>().0 = Some(own);
        }
        self.error = None;
        self.wanted = true;
        // One that ended starts again.
        let stands = self.page.as_ref().is_some_and(|page| {
            let page = page.read(cx);
            page.is_live() && *page.phase() == Phase::Shown
        });
        match (&self.page, self.is_here(cx)) {
            // Told as it opens otherwise.
            (Some(_), _) if stands && !self.opens => {
                self.send(json!({ "type": "playing", "playing": true }), cx);
            }
            (Some(_), _) => {}
            (None, true) => self.near(cx),
            (None, false) => self.read(cx),
        }
        cx.notify();
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.wanted = false;
        if self.playing {
            // Shown at once, where it is.
            self.time = self.time(cx.background_executor().now());
            self.playing = false;
        }
        self.send(json!({ "type": "playing", "playing": false }), cx);
        self.rests(cx);
        cx.notify();
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        self.reading = true;
        let read = self.kept.bytes("read_tool_output_file", cx);
        cx.spawn(async move |sound, cx| {
            let read = read.await;
            let _ = sound.update(cx, |sound, cx| {
                sound.reading = false;
                match read {
                    Ok((bytes, kind)) => {
                        let lent = Lent::new(bytes, played_as(&kind));
                        let address = lent.address();
                        sound.lent = Some(lent);
                        sound.open(address, cx);
                    }
                    Err(error) => {
                        // A read that failed leaves nothing to play.
                        sound.wanted = false;
                        sound.error = Some(error.into());
                        sound.rests(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Moves to `seconds`, within the sound.
    pub fn seek(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(length) = self.length else { return };
        self.time = seconds.max(0.).min(length);
        self.told = cx.background_executor().now();
        self.send(json!({ "type": "seek", "time": self.time }), cx);
        cx.notify();
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        self.send(json!({ "type": "muted", "muted": self.muted }), cx);
        cx.notify();
    }

    /// Reads it again after it could not be read or played, and plays it.
    pub fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        if let Some(page) = self.page.clone() {
            let gone = matches!(page.read(cx).phase(), Phase::Failed(_));
            page.update(cx, |page, cx| match gone {
                true => page.reload(window, cx),
                false => page.send(&json!({ "type": "retry" })),
            });
        }
        self.play(cx);
    }

    /// Has it drawn again in `after`, by when its position shows as another.
    pub fn moves_in(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.moves = Some(cx.spawn(async move |sound, cx| {
            cx.background_executor().timer(after).await;
            let _ = sound.update(cx, |_, cx| cx.notify());
        }));
    }

    /// What of it changes how high its card is.
    pub fn standing(&self) -> u64 {
        u64::from(self.error.is_some())
    }
}
