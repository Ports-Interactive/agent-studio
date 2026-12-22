//! A window that is never shown, for the tests of what it holds: what a test draws in it, and the
//! keyboard, the pointer and the clock.
use crate::{
    look,
    ui::{self, Measures},
};
use gpui_kit::{
    AnyElement, AppContext, Bounds, Context, Entity, IntoElement, KeyUpEvent, Keystroke, Modifiers,
    OperatingSystem, ParentElement, Pixels, Render, Styled, TestAppContext, VisualTestContext,
    Window, base::Root, div, px, size,
};
use std::{collections::BTreeMap, time::Duration};

type Draws = Box<dyn FnMut(&mut Window, &mut Context<Stage>) -> AnyElement>;

/// A view that draws what a test gives it, each time anew.
pub struct Stage(Draws);

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child((self.0)(window, cx))
    }
}

pub fn stage(
    cx: &mut TestAppContext,
    draw: impl FnMut(&mut Window, &mut Context<Stage>) -> AnyElement + 'static,
) -> (Entity<Stage>, &mut VisualTestContext) {
    cx.update(|cx| {
        look::init(&BTreeMap::new(), None, cx);
        ui::init(cx);
        cx.set_global(Measures::default());
    });
    let mut view = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let stage = cx.new(|_| Stage(Box::new(draw)));
        view = Some(stage.clone());
        Root::new(stage, window, cx)
    });
    cx.simulate_resize(size(px(900.), px(700.)));
    // Only a window in front tells its fields that they were left.
    cx.update(|window, _| window.activate_window());
    settle(cx);
    (view.unwrap(), cx)
}

/// Lets everything that moves come to its end.
pub fn settle(cx: &mut VisualTestContext) {
    for _ in 0..12 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
        });
        cx.run_until_parked();
    }
}

pub fn place(name: &str, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.update(|_, cx| cx.global_mut::<Measures>().0.clear());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| cx.global::<Measures>().0.get(name).copied())
}

pub fn click(name: &str, cx: &mut VisualTestContext) {
    let place = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    cx.simulate_mouse_move(place.center(), None, Modifiers::default());
    cx.simulate_click(place.center(), Modifiers::default());
    settle(cx);
}

/// Presses keys one after another and lets go of each, as a click from the keyboard waits for.
pub fn keys(keys: &str, cx: &mut VisualTestContext) {
    for key in keys.split(' ') {
        cx.simulate_keystrokes(key);
        let keystroke = Keystroke::parse_with_os(key, OperatingSystem::Windows).unwrap();
        cx.simulate_event(KeyUpEvent { keystroke });
        settle(cx);
    }
}

/// The control that shows it has the keyboard.
pub fn focused(cx: &mut VisualTestContext) -> Option<String> {
    place("", cx);
    cx.update(|_, cx| {
        let names = cx.global::<Measures>().0.keys();
        let mut on = names.filter_map(|name| name.strip_prefix("focus on "));
        on.next().map(Into::into)
    })
}

/// Chooses all of a field's text.
pub fn choose_all(cx: &mut VisualTestContext) {
    keys(
        if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        },
        cx,
    );
}
