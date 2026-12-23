//! Naming a group in its place in the tree: a new one, or one there is. Enter and leaving the field
//! save the name, Escape does not.
use super::{Tree, drag::Item};
use crate::{
    look::HasLook,
    screens::{
        calls::{Group, Regroup},
        shelves::Shelves,
    },
    ui::{TextStyles, aloud, editing, glowing},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, BoxShadow, Context, Entity, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, ParentElement, Role, SharedString, Styled, Subscription, Window,
    base::input::{InputAccessibility, InputEvent, InputState},
    div, point,
    prelude::*,
    px,
};

/// What gets a name.
#[derive(Clone, Debug, PartialEq)]
pub enum Names {
    /// A group to be, in the group `parent` or at the top of its computer, which the screen `holds`
    /// goes into.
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
    /// The computer it is under, as the lists name one, and the environment whose screens it holds.
    pub computer: SharedString,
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
        [computer, environment]: [SharedString; 2],
        back: Option<FocusHandle>,
        number: usize,
        window: &mut Window,
        cx: &mut Context<T>,
        mut leaves: impl FnMut(&mut T, usize, Leaves, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let name = match &names {
            Names::New { .. } => SharedString::default(),
            Names::Old { name, .. } => name.clone(),
        };
        let field = cx.new(|cx| {
            let field = InputState::new(window, cx);
            field.placeholder("Group name").default_value(name)
        });
        let hears = cx.subscribe_in(&field, window, move |this, field, event, window, cx| {
            let how = match event {
                InputEvent::PressEnter { .. } => Leaves::Entered,
                // Its own menu has the keyboard only for a moment.
                InputEvent::Blur if field.read(cx).has_selection_focus(window, cx) => return,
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
            computer,
            environment,
            back,
            field,
            error: None,
            busy: false,
            number,
            _hears: hears,
        }
    }

    /// Whether it names a new group in `parent`, under `computer`.
    pub fn is_new_in(&self, computer: &str, parent: Option<&SharedString>) -> bool {
        let own = matches!(&self.names, Names::New { parent: own, .. } if own.as_ref() == parent);
        own && self.computer == computer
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

    /// The field, which assistive technology calls `label`.
    pub fn draw(
        &self,
        label: String,
        escapes: impl Fn(&mut Window, &mut App) + 'static,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let focused = self.field.focus_handle(cx).is_focused(window);
        let edge = match (&self.error, focused) {
            (Some(_), _) => look.danger_border,
            (_, true) => look.accent_border,
            _ => look.border_strong,
        };
        self.field.update(cx, |field, _| {
            let read = InputAccessibility::new(Some(Role::TextInput));
            field.set_accessibility(read.with_label(Some(label.into())));
        });
        let ring = BoxShadow {
            color: look.focus_ring,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(2.),
            inset: false,
        };
        let line = look.line(look.text_base);
        let glow = if focused { 1. } else { 0. };
        let field = div()
            .flex()
            .items_center()
            .w_full()
            .h((line + px(10.)).max(px(28.)))
            .px(px(9.))
            .border_1()
            .border_color(edge)
            .rounded(look.radius_sm)
            .bg(look.surface_sunken)
            .when(focused, |field| field.shadow(vec![ring]))
            .line_height(line)
            .child(editing(&self.field, look.text_base, cx));
        let error = self.error.clone().map(|error| {
            div()
                .mt(px(3.))
                .mx(px(2.))
                .mb(px(4.))
                .text_size(look.text_xs)
                .leading(look.leading_normal)
                .text_color(look.danger)
                .id("trouble")
                .role(Role::Alert)
                .child(aloud(error))
        });
        div()
            .flex_1()
            .min_w(px(0.))
            .py(px(1.))
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    escapes(window, cx);
                    cx.stop_propagation();
                }
            })
            .child(glowing(
                &"screens/naming".into(),
                field,
                glow,
                look.radius_sm,
            ))
            .children(error)
            .into_any_element()
    }
}

impl Tree {
    /// Begins to name a group of `environment` under `computer`.
    pub(super) fn name(
        &mut self,
        names: Names,
        [computer, environment]: [SharedString; 2],
        back: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        if let Names::New { parent, .. } = &names {
            let groups = Shelves::of(cx).read(cx).groups();
            self.reveal(&computer, parent.as_deref(), &groups);
        }
        self.named += 1;
        let (of, number) = ([computer, environment], self.named);
        let naming = Naming::new(names, of, back, number, window, cx, Self::commit);
        self.naming = Some(naming);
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
        let (environment, computer) = (naming.environment.clone(), naming.computer.clone());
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
                        tree.wanted = takes.then(|| Item::Group(group).key());
                    }
                    (Ok(grouped), Names::New { holds, .. }) => {
                        tree.naming.take_if(|_| shown);
                        if let Some(made) = grouped.group {
                            tree.made(&environment, &computer, &made, holds, cx);
                            tree.wanted = takes.then(|| Item::Group(made.id).key());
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
        computer: &str,
        made: &Group,
        holds: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let groups = Shelves::of(cx).read(cx).groups();
        self.reveal(computer, Some(&made.id), &groups);
        if let Some(id) = holds {
            let group = Some(made.id.clone());
            let moved = Self::regroup(environment, &Regroup::MoveScreen { id, group }, cx);
            self.tell_failure(moved, cx);
        }
    }
}
