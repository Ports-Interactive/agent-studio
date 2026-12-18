//! Width follows a share of available room, matching the desktop panel.
//! This is a device preference, never part of a conversation or definition.
use super::*;
const PREFERENCE: &str = "workflow-chat-share";
pub(super) struct Split {
    pub(super) focus: FocusHandle,
    share: Option<f32>,
    touched: bool,
    drag: Option<Drag>,
}
struct Drag {
    origin: f32,
    start: f32,
    room: f32,
    previous: Option<f32>,
}
fn limit(width: f32, room: f32, scale: f32) -> f32 {
    let min = (360. * scale).min(room);
    let max = (room - 420. * scale).floor().max(min);
    width.round().clamp(min, max)
}
impl Split {
    pub(super) fn new(cx: &mut Context<Studio>) -> Self {
        Self {
            focus: cx.focus_handle(),
            share: None,
            touched: false,
            drag: None,
        }
    }
    pub(super) fn width(&self, room: f32) -> f32 {
        limit(room * self.share.unwrap_or(0.36), room, zoom())
    }
    fn choose(&mut self, width: Option<f32>, room: f32) {
        self.touched = true;
        self.share = width.map(|w| limit(w, room, zoom()) / room);
    }
}
impl Studio {
    pub(super) fn load_split(&self, cx: &mut Context<Self>) {
        let read = device_prefs::Store::device().read(PREFERENCE);
        cx.spawn(async move |weak, app| {
            if let Ok(Some(value)) = read.await
                && let Some(n) = value.as_f64().filter(|n| *n > 0. && *n < 1.)
            {
                let _ = weak.update(app, |s, cx| {
                    if let Some(f) = s.ws_mut().flows.as_mut().filter(|f| !f.split.touched) {
                        f.split.share = Some(n as f32);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
    fn save_split(&self, cx: &mut Context<Self>) {
        let Some(f) = self.ws().flows.as_ref() else {
            return;
        };
        let share = f.split.share;
        let prefs = device_prefs::Store::device();
        cx.spawn(async move |weak, app| {
            let result = if let Some(n) = share {
                prefs.write(PREFERENCE, json!(n)).await
            } else {
                prefs.remove(PREFERENCE).await
            };
            if let Err(e) = result {
                let _ = weak.update(app, |s, cx| s.warn(e, cx));
            }
        })
        .detach();
    }
    pub(in crate::workspace) fn end_split(&mut self, cancel: bool, cx: &mut Context<Self>) {
        if self.drag != 3 {
            return;
        }
        self.drag = 0;
        if let Some(f) = self.ws_mut().flows.as_mut()
            && let Some(d) = f.split.drag.take()
        {
            if cancel {
                f.split.share = d.previous
            } else {
                self.save_split(cx)
            }
        }
        cx.notify();
    }
    pub(in crate::workspace) fn drag_split(&mut self, x: f32, cx: &mut Context<Self>) {
        if let Some(f) = self.ws_mut().flows.as_mut()
            && let Some(d) = f.split.drag.as_ref()
        {
            f.split.choose(Some(d.start + x - d.origin), d.room);
            cx.notify();
        }
    }
    pub(super) fn split_control(&self, room: f32, cx: &Context<Self>) -> Stateful<Div> {
        let split = &self.ws().flows.as_ref().unwrap().split;
        let width = split.width(room);
        let p = palette();
        div()
            .id("resize-workflow-chat")
            .aria_label("Resize chat")
            .cursor_col_resize()
            .w(zoom_px(16.))
            .h_full()
            .flex_none()
            .bg(rgb(p.nav))
            .track_focus(&split.focus)
            .tab_stop(true)
            .focus_visible(move |d| d.bg(rgb(p.accent)))
            .when_some(self.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds("resize-workflow-chat".into()))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    let Some(f) = s.ws_mut().flows.as_mut() else {
                        return;
                    };
                    f.split.focus.focus(w, cx);
                    if e.click_count >= 2 {
                        f.split.choose(None, room);
                        s.save_split(cx);
                    } else {
                        f.split.drag = Some(Drag {
                            origin: e.position.x.into(),
                            start: width,
                            room,
                            previous: f.split.share,
                        });
                        s.drag = 3;
                    }
                    cx.notify()
                }),
            )
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                let step = if e.keystroke.modifiers.shift {
                    50.
                } else {
                    10.
                };
                let Some(f) = s.ws_mut().flows.as_mut() else {
                    return;
                };
                let n = match e.keystroke.key.as_str() {
                    "left" => Some(width - step),
                    "right" => Some(width + step),
                    "home" => Some(0.),
                    "end" => Some(room),
                    "enter" => None,
                    _ => return,
                };
                f.split.choose(n, room);
                s.save_split(cx);
                w.prevent_default();
                cx.stop_propagation();
                cx.notify()
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::limit;
    #[test]
    fn prefers_a_share_while_leaving_room_for_both_panels() {
        assert_eq!(limit(900. * 0.36, 900., 1.), 360.);
        assert_eq!(limit(1500. * 0.36, 1500., 1.), 540.);
        assert_eq!(limit(820., 1000., 1.), 580.);
        assert_eq!(limit(400., 1240., 1.25), 450.);
        assert_eq!(limit(400., 310., 1.), 310.);
    }
}
