//! Route result reads by the chat, reply, selected connection, run and call.
//! GPU objects are constructed only for validated local image bytes. A cache
//! budget affects re-use after collapse, never what the reader can open.
use super::{
    Event, History, field,
    state::{Readers, Scope},
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use gpui_kit::{Context, Image, ImageFormat, SharedString, Window};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Weak},
};
use studio_domain::{Chat, Message};

#[cfg(test)]
mod tests;

const UNAVAILABLE: &str = "The computer returned an invalid tool result.";
const WRONG_IMAGE: &str = "The computer returned an invalid image.";
const CACHE_BYTES: usize = 48_000_000;
const CACHE_ENTRIES: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Request {
    Text { full: bool },
    Picture { index: u64, kind: String },
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Key {
    chat: String,
    message: String,
    connection: Option<String>,
    run: String,
    tool: String,
    revision: Option<u64>,
    request: Request,
}
fn connection<'a>(chat: &'a Chat, m: &'a Message) -> Option<&'a str> {
    m.settings
        .as_ref()
        .unwrap_or(&chat.settings)
        .connection_id
        .as_deref()
}

impl Key {
    pub fn for_call(
        chat: &Chat,
        message: &Message,
        tool: &Value,
        request: Request,
    ) -> Option<Self> {
        if !tool["output"].is_object() {
            return None;
        }
        let run = message.run_id.as_deref().filter(|s| !s.is_empty())?;
        let id = tool["id"].as_str().filter(|s| !s.is_empty())?;
        Some(Self {
            chat: chat.id.clone(),
            message: message.id.clone(),
            connection: connection(chat, message).map(str::to_owned),
            run: run.into(),
            tool: id.into(),
            revision: tool["revision"].as_u64(),
            request,
        })
    }
    fn owner(&self, message: &Message) -> bool {
        self.message == message.id
            && message.run_id.as_deref() == Some(&self.run)
            && message.blocks.iter().filter_map(|b| b.tool()).any(|t| {
                t["id"] == self.tool
                    && t["revision"].as_u64() == self.revision
                    && t["output"].is_object()
            })
    }
    fn args(&self) -> (&'static str, Value) {
        match self.request {
            Request::Text { full } => (
                "read_tool_output",
                json!({"runId":self.run,"toolId":self.tool,"full":full}),
            ),
            Request::Picture { index, .. } => (
                "read_tool_output_image",
                json!({"runId":self.run,"toolId":self.tool,"index":index}),
            ),
        }
    }
    fn decode(&self, record: Value) -> Result<Data, String> {
        match &self.request {
            Request::Text { .. } => {
                let out: WireOutput = serde_json::from_value(record).map_err(|_| UNAVAILABLE)?;
                if out.version == 0 || out.tool_id != self.tool {
                    return Err(UNAVAILABLE.into());
                }
                let mut seen = HashSet::new();
                if out
                    .images
                    .iter()
                    .any(|info| !seen.insert(info.index) || !info.valid())
                {
                    return Err(UNAVAILABLE.into());
                }
                Ok(Data::Text(Box::new(Transcript::from_wire(out))))
            }
            Request::Picture { kind, .. } => {
                let m = field(&record, "mediaType");
                if m != kind || record["bytes"].as_u64().is_none() {
                    return Err(WRONG_IMAGE.into());
                }
                let format = picture_type(m).ok_or(WRONG_IMAGE)?;
                let bytes = field(&record, "data");
                let decoded = STANDARD
                    .decode(bytes)
                    .or_else(|_| STANDARD_NO_PAD.decode(bytes))
                    .map_err(|_| WRONG_IMAGE)?;
                if decoded.len() as u64 != record["bytes"].as_u64().unwrap_or_default() {
                    return Err(WRONG_IMAGE.into());
                }
                let detected = image::guess_format(&decoded).map_err(|_| WRONG_IMAGE)?;
                let matches = matches!(
                    (format, detected),
                    (ImageFormat::Png, image::ImageFormat::Png)
                        | (ImageFormat::Jpeg, image::ImageFormat::Jpeg)
                        | (ImageFormat::Webp, image::ImageFormat::WebP)
                        | (ImageFormat::Gif, image::ImageFormat::Gif)
                );
                if !matches {
                    return Err(WRONG_IMAGE.into());
                }
                let size =
                    image::ImageReader::with_format(std::io::Cursor::new(&decoded), detected)
                        .into_dimensions()
                        .map_err(|_| WRONG_IMAGE)?;
                if size.0 == 0 || size.1 == 0 {
                    return Err(WRONG_IMAGE.into());
                }
                let bytes = decoded.len();
                Ok(Data::Picture {
                    image: Arc::new(Image::from_bytes(format, decoded)),
                    bytes,
                })
            }
        }
    }
}
fn picture_type(s: &str) -> Option<ImageFormat> {
    Some(match s {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::Webp,
        "image/gif" => ImageFormat::Gif,
        _ => return None,
    })
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireOutput {
    version: u64,
    tool_id: String,
    start_line: Option<u64>,
    truncated: bool,
    stdout: WireStream,
    stderr: WireStream,
    images: Vec<Info>,
    images_omitted: u64,
    command: Option<String>,
    input: Option<String>,
}
#[derive(Deserialize)]
struct WireStream {
    text: String,
    bytes: u64,
    complete: bool,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Info {
    pub index: u64,
    pub media_type: String,
    pub bytes: u64,
    pub width: Option<u64>,
    pub height: Option<u64>,
}
impl Info {
    fn valid(&self) -> bool {
        picture_type(&self.media_type).is_some() && self.width != Some(0) && self.height != Some(0)
    }
    pub fn label(&self) -> String {
        match (self.width, self.height) {
            (Some(w), Some(h)) => format!("{w} × {h} · {}", bytes(self.bytes)),
            _ => bytes(self.bytes),
        }
    }
}
pub(super) fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let (size, unit) = if n < 1 << 20 {
        (n as f64 / 1024., "KB")
    } else if n < 1 << 30 {
        (n as f64 / (1u64 << 20) as f64, "MB")
    } else {
        (n as f64 / (1u64 << 30) as f64, "GB")
    };
    if size < 10. {
        format!("{:.1} {unit}", (size * 10.).round() / 10.)
    } else {
        format!("{} {unit}", size.round())
    }
}
#[derive(Debug)]
pub(super) struct Transcript {
    pub truncated: bool,
    pub command: Option<SharedString>,
    pub input: Option<SharedString>,
    pub stdout: SharedString,
    pub stderr: SharedString,
    pub copy: SharedString,
    pub gutter: Option<SharedString>,
    pub stdout_complete: bool,
    pub partial: bool,
    pub kept: u64,
    pub tall: bool,
    pub images: Vec<Info>,
    pub omitted: u64,
}
impl Transcript {
    fn from_wire(out: WireOutput) -> Self {
        let stdout: SharedString = out.stdout.text.into();
        let stderr: SharedString = out.stderr.text.into();
        let lines = stdout.lines().count();
        let tall = lines + stderr.lines().count() > 18;
        let gutter = out
            .start_line
            .filter(|_| out.stdout.complete && lines > 0)
            .map(|start| {
                let mut text = String::new();
                for i in 0..lines {
                    if i > 0 {
                        text.push('\n');
                    }
                    text.push_str(&(start as u128 + i as u128).to_string());
                }
                SharedString::from(text)
            });
        let copy = if stderr.is_empty() {
            stdout.clone()
        } else if stdout.is_empty() {
            stderr.clone()
        } else {
            let sep = if stdout.ends_with('\n') { "" } else { "\n" };
            SharedString::from(format!("{stdout}{sep}{stderr}"))
        };
        Self {
            truncated: out.truncated,
            command: out.command.map(Into::into),
            input: out.input.map(Into::into),
            stdout,
            stderr,
            copy,
            gutter,
            stdout_complete: out.stdout.complete,
            partial: !out.stdout.complete || !out.stderr.complete,
            kept: out.stdout.bytes.saturating_add(out.stderr.bytes),
            tall,
            images: out.images,
            omitted: out.images_omitted,
        }
    }
    fn weight(&self) -> usize {
        let size = |s: &Option<SharedString>| s.as_ref().map_or(0, |s| s.len());
        self.stdout
            .len()
            .saturating_add(self.stderr.len())
            .saturating_add(size(&self.command))
            .saturating_add(size(&self.input))
            .saturating_add(size(&self.gutter))
            .saturating_add(self.copy.len())
    }
}

pub(super) enum Data {
    Text(Box<Transcript>),
    Picture { image: Arc<Image>, bytes: usize },
}
impl Data {
    fn weight(&self) -> usize {
        match self {
            Self::Text(t) => t.weight(),
            Self::Picture { bytes, .. } => *bytes,
        }
    }
}
#[derive(Clone)]
pub(super) enum Load {
    Loading,
    Ready(Arc<Data>),
    Failed(String),
}
struct Entry {
    ticket: u64,
    used: u64,
    owner: Weak<Message>,
    load: Load,
    readers: Readers,
}
#[derive(Default)]
pub(super) struct Cache {
    entries: HashMap<Key, Entry>,
}
impl Cache {
    pub fn owns(&self, key: &Key, scope: &Scope) -> bool {
        scope.chat == key.chat
            && scope.message == key.message
            && self
                .entries
                .get(key)
                .is_some_and(|e| e.owner.upgrade().is_some_and(|m| key.owner(&m)))
    }
    pub fn forget(&mut self, chat: &str) {
        self.entries.retain(|key, _| key.chat != chat);
    }
    pub fn observe(&mut self, chat: &Chat, message: &Arc<Message>) {
        self.entries.retain(|key, entry| {
            if chat.id != key.chat || message.id != key.message {
                return true;
            }
            if connection(chat, message) != key.connection.as_deref()
                || message.run_id.as_ref() != Some(&key.run)
            {
                return false;
            }
            if entry.owner.as_ptr() != Arc::as_ptr(message) {
                if !key.owner(message) {
                    return false;
                }
                entry.owner = Arc::downgrade(message);
            }
            true
        });
    }
    pub fn retry(&mut self, key: &Key) {
        self.entries.remove(key);
    }
    pub(super) fn trim(&mut self) {
        self.entries
            .retain(|_, entry| entry.readers.open() || !matches!(entry.load, Load::Failed(_)));
        let mut total = 0usize;
        let mut count = 0usize;
        let mut idle = Vec::new();
        for (key, entry) in &self.entries {
            if let Load::Ready(data) = &entry.load {
                let size = data.weight();
                total = total.saturating_add(size);
                count += 1;
                if !entry.readers.open() {
                    idle.push((entry.used, key.clone(), size));
                }
            }
        }
        if total <= CACHE_BYTES && count <= CACHE_ENTRIES {
            return;
        }
        idle.sort_unstable_by_key(|(tick, _, _)| *tick);
        for (_, key, size) in idle {
            self.entries.remove(&key);
            total = total.saturating_sub(size);
            count -= 1;
            if total <= CACHE_BYTES && count <= CACHE_ENTRIES {
                break;
            }
        }
    }
    fn settle(&mut self, key: &Key, ticket: u64, result: Result<Data, String>) -> bool {
        let Some(entry) = self.entries.get_mut(key).filter(|e| e.ticket == ticket) else {
            return false;
        };
        if !entry.owner.upgrade().is_some_and(|m| key.owner(&m)) {
            self.entries.remove(key);
            return false;
        }
        entry.load = match result {
            Ok(value) => Load::Ready(Arc::new(value)),
            Err(reason) => Load::Failed(reason),
        };
        self.trim();
        true
    }
}
impl History {
    pub(super) fn cached(
        &mut self,
        key: &Key,
        id: SharedString,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Load> {
        let ticket = self.ticket();
        self.cache.entries.get(key)?;
        let hold = self.reader(id, w, cx);
        let item = self.cache.entries.get_mut(key)?;
        item.used = ticket;
        item.readers.add(hold);
        Some(item.load.clone())
    }
    pub(super) fn read(
        &mut self,
        key: Key,
        message: &Arc<Message>,
        scope: &Scope,
        hold: Weak<()>,
        cx: &mut Context<Self>,
    ) {
        if self.cache.entries.contains_key(&key)
            || key.chat != scope.chat
            || key.message != scope.message
            || !key.owner(message)
        {
            return;
        }
        let ticket = self.ticket();
        let mut readers = Readers::default();
        readers.add(hold);
        self.cache.entries.insert(
            key.clone(),
            Entry {
                ticket,
                used: ticket,
                owner: Arc::downgrade(message),
                load: Load::Loading,
                readers,
            },
        );
        let (method, args) = key.args();
        let (reply, rx) = async_channel::bounded(1);
        cx.emit(Event::Read {
            chat_id: key.chat.clone(),
            message_id: key.message.clone(),
            connection_id: key.connection.clone(),
            method,
            args,
            reply,
        });
        let scope = scope.clone();
        cx.spawn(async move |weak, cx| {
            let result = match rx.recv().await {
                Ok(Ok(record)) => {
                    let request = key.clone();
                    cx.background_executor()
                        .spawn(async move { request.decode(record) })
                        .await
                }
                Ok(Err(err)) => Err(err),
                Err(_) => Err("Output unavailable for this reply.".into()),
            };
            let _ = weak.update(cx, |history, cx| {
                if history.cache.settle(&key, ticket, result) {
                    history.resize(&scope, cx);
                    history.changed(&scope, cx);
                }
            });
        })
        .detach();
    }
}
