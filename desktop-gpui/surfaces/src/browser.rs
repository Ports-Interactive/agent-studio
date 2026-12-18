//! The browser overlay is an opaque-origin, script-only sandbox. Its viewer
//! script lives beside the installed PWA, relative to the app's own base path.
use crate::{
    Bounds, Content, Surfaces,
    core::{Command, Controller, Factory, Feedback, Renderer, Session},
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{Document, HtmlElement, HtmlIFrameElement, MessageEvent, Window};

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
    mounted
        .frame
        .set_src(&format!("./surface-viewer.html#{}", session.token));
    mounted.holder.append_child(&mounted.frame)?;
    browser
        .document
        .body()
        .ok_or(JsValue::NULL)?
        .append_child(&mounted.holder)?;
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
    let submit = Feedback::browser(tx);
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
