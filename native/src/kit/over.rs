//! What lies over the window for a moment: one line that tells what was done, with a way back where
//! there is one. Menus and dialogs lie over it by `Nav`, the last opened in front.
use super::{El, el};
use crate::look::WayBack;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, InteractiveElement as _, IntoElement, Render,
    SharedString, Task, Window,
};
use std::{rc::Rc, time::Duration};

/// What a press does.
pub(crate) type Does = Rc<dyn Fn(&mut Window, &mut App)>;
/// Whether something still holds.
type Holds = Rc<dyn Fn(&App) -> bool>;

/// What a line that was told offers to do.
#[derive(Clone)]
pub struct Way {
    pub name: SharedString,
    pub run: Does,
}

pub struct Toast {
    pub text: SharedString,
    pub way: Option<Way>,
    /// What it tells holds as long as this does.
    holds: Option<Holds>,
}

#[derive(Default)]
pub struct Over {
    toast: Option<Toast>,
    goes: Option<Task<()>>,
}

struct Shared(Entity<Over>);

impl Global for Shared {}

pub(super) fn init(cx: &mut App) {
    let over = cx.new(|_| Over::default());
    cx.set_global(Shared(over));
}

/// What lies over the window, a view that draws it.
pub fn over(cx: &App) -> Entity<Over> {
    cx.global::<Shared>().0.clone()
}

impl Over {
    pub fn toast(&self) -> Option<&Toast> {
        self.toast.as_ref()
    }

    fn tell(&mut self, toast: Toast, cx: &mut Context<Self>) {
        // One with a way back stays for longer, to be read and reached.
        let stays = Duration::from_millis(if toast.way.is_some() { 6000 } else { 3200 });
        self.toast = Some(toast);
        self.goes = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(stays).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn line(&self, cx: &mut Context<Self>) -> Option<El> {
        let toast = self.toast.as_ref()?;
        if toast.holds.as_ref().is_some_and(|holds| !holds(cx)) {
            return None;
        }
        let line = el("div.toast")
            .occlude()
            .role("status")
            .says(toast.text.clone());
        let line = line.child(el("span").child(toast.text.clone()));
        Some(match toast.way.clone() {
            None => line,
            Some(way) => {
                let own = cx.entity();
                line.child(el("button").key("toast-way").child(way.name.clone()).press(
                    move |_, window, cx| {
                        own.update(cx, |own, cx| {
                            own.toast = None;
                            cx.notify();
                        });
                        (way.run)(window, cx);
                    },
                ))
            }
        })
    }
}

impl Render for Over {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.line(cx) {
            Some(line) => line.into_any_element(),
            None => gpui_kit::Empty.into_any_element(),
        }
    }
}

/// Tells `text` at the top of the window for a moment.
pub fn tell(text: impl Into<SharedString>, cx: &mut App) {
    let toast = Toast {
        text: text.into(),
        way: None,
        holds: None,
    };
    over(cx).update(cx, |over, cx| over.tell(toast, cx));
}

/// Tells `text`, with a way to do something about it, such as Undo.
pub fn tell_with(
    text: impl Into<SharedString>,
    name: impl Into<SharedString>,
    run: impl Fn(&mut Window, &mut App) + 'static,
    cx: &mut App,
) {
    let toast = Toast {
        text: text.into(),
        way: Some(Way {
            name: name.into(),
            run: Rc::new(run),
        }),
        holds: None,
    };
    over(cx).update(cx, |over, cx| over.tell(toast, cx));
}

/// Tells `text` of a change to the look, with Undo for that one, until it was taken back in another way.
pub fn tell_undo(text: impl Into<SharedString>, back: WayBack, cx: &mut App) {
    let (back, still) = {
        let back = Rc::new(back);
        (back.clone(), back)
    };
    let toast = Toast {
        text: text.into(),
        way: Some(Way {
            name: "Undo".into(),
            run: Rc::new(move |_, cx| back.take(cx)),
        }),
        holds: Some(Rc::new(move |cx| still.is_there(cx))),
    };
    over(cx).update(cx, |over, cx| over.tell(toast, cx));
}

/// Puts `text` on the clipboard, and says so.
pub fn copy(text: impl Into<String>, cx: &mut App) {
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.into()));
    tell("Copied.", cx);
}
