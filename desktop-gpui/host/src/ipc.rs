//! The narrow boundary used by the production command functions. A call is a numbered
//! request on our own pipes. Events for one run keep the request id, global events do not.
use crate::{
    calls,
    wire::{Frame, Payload},
    AppHandle, Runtime,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{value::RawValue, Value};
use std::sync::Arc;

pub enum InvokeBody {
    Raw(Vec<u8>),
    Json(Value),
}

pub struct Request<'a>(&'a mut InvokeBody);
impl Request<'_> {
    pub fn body(&self) -> &InvokeBody {
        self.0
    }
    /// The parent has already serialized a save once. Move that buffer to the
    /// blocking parser without cloning it or constructing a Value for every chat.
    pub(crate) fn into_sent(self) -> crate::sent::Sent {
        match self.0 {
            InvokeBody::Raw(bytes) => crate::sent::Sent::Bytes(std::mem::take(bytes)),
            body => crate::sent::Sent::of(body),
        }
    }
}

pub struct Response(Vec<u8>);
impl Response {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
    pub(crate) fn raw(self) -> Result<Payload, String> {
        const INVALID: &str = "Invalid saved conversation data";
        let content = String::from_utf8(self.0).map_err(|_| INVALID)?;
        RawValue::from_string(content)
            .map(Payload::Raw)
            .map_err(|_| INVALID.into())
    }
    pub(crate) fn base64(self) -> Payload {
        Payload::Json(Value::String(STANDARD.encode(self.0)))
    }
}

pub(crate) fn json(value: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|_| "Could not encode the native response".into())
}

/// The 1.x once-only guard reads this header and takes its shared call registry from the
/// window. Here the host's AppHandle owns that registry. An id never repeats in a client.
pub struct CommandItem<'a, R> {
    pub message: CommandMessage<'a, R>,
}
pub struct CommandMessage<'a, R> {
    app: &'a AppHandle,
    headers: http::HeaderMap,
    runtime: std::marker::PhantomData<R>,
}
impl<R> CommandMessage<'_, R> {
    pub fn headers(&self) -> &http::HeaderMap {
        &self.headers
    }
    pub fn webview(&self) -> &AppHandle {
        self.app
    }
}
pub type InvokeError = String;
pub trait CommandArg<'a, R: Runtime>: Sized {
    fn from_command(command: CommandItem<'a, R>) -> Result<Self, InvokeError>;
}

#[derive(Clone)]
pub struct Channel<T>(Arc<dyn Fn(T) -> Result<(), String> + Send + Sync>);
impl<T> Channel<T> {
    pub fn send(&self, event: T) -> Result<(), String> {
        (self.0)(event)
    }
}

pub(crate) struct Invocation {
    pub(crate) app: AppHandle,
    pub(crate) name: String,
    id: u64,
    body: InvokeBody,
}
impl Invocation {
    pub(crate) fn raw(app: AppHandle, id: u64, name: String, args: Box<RawValue>) -> Self {
        let raw: Box<str> = args.into();
        Self {
            app,
            name,
            id,
            body: InvokeBody::Raw(raw.into_string().into_bytes()),
        }
    }

    pub(crate) fn new(app: AppHandle, id: u64, name: String, args: Value) -> Result<Self, String> {
        let body = match (name.as_str(), args) {
            ("store_chat_image", Value::String(text)) => {
                InvokeBody::Raw(STANDARD.decode(text).map_err(|_| "Invalid image data")?)
            }
            (_, body) => InvokeBody::Json(body),
        };
        Ok(Self {
            app,
            name,
            id,
            body,
        })
    }

    pub(crate) fn argument<T: DeserializeOwned>(&mut self, name: &str) -> Result<T, String> {
        let InvokeBody::Json(value) = &mut self.body else {
            return Err("Expected named arguments".into());
        };
        let field = value.get_mut(name).map(Value::take).unwrap_or(Value::Null);
        serde_json::from_value(field).map_err(|_| format!("Invalid {name} for {}", self.name))
    }

    pub(crate) fn request(&mut self) -> Result<Request<'_>, String> {
        Ok(Request(&mut self.body))
    }

    pub(crate) fn call(&self) -> calls::Call {
        let mut headers = http::HeaderMap::new();
        headers.insert(calls::HEADER, http::HeaderValue::from(self.id));
        let message = CommandMessage::<AppHandle> {
            app: &self.app,
            headers,
            runtime: std::marker::PhantomData,
        };
        calls::Call::from_command(CommandItem { message })
            .expect("host supplied a numbered request")
    }

    pub(crate) fn channel<T: Serialize>(&self) -> Channel<T> {
        let (id, sink) = (self.id, self.app.output());
        Channel(Arc::new(move |event| {
            let frame = Frame::Event {
                id,
                event: Payload::Json(json(event)?),
            };
            sink.send(frame)
                .map_err(|_| "The window is closed".to_owned())
        }))
    }
}
