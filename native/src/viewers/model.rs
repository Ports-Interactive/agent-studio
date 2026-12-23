//! A 3D model a reply shows (src/lib/model-pane.svelte.ts): its page, which is one wherever the model
//! is shown, so that its camera and its animation go on as it is opened large. One on another computer
//! is read whole; one that cannot come whole shows the pictures that computer draws of it, which the
//! reader turns through.
use super::{lighting, picture::Need, shelf::Kept, shown, sync::Camera, turntable::Turntable};
use crate::{
    client::Host,
    format,
    web::{Content, Left, Lent, PageEvent, Phase, Source, WebPage, model_address},
};
use gpui_kit::{Context, Entity, EventEmitter, FocusHandle, SharedString, Window};
use serde_json::{Value, json};

/// What a model tells the comparison that holds it, and the viewer that shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Told {
    /// The reader moved its camera.
    Moved(Camera),
    /// The reader turned to another of its pictures.
    Turned(usize),
    /// Escape was pressed in its page.
    Escaped,
}

/// How far its page is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Loading,
    Ready,
    Failed(SharedString),
}

pub struct Model {
    pub kept: Kept,
    page: Option<Entity<WebPage>>,
    /// Another computer's file, for as long as the page may load it.
    lent: Option<Lent>,
    status: Status,
    turntable: Option<Turntable>,
    /// Its bytes are read from another computer.
    reading: bool,
    clips: Vec<SharedString>,
    clip: usize,
    playing: bool,
    camera: Option<Camera>,
    /// The viewer shows it, and its place in the chat stands empty.
    pub large: bool,
    /// What its page was told of the reader working with its card.
    engaged: bool,
    /// The card has the keyboard, from a press on the model or on one of its controls.
    pub focus: FocusHandle,
}

impl EventEmitter<Told> for Model {}

impl Model {
    pub fn new(kept: Kept, cx: &mut Context<Self>) -> Self {
        Self {
            kept,
            page: None,
            lent: None,
            status: Status::default(),
            turntable: None,
            reading: false,
            clips: Vec::new(),
            clip: 0,
            // Animations play by themselves unless the reader asked for less motion.
            playing: !cx.reduce_motion(),
            camera: None,
            large: false,
            engaged: false,
            focus: cx.focus_handle(),
        }
    }

    pub fn name(&self) -> &SharedString {
        &self.kept.file.name
    }

    fn format(&self) -> &'static str {
        shown::model_format(&self.kept.file.media_type)
    }

    /// Its format and its size, and that only pictures of it could be had.
    pub fn detail(&self) -> SharedString {
        let format = self.format().to_uppercase();
        let size = format::bytes(self.kept.file.bytes);
        match &self.turntable {
            Some(views) => format!("{format} · {size} · {} views", views.count()).into(),
            None => format!("{format} · {size}").into(),
        }
    }

    pub fn page(&self) -> Option<&Entity<WebPage>> {
        self.page.as_ref()
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn turntable(&self) -> Option<&Turntable> {
        self.turntable.as_ref()
    }

    pub fn clips(&self) -> &[SharedString] {
        &self.clips
    }

    pub fn clip(&self) -> usize {
        self.clip
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    /// Where the reader left its camera.
    pub fn camera(&self) -> Option<Camera> {
        self.camera
    }

    /// Reads it, once, as its place comes near the screen.
    pub fn near(&mut self, cx: &mut Context<Self>) {
        if self.page.is_some() || self.reading || self.turntable.is_some() {
            return;
        }
        let host = self.kept.host(cx);
        if host == Host::Here {
            let id = &self.kept.id;
            let address = model_address(&id.run, id.index as usize, &id.tool);
            return self.open(address, cx);
        }
        self.reading = true;
        let read = self.kept.bytes("read_tool_output_model", cx);
        cx.spawn(async move |model, cx| {
            let read = read.await;
            let _ = model.update(cx, |model, cx| {
                model.reading = false;
                match read {
                    Ok((bytes, _)) => {
                        let lent = Lent::new(bytes, "application/octet-stream");
                        let address = lent.address();
                        model.lent = Some(lent);
                        model.open(address, cx);
                    }
                    // It could not come whole.
                    Err(_) => model.turn_instead(cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open(&mut self, url: String, cx: &mut Context<Self>) {
        let content = Content::Model {
            name: format!("3D model {}", self.name()),
            format: self.format().into(),
            url,
            lighting: lighting::chosen(cx).into(),
            chat: !self.engaged,
            left: Left {
                playing: Some(self.playing),
                ..Left::default()
            },
        };
        let page = WebPage::new(Source::App(content), cx);
        cx.subscribe(&page, |model, _, event: &PageEvent, cx| {
            if let PageEvent::Status(said) = event {
                model.hear(said, cx);
            }
        })
        .detach();
        // What the page's own state shows as is drawn with the model.
        cx.observe(&page, |_, _, cx| cx.notify()).detach();
        self.page = Some(page);
    }

    fn turn_instead(&mut self, cx: &mut Context<Self>) {
        let mut views = Turntable::default();
        views.read(&self.kept, cx);
        self.turntable = Some(views);
    }

    fn hear(&mut self, said: &Value, cx: &mut Context<Self>) {
        match said["type"].as_str().unwrap_or_default() {
            "model" => {
                self.status = match said["phase"].as_str() {
                    Some("ready") => Status::Ready,
                    Some("failed") => {
                        let reason = said["message"].as_str().unwrap_or_default();
                        Status::Failed(reason.to_owned().into())
                    }
                    _ => Status::Loading,
                };
                if self.status == Status::Ready {
                    let clips = said["clips"].as_array().into_iter().flatten();
                    let names = clips.filter_map(|name| name.as_str());
                    self.clips = names.map(|name| name.to_owned().into()).collect();
                }
                cx.notify();
            }
            "camera" => {
                if let Ok(camera) = serde_json::from_value::<Camera>(said["camera"].clone()) {
                    self.camera = Some(camera);
                    cx.emit(Told::Moved(camera));
                }
            }
            "escape" => cx.emit(Told::Escaped),
            _ => {}
        }
    }

    /// Tells its page something it goes on with once it opens again.
    fn change(&self, message: Value, cx: &mut Context<Self>) {
        if let Some(page) = &self.page {
            page.update(cx, |page, _| page.change(&message));
        }
    }

    fn send(&self, message: Value, cx: &Context<Self>) {
        if let Some(page) = &self.page {
            page.read(cx).send(&message);
        }
    }

    pub fn light(&mut self, lighting: &str, cx: &mut Context<Self>) {
        self.change(json!({ "type": "lighting", "lighting": lighting }), cx);
        cx.notify();
    }

    /// Plays another of its animations.
    pub fn choose_clip(&mut self, clip: usize, cx: &mut Context<Self>) {
        self.clip = clip;
        self.change(json!({ "type": "clip", "clip": clip }), cx);
        self.play(true, cx);
    }

    pub fn play(&mut self, playing: bool, cx: &mut Context<Self>) {
        self.playing = playing;
        self.change(json!({ "type": "playing", "playing": playing }), cx);
        cx.notify();
    }

    /// Brings the camera closer by a `factor` below one, and takes it away above.
    pub fn zoom(&self, factor: f64, cx: &Context<Self>) {
        self.send(json!({ "type": "zoom", "factor": factor }), cx);
    }

    /// Shows it from where the camera starts, or its first picture.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        match self.turntable.is_some() {
            true => self.turn_to(0, cx),
            false => self.send(json!({ "type": "reset" }), cx),
        }
    }

    /// Takes the camera of a model beside it, without telling of it.
    pub fn follow(&mut self, camera: Camera, cx: &mut Context<Self>) {
        self.camera = Some(camera);
        self.change(json!({ "type": "camera", "camera": camera }), cx);
    }

    /// Shows the picture a model beside it turned to, without telling of it.
    pub fn follow_turn(&mut self, turn: usize, cx: &mut Context<Self>) {
        if let Some(views) = &mut self.turntable {
            views.turn_to(turn as i64);
            cx.notify();
        }
    }

    /// Its pictures show this large.
    pub fn need_views(&self, need: Need, cx: &mut Context<Self>) {
        if let Some(views) = &self.turntable {
            views.need(need, cx);
        }
    }

    pub fn turn_to(&mut self, turn: i64, cx: &mut Context<Self>) {
        if let Some(views) = &mut self.turntable {
            views.turn_to(turn);
            let turn = views.turn();
            cx.emit(Told::Turned(turn));
            cx.notify();
        }
    }

    /// Turns `by` pictures on.
    pub fn turn(&mut self, by: i64, cx: &mut Context<Self>) {
        if let Some(turn) = self.turntable.as_ref().map(Turntable::turn) {
            self.turn_to(turn as i64 + by, cx);
        }
    }

    /// Whether the wheel over it zooms it: always in the viewer, and in the chat while the reader
    /// works with its card.
    pub fn engage(&mut self, engaged: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.engaged, engaged) != engaged {
            self.change(json!({ "type": "engaged", "engaged": engaged }), cx);
        }
    }

    /// Reads it, or its pictures, again after that failed.
    pub fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut views) = self.turntable.take() {
            views.read(&self.kept, cx);
            self.turntable = Some(views);
        } else if let Some(page) = self.page.clone() {
            self.status = Status::Loading;
            let gone = matches!(page.read(cx).phase(), Phase::Failed(_));
            page.update(cx, |page, cx| match gone {
                true => page.reload(window, cx),
                false => page.send(&json!({ "type": "retry" })),
            });
        }
        cx.notify();
    }

    /// Its pictures came from the computer that has it, or could not.
    pub(super) fn drawn(&mut self, views: Result<Vec<Value>, String>, cx: &mut Context<Self>) {
        if let Some(turntable) = &mut self.turntable {
            turntable.take(views, &self.kept, cx);
        }
        cx.notify();
    }

    /// What of it changes how high its card is.
    pub fn standing(&self) -> u64 {
        u64::from(self.turntable.is_some()) + 2 * u64::from(self.clips.len() > 1)
    }
}
