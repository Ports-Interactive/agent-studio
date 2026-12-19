//! Workspace data actions. Transcript input never enters Store, sync, media,
//! draft persistence, the provider transport or normal chat renderers.
use super::*;
use crate::{
    controls::{ButtonKind, button_height, command},
    portability::{self, Closed, Export, Prepared, Session, Transcript},
};

#[derive(Default)]
pub(super) struct WorkspaceData {
    reader: Option<Entity<Transcript>>,
    exporting: bool,
    opening: bool,
    status: Option<Result<(String, usize), String>>,
}

impl WorkspaceData {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn busy(&self) -> bool {
        self.exporting || self.opening
    }

    pub(super) fn report(&self, cx: &App) -> Value {
        json!({"exporting":self.exporting,"opening":self.opening,
            "done":matches!(self.status,Some(Ok(_))),"failed":matches!(self.status,Some(Err(_))),
            "missing":self.status.as_ref().and_then(|v|v.as_ref().ok()).map(|(_,n)|*n),
            "transcript":self.reader.as_ref().map(|v|v.read(cx).report(cx))})
    }
}

impl Studio {
    pub(super) fn workspace_data(&self, width: f32, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let state = &ws.portability;
        let p = palette();
        let busy = state.exporting || state.opening;
        let button = |id: &'static str,
                      name: &'static str,
                      glyph: &'static str,
                      action: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let base = command(id, name, ButtonKind::Secondary)
                .min_h(button_height())
                .max_w_full()
                .px(zoom_px(12.))
                .gap(zoom_px(6.))
                .child(icon(glyph, 15., p.sub))
                .child(name)
                .relative()
                .children(ws.inspect.as_ref().map(|probe| probe.bounds(id.into())));
            if busy {
                base.tab_stop(false)
                    .cursor_default()
                    .opacity(0.45)
                    .aria_disabled(true)
            } else {
                base.on_click(cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    action(s, w, cx);
                }))
            }
        };
        let actions = row().w_full().flex_wrap().gap(zoom_px(8.)).child(button(
            "export-workspace",
            if state.exporting {
                "Exporting…"
            } else {
                "Export workspace"
            },
            "download",
            Self::export_workspace,
        ));
        #[cfg(not(target_family = "wasm"))]
        let actions = actions.child(button(
            "import-chats",
            "Import chats",
            "import",
            Self::open_import,
        ));
        let actions = actions.child(button(
            "open-transcript",
            if state.opening {
                "Opening…"
            } else {
                "Open transcript"
            },
            "file-text",
            Self::open_transcript,
        ));
        let mut card = self
            .setting("shield-check", "Workspace data", width)
            .child(actions);
        if let Some(status) = &state.status {
            let (text, color) = match status {
                Ok((notice, 0)) => (notice.clone(), p.sub),
                Ok((notice, 1)) => (
                    format!("{notice} 1 image was not available and keeps its reference."),
                    p.orange,
                ),
                Ok((notice, n)) => (
                    format!("{notice} {n} images were not available and keep their references."),
                    p.orange,
                ),
                Err(error) => (error.clone(), p.alert),
            };
            card = card.child(
                div()
                    .min_w_0()
                    .w_full()
                    .text_size(ui_px(13.))
                    .line_height(ui_px(19.))
                    .text_color(rgb(color))
                    .child(
                        gpui_kit::base::SelectableText::new("workspace-export-status", text)
                            .selection_color(rgba(token_rgba("selection")).into()),
                    ),
            );
        }
        card
    }

    pub(crate) fn transcript_layer(&self) -> Option<Entity<Transcript>> {
        self.ws().portability.reader.clone()
    }

    fn allow_data(&self) -> bool {
        let ws = self.ws();
        ws.ready
            && !ws.sync.closing
            && !ws.portability.exporting
            && !ws.portability.opening
            && ws.portability.reader.is_none()
    }
    fn same_data(&self, instance: &str) -> bool {
        self.workspace
            .as_ref()
            .is_some_and(|w| w.instance == instance && w.ready && !w.sync.closing)
    }

    pub(crate) fn export_workspace(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.allow_data() {
            return;
        }
        let ws = self.ws_mut();
        let session = match Session::capture(ws.link.bridge.as_ref(), ws.link.binding.as_ref()) {
            Ok(value) => value,
            Err(error) => {
                ws.portability.status = Some(Err(error));
                cx.notify();
                return;
            }
        };
        let Some(service) = ws.flows.as_ref().map(|v| v.service.export()) else {
            ws.portability.status = Some(Err("Workflows unavailable. Try again.".into()));
            cx.notify();
            return;
        };
        ws.portability.exporting = true;
        ws.portability.status = None;
        let instance = ws.instance.clone();
        cx.notify();
        self.after_save(
            w,
            cx,
            Box::new(move |s, result, _, cx| {
                if !s.same_data(&instance) {
                    return;
                }
                if let Err(error) = result {
                    s.export_done(Err(error), cx);
                    return;
                }
                let ws = s.ws();
                #[cfg(not(target_family = "wasm"))]
                let Some(client) = ws.native.as_ref().map(|host| host.client.clone()) else {
                    s.export_done(Err("Workspace unavailable.".into()), cx);
                    return;
                };
                let snapshot = ws.store.seed();
                cx.spawn(async move |weak, app| {
                    let result = async {
                        let workflows = service.await?;
                        if !weak
                            .read_with(app, |s, _| s.same_data(&instance))
                            .unwrap_or(false)
                        {
                            return Err("The workspace changed during export.".into());
                        }
                        let request = Export {
                            snapshot,
                            session,
                            workflows,
                            #[cfg(not(target_family = "wasm"))]
                            client,
                        };
                        #[cfg(not(target_family = "wasm"))]
                        {
                            app.background_executor()
                                .spawn(async move { request.save() })
                                .await
                        }
                        #[cfg(target_family = "wasm")]
                        {
                            request.save().await
                        }
                    }
                    .await;
                    let _ = weak.update(app, |s, cx| {
                        if s.same_data(&instance) {
                            s.export_done(result, cx);
                        }
                    });
                })
                .detach();
            }),
        );
    }

    fn export_done(&mut self, result: Result<(String, usize), String>, cx: &mut Context<Self>) {
        self.ws_mut().portability.exporting = false;
        self.ws_mut().portability.status = Some(result);
        cx.notify();
    }

    pub(crate) fn open_transcript(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.allow_data() {
            return;
        }
        let ws = self.ws_mut();
        let instance = ws.instance.clone();
        ws.portability.opening = true;
        ws.portability.status = None;
        #[cfg(not(target_family = "wasm"))]
        let fixture = ws.inspect.is_some()
            && native::installed_verification().is_none()
            && std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_some()
            && std::env::var_os("STUDIO_GPUI_TRANSCRIPT_FIXTURE").is_some_and(|v| v == "1");
        #[cfg(not(target_family = "wasm"))]
        let picker = (!fixture).then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Open Agent Studio JSON".into()),
            })
        });
        #[cfg(target_family = "wasm")]
        let picker = crate::browser::open_transcript();
        cx.notify();
        cx.spawn_in(w, async move |weak, app| {
            #[cfg(not(target_family = "wasm"))]
            let result = async {
                let path = if let Some(picker) = picker {
                    match picker.await {
                        Ok(Ok(Some(mut paths))) => match paths.pop() {
                            Some(path) => Some(path),
                            None => return Ok(None),
                        },
                        Ok(Ok(None)) => return Ok(None),
                        _ => return Err("Could not open file picker.".to_string()),
                    }
                } else {
                    None
                };
                app.background_executor()
                    .spawn(async move {
                        let path = match path {
                            Some(path) => path,
                            None => fixture_path()?,
                        };
                        let file =
                            std::fs::File::open(path).map_err(|_| "Could not open transcript.")?;
                        portability::read(std::io::BufReader::new(file)).map(Some)
                    })
                    .await
            }
            .await;
            #[cfg(target_family = "wasm")]
            let result = match picker.await {
                Ok(text) => text
                    .as_string()
                    .map(|value| portability::read(value.as_bytes()))
                    .transpose(),
                Err(_) => Err("Could not read transcript.".into()),
            };
            let _ = weak.update_in(app, |s, w, cx| {
                if s.same_data(&instance) {
                    s.transcript_ready(result, w, cx);
                }
            });
        })
        .detach();
    }

    fn transcript_ready(
        &mut self,
        result: Result<Option<Prepared>, String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ws_mut().portability.opening = false;
        match result {
            Ok(None) => {}
            Err(error) => {
                if self.ws().page != Page::Settings {
                    self.warn(error.clone(), cx);
                }
                self.ws_mut().portability.status = Some(Err(error));
            }
            Ok(Some(data)) => {
                let probe = self.ws().inspect.clone();
                let calendar = dates::Calendar::default();
                let now = millis();
                let view = cx.new(|cx| {
                    let transcript = Transcript::new(
                        data,
                        move |ms| calendar.session_title(ms, now, true),
                        w,
                        cx,
                    );
                    if let Some(probe) = probe {
                        transcript.with_probe(move |id| probe.bounds(id.into()).into_any_element())
                    } else {
                        transcript
                    }
                });
                cx.subscribe(&view, |s, source, _: &Closed, cx| {
                    if s.ws().portability.reader.as_ref() == Some(&source) {
                        s.ws_mut().portability.reader = None;
                        cx.notify();
                    }
                })
                .detach();
                if self.ws().inspect.is_some() {
                    cx.observe(&view, |_, _, cx| cx.notify()).detach();
                }
                self.ws_mut().portability.reader = Some(view);
            }
        }
        cx.notify();
    }
}

/// Only a named file inside the marked test profile may replace the OS
/// picker during a native UI journey. The command line supplies no path.
#[cfg(not(target_family = "wasm"))]
fn fixture_path() -> Result<std::path::PathBuf, String> {
    const ERROR: &str = "Transcript fixture unavailable.";
    let profile = crate::profile_dir().ok_or(ERROR)?;
    let root = profile.canonicalize().map_err(|_| ERROR)?;
    let path = profile.join("tmp").join("transcript.json");
    if !profile.join(".studio-qa").is_file()
        || !path.is_file()
        || path.canonicalize().map_err(|_| ERROR)? != root.join("tmp").join("transcript.json")
    {
        return Err(ERROR.into());
    }
    Ok(path)
}
