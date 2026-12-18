//! The window owns presentation and each out-of-process browser owns its
//! sandbox. Authenticate reads against the original record even after a switch.
use super::*;
use std::rc::Rc;
use studio_surfaces::{Event, Key, Operation, Request, Surfaces};

#[derive(Default)]
pub(super) struct Viewers {
    engine: Option<Rc<Surfaces>>,
    #[cfg(not(target_family = "wasm"))]
    renders: HashMap<Key, async_channel::Sender<Reply>>,
    routes: HashMap<Key, String>,
}

impl Studio {
    pub(super) fn start_viewers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ws().content.engine.is_some() {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if native::installed_verification().is_some() {
            return;
        }
        #[cfg(windows)]
        let engine = self
            .ws()
            .native
            .as_ref()
            .and_then(|n| n.window.hwnd)
            .zip(crate::profile_dir())
            .ok_or_else(|| "Window unavailable.".to_owned())
            .and_then(|(handle, root)| Surfaces::windows(handle, root));
        #[cfg(target_family = "wasm")]
        let engine = Surfaces::browser();
        #[cfg(not(any(windows, target_family = "wasm")))]
        let engine: Result<Surfaces, String> = Err("No web renderer on this platform.".to_owned());
        let engine = match engine {
            Ok(engine) => Rc::new(engine),
            Err(error) => return self.warn(error, cx),
        };
        #[cfg(windows)]
        engine.set_local_environment(Some(self.ws().environment.clone()));
        let events = engine.events();
        let owner = Rc::downgrade(&engine);
        self.ws_mut().content.engine = Some(engine);
        cx.spawn_in(w, async move |weak, app| {
            while let Ok(event) = events.recv().await {
                if weak
                    .update_in(app, |s, w, cx| {
                        let Some(engine) = owner.upgrade().filter(|engine| {
                            s.ws()
                                .content
                                .engine
                                .as_ref()
                                .is_some_and(|live| Rc::ptr_eq(live, engine))
                        }) else {
                            return false;
                        };
                        s.viewer_event(engine, event, w, cx);
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    return;
                }
            }
        })
        .detach();
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn render_views(&mut self, args: Value, respond: async_channel::Sender<Reply>) {
        #[cfg(windows)]
        if let Some(engine) = &self.ws().content.engine {
            let key = Key::new("model-views", new_id());
            match engine.model_views(key.clone(), self.ws().environment.clone(), args) {
                Ok(()) => {
                    self.ws_mut().content.renders.insert(key, respond);
                }
                Err(e) => {
                    let _ = respond.try_send(Err(e));
                }
            }
            return;
        }
        let _ = respond.try_send(Err("The model renderer is unavailable.".into()));
    }
    fn viewer_event(
        &mut self,
        engine: Rc<Surfaces>,
        event: Event,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::Views { key, result } => {
                #[cfg(not(target_family = "wasm"))]
                if let Some(owner) = self.ws_mut().content.renders.remove(&key) {
                    let _ = owner.try_send(result);
                }
                #[cfg(target_family = "wasm")]
                let _ = (key, result);
            }
            Event::Request(request) => self.viewer_read(engine, request, w, cx),
            Event::Failure { message, .. } => self.warn(message, cx),
            Event::Action { id, .. } => {
                engine.complete(id, Err("The viewer is closed.".to_owned()))
            }
            _ => {}
        }
    }
    fn viewer_read(
        &mut self,
        engine: Rc<Surfaces>,
        request: Request,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = request.id;
        let method = request.command();
        let mut args;
        if request.operation == Operation::Screen {
            let env = request.environment.clone();
            args = request.into_args();
            args["environmentId"] = json!(env);
        } else {
            let environment = request.environment.clone();
            let link = self.ws().content.routes.get(&request.key);
            #[cfg(not(target_family = "wasm"))]
            let render = self.ws().content.renders.contains_key(&request.key)
                && environment == self.ws().environment;
            #[cfg(target_family = "wasm")]
            let render = false;
            let conn = link
                .and_then(|id| self.ws().store.meta.fleet.connection(id))
                .filter(|c| c.environment_id == environment);
            if !render && conn.is_none() {
                engine.complete(id, Err("The original connection is unavailable.".into()));
                return;
            }
            args = request.into_args();
            if let Some(c) = conn
                && !self.ws().local(&c.id)
            {
                args["connectionId"] = json!(c.id);
            }
        }
        let owner = Rc::downgrade(&engine);
        self.request(method, args, w, cx, move |_, result, _, _| {
            if let Some(owner) = owner.upgrade() {
                owner.complete(id, result)
            }
        });
    }
}
