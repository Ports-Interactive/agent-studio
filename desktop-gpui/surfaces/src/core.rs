//! Shared controller. It owns the only mapping from a page request to a host
//! operation. Neither the browser nor WebView2 directly invokes the host.
use crate::{
    Bounds, Content, Event, Key, Lighting, Look, Scroll,
    request::{self, ResultShape},
};
use async_channel::Sender;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Clone)]
pub(crate) struct Feedback {
    tx: Sender<Command>,
    #[cfg(windows)]
    wake: std::sync::Arc<crate::windows::Wake>,
}
impl Feedback {
    #[cfg(windows)]
    pub fn windows(tx: Sender<Command>, wake: std::sync::Arc<crate::windows::Wake>) -> Self {
        Self { tx, wake }
    }
    #[cfg(any(target_family = "wasm", target_os = "linux"))]
    pub fn channel(tx: Sender<Command>) -> Self {
        Self { tx }
    }
    pub fn send(&self, command: Command) -> Result<(), String> {
        self.tx
            .try_send(command)
            .map_err(|_| "Content renderer unavailable")?;
        #[cfg(windows)]
        self.wake.signal();
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Session {
    pub key: Key,
    pub token: String,
}
pub(crate) enum Command {
    Open(Key, Box<Content>),
    Place(Key, Option<Bounds>),
    Close(Key),
    Reload(Key),
    Retain(String),
    Remove(String),
    Clear,
    Look(Key, Look),
    Lighting(Lighting),
    Local(Option<String>),
    Scroll(Key, Vec<Scroll>),
    Complete(u64, Result<Value, String>),
    Input(Session, String),
    Failed(Session, String),
    External(Session, String),
    #[cfg(windows)]
    Focus(Session, bool),
    #[cfg(windows)]
    Render(Key, Box<Content>),
    #[cfg(windows)]
    Loaded(Session),
    #[cfg(windows)]
    Media(Session, usize, Option<String>, crate::windows::Stream),
    Shutdown,
}

pub(crate) trait Renderer {
    fn place(&mut self, bounds: Option<Bounds>) -> Result<(), String>;
    fn send(&self, message: String) -> Result<(), String>;
}
pub(crate) trait Factory {
    type View: Renderer;
    fn create(&mut self, session: &Session, content: &Content) -> Result<Self::View, String>;
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Message<'a> {
    Display {
        content: &'a Content,
        look: &'a Look,
        scroll: &'a [Scroll],
        stream: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        lighting: Option<Lighting>,
    },
    Appearance {
        look: &'a Look,
    },
    FileView {
        inline: bool,
        sequence: Option<[usize; 2]>,
    },
    Light {
        mode: Lighting,
    },
    Pause,
    Visibility {
        visible: bool,
    },
    Reply {
        id: u64,
        result: Result<Value, String>,
    },
    // Emit the same reply envelope directly from the selected raw value.
    #[serde(rename = "reply")]
    SavedValue {
        id: u64,
        result: Result<&'a serde_json::value::RawValue, String>,
    },
}

#[derive(Deserialize)]
struct Incoming {
    token: String,
    #[serde(flatten)]
    message: IncomingMessage,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum IncomingMessage {
    Hello,
    Ready,
    Error {
        message: String,
    },
    Height {
        height: f64,
    },
    Scroll {
        places: Vec<Scroll>,
    },
    Expand,
    ReadPast {
        pixels: f32,
        wheel: bool,
    },
    Light {
        mode: Lighting,
    },
    Playing,
    Paused,
    Duration {
        seconds: f64,
    },
    Adjacent {
        forward: bool,
    },
    Select {
        index: usize,
    },
    Close,
    Focus {
        focused: bool,
    },
    #[cfg(windows)]
    Rendered {
        renderer: u32,
        views: Vec<Value>,
    },
    Call {
        id: u64,
        call: Value,
    },
}

struct Slot<R> {
    content: Box<Content>,
    look: Look,
    scroll: Vec<Scroll>,
    bounds: Option<Bounds>,
    view: Option<R>,
    token: String,
    initialized: bool,
    ready: bool,
    failed: bool,
}
impl<R: Renderer> Slot<R> {
    fn new(content: Box<Content>) -> Self {
        Self {
            content,
            look: Look::default(),
            scroll: vec![],
            bounds: None,
            view: None,
            token: String::new(),
            initialized: false,
            ready: false,
            failed: false,
        }
    }
    fn send(&self, message: Message) -> Result<(), String> {
        if let Some(view) = &self.view {
            let encoded =
                serde_json::to_string(&message).map_err(|_| "Could not send page data")?;
            view.send(encoded)?;
        }
        Ok(())
    }
    fn release(&mut self) {
        self.view = None;
        self.initialized = false;
        self.ready = false;
        self.failed = false;
        self.token.clear();
    }
    fn present(&mut self, key: &Key, factory: &mut impl Factory<View = R>) -> Result<(), String> {
        if self.failed {
            return Ok(());
        }
        if let Some(view) = self.view.as_mut() {
            return view.place(if self.ready { self.bounds } else { None });
        }
        if self.bounds.is_none() && !self.content.background() {
            return Ok(());
        }
        let token = Uuid::new_v4().simple().to_string();
        let session = Session {
            key: key.clone(),
            token: token.clone(),
        };
        self.view = Some(factory.create(&session, &self.content)?);
        self.token = token;
        Ok(())
    }
}

struct Pending {
    session: Session,
    response: Target,
}
enum Target {
    Frame {
        id: u64,
        shape: ResultShape,
    },
    #[cfg(windows)]
    Media(crate::windows::Stream),
    #[cfg(windows)]
    SavedViews(Value),
}
pub(crate) struct Controller<F: Factory> {
    factory: F,
    events: Sender<Event>,
    slots: HashMap<Key, Slot<F::View>>,
    pending: HashMap<u64, Pending>,
    sequence: u64,
    local: Option<String>,
    lighting: Lighting,
    #[cfg(windows)]
    rendering: Option<Key>,
    #[cfg(windows)]
    waiting: std::collections::VecDeque<(Key, Box<Content>)>,
}

impl<F: Factory> Controller<F> {
    pub fn new(factory: F, events: Sender<Event>) -> Self {
        Self {
            factory,
            events,
            slots: HashMap::new(),
            pending: HashMap::new(),
            sequence: 0,
            local: None,
            lighting: Lighting::default(),
            #[cfg(windows)]
            rendering: None,
            #[cfg(windows)]
            waiting: Default::default(),
        }
    }
    fn emit(&self, event: Event) {
        let _ = self.events.try_send(event);
    }
    fn fail(&mut self, key: Key, message: String) {
        #[cfg(windows)]
        if self.rendering.as_ref() == Some(&key) {
            self.finish_views(key, Err(message));
            return;
        }
        if let Some(slot) = self.slots.get_mut(&key) {
            self.pending.retain(|_, p| p.session.key != key);
            slot.release();
            slot.failed = true;
            self.emit(Event::Failure {
                key: Some(key),
                message,
            });
        }
    }
    #[cfg(windows)]
    fn advance(&mut self) {
        // A single hidden GPU context draws one model at a time. Each
        // response frees it before the next full-resolution model is read.
        while self.rendering.is_none()
            && let Some((key, content)) = self.waiting.pop_front()
        {
            let mut slot = Slot::new(content);
            let result = if matches!(&*slot.content,Content::Render{environment,..} if Some(environment)==self.local.as_ref())
            {
                slot.present(&key, &mut self.factory)
            } else {
                Err("The model is on another computer.".into())
            };
            match result {
                Ok(()) => {
                    self.rendering = Some(key.clone());
                    self.slots.insert(key, slot);
                }
                Err(error) => self.emit(Event::Views {
                    key,
                    result: Err(error),
                }),
            }
        }
    }
    #[cfg(windows)]
    fn finish_views(&mut self, key: Key, result: Result<Value, String>) {
        self.pending.retain(|_, p| p.session.key != key);
        self.slots.remove(&key);
        self.rendering = None;
        self.emit(Event::Views { key, result });
        self.advance();
    }
    fn clear(&mut self) {
        self.pending.clear();
        self.slots.clear();
        #[cfg(windows)]
        for key in self
            .rendering
            .take()
            .into_iter()
            .chain(self.waiting.drain(..).map(|(key, _)| key))
        {
            let _ = self.events.try_send(Event::Views {
                key,
                result: Err("Model rendering was cancelled.".into()),
            });
        }
    }
    fn current(&self, session: &Session) -> bool {
        self.slots
            .get(&session.key)
            .is_some_and(|slot| slot.view.is_some() && slot.token == session.token)
    }
    fn ready(&mut self, key: &Key) {
        if let Some(slot) = self.slots.get_mut(key)
            && !slot.ready
        {
            slot.ready = true;
            if let Err(message) = slot.present(key, &mut self.factory) {
                self.fail(key.clone(), message);
            } else {
                self.emit(Event::Ready { key: key.clone() });
            }
        }
    }
    fn complete(&mut self, id: u64, result: Result<Value, String>) {
        let Some(Pending { session, response }) = self.pending.remove(&id) else {
            return;
        };
        if !self.current(&session) {
            return;
        }
        let key = session.key;
        let slot = self.slots.get_mut(&key).unwrap();
        let reply = match response {
            Target::Frame { id, shape } => {
                if let ResultShape::ScreenValue(name) = &shape
                    && let Ok(response) = &result
                    && let Some(text) = response["values"].as_str()
                {
                    let result = crate::screen_values::load(text, name);
                    slot.send(Message::SavedValue { id, result })
                } else {
                    let result = result.and_then(|value| shape.finish(&mut slot.content, value));
                    slot.send(Message::Reply { id, result })
                }
            }
            #[cfg(windows)]
            Target::Media(stream) => {
                stream.finish(result);
                Ok(())
            }
            #[cfg(windows)]
            Target::SavedViews(views) => {
                // Caching is an optimization. Views can reach the device even
                // when a read-only or full disk prevented saving them.
                self.finish_views(key, Ok(views));
                return;
            }
        };
        if let Err(error) = reply {
            self.fail(key, error);
        }
    }
    fn request(&mut self, session: Session, plan: request::Plan, response: Target) {
        self.sequence += 1;
        let id = self.sequence;
        let event = plan.event(id, &session.key);
        self.pending.insert(id, Pending { session, response });
        self.emit(event);
    }
    fn set_lighting(&mut self, mode: Lighting) {
        if mode == self.lighting {
            return;
        }
        self.lighting = mode;
        let mut failed = Vec::new();
        for (key, slot) in &self.slots {
            if slot.initialized
                && slot.content.contains_models()
                && let Err(message) = slot.send(Message::Light { mode })
            {
                failed.push((key.clone(), message));
            }
        }
        for (key, message) in failed {
            self.fail(key, message);
        }
    }
    fn incoming(&mut self, session: Session, text: String) -> Result<(), String> {
        use IncomingMessage::*;
        if !self.current(&session) {
            return Ok(());
        }
        let Ok(Incoming { token, message }) = serde_json::from_str::<Incoming>(&text) else {
            return Ok(());
        };
        if token != session.token {
            return Ok(());
        }
        let key = session.key.clone();
        let slot = self.slots.get_mut(&key).unwrap();
        if !slot.initialized && !matches!(message, Hello) {
            return Ok(());
        }
        if matches!(&*slot.content, Content::Published { .. }) {
            return Ok(());
        }
        match message {
            Hello if !slot.initialized => {
                slot.initialized = true;
                let stream = slot.content.background()
                    || (cfg!(windows)
                        && matches!(&*slot.content,Content::Files{environment,..} if Some(environment)==self.local.as_ref()));
                slot.send(Message::Display {
                    content: &slot.content,
                    look: &slot.look,
                    scroll: &slot.scroll,
                    lighting: slot.content.contains_models().then_some(self.lighting),
                    stream,
                })?;
            }
            Ready if !slot.content.background() => self.ready(&key),
            Focus { focused } if !cfg!(windows) && slot.bounds.is_some() => {
                self.emit(Event::Focus { key, focused })
            }
            #[cfg(windows)]
            Rendered { renderer, views } if self.rendering.as_ref() == Some(&key) => {
                let Content::Render { environment, model } = &*slot.content else {
                    return Ok(());
                };
                let result = request::rendered(model, environment, renderer, views)?;
                self.request(session, result.0, Target::SavedViews(result.1));
            }
            Error { message } => return Err(message),
            Height { height }
                if height.is_finite()
                    && height >= 0.
                    && (matches!(&*slot.content, Content::Visual { .. })
                        || slot.content.inline()) =>
            {
                self.emit(Event::Height { key, height });
            }
            Scroll { places }
                if matches!(
                    &*slot.content,
                    Content::Artifact { .. } | Content::Visual { .. }
                ) =>
            {
                slot.scroll = places.clone();
                self.emit(Event::Scroll { key, places });
            }
            Expand if slot.ready && slot.bounds.is_some() && slot.content.inline() => {
                self.emit(Event::Expand { key });
            }
            ReadPast { pixels, wheel }
                if slot.ready
                    && slot.bounds.is_some()
                    && slot.content.inline()
                    && pixels.is_finite()
                    && pixels != 0. =>
            {
                self.emit(Event::ReadPast { key, pixels, wheel });
            }
            Light { mode }
                if slot.ready
                    && slot.bounds.is_some()
                    && slot.content.has_model()
                    && self.lighting != mode =>
            {
                self.set_lighting(mode);
                self.emit(Event::Lighting { mode });
            }
            Duration { seconds }
                if slot.initialized
                    && slot.content.audio()
                    && seconds.is_finite()
                    && seconds > 0. =>
            {
                self.emit(Event::Duration { key, seconds });
            }
            Paused if slot.initialized && slot.content.audio() => {
                self.emit(Event::Playback {
                    key,
                    playing: false,
                });
            }
            Playing if slot.ready && slot.bounds.is_some() && slot.content.audio() => {
                // Pause even an offscreen sound. A late Stop from that player
                // cannot release the new owner's renderer.
                for (other, entry) in &self.slots {
                    if *other != key && entry.initialized && entry.content.audio() {
                        let _ = entry.send(Message::Pause);
                    }
                }
                self.emit(Event::Playback { key, playing: true });
            }
            Adjacent { forward }
                if slot.bounds.is_some() && slot.content.at_group_edge(forward) =>
            {
                self.emit(Event::AdjacentGroup { key, forward });
            }
            Select { index } if slot.bounds.is_some() => {
                if let Content::Files {
                    group, selected, ..
                } = &mut *slot.content
                    && !group.compare
                    && index < group.files.len()
                {
                    *selected = index;
                    self.emit(Event::Selected { key, index });
                }
            }
            Close if slot.bounds.is_some() => self.emit(Event::Close { key }),
            Call { id, call } => match request::plan(
                &slot.content,
                call,
                slot.bounds.is_some(),
                self.local.as_deref(),
            ) {
                Ok((plan, shape)) => self.request(session, plan, Target::Frame { id, shape }),
                Err(message) => slot.send(Message::Reply {
                    id,
                    result: Err(message),
                })?,
            },
            _ => {}
        }
        Ok(())
    }
    fn reload(&mut self, key: &Key) {
        if let Some(slot) = self.slots.get_mut(key) {
            self.pending.retain(|_, p| &p.session.key != key);
            slot.release();
            if let Err(message) = slot.present(key, &mut self.factory) {
                self.fail(key.clone(), message);
            }
        }
    }
    pub fn handle(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::Open(key, content) => {
                #[cfg(windows)]
                if self.rendering.as_ref() == Some(&key)
                    || self.waiting.iter().any(|(id, _)| id == &key)
                {
                    self.emit(Event::Failure {
                        key: Some(key),
                        message: "Model request already in progress.".into(),
                    });
                    return true;
                }
                if let Some(slot) = self.slots.get_mut(&key) {
                    if slot.content.same_card(&content) {
                        slot.content = content;
                        if slot.initialized
                            && let Content::Files {
                                inline, sequence, ..
                            } = &*slot.content
                            && let Err(message) = slot.send(Message::FileView {
                                inline: *inline,
                                sequence: *sequence,
                            })
                        {
                            self.fail(key, message);
                        }
                    } else if !slot.content.same_page(&content) {
                        slot.content = content;
                        slot.scroll.clear();
                        self.reload(&key);
                    }
                } else {
                    self.slots.insert(key, Slot::new(content));
                }
            }
            Command::Place(key, bounds) => {
                if let Some(slot) = self.slots.get_mut(&key)
                    && !slot.content.background()
                {
                    let next = bounds.filter(|b| b.visible().is_some());
                    if next != slot.bounds {
                        let changed = slot.bounds.is_some() != next.is_some();
                        slot.bounds = next;
                        if let Err(message) = slot.present(&key, &mut self.factory) {
                            self.fail(key, message);
                        } else if changed {
                            let visible = next.is_some();
                            let result = if slot.initialized {
                                slot.send(Message::Visibility { visible })
                            } else {
                                Ok(())
                            };
                            if !visible {
                                self.emit(Event::Focus {
                                    key: key.clone(),
                                    focused: false,
                                });
                            }
                            if let Err(message) = result {
                                self.fail(key, message);
                            }
                        }
                    }
                }
            }
            Command::Close(key) => {
                #[cfg(windows)]
                {
                    if self.rendering.as_ref() == Some(&key) {
                        self.finish_views(key, Err("Model rendering was cancelled.".into()));
                        return true;
                    }
                    if let Some(i) = self.waiting.iter().position(|(id, _)| id == &key) {
                        self.waiting.remove(i);
                        self.emit(Event::Views {
                            key,
                            result: Err("Model rendering was cancelled.".into()),
                        });
                        return true;
                    }
                }
                self.pending.retain(|_, p| p.session.key != key);
                self.slots.remove(&key);
            }
            Command::Reload(key) => self.reload(&key),
            Command::Retain(chat) => {
                let mut hidden = vec![];
                for (key, slot) in &mut self.slots {
                    if key.chat == chat || slot.content.background() {
                        continue;
                    }
                    if matches!(&*slot.content, Content::Screen { .. }) {
                        if slot.bounds.is_some() {
                            hidden.push(key.clone());
                        }
                    } else {
                        slot.release();
                        slot.bounds = None;
                    }
                }
                self.pending.retain(|_, p| {
                    self.slots
                        .get(&p.session.key)
                        .is_some_and(|slot| slot.view.is_some())
                });
                for key in hidden {
                    self.handle(Command::Place(key, None));
                }
            }
            Command::Remove(chat) => {
                self.slots
                    .retain(|key, slot| key.chat != chat || slot.content.background());
                self.pending
                    .retain(|_, p| self.slots.contains_key(&p.session.key));
            }
            Command::Lighting(mode) => self.set_lighting(mode),
            Command::Clear => self.clear(),
            Command::Local(local) => self.local = local,
            Command::Scroll(key, places) => {
                if let Some(slot) = self.slots.get_mut(&key) {
                    slot.scroll = places;
                }
            }
            Command::Look(key, look) => {
                if let Some(slot) = self.slots.get_mut(&key)
                    && slot.look != look
                {
                    slot.look = look;
                    if slot.initialized
                        && let Err(message) = slot.send(Message::Appearance { look: &slot.look })
                    {
                        self.fail(key, message);
                    }
                }
            }
            Command::Complete(id, result) => self.complete(id, result),
            Command::Input(session, text) => {
                let key = session.key.clone();
                if let Err(message) = self.incoming(session, text) {
                    self.fail(key, message);
                }
            }
            Command::Failed(session, message) => {
                if self.current(&session) {
                    self.fail(session.key, message);
                }
            }
            Command::External(session, url) => {
                let Some(slot) = self
                    .slots
                    .get(&session.key)
                    .filter(|s| self.current(&session) && s.bounds.is_some())
                else {
                    return true;
                };
                let Content::Published { url: address, .. } = slot.content.as_ref() else {
                    return true;
                };
                #[cfg(windows)]
                let allowed = slot.ready
                    && crate::published(address)
                    && crate::windows::published::external(&url);
                #[cfg(not(windows))]
                let allowed = address == &url && crate::published(address);
                if allowed {
                    self.emit(Event::External {
                        key: session.key,
                        url,
                    });
                }
            }
            #[cfg(windows)]
            Command::Render(key, content) => {
                if self.slots.contains_key(&key) || self.waiting.iter().any(|(id, _)| id == &key) {
                    self.emit(Event::Views {
                        key,
                        result: Err("Duplicate model request.".into()),
                    });
                } else {
                    self.waiting.push_back((key, content));
                    self.advance();
                }
            }
            #[cfg(windows)]
            Command::Focus(session, focused) => {
                if self.current(&session) && self.slots[&session.key].bounds.is_some() {
                    self.emit(Event::Focus {
                        key: session.key,
                        focused,
                    });
                }
            }
            #[cfg(windows)]
            Command::Loaded(session) => {
                if self.current(&session)
                    && matches!(
                        &*self.slots[&session.key].content,
                        Content::Published { .. }
                    )
                {
                    self.ready(&session.key);
                }
            }
            #[cfg(windows)]
            Command::Media(session, index, range, stream) => {
                if self.current(&session)
                    && let Ok(plan) = request::media(
                        &self.slots[&session.key].content,
                        self.local.as_deref(),
                        index,
                        range,
                    )
                {
                    self.request(session, plan, Target::Media(stream));
                }
            }
            Command::Shutdown => {
                self.clear();
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;
