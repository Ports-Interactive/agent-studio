//! Naming a group in its place in the tree: a new one, or one there is. Enter and leaving the field
//! save the name, Escape does not.
use super::{NAMING, Tree, Wanted, drag::Item};
use crate::{
    kit::{El, el, icon, renames},
    screens::{
        calls::{Group, Regroup},
        shelves::Shelves,
    },
    ui::has_its_menu,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    KeyDownEvent, SharedString, Subscription, Window,
    base::input::{InputEvent, InputState},
};

/// What gets a name.
#[derive(Clone, Debug, PartialEq)]
pub enum Names {
    /// A group to be, in the group `parent` or in none, which the screen `holds` goes into.
    New {
        parent: Option<SharedString>,
        holds: Option<SharedString>,
    },
    Old {
        group: SharedString,
        name: SharedString,
    },
}

pub struct Naming {
    pub names: Names,
    /// The environment whose screens it holds.
    pub environment: SharedString,
    /// What had the keyboard before.
    pub back: Option<FocusHandle>,
    pub field: Entity<InputState>,
    pub error: Option<SharedString>,
    /// Its computer is asked.
    pub busy: bool,
    /// Told apart from the ones before it, whose answers may still come.
    pub number: usize,
    _hears: Subscription,
}

/// How the field was left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaves {
    /// With Enter: what is named has the keyboard next.
    Entered,
    /// The keyboard went elsewhere, where it stays.
    Left,
}

impl Naming {
    pub fn new<T: 'static>(
        names: Names,
        environment: SharedString,
        number: usize,
        window: &mut Window,
        cx: &mut Context<T>,
        mut leaves: impl FnMut(&mut T, usize, Leaves, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let back = window.focused(cx);
        let name = match &names {
            Names::New { .. } => SharedString::default(),
            Names::Old { name, .. } => name.clone(),
        };
        let field = cx.new(|cx| {
            let field = InputState::new(window, cx);
            field.placeholder("Name").default_value(name)
        });
        let hears = cx.subscribe_in(&field, window, move |this, field, event, window, cx| {
            let how = match event {
                InputEvent::PressEnter { .. } => Leaves::Entered,
                // Its own menu has the keyboard only for a moment.
                InputEvent::Blur if has_its_menu(&field.focus_handle(cx), window, cx) => return,
                InputEvent::Blur => Leaves::Left,
                InputEvent::Change | InputEvent::Focus => return,
            };
            leaves(this, number, how, window, cx);
        });
        field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        Self {
            names,
            environment,
            back,
            field,
            error: None,
            busy: false,
            number,
            _hears: hears,
        }
    }

    /// Whether it names a new group in `parent`.
    pub fn is_new_in(&self, parent: Option<&SharedString>) -> bool {
        matches!(&self.names, Names::New { parent: own, .. } if own.as_ref() == parent)
    }

    pub fn renames(&self, group: &str) -> bool {
        matches!(&self.names, Names::Old { group: own, .. } if own == group)
    }

    /// What to ask its computer, or none where the name says nothing new.
    pub fn asks(&self, cx: &App) -> Option<Regroup> {
        let typed = self.field.read(cx).value();
        let typed = SharedString::from(typed.trim().to_owned());
        match &self.names {
            _ if typed.is_empty() => None,
            Names::Old { name, .. } if typed == *name => None,
            Names::Old { group, .. } => Some(Regroup::Rename {
                group: group.clone(),
                name: typed,
            }),
            Names::New { parent, .. } => Some(Regroup::Create {
                environment: self.environment.clone(),
                name: typed,
                parent: parent.clone(),
            }),
        }
    }

    /// The heading of the group with a field for its name, which assistive technology calls `label`, and
    /// `beside` it what else that has, with why the name was refused.
    pub fn draw(
        &self,
        label: String,
        beside: impl IntoIterator<Item = El>,
        escapes: impl Fn(&mut Window, &mut App) + 'static,
        cx: &App,
    ) -> El {
        let error = self.error.clone();
        let fold = el("div.fold")
            .child(icon("folder", 15.))
            .child(renames(&self.field, label, cx))
            .children(beside);
        el("div.group-name")
            .key(NAMING)
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    escapes(window, cx);
                    cx.stop_propagation();
                }
            })
            .child(el("header").child(fold))
            .children(error.map(|error| {
                let line = el("p.error").role("alert").says(error.clone());
                line.child(error)
            }))
    }
}

impl Tree {
    /// Begins to name a group of `environment`.
    pub fn name(
        &mut self,
        names: Names,
        environment: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Names::New { parent, .. } = &names {
            let groups = Shelves::of(cx).read(cx).groups();
            self.reveal(parent.as_deref(), &groups);
        }
        self.named += 1;
        self.naming = Some(Naming::new(
            names,
            environment,
            self.named,
            window,
            cx,
            Self::commit,
        ));
        self.wanted = Some(Wanted::Sight(NAMING.into()));
        cx.notify();
    }

    /// Lets go of the name being written. The keyboard goes back to where it was if that is asked.
    pub(super) fn stop_naming(
        &mut self,
        gives_back: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(naming) = self.naming.take() else {
            return;
        };
        if let Some(back) = naming.back.filter(|_| gives_back) {
            back.focus(window, cx);
        }
        cx.notify();
    }

    /// Saves the name `number`, unless it says nothing new.
    fn commit(
        &mut self,
        number: usize,
        leaves: Leaves,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let naming = self.naming.as_mut();
        let Some(naming) = naming.filter(|naming| naming.number == number && !naming.busy) else {
            return;
        };
        let Some(change) = naming.asks(cx) else {
            // Leaving the field put the keyboard elsewhere already, where it stays.
            return self.stop_naming(leaves == Leaves::Entered, window, cx);
        };
        (naming.busy, naming.error) = (true, None);
        naming
            .field
            .update(cx, |field, cx| field.set_readonly(true, cx));
        let environment = naming.environment.clone();
        let names = naming.names.clone();
        let asked = Self::regroup(&environment, &change, cx);
        cx.spawn_in(window, async move |tree, cx| {
            let answer = asked.await;
            let _ = tree.update_in(cx, |tree, window, cx| {
                let own = tree.naming.as_ref();
                let shown = own.is_some_and(|naming| naming.number == number);
                // Where the field was left for something else, that keeps the keyboard.
                let takes = leaves == Leaves::Entered;
                match (answer, names) {
                    (Ok(_), Names::Old { group, .. }) => {
                        tree.naming.take_if(|_| shown);
                        tree.wanted = takes.then(|| Wanted::Keyboard(Item::Group(group).key()));
                    }
                    (Ok(grouped), Names::New { holds, .. }) => {
                        tree.naming.take_if(|_| shown);
                        if let Some(made) = grouped.group {
                            tree.made(&environment, &made, holds, cx);
                            let made = Item::Group(made.id).key();
                            tree.wanted = takes.then_some(Wanted::Keyboard(made));
                        }
                    }
                    (Err(error), _) => {
                        if let Some(naming) = tree.naming.as_mut().filter(|_| shown) {
                            (naming.busy, naming.error) = (false, Some(error));
                            naming.field.update(cx, |field, cx| {
                                field.set_readonly(false, cx);
                                field.focus(window, cx);
                            });
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The group `made` is there now: it shows, with the screen it was made for in it.
    fn made(
        &mut self,
        environment: &str,
        made: &Group,
        holds: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let groups = Shelves::of(cx).read(cx).groups();
        self.reveal(Some(&made.id), &groups);
        if let Some(id) = holds {
            let group = Some(made.id.clone());
            let moved = Self::regroup(environment, &Regroup::MoveScreen { id, group }, cx);
            self.tell_failure(moved, cx);
        }
    }
}
