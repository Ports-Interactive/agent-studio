//! Dialogs, only for what must be decided or filled in: a title, what it holds, and what it can do at
//! its foot, over the window dimmed. The keyboard stays in it until it closes, by Escape, its button or
//! a press beside it, and is back where it was then.
use super::{Child, El, el, ib, scrolled};
use crate::{
    model::{HasModel, STANDS},
    ui::{self, Standing},
    web,
};
use gpui_kit::{
    AnyView, App, AppContext as _, Bounds, Context, ElementId, FocusHandle, HitboxBehavior,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, Pixels,
    Render, SharedString, Styled as _, Task, Window, canvas,
};
use std::{cell::Cell, rc::Rc};

/// What a dialog opens with, while that is on its way: the window is dimmed from the press on, and the dialog shows
/// once it `came`, or without it after a moment.
pub struct Opens {
    stands: Opening,
    _late: Task<()>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Opening {
    /// Nothing of it is awaited.
    #[default]
    Whole,
    Waits,
    Came,
    /// It shows without what it waited for.
    Late,
}

impl Opens {
    /// For the view that is being made, which has it as `own`.
    pub fn new<T: 'static>(cx: &mut Context<T>, own: fn(&mut T) -> &mut Self) -> Self {
        let late = cx.spawn(async move |view, cx| {
            cx.background_executor().timer(STANDS).await;
            let _ = view.update(cx, |view, cx| {
                let opens = own(view);
                if opens.stands == Opening::Waits {
                    opens.stands = Opening::Late;
                    cx.notify();
                }
            });
        });
        Self {
            stands: Opening::Waits,
            _late: late,
        }
    }

    /// It is there, or why it will not be.
    pub fn came(&mut self) {
        if self.stands == Opening::Waits {
            self.stands = Opening::Came;
        }
    }
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// Goes on to the next place for the keyboard within `focus`, or to the one before, and around at its
/// end.
fn go_around(focus: &FocusHandle, back: bool, window: &mut Window, cx: &mut App) {
    let mut seen: Vec<FocusHandle> = Vec::new();
    loop {
        match back {
            true => window.focus_prev(cx),
            false => window.focus_next(cx),
        }
        let Some(now) = window.focused(cx) else {
            return;
        };
        if focus.contains(&now, window) || seen.contains(&now) {
            return;
        }
        seen.push(now);
    }
}

/// Keeps Tab within `own`, whose place for the keyboard `focus` is: the window goes by the order of all
/// that is drawn before a key is heard by what has the keyboard.
pub fn holds_tab(own: El, focus: &FocusHandle, cx: &App) -> El {
    let ways = [("root::Tab", false), ("root::TabPrev", true)].into_iter();
    ways.fold(own, |own, (name, back)| match cx.build_action(name, None) {
        Ok(action) => {
            let focus = focus.clone();
            own.on_boxed_action(&*action, move |_, window, cx| {
                go_around(&focus, back, window, cx);
            })
        }
        Err(_) => own,
    })
}

/// Goes on to the next place for the keyboard, or `back` to the one before, as Tab does, for what takes
/// that key itself.
pub fn goes_on(back: bool, window: &mut Window, cx: &mut App) {
    let name = if back { "root::TabPrev" } else { "root::Tab" };
    if let Ok(tab) = cx.build_action(name, None) {
        window.dispatch_action(tab, cx);
    }
}

pub struct Dialog {
    id: ElementId,
    title: SharedString,
    size: Option<&'static str>,
    class: Option<&'static str>,
    back: Option<Act>,
    /// It has no button to close it, nor does a press beside it.
    quiet: bool,
    busy: bool,
    opening: Opening,
    room: Option<f32>,
    first: Option<FocusHandle>,
    close: Option<Act>,
    head: Vec<Child>,
    body: Vec<Child>,
    foot: Vec<Child>,
}

/// A dialog that is open for as long as it is drawn.
pub fn dialog(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Dialog {
    Dialog {
        id: id.into(),
        title: title.into(),
        size: None,
        class: None,
        back: None,
        quiet: false,
        busy: false,
        opening: Opening::default(),
        room: None,
        first: None,
        close: None,
        head: Vec::new(),
        body: Vec::new(),
        foot: Vec::new(),
    }
}

impl Dialog {
    /// Another size than the usual one: `small`, `wide`, `tall`, by its class in the sheets.
    pub fn size(mut self, size: &'static str) -> Self {
        self.size = Some(size);
        self
    }

    /// Leads back to what it showed before.
    pub fn back(mut self, back: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.back = Some(Rc::new(back));
        self
    }

    /// Only what is at its foot answers it.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    /// Nothing closes it while it works.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// It shows as `opens` says.
    pub fn opens(mut self, opens: &Opens) -> Self {
        self.opening = opens.stands;
        self
    }

    /// It is as high as this holds from the first, where it shows before what it opens with is there and that may be of
    /// any length.
    pub fn with_room(mut self, room: f32) -> Self {
        self.room = Some(room);
        self
    }

    /// What in it has the keyboard as it opens.
    pub fn first(mut self, focus: &FocusHandle) -> Self {
        self.first = Some(focus.clone());
        self
    }

    pub fn on_close(mut self, close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.close = Some(Rc::new(close));
        self
    }

    pub fn child(mut self, child: impl Into<Child>) -> Self {
        self.body.push(child.into());
        self
    }

    pub fn children<C: Into<Child>>(mut self, children: impl IntoIterator<Item = C>) -> Self {
        self.body.extend(children.into_iter().map(Into::into));
        self
    }

    /// Something it can do, at its foot.
    pub fn foot(mut self, child: impl Into<Child>) -> Self {
        self.foot.push(child.into());
        self
    }

    pub fn draw(self, window: &mut Window, cx: &mut App) -> El {
        let Standing { focus, topmost } =
            ui::stands_with(&self.id, self.first.as_ref(), window, cx);
        web::look_behind(window, cx);
        let shut = self.close.clone().filter(|_| !self.busy);
        let lies = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let own = lies.clone();
        let escapes = shut.clone();
        let keys = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.key != "escape" {
                return;
            }
            if let Some(shut) = &escapes {
                shut(window, cx);
            }
            cx.stop_propagation();
        };
        let leads = |name: &str, title: &'static str, act: Option<Act>| {
            let button = ib(name, title).disabled(act.is_none());
            button.press(move |_, window, cx| {
                if let Some(act) = &act {
                    act(window, cx);
                }
            })
        };
        let header = el("header")
            .children(self.back.map(|back| {
                let named = format!("{}/back", ui::name_of(&self.id));
                leads("arrow-left", "Back", Some(back)).key(SharedString::from(named))
            }))
            .child(el("h2").child(self.title.clone()))
            .children(self.head)
            .children((!self.quiet).then(|| {
                let named = format!("{}/close", ui::name_of(&self.id));
                leads("x", "Close", shut.clone()).key(SharedString::from(named))
            }));
        let scroll = SharedString::from(format!("{}/scroll", ui::name_of(&self.id)));
        let body = el("div.d-body.scroll").children(self.body);
        let body = match self.room.filter(|_| self.opening == Opening::Late) {
            Some(room) => body.style(format!("flex:0 1 {room}px")),
            None => body,
        };
        let body = scrolled(scroll, body, window, cx);
        let foot = (!self.foot.is_empty()).then(|| el("footer.d-foot").children(self.foot));
        let panel = el("section.dialog");
        let panel = match self.size {
            Some(size) => panel.class(&format!("d-{size}")),
            None => panel,
        };
        let panel = match self.class {
            Some(class) => panel.class(class),
            None => panel,
        };
        // It has the keyboard already, so that Escape closes it and what is typed meanwhile is written.
        let panel = match self.opening {
            Opening::Waits => panel.class("comes"),
            Opening::Came | Opening::Late => panel.class("came"),
            Opening::Whole => panel,
        };
        let panel = holds_tab(panel, &focus, cx)
            .key(self.id.clone())
            .role("dialog")
            .says(self.title)
            .track_focus(&focus)
            .on_key_down(keys)
            .lies(move |bounds, _, _| own.set(bounds))
            // A test sees by it that nobody sees the dialog yet.
            .children((cfg!(test) && self.opening == Opening::Waits).then(|| el("i").key("comes")))
            .child(header)
            .child(body)
            .children(foot);
        // A press beside it closes it: one that only ends there does not, nor one on what lies over it, as
        // a menu that reaches out of it or a line that tells what was done.
        let beside = shut.filter(|_| !self.quiet && topmost).map(|shut| {
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |_, veil, window, _| {
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        let left = phase.bubble() && event.button == MouseButton::Left;
                        let within =
                            lies.get().contains(&event.position) || !veil.is_hovered(window);
                        if left && !within && super::menu::open_menu(cx).is_none() {
                            shut(window, cx);
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
        });
        let veil = el("div.veil.center").occlude();
        let veil = beside.into_iter().fold(veil, El::beneath);
        veil.child(panel)
    }
}

/// The button that does what a dialog is for.
pub fn go(name: impl Into<SharedString>) -> El {
    el("button.go").child(name.into())
}

/// The button that closes a dialog and does nothing else.
pub fn cancel(
    name: impl Into<SharedString>,
    close: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    el("button.soft")
        .child(name.into())
        .press(move |_, window, cx| close(window, cx))
}

/// Opens `view`, which draws a dialog, over the window under the name `id`.
pub fn open_dialog(
    id: impl Into<SharedString>,
    view: impl Into<AnyView>,
    window: &mut Window,
    cx: &mut App,
) {
    super::close_menu(window, cx);
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(id, view, cx));
}

pub fn shut_dialog(id: &str, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(id, cx));
}

/// Asks before something that cannot be taken back.
pub struct Sure {
    title: SharedString,
    text: Option<SharedString>,
    list: Vec<SharedString>,
    yes: SharedString,
    no: SharedString,
    danger: bool,
    run: Option<Act>,
    first: Option<FocusHandle>,
}

/// Asks `title`, which `yes` answers.
pub fn sure(title: impl Into<SharedString>, yes: impl Into<SharedString>) -> Sure {
    Sure {
        title: title.into(),
        text: None,
        list: Vec::new(),
        yes: yes.into(),
        no: "Cancel".into(),
        danger: false,
        run: None,
        first: None,
    }
}

const SURE: &str = "sure";

impl Sure {
    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Opens it. `run` is done once its button is pressed.
    pub fn ask(
        mut self,
        run: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.run = Some(Rc::new(run));
        self.first = Some(cx.focus_handle().tab_stop(true));
        let view = cx.new(|_| self);
        open_dialog(SURE, view, window, cx);
    }
}

impl Render for Sure {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| shut_dialog(SURE, cx);
        let run = self.run.clone();
        let yes = go(self.yes.clone())
            .class_if(self.danger, "danger")
            .key("sure/yes")
            .press(move |_, window, cx| {
                shut_dialog(SURE, cx);
                if let Some(run) = &run {
                    run(window, cx);
                }
            });
        let mut dialog = dialog(SURE, self.title.clone())
            .size("small")
            .on_close(close);
        let mut yes = yes;
        if let Some(first) = &self.first {
            yes = yes.focused_by(first);
            dialog = dialog.first(first);
        }
        let text = self.text.clone();
        let text = text.map(|text| el("p").role("paragraph").says(text.clone()).child(text));
        let list = (!self.list.is_empty()).then(|| {
            let entries = self.list.iter();
            let entries = entries.map(|own| {
                let entry = el("li").role("listitem").says(own.clone());
                entry.child(own.clone())
            });
            el("ul.d-list").children(entries)
        });
        dialog
            .children(text)
            .children(list)
            .foot(cancel(self.no.clone(), close).key("sure/no"))
            .foot(yes)
            .draw(window, cx)
    }
}
