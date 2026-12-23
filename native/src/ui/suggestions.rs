//! What a text field offers as its user types (ChoicePicker.svelte with an `anchor`): a list over the
//! field, which keeps the keyboard and hands it the keys that move through the list.
use super::{
    part,
    picker::{Choice, List, Opened},
    popover,
};
use crate::look::HasLook;
use gpui_kit::{
    App, AppContext as _, ElementId, Entity, IntoElement, RenderOnce, SharedString, Window,
};
use std::rc::Rc;

/// Where the list of a field stands: which of its options is highlighted, and how far it was
/// scrolled.
#[derive(Clone)]
pub struct Offered(Entity<Opened>);

impl Offered {
    pub fn new(cx: &mut App) -> Self {
        Self(cx.new(Opened::new))
    }

    pub fn highlighted(&self, cx: &App) -> usize {
        self.0.read(cx).highlighted
    }

    /// Moves to the option after or before the highlighted one of `count`, round their ends.
    pub fn step(&self, on: bool, count: usize, cx: &mut App) {
        if count == 0 {
            return;
        }
        let at = self.highlighted(cx).min(count - 1);
        let next = if on { at + 1 } else { at + count - 1 };
        self.0.update(cx, |opened, cx| opened.go(next % count, cx));
    }

    /// Begins at the first option again, as others are offered.
    pub fn restart(&self, cx: &mut App) {
        self.0.update(cx, |opened, cx| opened.go(0, cx));
    }
}

type Choose = Rc<dyn Fn(&Choice, &mut Window, &mut App)>;
type Close = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Suggestions {
    id: ElementId,
    label: SharedString,
    heading: SharedString,
    options: Rc<Vec<Choice>>,
    empty: SharedString,
    offered: Offered,
    on_choose: Option<Choose>,
    on_close: Option<Close>,
}

/// The list of `options` over a field, whose box holds this and is placed relatively. `empty` is
/// what it says without any.
pub fn suggestions(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    options: Rc<Vec<Choice>>,
    offered: &Offered,
) -> Suggestions {
    let label = label.into();
    Suggestions {
        id: id.into(),
        heading: label.clone(),
        label,
        options,
        empty: "No matches".into(),
        offered: offered.clone(),
        on_choose: None,
        on_close: None,
    }
}

impl Suggestions {
    pub fn heading(mut self, heading: impl Into<SharedString>) -> Self {
        self.heading = heading.into();
        self
    }

    pub fn empty(mut self, empty: impl Into<SharedString>) -> Self {
        self.empty = empty.into();
        self
    }

    pub fn on_choose(
        mut self,
        on_choose: impl Fn(&Choice, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_choose = Some(Rc::new(on_choose));
        self
    }

    /// A press elsewhere closes it.
    pub fn on_close(mut self, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }
}

impl RenderOnce for Suggestions {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let least = cx.look().text_px(288.);
        let opened = self.offered.0.clone();
        let highlighted = self.offered.0.clone();
        let list = List {
            id: part(&self.id, "options"),
            label: self.label,
            heading: self.heading,
            options: self.options,
            value: SharedString::default(),
            empty: self.empty,
            opened,
            filter: None,
            slider: None,
            footer: None,
            aside: None,
            choose: self.on_choose.unwrap_or_else(|| Rc::new(|_, _, _| {})),
            highlight: Rc::new(move |at, cx| {
                highlighted.update(cx, |opened, cx| opened.go(at, cx));
            }),
            close: self.on_close.unwrap_or_else(|| Rc::new(|_, _| {})),
        };
        let id = part(&self.id, "popover");
        // Over the field, leaving what stands under it in sight.
        let list = popover(id, least, move |room, window, cx| {
            list.draw(room, window, cx)
        });
        list.prefers_above()
    }
}
