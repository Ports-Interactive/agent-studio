//! Per-code-block state lives with the visible element. Sender handles are
//! looked up on activation, never captured by a cell from a previous session.
use super::{Console, Request, Shell, fence, icons};
use crate::{
    appearance::*,
    controls::{ButtonKind, command},
};
use gpui_kit::{
    base::{ScrollableMask, Scrollbar, text::CodeBlock},
    component::tooltip::Tooltip,
    prelude::FluentBuilder as _,
    *,
};
use std::time::Duration;
#[cfg(not(target_family = "wasm"))]
use std::time::Instant;
#[cfg(target_family = "wasm")]
use web_time::Instant;

const FADE: f32 = 0.12;

#[cfg(windows)]
fn clipboard_sequence() -> u32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    // SAFETY: this Win32 query has no arguments or ownership requirements.
    unsafe { GetClipboardSequenceNumber() }
}

#[derive(Clone, Default, PartialEq, Eq)]
enum Feedback {
    #[default]
    Rest,
    Busy,
    Done(SharedString),
    Failed,
}

#[derive(Default)]
struct Status {
    ticket: u64,
    state: Feedback,
}
impl Status {
    fn begin(&mut self) -> Option<u64> {
        if self.state == Feedback::Busy {
            return None;
        }
        self.ticket += 1;
        self.state = Feedback::Busy;
        Some(self.ticket)
    }
    fn finish(&mut self, ticket: u64, feedback: Feedback) -> bool {
        if self.ticket != ticket {
            return false;
        }
        self.state = feedback;
        true
    }
    fn invalidate(&mut self) {
        self.ticket += 1;
        self.state = Feedback::Rest;
    }
}

#[derive(Default)]
struct Hover {
    active: bool,
    change: Option<(Instant, f32)>,
}
impl Hover {
    fn value(&self, now: Instant) -> f32 {
        let target = if self.active { 1. } else { 0. };
        let Some((start, from)) = self.change else {
            return target;
        };
        let t = (now.duration_since(start).as_secs_f32() / FADE).min(1.);
        from + (target - from) * (1. - (1. - t).powi(3))
    }
    fn set(&mut self, visible: bool) {
        if self.active != visible {
            let now = Instant::now();
            self.change = Some((now, self.value(now)));
            self.active = visible;
        }
    }
}

struct Block {
    scroll: ScrollHandle,
    focus: FocusHandle,
    text: SharedString,
    copy: Status,
    run: Status,
    error: Option<String>,
    hover: Hover,
}
impl Block {
    fn new(text: SharedString, cx: &App) -> Self {
        Self {
            scroll: ScrollHandle::default(),
            focus: cx.focus_handle(),
            text,
            copy: Status::default(),
            run: Status::default(),
            error: None,
            hover: Hover::default(),
        }
    }
    fn sync(&mut self, text: SharedString) {
        if self.text != text {
            self.text = text;
            self.copy.invalidate();
            self.run.invalidate();
            self.error = None;
        }
    }
    fn opacity(&self, w: &mut Window, cx: &App, touch: bool) -> f32 {
        if touch
            || self.run.state != Feedback::Rest
            || self.copy.state != Feedback::Rest
            || self.focus.contains_focused(w, cx)
        {
            return 1.;
        }
        if cx.reduce_motion() {
            return if self.hover.active { 1. } else { 0. };
        }
        let now = Instant::now();
        if self
            .hover
            .change
            .is_some_and(|(at, _)| now.duration_since(at).as_secs_f32() < FADE)
        {
            w.request_animation_frame();
        }
        self.hover.value(now)
    }
    fn settle(
        &mut self,
        run: bool,
        ticket: u64,
        result: Feedback,
        duration: u64,
        cx: &mut Context<Self>,
    ) {
        let status = if run { &mut self.run } else { &mut self.copy };
        if !status.finish(ticket, result) {
            return;
        }
        cx.notify();
        if duration == 0 {
            return;
        }
        let timer = cx
            .background_executor()
            .timer(Duration::from_millis(duration));
        cx.spawn(async move |weak, cx| {
            timer.await;
            let _ = weak.update(cx, |state, cx| {
                let status = if run { &mut state.run } else { &mut state.copy };
                if status.finish(ticket, Feedback::Rest) {
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(ticket) = self.copy.begin() else {
            return;
        };
        #[cfg(not(target_family = "wasm"))]
        {
            if self.text.contains('\0') {
                self.settle(false, ticket, Feedback::Failed, 2500, cx);
                return;
            }
            // GPUI's Windows clipboard API has no return value. Notice a
            // busy clipboard without reading anything from it.
            #[cfg(windows)]
            let before = clipboard_sequence();
            cx.write_to_clipboard(ClipboardItem::new_string(self.text.to_string()));
            #[cfg(windows)]
            if clipboard_sequence() == before {
                self.settle(false, ticket, Feedback::Failed, 2500, cx);
                return;
            }
            self.settle(false, ticket, Feedback::Done("Copied".into()), 1500, cx);
        }
        #[cfg(target_family = "wasm")]
        {
            use wasm_bindgen::prelude::*;
            #[wasm_bindgen]
            extern "C" {
                #[wasm_bindgen(catch,js_namespace=studioHost,js_name=copy_theme)]
                fn write_text(text: &str) -> Result<js_sys::Promise, JsValue>;
            }
            // Start synchronously while the gesture still authorizes clipboard access.
            // Observe immediate rejection before handing off to the executor.
            let operation = write_text(&self.text).map(wasm_bindgen_futures::JsFuture::from);
            cx.spawn(async move |weak, cx| {
                let copied = match operation {
                    Ok(promise) => promise.await.is_ok(),
                    Err(_) => false,
                };
                let _ = weak.update(cx, |state, cx| {
                    if copied {
                        state.settle(false, ticket, Feedback::Done("Copied".into()), 1500, cx)
                    } else {
                        state.settle(false, ticket, Feedback::Failed, 2500, cx)
                    }
                });
            })
            .detach();
        }
    }
    fn run(&mut self, console: &Console, shell: Shell, cx: &mut Context<Self>) {
        let Some(target) = console.target(shell) else {
            return;
        };
        let Some(requests) = icons::requests(cx) else {
            return;
        };
        let Some(ticket) = self.run.begin() else {
            return;
        };
        self.error = None;
        cx.notify();
        let (reply, response) = async_channel::bounded(1);
        let job = Request::Run {
            chat_id: target.chat_id.clone(),
            environment_id: target.environment_id.clone(),
            connection_id: target.connection_id.clone(),
            location: target.location.clone().map(Box::new),
            shell,
            code: self.text.to_string(),
            reply,
        };
        cx.spawn(async move |weak, cx| {
            let result = if requests.send(job).await.is_ok() {
                response.recv().await.ok()
            } else {
                None
            };
            let _ = weak.update(cx, |state, cx| {
                if state.run.ticket != ticket {
                    return;
                }
                match result {
                    Some(Ok(name)) => state.settle(
                        true,
                        ticket,
                        Feedback::Done(format!("Opened in {name}").into()),
                        2500,
                        cx,
                    ),
                    error => {
                        state.error = Some(
                            error
                                .and_then(Result::err)
                                .unwrap_or_else(|| "Could not open a console.".to_owned()),
                        );
                        state.settle(true, ticket, Feedback::Rest, 0, cx);
                    }
                }
            });
        })
        .detach();
    }
}

fn button(
    action: Option<Shell>,
    status: &Status,
    touch: bool,
    motion: bool,
    description: Option<&'static str>,
) -> Stateful<Div> {
    let p = palette();
    let (id, caption, glyph, tip) = match action {
        Some(shell) => ("run", "Run", "terminal", shell.title()),
        None => ("copy", "Copy", "copy", "Copy this code"),
    };
    let (name, glyph, color): (SharedString, _, _) = match &status.state {
        Feedback::Rest => (caption.into(), glyph, p.muted),
        Feedback::Busy => (
            if action.is_some() {
                "Opening…"
            } else {
                "Copying…"
            }
            .into(),
            "loader-circle",
            p.txt,
        ),
        Feedback::Done(note) => (note.clone(), "check", p.green),
        Feedback::Failed => ("Not copied".into(), glyph, token("danger")),
    };
    let tip = description.unwrap_or(tip);
    let spoken = description.map_or_else(|| name.clone(), SharedString::from);
    command(id, spoken, ButtonKind::Quiet)
        .min_h(control_px(if touch { 30. } else { 24. }))
        .rounded(radius(6.))
        .gap(zoom_px(5.))
        .px(zoom_px(if touch { 10. } else { 8. }))
        .text_size(ui_px(11.))
        .line_height(ui_px(16.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(color))
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
        .child(if glyph == "loader-circle" {
            spinning(motion, color)
        } else {
            icon(glyph, 13., color)
        })
        .child(name)
}

/// An explicit clipboard action on inert content such as command transcripts.
/// It shares code-block selection feedback but can never offer Run.
pub fn copy_button(
    id: SharedString,
    label: &'static str,
    text: SharedString,
    w: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let state = w.use_keyed_state(id.clone(), cx, |_, cx| Block::new(text.clone(), cx));
    if state.read(cx).text != text {
        state.update(cx, |s, _| s.sync(text));
    }
    let touch = touch_controls() || w.viewport_size().width <= zoom_px(650.);
    let control = button(
        None,
        &state.read(cx).copy,
        touch,
        !cx.reduce_motion(),
        Some(label),
    )
    .on_click(move |_, _, cx| {
        cx.stop_propagation();
        state.update(cx, |s, cx| s.copy(cx));
    });
    div().id(id).flex_none().child(control)
}

pub(super) fn surface(
    id: &SharedString,
    source: &str,
    console: &Console,
    block: &CodeBlock,
    content: Div,
    w: &mut Window,
    cx: &mut App,
) -> Div {
    let at = block.span.map_or(0, |s| s.start);
    let code = block.code();
    let state = w.use_keyed_state((id.clone(), at), cx, |_, cx| Block::new(code.clone(), cx));
    if state.read(cx).text != code {
        state.update(cx, |s, _| s.sync(code));
    }
    painted(
        state,
        console,
        fence::actions(block, source),
        "Code",
        content,
        w,
        cx,
    )
}

pub fn structured(id: String, text: String) -> Div {
    div().w_full().min_w_0().child(Json {
        key: id.into(),
        text: text.into(),
    })
}

/// Use the code viewport directly. Even a partial response containing a
/// complete Markdown example must never be parsed as a page or command.
#[derive(IntoElement)]
struct Json {
    key: SharedString,
    text: SharedString,
}

#[derive(Default)]
struct Highlights {
    source: SharedString,
    colors: super::syntax::Colors,
    spans: Vec<(std::ops::Range<usize>, HighlightStyle)>,
}
impl RenderOnce for Json {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = self.key;
        let text = self.text;
        let state = w.use_keyed_state((key.clone(), 0usize), cx, |_, cx| {
            Block::new(text.clone(), cx)
        });
        if state.read(cx).text != text {
            state.update(cx, |s, _| s.sync(text.clone()));
        }
        let cache = w.use_keyed_state((key.clone(), 1usize), cx, |_, _| Highlights::default());
        let colors = super::syntax::colors();
        if cache.read(cx).source != text || cache.read(cx).colors != colors {
            cache.update(cx, |value, _| {
                *value = Highlights {
                    source: text.clone(),
                    colors,
                    spans: super::highlight(&text, "json"),
                }
            });
        }
        let content = div()
            .font_family(code_font())
            .font_features(code_features())
            .text_size(code_px(13.))
            .line_height(code_px(20.))
            .text_color(rgb(token("code-text")))
            .child(
                gpui_kit::base::SelectableText::new("literal", text)
                    .highlights(cache.read(cx).spans.iter().cloned())
                    .selection_color(rgba(token_rgba("selection")).into()),
            );
        let area = painted(
            state,
            &Console::default(),
            fence::Actions {
                copy: true,
                run: None,
            },
            "Structured output",
            content,
            w,
            cx,
        );
        div().id(key).w_full().min_w_0().child(area)
    }
}
fn painted(
    state: Entity<Block>,
    console: &Console,
    allowed: fence::Actions,
    label_text: &'static str,
    content: Div,
    w: &mut Window,
    cx: &mut App,
) -> Div {
    let data = state.read(cx);
    let touch = touch_controls() || w.viewport_size().width <= zoom_px(650.);
    let top = if touch && allowed.copy {
        control_px(30.) + zoom_px(10.)
    } else {
        zoom_px(14.)
    };
    let area = row()
        .id("body")
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .track_scroll(&data.scroll)
        .child(
            content
                .flex_none()
                .w_auto()
                .min_w_full()
                .border_0()
                .rounded_none()
                .whitespace_nowrap()
                .px(zoom_px(16.))
                .pt(top)
                .pb(zoom_px(14.)),
        );
    let surface_state = state.clone();
    let mut body = div()
        .id("code-surface")
        .role(Role::Group)
        .aria_label(label_text)
        .w_full()
        .min_w_0()
        .relative()
        .overflow_hidden()
        .bg(rgb(token("code-bg")))
        .border_1()
        .border_color(rgba(token_rgba("border")))
        .rounded(radius(10.))
        .child(area)
        .children(crate::controls::pan::horizontal(&data.scroll))
        .child(ScrollableMask::new(Axis::Horizontal, &data.scroll))
        .child(Scrollbar::horizontal(&data.scroll))
        .on_hover(move |hover, _, cx| {
            surface_state.update(cx, |s, cx| {
                s.hover.set(*hover);
                cx.notify();
            })
        });
    if allowed.copy {
        let opacity = data.opacity(w, cx, touch);
        let mut controls = row()
            .id("actions")
            .track_focus(&data.focus)
            .absolute()
            .top_0()
            .right_0()
            .max_w_full()
            .rounded_bl(radius(8.))
            .rounded_tr(radius(9.))
            .p(zoom_px(if touch { 4. } else { 6. }))
            .gap(zoom_px(2.))
            .bg(rgb(token("code-bg")))
            .opacity(opacity);
        if let Some(shell) = allowed.run
            && console.target(shell).is_some()
            && icons::requests(cx).is_some()
        {
            let run = state.clone();
            let target = console.clone();
            controls = controls.child(
                button(Some(shell), &data.run, touch, !cx.reduce_motion(), None)
                    .relative()
                    .children(icons::control(cx, "run-code"))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        run.update(cx, |s, cx| s.run(&target, shell, cx));
                    }),
            );
        }
        let copy = state.clone();
        controls = controls.child(
            button(None, &data.copy, touch, !cx.reduce_motion(), None)
                .relative()
                .children(icons::control(cx, "copy-code"))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    copy.update(cx, |s, cx| s.copy(cx));
                }),
        );
        body = body.child(controls);
    }
    col()
        .w_full()
        .min_w_0()
        .child(body)
        .when_some(data.error.as_ref(), |d, error| {
            d.child(
                label(error.clone(), 11., token("danger"))
                    .id("code-error")
                    .role(Role::Alert)
                    .aria_label(error.clone())
                    .font_family(interface_font())
                    .mt(zoom_px(6.))
                    .mx(zoom_px(2.)),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{Feedback, Status};
    #[test]
    fn one_send_at_a_time_and_only_the_matching_completion_can_change_its_state() {
        let mut status = Status::default();
        let first = status.begin().unwrap();
        assert!(status.begin().is_none());
        assert!(status.finish(first, Feedback::Done("Opened".into())));
        let second = status.begin().unwrap();
        assert!(!status.finish(first, Feedback::Rest));
        assert!(status.state == Feedback::Busy);
        status.invalidate();
        assert!(!status.finish(second, Feedback::Failed));
        assert!(status.state == Feedback::Rest);
    }
}
