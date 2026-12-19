//! Same-origin Viewer. Browser session keys stay in HttpOnly cookies. The epoch in localStorage
//! identifies one sign-in, allowing stale tabs to stop even before the next relay response.
use super::{Binding, Body, Error, Relay, Response, Result, Revision, origin_of, verify_id};
use js_sys::{Reflect, Uint8Array};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, Headers, ReadableStreamDefaultReader, Request, RequestCache,
    RequestCredentials, RequestInit, RequestMode, RequestRedirect, Storage, Window,
};

const EPOCH: &str = "studio-gpui.session";
const DEVICE: &str = "studio-gpui.device";
pub(crate) const SIGNED_OUT: &str = "signed-out";
const SIGNING_OUT: &str = "signing-out.";

pub(super) struct Logout(String);
impl Logout {
    pub(super) fn current(&self) -> Result<bool> {
        Ok(epoch()?.as_deref() == Some(&self.0))
    }
}

fn window() -> Result<Window> {
    web_sys::window().ok_or(Error::Storage)
}

fn storage() -> Result<Storage> {
    window()?
        .local_storage()
        .ok()
        .flatten()
        .ok_or(Error::Storage)
}

pub(crate) fn epoch() -> Result<Option<String>> {
    storage()?.get_item(EPOCH).map_err(|_| Error::Storage)
}

fn set_epoch(value: &str) -> Result<()> {
    storage()?
        .set_item(EPOCH, value)
        .map_err(|_| Error::Storage)
}

pub(super) fn origin(value: &str) -> Result<String> {
    let here = origin_of(
        &window()?
            .location()
            .origin()
            .map_err(|_| Error::InvalidOrigin)?,
    )?;
    if !value.is_empty() && origin_of(value)? != here {
        return Err(Error::InvalidOrigin);
    }
    Ok(here)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    workspace_id: String,
    environment_id: String,
}

pub(super) struct Http {
    environment: String,
    workspace: String,
    generation: String,
}

impl Http {
    async fn session(environment: &str, key: Option<&str>) -> Result<Self> {
        verify_id(environment)?;
        let previous = epoch()?;
        if key.is_none()
            && previous
                .as_deref()
                .is_some_and(|s| s == SIGNED_OUT || s.starts_with(SIGNING_OUT))
        {
            return Err(Error::SignedOut);
        }
        let (method, body) = match key {
            Some(key) => (
                "POST",
                Body::json(&json!({"token":key,"environmentId":environment}))?,
            ),
            None => ("GET", Body::Empty),
        };
        let reply = fetch(method, "v1/browser-session", body, environment, None).await?;
        if previous != epoch()? {
            return Err(Error::WorkspaceChanged);
        }
        if reply.status == 401 {
            if key.is_some() {
                return Err(Error::IncorrectKey);
            }
            set_epoch(SIGNED_OUT)?;
            crate::cache::clear().await?;
            return Err(Error::SignedOut);
        }
        let session: Session = reply.checked()?.json()?;
        if session.environment_id != environment {
            return Err(Error::WorkspaceChanged);
        }
        if session.workspace_id != "owner" {
            verify_id(&session.workspace_id)?;
        }
        let generation = match (key, previous) {
            (None, Some(value)) if value.ends_with(&format!(":{}", session.workspace_id)) => value,
            _ => {
                let value = format!("{}:{}", Uuid::new_v4(), session.workspace_id);
                set_epoch(&value)?;
                value
            }
        };
        Ok(Self {
            environment: environment.into(),
            workspace: session.workspace_id,
            generation,
        })
    }

    pub(super) async fn pair(_: &str, environment: &str, key: &str) -> Result<Self> {
        Self::session(environment, Some(key)).await
    }

    pub(super) fn current(&self) -> bool {
        epoch().ok().flatten().as_deref() == Some(&self.generation)
    }

    pub(super) async fn accept(&self, binding: &Binding) -> Result<()> {
        if !self.current() || binding.workspace_id != self.workspace {
            return Err(Error::WorkspaceChanged);
        }
        crate::cache::activate(binding, &self.generation).await?;
        if !self.current() {
            return Err(Error::WorkspaceChanged);
        }
        Ok(())
    }

    pub(super) async fn abandon(&self) -> Result<()> {
        if self.current() {
            set_epoch(SIGNED_OUT)?;
            crate::cache::clear().await?;
        }
        Ok(())
    }

    pub(super) fn begin_logout(&self) -> Result<Option<Logout>> {
        if !self.current() {
            return Ok(None);
        }
        // Lock every tab out immediately, including offline. A unique marker
        // guards cleanup if a different session opens while a login is closing.
        let logout = Logout(format!("{SIGNING_OUT}{}", Uuid::new_v4()));
        set_epoch(&logout.0)?;
        Ok(Some(logout))
    }

    pub(super) async fn disconnect(&self, logout: Logout) -> Result<()> {
        if !logout.current()? {
            return Ok(());
        }
        set_epoch(SIGNED_OUT)?;
        let request = fetch(
            "DELETE",
            "v1/browser-session",
            Body::Empty,
            &self.environment,
            Some(&self.workspace),
        );
        let result = request.await;
        if epoch()?.as_deref() == Some(SIGNED_OUT) {
            crate::cache::clear().await?;
        }
        result?.checked()?;
        Ok(())
    }

    pub(super) async fn identify(&self) -> Result<Revision> {
        if !self.current() {
            return Err(Error::WorkspaceChanged);
        }
        let mut probe = self
            .send(
                "GET",
                "v1/state/revision",
                Body::Empty,
                Some(&self.workspace),
            )
            .await?;
        if probe.status == 404 {
            probe = self
                .send("GET", "v1/state", Body::Empty, Some(&self.workspace))
                .await?;
        }
        probe.checked()?.json()
    }

    pub(super) async fn send(
        &self,
        method: &str,
        path: &str,
        body: Body,
        workspace: Option<&str>,
    ) -> Result<Response> {
        fetch(method, path, body, &self.environment, workspace).await
    }
}

impl Relay {
    pub fn environment_id() -> Result<String> {
        let storage = storage()?;
        if let Some(id) = storage.get_item(DEVICE).map_err(|_| Error::Storage)? {
            verify_id(&id)?;
            return Ok(id);
        }
        let id = Uuid::new_v4().to_string();
        storage.set_item(DEVICE, &id).map_err(|_| Error::Storage)?;
        Ok(id)
    }

    /// A temporary outage is an error with transient() true. Remain at the sign-in gate and
    /// retry it. None means the user needs to pair this browser.
    pub async fn restore(environment: &str) -> Result<Option<Self>> {
        let origin = origin("")?;
        match Http::session(environment, None).await {
            Err(Error::SignedOut | Error::Http(404)) => Ok(None),
            Err(error) => Err(error),
            Ok(client) => Self::establish(client, origin, environment, None)
                .await
                .map(Some),
        }
    }

    pub(crate) fn epoch(&self) -> &str {
        &self.0.client.generation
    }

    /// Keep the listener alive alongside the signed-in GPUI view. Dropping it removes the hook.
    pub fn on_session_end(&self, mut notify: impl FnMut() + 'static) -> Result<SessionListener> {
        let relay = self.clone();
        let listener = Closure::wrap(Box::new(move |_: web_sys::StorageEvent| {
            if relay.0.active.load(std::sync::atomic::Ordering::Acquire) && !relay.is_connected() {
                relay.invalidate();
                notify();
            }
        }) as Box<dyn FnMut(_)>);
        window()?
            .add_event_listener_with_callback("storage", listener.as_ref().unchecked_ref())
            .map_err(|_| Error::Storage)?;
        Ok(SessionListener(listener))
    }
}

pub struct SessionListener(Closure<dyn FnMut(web_sys::StorageEvent)>);
impl Drop for SessionListener {
    fn drop(&mut self) {
        if let Ok(window) = window() {
            let _ = window
                .remove_event_listener_with_callback("storage", self.0.as_ref().unchecked_ref());
        }
    }
}

// WebKit can throw synchronously when the old document is leaving the
// page. web_sys::Window::fetch_with_request assumes a Promise is always
// returned, so handling its rejection alone cannot catch this failure.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = window, js_name = fetch)]
    fn begin_fetch(request: &Request) -> std::result::Result<js_sys::Promise, JsValue>;
}

async fn fetch(
    method: &str,
    path: &str,
    body: Body,
    environment: &str,
    workspace: Option<&str>,
) -> Result<Response> {
    let headers = Headers::new().map_err(|_| Error::Network)?;
    let add = |key, value| headers.set(key, value).map_err(|_| Error::InvalidRequest);
    add("X-Studio-Images", "1")?;
    add("X-Environment-Id", environment)?;
    if let Some(id) = workspace {
        add("X-Workspace-Id", id)?;
    }
    let init = RequestInit::new();
    init.set_method(method);
    init.set_cache(RequestCache::NoStore);
    init.set_credentials(RequestCredentials::SameOrigin);
    init.set_mode(RequestMode::SameOrigin);
    init.set_redirect(RequestRedirect::Error);
    let controller = AbortController::new().map_err(|_| Error::Network)?;
    init.set_signal(Some(&controller.signal()));
    let binary = matches!(body, Body::Bytes(_));
    if let Body::Bytes(bytes) | Body::Json(bytes) = body {
        if path == "v1/notification-view" || (path == "v1/drafts/write" && bytes.len() < 64_000) {
            // keepalive is an optimization within browser quotas. Larger writes still go out.
            let _ = Reflect::set(init.as_ref(), &"keepalive".into(), &JsValue::TRUE);
        }
        add(
            "Content-Type",
            if binary {
                "application/octet-stream"
            } else {
                "application/json"
            },
        )?;
        init.set_body_opt_u8_array(Some(&Uint8Array::from(bytes.as_slice())));
    }
    init.set_headers_headers(&headers);
    let request = Request::new_with_str_and_init(&format!("/{path}"), &init)
        .map_err(|_| Error::InvalidRequest)?;
    let pending = begin_fetch(&request).map_err(|_| Error::Network)?;
    let response: web_sys::Response = JsFuture::from(pending)
        .await
        .map_err(|_| Error::Network)?
        .dyn_into()
        .map_err(|_| Error::InvalidResponse)?;
    let status = response.status();
    let mut bytes = Vec::new();
    if let Some(stream) = response.body() {
        let reader =
            ReadableStreamDefaultReader::new(&stream).map_err(|_| Error::InvalidResponse)?;
        let timer = controller.clone();
        let abort = Closure::wrap(Box::new(move || timer.abort()) as Box<dyn FnMut()>);
        let window = window()?;
        loop {
            let handle = window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    abort.as_ref().unchecked_ref(),
                    30_000,
                )
                .map_err(|_| Error::Network)?;
            let result = JsFuture::from(reader.read()).await;
            window.clear_timeout_with_handle(handle);
            let chunk = result.map_err(|_| {
                if controller.signal().aborted() {
                    Error::Stalled
                } else {
                    Error::Network
                }
            })?;
            if Reflect::get(&chunk, &"done".into())
                .ok()
                .and_then(|v| v.as_bool())
                == Some(true)
            {
                break;
            }
            let value: Uint8Array = Reflect::get(&chunk, &"value".into())
                .ok()
                .and_then(|v| v.dyn_into().ok())
                .ok_or(Error::InvalidResponse)?;
            let start = bytes.len();
            bytes.resize(start + value.length() as usize, 0);
            value.copy_to(&mut bytes[start..]);
        }
    }
    Ok(Response { status, bytes })
}
