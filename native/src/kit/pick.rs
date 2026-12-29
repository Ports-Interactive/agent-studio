//! One choice of a list, opened as a menu: a check on the chosen, arrows and letters to move, a field
//! to find by where the list is long.
use super::{Child, El, Item, el, field, icon, item, menu};
use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, SharedString, Window, base::input::InputState,
};
use std::rc::Rc;

type Chooses<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// From how many on a list has a field to find by.
const LONG: usize = 9;

/// Something to choose: what it stands for, its name, and a few more words.
#[derive(Clone)]
pub struct Choice<T> {
    pub own: T,
    pub name: SharedString,
    pub note: Option<SharedString>,
}

impl<T> Choice<T> {
    pub fn new(own: T, name: impl Into<SharedString>) -> Self {
        Self {
            own,
            name: name.into(),
            note: None,
        }
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
}

pub struct Pick<T> {
    label: SharedString,
    value: T,
    list: Vec<Choice<T>>,
    /// Shown for a value the list has not.
    unknown: Option<SharedString>,
    icon: Option<&'static str>,
    wide: bool,
    off: bool,
    choose: Chooses<T>,
}

/// What chooses one of `list`, called `label`.
pub fn pick<T: Clone + PartialEq + 'static>(
    label: impl Into<SharedString>,
    value: T,
    list: Vec<Choice<T>>,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Pick<T> {
    Pick {
        label: label.into(),
        value,
        list,
        unknown: None,
        icon: None,
        wide: false,
        off: false,
        choose: Rc::new(choose),
    }
}

impl<T: Clone + PartialEq + 'static> Pick<T> {
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// As wide as what it stands in, as a field.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    /// What it shows for a value the list has not.
    pub fn unknown(mut self, name: impl Into<SharedString>) -> Self {
        self.unknown = Some(name.into());
        self
    }

    pub fn draw(self) -> El {
        let chosen = self.list.iter().find(|own| own.own == self.value);
        let name = chosen.map(|own| own.name.clone());
        let name = name.or(self.unknown.clone()).unwrap_or_default();
        let says = match self.label.is_empty() {
            true => name.clone(),
            false => format!("{}: {name}", self.label).into(),
        };
        let own = el("button.soft.pick")
            .class_if(self.wide, "wide")
            .says(says)
            .children(self.icon.map(|name| icon(name, 14.)))
            .child(el("span").child(name))
            .child(icon("chevron-down", 13.));
        self.draw_as(own)
    }

    /// Opens the list from `button`, which says by itself what is chosen.
    pub fn draw_as(self, button: El) -> El {
        let (label, value, list, choose) = (self.label, self.value, self.list, self.choose);
        button.disabled(self.off).press(move |press, window, cx| {
            let finds = (list.len() > LONG)
                .then(|| cx.new(|cx| InputState::new(window, cx).placeholder("Find")));
            let (value, list, choose) = (value.clone(), list.clone(), choose.clone());
            let label_of = label.clone();
            let own = menu("pick", press).label(label.clone());
            let own = match &finds {
                Some(finds) => own.first(&finds.focus_handle(cx)),
                None => own,
            };
            own.open(
                move |window, cx| {
                    entries(
                        &label_of,
                        &value,
                        &list,
                        finds.as_ref(),
                        &choose,
                        window,
                        cx,
                    )
                },
                window,
                cx,
            );
        })
    }
}

/// The list as a menu holds it, with those alone that what is sought is in.
fn entries<T: Clone + PartialEq + 'static>(
    label: &SharedString,
    value: &T,
    list: &[Choice<T>],
    finds: Option<&Entity<InputState>>,
    choose: &Chooses<T>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let sought = finds.map(|finds| finds.read(cx).value().to_lowercase());
    let sought = sought.unwrap_or_default();
    let found = list
        .iter()
        .filter(|own| own.name.to_lowercase().contains(&sought));
    let found: Vec<Item> = found
        .map(|own| {
            let (to, choose) = (own.own.clone(), choose.clone());
            let entry = item(own.name.clone())
                .on(own.own == *value)
                .press(move |window, cx| choose(to.clone(), window, cx));
            match own.note.clone() {
                Some(note) => entry.note(note),
                None => entry,
            }
        })
        .collect();
    let none = found.is_empty();
    let entries = el("div.menu-list").role("listbox").says(label.clone());
    let entries = entries
        .children(found)
        .children(none.then(|| el("p.none").child("Nothing found.")));
    let entries = super::scrolled("pick-list", entries, window, cx);
    let field = finds.map(|finds| field(finds, "Find").class("menu-find"));
    field
        .map(Into::into)
        .into_iter()
        .chain([entries.into()])
        .collect()
}
