//! A video a reply shows (VideoView.svelte), in the browser's own player, which is one wherever the
//! video is shown: opened large it goes on from where it was, and it pauses as the viewer closes. One
//! on this computer streams as it plays; another computer's is read whole, once the reader asks to
//! play it.
use super::{
    card::{Figures, Tone, file_card, note, own_keys, retry},
    room::shaped,
    shelf::Kept,
    shown,
};
use crate::{
    client::Host,
    format,
    look::HasLook,
    motion::fading,
    ui::{Held, TextStyles, Touchable, icon, measured, ringed},
    web::{Content, Lent, PageEvent, Phase, Source, WebPage, file_address, web_view},
};
use gpui_kit::{
    AnyElement, App, Context, Corners, Entity, EventEmitter, IntoElement, ParentElement, Pixels,
    SharedString, Size, Styled, Window, base, div, prelude::*, px, size,
};
use serde_json::{Value, json};
use std::cell::Cell;

/// What a video tells the viewer that shows it: Escape was pressed in its player.
pub struct Escaped;

pub struct Video {
    pub kept: Kept,
    page: Option<Entity<WebPage>>,
    /// Another computer's file, for as long as the player may read it.
    lent: Option<Lent>,
    reading: bool,
    /// Why it could not be read, or cannot play.
    error: Option<SharedString>,
    /// How large its picture is, once its player read that from it.
    natural: Option<(u32, u32)>,
    playing: bool,
    /// The reader asked for it, and it is not there yet.
    wanted: bool,
    /// The viewer shows it, and its place in the chat stands empty.
    pub large: bool,
}

impl EventEmitter<Escaped> for Video {}

impl Video {
    pub fn new(kept: Kept) -> Self {
        Self {
            kept,
            page: None,
            lent: None,
            reading: false,
            error: None,
            natural: None,
            playing: false,
            wanted: false,
            large: false,
        }
    }

    pub fn name(&self) -> &SharedString {
        &self.kept.file.name
    }

    fn size(&self) -> Option<(u32, u32)> {
        self.natural.or_else(|| shown::reported(&self.kept.file))
    }

    pub fn detail(&self) -> SharedString {
        let file = &self.kept.file;
        let format = shown::format_name(&file.media_type).to_owned();
        let size = self.size();
        let size = size.map(|(width, height)| format!("{width} × {height}"));
        let parts = [Some(format), size, Some(format::bytes(file.bytes))];
        let parts: Vec<String> = parts.into_iter().flatten().collect();
        parts.join(" · ").into()
    }

    fn is_here(&self, cx: &App) -> bool {
        self.kept.host(cx) == Host::Here
    }

    /// Its place came near the screen, where one on this computer shows its first picture.
    fn near(&mut self, cx: &mut Context<Self>) {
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

    /// Its reader is near: it stands at its first picture when they come to it, and plays at once.
    /// Answers whether it does, unless it is on screen by now.
    pub fn get_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.near(cx);
        let Some(page) = self.page.clone() else {
            return false;
        };
        let width = px(WIDE.get());
        let height = room_height(self.size(), window.viewport_size().height)(width);
        let (room, under) = (size(width, height), cx.look().viewer_scrim);
        page.update(cx, |page, cx| page.get_ready(room, under, window, cx))
    }

    fn open(&mut self, url: String, cx: &mut Context<Self>) {
        let content = Content::Video {
            name: self.name().to_string(),
            url,
            time: 0.,
        };
        let page = WebPage::new(Source::App(content), cx);
        cx.subscribe(&page, |video, _, event: &PageEvent, cx| {
            if let PageEvent::Status(said) = event {
                video.hear(said, cx);
            }
        })
        .detach();
        cx.observe(&page, |video, _, cx| {
            video.play_wanted(cx);
            cx.notify();
        })
        .detach();
        self.page = Some(page);
    }

    /// Plays what the reader asked for before it was there, unless they are out of its sight by now: it
    /// then does as they come back.
    fn play_wanted(&mut self, cx: &mut Context<Self>) {
        let page = self.page.as_ref().map(|page| page.read(cx));
        let shows = page.is_some_and(|page| page.is_on_screen() && *page.phase() == Phase::Shown);
        if self.wanted && shows {
            self.wanted = false;
            self.send(json!({ "type": "playing", "playing": true }), cx);
        }
    }

    fn hear(&mut self, said: &Value, cx: &mut Context<Self>) {
        if said["type"] == "escape" {
            return cx.emit(Escaped);
        }
        let side = |name: &str| said[name].as_u64().filter(|side| *side > 0);
        if let (Some(width), Some(height)) = (side("width"), side("height")) {
            self.natural = Some((width as u32, height as u32));
        }
        self.playing = said["playing"] == true;
        let error = said["error"].as_str();
        self.error = error.map(|error| error.to_owned().into());
        self.play_wanted(cx);
        cx.notify();
    }

    fn send(&self, message: Value, cx: &Context<Self>) {
        if let Some(page) = &self.page {
            page.read(cx).send(&message);
        }
    }

    /// Reads another computer's, and plays it as it comes.
    pub fn play(&mut self, cx: &mut Context<Self>) {
        if self.reading || self.page.is_some() {
            return;
        }
        self.error = None;
        self.reading = true;
        self.wanted = true;
        let read = self.kept.bytes("read_tool_output_file", cx);
        cx.spawn(async move |video, cx| {
            let read = read.await;
            let _ = video.update(cx, |video, cx| {
                video.reading = false;
                match read {
                    Ok((bytes, kind)) => {
                        let lent = Lent::new(bytes, played_as(&kind));
                        let address = lent.address();
                        video.lent = Some(lent);
                        video.open(address, cx);
                    }
                    Err(error) => {
                        video.wanted = false;
                        video.error = Some(error.into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The viewer that showed it closed, or went to another file.
    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if self.playing {
            self.send(json!({ "type": "playing", "playing": false }), cx);
        }
    }

    fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        match self.page.clone() {
            Some(page) => {
                let gone = matches!(page.read(cx).phase(), Phase::Failed(_));
                page.update(cx, |page, cx| match gone {
                    true => page.reload(window, cx),
                    false => page.send(&json!({ "type": "retry" })),
                });
            }
            None if self.is_here(cx) => self.near(cx),
            None => self.play(cx),
        }
        cx.notify();
    }

    /// What of it changes how high its card is.
    pub fn standing(&self) -> u64 {
        let (width, height) = self.size().unwrap_or_default();
        u64::from(width) << 32 | u64::from(height)
    }
}

/// A QuickTime movie plays as the MP4 it is built like.
pub fn played_as(kind: &str) -> &str {
    match kind {
        "video/quicktime" => "video/mp4",
        kind => kind,
    }
}

/// The player, or what stands in its place until it is there.
fn player(
    video: &Entity<Video>,
    corners: impl Into<Corners<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    video.update(cx, |video, cx| video.near(cx));
    let look = cx.look();
    let state = video.read(cx);
    let page = state.page.clone();
    let failed = page
        .as_ref()
        .and_then(|page| match page.read(cx).phase().clone() {
            Phase::Failed(reason) => Some(reason),
            _ => None,
        })
        .or_else(|| state.error.clone());
    let corners = corners.into();
    let room = div()
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_br(corners.bottom_right)
        .rounded_bl(corners.bottom_left)
        .bg(look.viewer_scrim);
    if let Some(reason) = failed {
        let id = state.kept.element("retry-video");
        let video = video.clone();
        let again = retry(id, move |window, cx| {
            video.update(cx, |video, cx| video.retry(window, cx));
        });
        let failed = note(state.kept.element("video-note"), reason)
            .failed(again)
            .tone(Tone::Viewer);
        return room.child(failed).into_any_element();
    }
    if let Some(page) = page {
        return room
            .on_key_down(own_keys)
            .child(
                web_view(&page)
                    .named(state.name().clone())
                    .rounded(corners)
                    .on(look.viewer_scrim),
            )
            .into_any_element();
    }
    if state.reading {
        let id = state.kept.element("video-note");
        let reads = note(id, "Loading video…").tone(Tone::Viewer);
        return room.child(reads).into_any_element();
    }
    let size = format::bytes(state.kept.file.bytes);
    room.child(start(video, size, window, cx))
        .into_any_element()
}

/// The button that asks for another computer's video, which may be large.
fn start(
    video: &Entity<Video>,
    size: String,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let look = cx.look();
    let id = video.read(cx).kept.element("play-video");
    let held = Held::new(id, None, true, window, cx);
    let background = match held.hovered() {
        true => look.viewer_control_hover,
        false => look.viewer_control,
    };
    let background = fading(&held.id, "background", background, window, cx);
    let height = look.control_px(40.);
    let video = video.clone();
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(format!("Play video · {size}"))
        .flex()
        .items_center()
        .gap(px(8.))
        .h(height)
        .px(px(18.))
        .border_1()
        .border_color(look.viewer_border)
        .rounded_full()
        .bg(background)
        .text_color(look.viewer_text)
        .sized(look.text_sm, &look)
        .cursor_pointer()
        .on_click(move |_, _, cx| video.update(cx, |video, cx| video.play(cx)))
        .child(icon("play", 18.).color(look.viewer_text))
        .child(div().figures(&look).child(format!("Play video · {size}")));
    ringed(button, &held, height / 2.)
}

thread_local! {
    /// How wide the last video of a chat stood there, as the next one will.
    static WIDE: Cell<f32> = const { Cell::new(768.) };
}

/// How high a video's room in the chat is for its width, by its picture's shape.
fn room_height(picture: Option<(u32, u32)>, view: Pixels) -> impl Fn(Pixels) -> Pixels {
    let aspect = picture.map_or(16. / 9., |(width, height)| width as f32 / height as f32);
    move |width| (width / aspect).min(view * 0.7).min(px(560.))
}

/// The card of a video in the chat.
pub fn card(
    video: &Entity<Video>,
    expand: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let state = video.read(cx);
    let id = state.kept.element("video");
    let place = format!("video-picture/{}", state.kept.key());
    let (name, detail, large) = (state.name().clone(), state.detail(), state.large);
    let height = room_height(state.size(), window.viewport_size().height);
    let height = move |width: Pixels| {
        WIDE.set(width.as_f32());
        height(width)
    };
    let shows = match large {
        // The viewer has it: its place stays, so that nothing moves.
        true => div()
            .size_full()
            .rounded(look.radius_xs)
            .bg(look.viewer_scrim)
            .into_any_element(),
        false => player(video, look.radius_xs, window, cx),
    };
    file_card(id, "film", name, detail, expand)
        .child(measured(place, shaped(height, shows)))
        .into_any_element()
}

/// How large a picture shows whole in `room`, in whole pixels.
fn fitted(picture: (u32, u32), room: Size<Pixels>) -> Size<Pixels> {
    let (width, height) = (picture.0 as f32, picture.1 as f32);
    let scale = (room.width.as_f32() / width).min(room.height.as_f32() / height);
    size(px((width * scale).floor()), px((height * scale).floor()))
}

/// A video at full size, as large as `room` allows.
pub fn large(
    video: &Entity<Video>,
    room: Size<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let state = video.read(cx);
    let id = state.kept.element("video-large");
    let plays = state.page.is_some();
    let size = match state.size().filter(|_| plays) {
        Some(picture) => fitted(picture, room),
        // Without a player there is a box for its button, 16 by 9.
        None => {
            let width = room.width.min(px(720.));
            size(width, (width / 16. * 9.).min(room.height))
        }
    };
    let radius = if plays {
        look.radius_md
    } else {
        look.radius_xs
    };
    let shown = player(video, radius, window, cx);
    div()
        .id(id)
        .occlude()
        .flex_none()
        .w(size.width)
        .h(size.height)
        .rounded(radius)
        .when(plays, |this| this.shadow(look.shadow_xl.clone()))
        .child(shown)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_stands_in_its_own_shape_as_far_as_there_is_room() {
        let view = px(1000.);
        assert_eq!(room_height(Some((1920, 1080)), view)(px(640.)), px(360.));
        assert_eq!(room_height(None, view)(px(640.)), px(360.));
        assert_eq!(room_height(Some((1080, 1920)), view)(px(640.)), px(560.));
        assert_eq!(
            room_height(Some((1080, 1920)), px(600.))(px(640.)),
            px(420.)
        );
        let room = size(px(1000.), px(500.));
        assert_eq!(fitted((1920, 1080), room), size(px(888.), px(500.)));
        assert_eq!(played_as("video/quicktime"), "video/mp4");
    }
}
