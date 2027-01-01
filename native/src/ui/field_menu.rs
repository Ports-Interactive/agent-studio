//! The menu of a text field: what a browser gives every field of a page, by a press of the other
//! button, and first what a word there may have been meant to be that is spelled wrong. A field that
//! is a part of the window to be customized has that at its end (`ends_with`).
use super::{Item, Menu, menu};
use gpui_kit::{
    Action, App, AppContext as _, Context, Entity, EntityId, FocusHandle, Global, IntoElement,
    Pixels, Point, Render, SharedString, Window,
    base::{
        Root, RootPlugin,
        input::{
            Copy, CorrectSpelling, Cut, InputBaseState, InputContextMenuCapabilities,
            InputModeKind, LearnSpelling, Misspelling, NativeMenu, Paste, SelectAll,
        },
    },
    div,
};
use std::{collections::HashMap, rc::Rc};

/// What the menu of a field ends with beside what that of every field has.
#[derive(Default)]
struct Ends(HashMap<EntityId, Item>);

impl Global for Ends {}

/// Has the menu of `field` end with `item`.
pub fn ends_with<M: InputModeKind + 'static>(
    field: &Entity<InputBaseState<M>>,
    item: Item,
    cx: &mut App,
) {
    let of = field.entity_id();
    cx.default_global::<Ends>().0.insert(of, item);
    cx.observe_release(field, move |_, cx| {
        cx.default_global::<Ends>().0.remove(&of);
    })
    .detach();
}

/// Has windows opened from now on show the menus of their fields.
pub(super) fn init(cx: &mut App) {
    Root::register_plugin(cx, |_, _| FieldMenu(None));
}

/// The menu over the field that was pressed, while it is open.
struct FieldMenu(Option<Asked>);

struct Asked {
    menu: Entity<Menu>,
    /// It has the keyboard again before it does what is chosen.
    field: FocusHandle,
    can: InputContextMenuCapabilities,
    /// The word pressed on, where it is spelled wrong.
    wrong: Option<Misspelling>,
    last: Option<Item>,
}

type Opens =
    Rc<dyn Fn(NativeMenu, InputContextMenuCapabilities, Point<Pixels>, &mut Window, &mut App)>;

/// What opens the menu of `field` as the other button is pressed on it.
pub fn opens<M: InputModeKind + 'static>(field: &Entity<InputBaseState<M>>) -> Opens {
    let own = field.downgrade();
    Rc::new(
        move |_: NativeMenu,
              can: InputContextMenuCapabilities,
              at: Point<Pixels>,
              window: &mut Window,
              cx: &mut App| {
            let own = own.upgrade();
            let last = own.as_ref().and_then(|own| {
                let ends = cx.try_global::<Ends>()?;
                ends.0.get(&own.entity_id()).cloned()
            });
            let wrong = own.and_then(|own| own.read(cx).context_menu_misspelling(cx));
            open((wrong, last), can, at, window, cx);
        },
    )
}

/// Whether the menu of the field `focus` is of is open, which has the keyboard for as long.
pub fn is_open_at(focus: &FocusHandle, window: &Window, cx: &App) -> bool {
    let shown = Root::read(window, cx).plugin::<FieldMenu>();
    shown.is_some_and(|shown| {
        let asked = &shown.read(cx).0;
        asked.as_ref().is_some_and(|asked| asked.field == *focus)
    })
}

/// Opens the menu of the field with the keyboard at `at`, for what it `can` do now.
fn open(
    (wrong, last): (Option<Misspelling>, Option<Item>),
    can: InputContextMenuCapabilities,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(field) = window.focused(cx) else {
        return;
    };
    let Some(shown) = Root::read(window, cx).plugin::<FieldMenu>() else {
        return;
    };
    let menu = cx.new(|cx| Menu::open(at, window, cx));
    shown.update(cx, |shown, cx| {
        shown.0 = Some(Asked {
            menu,
            field,
            can,
            wrong,
            last,
        });
        cx.notify();
    });
}

impl Render for FieldMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(asked) = &self.0 else {
            return div().into_any_element();
        };
        let writes = asked.can.is_editable();
        let chosen = asked.can.has_selection() && !asked.can.is_masked();
        let item = |id: SharedString, name: SharedString, glyph, does: Box<dyn Action>| {
            let field = asked.field.clone();
            Item::new(id, name, glyph, move |window, cx| {
                field.focus(window, cx);
                window.dispatch_action(does.boxed_clone(), cx);
            })
        };
        let mut items = Vec::new();
        if let Some(wrong) = asked.wrong.as_ref().filter(|_| writes) {
            items.extend(wrong.guesses.iter().map(|guess| {
                let replacement = guess.clone();
                let corrects = Box::new(CorrectSpelling { replacement });
                item(guess.clone(), guess.clone(), "spell-check", corrects)
            }));
            let learns = Box::new(LearnSpelling);
            items.push(item(
                "learn".into(),
                "Add to dictionary".into(),
                "book-plus",
                learns,
            ));
        }
        let usual = |name: &'static str, glyph, does: Box<dyn Action>, usable: bool| {
            let id = name.to_lowercase().replace(' ', "-");
            item(id.into(), name.into(), glyph, does).disabled(!usable)
        };
        items.extend([
            usual("Cut", "scissors", Box::new(Cut), writes && chosen),
            usual("Copy", "copy", Box::new(Copy), chosen),
            usual("Paste", "clipboard-paste", Box::new(Paste), writes),
            usual(
                "Select all",
                "square-dashed-text",
                Box::new(SelectAll),
                true,
            ),
        ]);
        items.extend(asked.last.clone());
        let own = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = own.update(cx, |shown, cx| {
                shown.0 = None;
                cx.notify();
            });
        };
        menu("field-menu", "Text field", &asked.menu, items, close).into_any_element()
    }
}

impl RootPlugin for FieldMenu {
    fn has_open_layers(&self, _: &App) -> bool {
        self.0.is_some()
    }
}
