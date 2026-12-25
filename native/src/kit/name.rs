//! A dialog that asks for a name, and stays with why where that is refused.
use super::{cancel, dialog, el, field, go, open_dialog, shut_dialog};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, Render, SharedString,
    Subscription, Task, Window,
    base::input::{InputEvent, InputState},
};
use std::rc::Rc;

/// What is done with a name, and why it was refused where it was.
type Run = Rc<dyn Fn(SharedString, &mut Window, &mut App) -> Task<Result<(), SharedString>>>;

/// A name about to be asked for.
pub struct Naming {
    title: SharedString,
    value: SharedString,
    yes: SharedString,
}

/// Asks for a name by `title`, which `yes` gives.
pub fn name(title: impl Into<SharedString>, yes: impl Into<SharedString>) -> Naming {
    Naming {
        title: title.into(),
        value: SharedString::default(),
        yes: yes.into(),
    }
}

const NAME: &str = "name";

impl Naming {
    /// The name it has now.
    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = value.into();
        self
    }

    /// Opens it. `run` is told the name, and the dialog goes once that answers that it took it.
    pub fn ask(
        self,
        run: impl Fn(SharedString, &mut Window, &mut App) -> Task<Result<(), SharedString>> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| Asking::new(self, Rc::new(run), window, cx));
        open_dialog(NAME, view, window, cx);
    }
}

struct Asking {
    name: Naming,
    run: Run,
    field: Entity<InputState>,
    busy: bool,
    error: Option<SharedString>,
    _hears: Subscription,
}

impl Asking {
    fn new(name: Naming, run: Run, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let value = name.value.clone();
        let field = cx.new(|cx| {
            let field = InputState::new(window, cx);
            field.placeholder("Name").default_value(value)
        });
        field.update(cx, |field, cx| field.select_all(window, cx));
        let hears = cx.subscribe_in(&field, window, |own, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => own.give(window, cx),
            InputEvent::Change => cx.notify(),
            InputEvent::Blur | InputEvent::Focus => {}
        });
        Self {
            name,
            run,
            field,
            busy: false,
            error: None,
            _hears: hears,
        }
    }

    fn written(&self, cx: &App) -> SharedString {
        self.field.read(cx).value().trim().to_owned().into()
    }

    fn give(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.written(cx);
        if self.busy || written.is_empty() {
            return;
        }
        (self.busy, self.error) = (true, None);
        // What it does may look at what lies over the window.
        let run = self.run.clone();
        cx.spawn_in(window, async move |own, cx| {
            let Ok(asked) = cx.update(|window, cx| run(written, window, cx)) else {
                return;
            };
            let answer = asked.await;
            let _ = own.update(cx, |own, cx| {
                own.busy = false;
                match answer {
                    Ok(()) => shut_dialog(NAME, cx),
                    Err(error) => own.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Asking {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| shut_dialog(NAME, cx);
        let own = cx.entity();
        let yes = go(self.name.yes.clone())
            .key("name/yes")
            .disabled(self.busy || self.written(cx).is_empty())
            .press(move |_, window, cx| own.update(cx, |own, cx| own.give(window, cx)));
        let error = self.error.clone();
        dialog(NAME, self.name.title.clone())
            .size("small")
            .busy(self.busy)
            .first(&self.field.focus_handle(cx))
            .on_close(close)
            .child(field(&self.field, self.name.title.clone()))
            .children(error.map(|error| {
                let line = el("p.error").role("alert").says(error.clone());
                line.child(error)
            }))
            .foot(cancel("Cancel", close))
            .foot(yes)
            .draw(window, cx)
    }
}
