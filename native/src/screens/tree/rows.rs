//! The list as it is drawn, with the rows of the sidebar's other lists: a group with what it holds under
//! its heading, a screen, and what begins a group.
use super::{
    Item, Laid, NAMING, NEW_GROUP, Names, Tree, Zone,
    parts::{lifted, noted},
};
use crate::{
    kit::{self, Child, El, el, ib_of, icon, item},
    model::{HasModel, Place},
    screens::{
        calls::Listed,
        groups::Node,
        menus, over, quiet,
        shelves::{Shelves, Shown},
    },
    ui::{asks_menu, pointed},
};
use gpui_kit::{
    App, Context, CursorStyle, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, SharedString, Styled as _, Window,
    canvas,
};
use std::rc::Rc;

impl Shown {
    /// What tells which computer this is, beside a name: nothing for this one.
    fn beside(&self) -> Option<SharedString> {
        let name = &self.section.computer.name;
        match (self.here, self.online) {
            (true, _) => None,
            (false, true) => Some(name.clone()),
            (false, false) => Some(format!("{name}, offline").into()),
        }
    }
}

impl Tree {
    /// `own`, which stands for `item`, over the others while it is moved.
    fn placed(&self, item: &Item, own: El, cx: &Context<Self>) -> Child {
        match self.moved(item, cx) {
            Some(by) => lifted(own.class_if(self.drag.is_some(), "lifted"), by),
            None => own.into(),
        }
    }

    /// Whether what is dragged would land in `group`, or outside of all.
    fn lands_in(&self, group: Option<&SharedString>) -> bool {
        let over = self.drag.as_ref().and_then(|drag| drag.over.as_ref());
        over.is_some_and(|over| over.as_ref() == group)
    }

    /// The field that names a group, where it stands.
    fn field(
        &self,
        label: String,
        beside: impl IntoIterator<Item = El>,
        cx: &mut Context<Self>,
    ) -> Option<El> {
        let naming = self.naming.as_ref()?;
        let tree = cx.entity();
        let escapes = move |window: &mut Window, cx: &mut App| {
            tree.update(cx, |tree, cx| tree.stop_naming(true, window, cx));
        };
        let field = naming.draw(label, beside, escapes, cx);
        Some(noted(field, &self.laid, |laid, bounds, _| {
            laid.rows.insert(NAMING.into(), bounds);
        }))
    }

    fn names_new_in(&self, parent: Option<&SharedString>) -> bool {
        let naming = self.naming.as_ref();
        naming.is_some_and(|naming| naming.is_new_in(parent))
    }

    /// Gives the row of `item` what its menu and a drag need.
    fn answers(&self, row: El, item: &Item, shown: &Shown, cx: &mut Context<Self>) -> El {
        let (tree, usable) = (cx.entity(), shown.is_usable());
        let (held, asked, by_key) = (item.clone(), item.clone(), item.clone());
        let (asks, keyed) = (tree.clone(), tree.clone());
        row.on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            tree.update(cx, |tree, cx| {
                tree.pressed(held.clone(), usable, event, cx);
            });
        })
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                asks.update(cx, |tree, cx| {
                    tree.open_menu(asked.clone(), Some(pointed(event.position)), window, cx);
                });
            },
        )
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if asks_menu(event) {
                keyed.update(cx, |tree, cx| {
                    tree.open_menu(by_key.clone(), None, window, cx);
                });
                cx.stop_propagation();
            }
        })
    }

    /// A screen. `beside` tells its computer, where nothing around it does.
    fn screen(
        &mut self,
        screen: &Listed,
        beside: Option<SharedString>,
        shown: &Shown,
        cx: &mut Context<Self>,
    ) -> Child {
        let item = Item::Screen(screen.id.clone());
        let (key, place) = (item.key(), screen.place());
        let current = *cx.model().nav.read(cx).place() == place;
        let running = (screen.running > 0).then(|| format!("{} running", screen.running));
        let says = [
            Some(screen.title.to_string()),
            beside.as_ref().map(ToString::to_string),
        ];
        let says: Vec<_> = says.into_iter().flatten().chain(running).collect();
        // What it is for, and in which folder it runs, as the pointer rests on it.
        let folder = (!screen.project.is_empty()).then(|| screen.folder_name());
        let about = [Some(&*screen.description), folder].into_iter().flatten();
        let about: Vec<_> = about.filter(|part| !part.is_empty()).collect();
        let works = screen.running > 0;
        let end = (beside.is_some() || works).then(|| {
            el("span.end")
                .children(beside.map(|beside| el("small").child(beside)))
                .children(works.then(|| el("i.light.work")))
        });
        let (tree, opened) = (cx.entity(), place.clone());
        let face = el("button")
            .key(key.clone())
            .focused_by(&self.handle(&key, cx))
            .title(about.join("\n"))
            .says(says.join(", "))
            .selected(current)
            .child(icon(screen.glyph(), 16.))
            .child(el("span.name").child(el("span").child(screen.title.clone())))
            .children(end)
            .press(move |press, _, cx| {
                if press.event.click_count() == 2 {
                    let nav = cx.model().nav.clone();
                    return nav.update(cx, |nav, cx| nav.used(cx));
                }
                let apart = press.event.modifiers().secondary(cx);
                tree.update(cx, |tree, cx| tree.open_screen(opened.clone(), apart, cx));
            });
        let tree = cx.entity();
        let row = el("div.row")
            .key(SharedString::from(format!("row/{key}")))
            .class_if(current, "on")
            .child(face);
        let row = kit::middle(row, move |_, cx| {
            tree.update(cx, |tree, cx| tree.open_screen(place.clone(), true, cx));
        });
        let row = self.answers(row, &item, shown, cx);
        let row = noted(row, &self.laid, move |laid, bounds, _| {
            laid.rows.insert(key.clone(), bounds);
        });
        self.placed(&item, row, cx)
    }

    /// A group with what it holds, `nested` in another or in none.
    fn group(
        &mut self,
        node: &Node,
        nested: bool,
        shown: &Rc<Shown>,
        cx: &mut Context<Self>,
    ) -> Child {
        let group = node.group.clone();
        let item = Item::Group(group.id.clone());
        let expanded = !self.folded.contains(&group.id);
        let names = self.naming.as_ref();
        let names = names.is_some_and(|naming| naming.renames(&group.id));
        let field = names.then(|| {
            let beside = Self::after(expanded, nested, shown);
            self.field(format!("Rename {}", group.name), beside, cx)
        });
        let heading = match field.flatten() {
            Some(field) => field,
            None => self.heading(node, &item, expanded, nested, shown, cx),
        };
        let mut whole = el("section.group")
            .key(SharedString::from(format!("{}/held", item.key())))
            .role("group")
            .says(group.name.clone())
            .class_if(nested, "nested")
            .class_if(self.lands_in(Some(&group.id)), "takes")
            .child(heading);
        if expanded {
            let names = self.names_new_in(Some(&group.id));
            let field = names.then(|| self.field(format!("New group in {}", group.name), None, cx));
            let field = field.flatten();
            let empty = node.groups.is_empty() && node.screens.is_empty() && field.is_none();
            whole = whole.children(field);
            for node in &node.groups {
                whole = whole.child(self.group(node, true, shown, cx));
            }
            for screen in &node.screens {
                whole = whole.child(self.screen(screen, None, shown, cx));
            }
            whole = whole.children(empty.then(|| quiet("status", "Empty").class("in-group")));
        }
        let id = group.id;
        let whole = noted(whole, &self.laid, move |laid: &mut Laid, _, bounds| {
            laid.zones.push(Zone {
                group: Some(id.clone()),
                bounds,
            });
        });
        self.placed(&item, whole, cx)
    }

    /// What stands after the name of a group: the computer it is on, and whether it is folded.
    fn after(expanded: bool, nested: bool, shown: &Shown) -> impl Iterator<Item = El> + use<> {
        // One in another is on the computer that has.
        let beside = shown.beside().filter(|_| !nested);
        let turn = icon("chevron-right", 13.).class("turn");
        let beside = beside.map(|beside| el("small").child(beside)).into_iter();
        beside.chain([turn.class_if(expanded, "down")])
    }

    /// The heading of a group, which folds what it holds.
    fn heading(
        &mut self,
        node: &Node,
        item: &Item,
        expanded: bool,
        nested: bool,
        shown: &Shown,
        cx: &mut Context<Self>,
    ) -> El {
        let (group, key) = (node.group.clone(), item.key());
        let beside = shown.beside().filter(|_| !nested);
        let says = [
            Some(group.name.to_string()),
            beside.as_ref().map(ToString::to_string),
        ];
        let says: Vec<_> = says.into_iter().flatten().collect();
        let (tree, folds) = (cx.entity(), group.id.clone());
        let face = el("button.fold")
            .key(key.clone())
            .focused_by(&self.handle(&key, cx))
            .expanded(expanded)
            .title(node.path.join(" › "))
            .says(says.join(", "))
            .child(icon("folder", 15.))
            .child(el("span").child(group.name.clone()))
            .children(Self::after(expanded, nested, shown))
            .press(move |_, _, cx| tree.update(cx, |tree, cx| tree.fold(&folds, cx)));
        let more = ib_of("ellipsis", 14., "Group")
            .class("act")
            .key(SharedString::from(format!("{key}/more")))
            .says(format!("Actions for {}", group.name))
            .keeps_press()
            .press(move |press, window, cx| {
                let group = group.clone();
                kit::menu("screengroup", press).label("Group").ends().open(
                    move |_, cx| menus::of_item(&Item::Group(group.id.clone()), cx),
                    window,
                    cx,
                );
            });
        let header = self.answers(el("header").child(face).child(more), item, shown, cx);
        noted(header, &self.laid, move |laid, bounds, _| {
            laid.rows.insert(key.clone(), bounds);
        })
    }

    /// What begins a group outside of all others, on the computer its reader chooses where more than one
    /// keeps screens. Or the field that names it.
    fn new_group(&mut self, all: &[Rc<Shown>], cx: &mut Context<Self>) -> Option<El> {
        if self.names_new_in(None) {
            return self.field("New group".into(), None, cx);
        }
        let on = all.iter().filter(|shown| shown.groups);
        let on: Vec<(SharedString, SharedString, bool)> = on
            .filter_map(|shown| {
                let name = shown.section.computer.name.clone();
                Some((shown.environment.clone()?, name, shown.online))
            })
            .collect();
        if on.is_empty() {
            return None;
        }
        let begins = |environment: SharedString| {
            let tree = cx.entity();
            move |window: &mut Window, cx: &mut gpui_kit::App| {
                let names = Names::New {
                    parent: None,
                    holds: None,
                };
                let environment = environment.clone();
                tree.update(cx, |tree, cx| tree.name(names, environment, window, cx));
            }
        };
        let usable = on.iter().any(|(_, _, online)| *online);
        let first = begins(on[0].0.clone());
        let list: Vec<_> = on
            .iter()
            .map(|(environment, name, online)| {
                (name.clone(), *online, Rc::new(begins(environment.clone())))
            })
            .collect();
        let button = el("button.older")
            .key(NEW_GROUP)
            .focused_by(&self.handle(&NEW_GROUP.into(), cx))
            .disabled(!usable)
            .child(icon("plus", 14.))
            .child("New group")
            .press(move |press, window, cx| {
                if list.len() == 1 {
                    return first(window, cx);
                }
                let list = list.clone();
                kit::menu("newgroup", press).label("New group").open(
                    move |_, _| {
                        let on = list.iter().map(|(name, online, begins)| {
                            let begins = begins.clone();
                            let on = item(name.clone()).icon("laptop").off(!online);
                            on.press(move |window, cx| begins(window, cx)).into()
                        });
                        std::iter::once(over("New group on").into())
                            .chain(on)
                            .collect()
                    },
                    window,
                    cx,
                );
            });
        Some(noted(button, &self.laid, |laid, bounds, _| {
            laid.rows.insert(NEW_GROUP.into(), bounds);
        }))
    }
}

impl Listed {
    /// Where the window shows it.
    fn place(&self) -> Place {
        Place::Screen {
            environment: self.environment_id.clone(),
            id: self.id.clone(),
        }
    }
}

impl Render for Tree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shelves = Shelves::of(cx);
        let all = shelves.read(cx).tree(cx);
        let all: Vec<Rc<Shown>> = all.into_iter().map(Rc::new).collect();
        self.keep_menu(window, cx);
        self.drag_on(window, cx);
        *self.laid.borrow_mut() = Laid::default();
        // The groups of every computer by name, and then the screens in none, the newest first.
        let mut groups: Vec<_> = all
            .iter()
            .flat_map(|shown| shown.section.groups.iter().map(move |node| (shown, node)))
            .collect();
        groups.sort_by(|(_, one), (_, other)| {
            crate::format::by_name_and_number(&one.group.name, &other.group.name)
        });
        let mut screens: Vec<_> = all
            .iter()
            .flat_map(|shown| shown.section.screens.iter().map(move |own| (shown, own)))
            .collect();
        screens.sort_by(|(_, one), (_, other)| other.updated_at.cmp(&one.updated_at));
        let groups: Vec<Child> = groups
            .into_iter()
            .map(|(shown, node)| self.group(node, false, shown, cx))
            .collect();
        let screens: Vec<Child> = screens
            .into_iter()
            .map(|(shown, screen)| self.screen(screen, shown.beside(), shown, cx))
            .collect();
        let new = self.new_group(&all, cx);
        let tree = cx.entity();
        let wants = self.wanted.is_some();
        let settles = cx.weak_entity();
        let follows = canvas(
            move |_, window, cx| {
                if wants {
                    let settles = settles.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = settles.update(cx, |tree, cx| tree.settle(window, cx));
                    });
                }
            },
            move |_, _, window, cx| {
                if tree.read(cx).drag.is_some() {
                    window.set_window_cursor_style(CursorStyle::ClosedHand);
                }
                let held = |tree: &Tree| tree.press.is_some() || tree.drag.is_some();
                let moves = tree.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && held(moves.read(cx)) {
                        moves.update(cx, |tree, cx| tree.pointer(event.position, cx));
                    }
                });
                let ends = tree.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && held(ends.read(cx)) {
                        ends.update(cx, |tree, cx| tree.let_go(true, cx));
                    }
                });
            },
        );
        el("div")
            .key("screens/list")
            .class_if(self.lands_in(None), "takes-all")
            .children(groups)
            .children((!screens.is_empty()).then(|| el("section.group").children(screens)))
            .children(new)
            .still(follows.absolute())
    }
}
