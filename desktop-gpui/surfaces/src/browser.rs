//! The browser overlay is an opaque-origin, script-only sandbox. Its viewer
//! script lives beside the installed PWA, relative to the app's own base path.
use crate::{
    Bounds, Content, Kind, Surfaces,
    core::{Command, Controller, Factory, Feedback, Renderer, Session},
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    CacheQueryOptions, Document, HtmlElement, HtmlIFrameElement, MessageEvent, Response, Url,
    Window,
};

struct Browser {
    window: Window,
    document: Document,
    send: Feedback,
}
struct Mounted {
    window: Window,
    holder: HtmlElement,
    frame: HtmlIFrameElement,
    messages: Closure<dyn FnMut(MessageEvent)>,
    failed: Closure<dyn FnMut()>,
}
impl Drop for Mounted {
    fn drop(&mut self) {
        let _ = self
            .window
            .remove_event_listener_with_callback("message", self.messages.as_ref().unchecked_ref());
        let _ = self
            .frame
            .remove_event_listener_with_callback("error", self.failed.as_ref().unchecked_ref());
        self.holder.remove();
    }
}
struct View(Option<Mounted>);

const FAILED: &str = "Could not create the browser viewer.";

/// WebKit can reject even a controlled window's fetch in airplane mode.
/// Restrict the fallback to the GPUI shell under this exact install scope.
/// Read-only CacheStorage.match avoids reopening a superseded cache.
async fn cached(window: &Window, path: &'static str) -> Result<Response, JsValue> {
    let root = Url::new_with_base("./", &window.location().href()?)?.href();
    let prefix = format!("studio-gpui-{root}-");
    let caches = window.caches()?;
    let keys = JsFuture::from(caches.keys())
        .await?
        .dyn_into::<js_sys::Array>()?;
    for key in keys.iter().filter_map(|name| name.as_string()) {
        if key
            .strip_prefix(&prefix)
            .is_none_or(|version| version.is_empty() || version.contains('/'))
        {
            continue;
        }
        let options = CacheQueryOptions::new();
        options.set_cache_name(&key);
        let found = JsFuture::from(caches.match_with_str_and_options(path, &options)).await?;
        if let Ok(data) = found.dyn_into::<Response>() {
            return Ok(data);
        }
    }
    Err(JsValue::NULL)
}

async fn source(
    window: &Window,
    path: &'static str,
    mime: &'static str,
) -> Result<String, JsValue> {
    let data = if !window.navigator().on_line()
        && let Ok(hit) = cached(window, path).await
    {
        hit
    } else {
        match JsFuture::from(window.fetch_with_str(path)).await {
            Ok(data) => data.dyn_into::<Response>()?,
            Err(_) => cached(window, path).await?,
        }
    };
    let header = data.headers().get("content-type")?.unwrap_or_default();
    let actual = header.split(';').next().unwrap_or_default().trim();
    if data.redirected()
        || !data.ok()
        || !(actual == mime || (mime == "text/javascript" && actual == "application/javascript"))
    {
        return Err(JsValue::NULL);
    }
    JsFuture::from(data.text()?)
        .await?
        .as_string()
        .ok_or(JsValue::NULL)
}

/// The parent's service worker owns only the trusted shell. Opaque iframes
/// cannot use it directly. The template contains static code with its own
/// CSP. All conversation data arrives later, over the checked message path.
async fn program(window: &Window, path: &'static str, model: bool) -> Result<String, JsValue> {
    let html = source(window, path, "text/html").await?;
    if !html.contains("<meta http-equiv=\"Content-Security-Policy\"") {
        return Err(JsValue::NULL);
    }
    if model {
        let script = source(window, "./surface-model.js", "text/javascript").await?;
        if script.split('<').skip(1).any(|start| {
            start
                .get(..7)
                .is_some_and(|tag| tag.eq_ignore_ascii_case("/script"))
        }) {
            return Err(JsValue::NULL);
        }
        let (before, after) = html
            .split_once("<!--studio-model-->")
            .ok_or(JsValue::NULL)?;
        return Ok(format!("{before}<script>{script}</script>{after}"));
    }
    Ok(html)
}

fn mount(browser: &Browser, session: &Session, content: &Content) -> Result<Mounted, JsValue> {
    let holder = browser
        .document
        .create_element("div")?
        .dyn_into::<HtmlElement>()?;
    let frame = browser
        .document
        .create_element("iframe")?
        .dyn_into::<HtmlIFrameElement>()?;
    holder.set_attribute("data-studio-surface", "")?;
    holder
        .style()
        .set_css_text("position:fixed;display:none;z-index:1;overflow:hidden;contain:strict");
    frame
        .style()
        .set_css_text("position:absolute;border:none;margin:0;display:block;color-scheme:normal");
    frame.set_attribute("title", content.label())?;
    frame.set_attribute("sandbox", "allow-scripts")?;
    frame.set_attribute("referrerpolicy", "no-referrer")?;
    frame.set_attribute("allow","camera 'none'; microphone 'none'; geolocation 'none'; clipboard-read 'none'; clipboard-write 'none'; payment 'none'; usb 'none'")?;
    let receive = frame.clone();
    let respond = browser.send.clone();
    let check = session.clone();
    let messages = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let (Some(source), Some(own)) = (event.source(), receive.content_window()) else {
            return;
        };
        if !js_sys::Object::is(source.as_ref(), own.as_ref()) || event.origin() != "null" {
            return;
        }
        if let Some(text) = event.data().as_string() {
            let _ = respond.send(Command::Input(check.clone(), text));
        }
    });
    let notify = browser.send.clone();
    let current = session.clone();
    let failed = Closure::<dyn FnMut()>::new(move || {
        let _ = notify.send(Command::Failed(current.clone(), FAILED.into()));
    });
    // Set up teardown before registering callbacks so a failed setup leaks no listener.
    let mounted = Mounted {
        window: browser.window.clone(),
        holder,
        frame,
        messages,
        failed,
    };
    mounted
        .window
        .add_event_listener_with_callback("message", mounted.messages.as_ref().unchecked_ref())?;
    mounted
        .frame
        .add_event_listener_with_callback("error", mounted.failed.as_ref().unchecked_ref())?;
    mounted.frame.set_name(&session.token);
    mounted.holder.append_child(&mounted.frame)?;
    browser
        .document
        .body()
        .ok_or(JsValue::NULL)?
        .append_child(&mounted.holder)?;
    let (path, model) = match content {
        Content::Artifact { .. } => ("./surface-page.html", false),
        Content::Visual { .. } | Content::Screen { .. } => ("./surface-preview.html", false),
        Content::Files { group, .. } => (
            "./surface-viewer.html",
            group.files.iter().any(|file| file.kind() == Kind::Model),
        ),
        Content::Published { .. } => unreachable!(),
    };
    let (target, window, notify, current) = (
        mounted.frame.clone(),
        browser.window.clone(),
        browser.send.clone(),
        session.clone(),
    );
    wasm_bindgen_futures::spawn_local(async move {
        let document = program(&window, path, model).await;
        if !target.is_connected() {
            return;
        }
        match document {
            Ok(text) => target.set_srcdoc(&text),
            Err(_) => {
                let _ = notify.send(Command::Failed(current, FAILED.into()));
            }
        }
    });
    Ok(mounted)
}
impl Factory for Browser {
    type View = View;
    fn create(&mut self, session: &Session, content: &Content) -> Result<View, String> {
        if let Content::Published { url, .. } = content {
            self.send
                .send(Command::External(session.clone(), url.clone()))?;
            return Ok(View(None));
        }
        mount(self, session, content)
            .map(|view| View(Some(view)))
            .map_err(|_| FAILED.into())
    }
}

impl Renderer for View {
    fn place(&mut self, bounds: Option<Bounds>) -> Result<(), String> {
        let Some(mounted) = &self.0 else {
            return Ok(());
        };
        let holder = mounted.holder.style();
        let Some((full, clip)) = bounds.and_then(|b| Some((b.content, b.visible()?))) else {
            return holder
                .set_property("display", "none")
                .map_err(|_| FAILED.into());
        };
        for (style, x, y, w, h) in [
            (&holder, clip.x, clip.y, clip.width, clip.height),
            (
                &mounted.frame.style(),
                full.x - clip.x,
                full.y - clip.y,
                full.width,
                full.height,
            ),
        ] {
            for (name, value) in [("left", x), ("top", y), ("width", w), ("height", h)] {
                style
                    .set_property(name, &format!("{value}px"))
                    .map_err(|_| FAILED)?;
            }
        }
        // A retained frame may move from a modal to a flat-edged dock.
        // Round the clipping holder, never the page's document element.
        let radius = bounds.map_or(0, Bounds::bottom_radius);
        holder
            .set_property("border-radius", &format!("0 0 {radius}px {radius}px"))
            .map_err(|_| FAILED)?;
        holder
            .set_property("display", "block")
            .map_err(|_| FAILED.into())
    }
    fn send(&self, message: String) -> Result<(), String> {
        if let Some(mounted) = &self.0 {
            mounted
                .frame
                .content_window()
                .ok_or(FAILED)?
                .post_message(&JsValue::from_str(&message), "*")
                .map_err(|_| FAILED)?;
        }
        Ok(())
    }
}

pub(super) fn start() -> Result<Surfaces, String> {
    let window = web_sys::window().ok_or(FAILED)?;
    let document = window.document().ok_or(FAILED)?;
    let (tx, rx) = async_channel::unbounded();
    let (emit, events) = async_channel::unbounded();
    let submit = Feedback::channel(tx);
    let browser = Browser {
        window,
        document,
        send: submit.clone(),
    };
    wasm_bindgen_futures::spawn_local(async move {
        let mut controller = Controller::new(browser, emit);
        while let Ok(cmd) = rx.recv().await {
            if !controller.handle(cmd) {
                break;
            }
        }
    });
    Ok(Surfaces { submit, events })
}
