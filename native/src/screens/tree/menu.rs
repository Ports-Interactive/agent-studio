//! The menu of a screen or a group in the tree (ScreenTreeMenu.svelte): what it can do, and the places
//! it can move to, its computer's top and each group there, the one it is in checked. It opens at the
//! pointer, or under the row from the keyboard.
use super::{OpenMenu, Subject, Tree, naming::Names, scrolled};
use crate::{
    look::HasLook,
    motion::{entering, fading},
    screens::{
        groups::{self, Destination, group_of, parent_of},
        shelves::{Shelves, Shown},
    },
    ui::{
        Held, TextStyles, Touchable, aloud, faded, icon, layered, measured, name_of, part,
        placed_at, scroll_box, stepped,
    },
};
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, FocusHandle, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Point, RenderOnce, Role, ScrollHandle, SharedString, Styled, Window,
    div, point, prelude::*, px,
};
use std::rc::Rc;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
/// Moves what the menu is of into a group, or to the top of its computer where that is none.
type Choose = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
/// Closes the menu. The keyboard goes back to its row where that is asked.
type Close = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Something the menu does.
#[derive(Clone)]
pub struct Action {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub act: Act,
}

/// An open menu: where it opened, and the line the keyboard stands on.
pub struct Opened {
    pub at: Point<Pixels>,
    pub focus: FocusHandle,
    current: Option<usize>,
    scroll: ScrollHandle,
}

impl Opened {
    pub fn new(at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            at,
            focus,
            current: None,
            scroll: ScrollHandle::new(),
        }
    }
}

#[derive(IntoElement)]
pub struct TreeMenu {
    pub opened: Entity<Opened>,
    /// What it is of.
    pub name: SharedString,
    pub actions: Vec<Action>,
    pub places: Vec<Destination>,
    /// The group it is in now, or none at the top.
    pub within: Option<SharedString>,
    /// The places stand before the actions, as a screen's do.
    pub places_first: bool,
    pub choose: Choose,
    pub close: Close,
}

/// A line of the menu.
struct Line {
    id: SharedString,
    name: SharedString,
    icon: &'static str,
    /// How far in it stands, as what lies within another does.
    depth: usize,
    /// It is where the thing is now, which cannot be chosen: none where it is no place.
    here: Option<bool>,
    act: Act,
}

const ID: &str = "screens/menu";

impl TreeMenu {
    fn lines(&self) -> (Vec<Line>, Vec<Line>) {
        let actions = self.actions.iter().map(|action| Line {
            id: action.id.into(),
            name: action.name.into(),
            icon: action.icon,
            depth: 0,
            here: None,
            act: {
                let (act, close) = (action.act.clone(), self.close.clone());
                Rc::new(move |window, cx| {
                    close(false, window, cx);
                    act(window, cx);
                })
            },
        });
        let places = self.places.iter().enumerate().map(|(at, place)| {
            let (choose, close) = (self.choose.clone(), self.close.clone());
            let group = place.group.clone();
            Line {
                id: format!("to/{}", group.as_deref().unwrap_or("top")).into(),
                name: place.name.clone(),
                icon: if at == 0 { "laptop" } else { "folder" },
                depth: place.depth,
                here: Some(place.group == self.within),
                act: Rc::new(move |window, cx| {
                    close(false, window, cx);
                    choose(group.clone(), window, cx);
                }),
            }
        });
        (actions.collect(), places.collect())
    }
}

impl RenderOnce for TreeMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let id = ElementId::from(ID);
        let (actions, places) = self.lines();
        let (at, focus, current, scroll) = {
            let opened = self.opened.read(cx);
            let scroll = opened.scroll.clone();
            (opened.at, opened.focus.clone(), opened.current, scroll)
        };
        let count = actions.len();
        let (first, second) = match self.places_first {
            true => (places, actions),
            false => (actions, places),
        };
        // The places stand under a word of their own, and a line parts them from the actions.
        let heads = if self.places_first { 0 } else { first.len() };
        let parts = first.len();
        let lines: Vec<Line> = first.into_iter().chain(second).collect();
        let usable: Vec<bool> = lines.iter().map(|line| line.here != Some(true)).collect();
        // The first that can be used has the keyboard as the menu opens.
        let current = current.or_else(|| usable.iter().position(|usable| *usable));
        let by_key = window.last_input_was_keyboard();
        let mut rows = Vec::with_capacity(lines.len() + 2);
        for (at, line) in lines.iter().enumerate() {
            if at == parts && count > 0 && parts > 0 {
                let rule = div().flex_none().h(px(1.)).mx(px(4.)).my(px(5.));
                rows.push(rule.bg(look.border).into_any_element());
            }
            if at == heads {
                let head = div()
                    .flex_none()
                    .px(px(9.))
                    .pt(px(6.))
                    .pb(px(4.))
                    .sized(look.text_xs, &look)
                    .weight(500.)
                    .text_color(look.text_faint)
                    .child(aloud("Move to"));
                rows.push(head.into_any_element());
            }
            let here = line.here == Some(true);
            let held = Held::new(part(&id, line.id.clone()), None, !here, window, cx);
            let lit = held.hovered() || (by_key && current == Some(at) && !here);
            let ground = look.active.opacity(if lit { 1. } else { 0. });
            let ground = fading(&held.id, "background", ground, window, cx);
            let ink = if here { look.text_secondary } else { look.text };
            let act = line.act.clone();
            let row = div()
                .id(held.id.clone())
                .touches(&held.touch)
                .role(match line.here {
                    Some(_) => Role::MenuItemRadio,
                    None => Role::MenuItem,
                })
                .aria_label(line.name.clone())
                .when_some(line.here, |row, here| row.aria_toggled(here.into()))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .w_full()
                .min_h(px(32.))
                .pl(px(9. + line.depth as f32 * 14.))
                .pr(px(9.))
                .py(px(6.))
                .gap(px(9.))
                .rounded(look.radius_sm)
                .bg(ground)
                .text_color(ink)
                .sized(look.text_base, &look)
                .map(|row| match here {
                    true => row.cursor_not_allowed(),
                    false => row
                        .cursor_pointer()
                        .on_click(move |_, window, cx| act(window, cx)),
                })
                .child(icon(line.icon, 15.).color(look.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .one_line()
                        .child(line.name.clone()),
                )
                .when(here, |row| {
                    row.child(icon("check", 14.).color(look.accent_text))
                });
            rows.push(measured(name_of(&held.id), row).into_any_element());
        }
        let keys = {
            let (opened, close) = (self.opened.clone(), self.close.clone());
            let acts: Vec<Act> = lines.iter().map(|line| line.act.clone()).collect();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = event.keystroke.key.as_str();
                match key {
                    "escape" | "tab" => close(true, window, cx),
                    "enter" | "space" => {
                        if let Some(act) = current.and_then(|at| acts.get(at)).cloned() {
                            act(window, cx);
                        }
                    }
                    _ => match stepped(key, current, &usable) {
                        Some(to) => opened.update(cx, |opened, cx| {
                            opened.current = Some(to);
                            // The word over the places and the line between come before it.
                            let above = usize::from(to >= heads);
                            let above = above + usize::from(to >= parts && count > 0 && parts > 0);
                            opened.scroll.scroll_to_item(to + above);
                            cx.notify();
                        }),
                        None => return,
                    },
                }
                cx.stop_propagation();
            }
        };
        let outside = self.close.clone();
        let most = window.viewport_size();
        // Within its border and its own room.
        let around = px(12.);
        let panel = div()
            .id(id.clone())
            .occlude()
            .track_focus(&focus)
            .role(Role::Menu)
            .aria_label(format!("Actions for {}", self.name))
            .on_key_down(keys)
            .on_mouse_down_out(move |_, window, cx| outside(false, window, cx))
            .w(look.text_px(230.).min(most.width - px(16.)))
            .p(px(5.))
            .border_1()
            .border_color(look.border_strong)
            .rounded(look.radius_lg)
            .bg(look.surface_overlay)
            .shadow(look.shadow_lg.clone())
            .text_color(look.text)
            .child(
                scroll_box("screens/menu/scroll")
                    .track(&scroll)
                    .max_h(most.height - px(16.) - around)
                    .children(rows),
            );
        let shown = entering(&id, look.duration_fast, window, cx);
        let panel = faded(layered(panel), shown).reaching(px(120.));
        placed_at(id, at, panel.into_any_element())
    }
}

/// Where a menu opens from the keyboard: under the row, a little in.
pub fn under(row: gpui_kit::Bounds<Pixels>) -> Point<Pixels> {
    point(row.left() + px(12.), row.bottom())
}

impl Tree {
    /// Opens the menu of `of` at the pointer, or under its row.
    pub(super) fn open_menu(
        &mut self,
        of: Subject,
        shown: &Shown,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.press = None;
        if !shown.is_usable() {
            return;
        }
        let row = || {
            let laid = self.laid.borrow();
            laid.rows.get(&of.item().key()).copied().map(under)
        };
        let Some(at) = at.or_else(row) else { return };
        self.menu = Some(OpenMenu {
            of,
            computer: shown.section.computer.clone(),
            opened: cx.new(|cx| Opened::new(at, window, cx)),
            scrolled: scrolled(cx),
            window: window.viewport_size(),
        });
        cx.notify();
    }

    fn close_menu(&mut self, gives_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else { return };
        if gives_back {
            let handle = self.handle(&menu.of.item().key(), cx);
            handle.focus(window, cx);
        }
        cx.notify();
    }

    /// The open menu, as it is drawn.
    pub(super) fn offered(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<TreeMenu> {
        // It closes as the list goes on beneath it, and as the window gets another size.
        let now = (scrolled(cx), window.viewport_size());
        self.menu
            .take_if(|menu| (menu.scrolled, menu.window) != now);
        let menu = self.menu.as_ref()?;
        let (of, computer, opened) = (menu.of.clone(), menu.computer.clone(), menu.opened.clone());
        let groups = Shelves::of(cx).read(cx).groups();
        let environment = of.environment().clone();
        let (name, moving, within) = match &of {
            Subject::Screen(screen) => (&screen.title, None, group_of(&groups, screen)),
            Subject::Group(group) => (&group.name, Some(&*group.id), parent_of(&groups, group)),
        };
        let places = groups::destinations(&groups, &environment, computer.name.clone(), moving);
        let item = of.item();
        let back = self.handle(&item.key(), cx);
        let begins = |names: Names, id: &'static str, name: &'static str, icon: &'static str| {
            let of = [computer.id.clone(), environment.clone()];
            let (tree, back) = (cx.weak_entity(), back.clone());
            Action {
                id,
                name,
                icon,
                act: Rc::new(move |window, cx| {
                    let (names, of, back) = (names.clone(), of.clone(), Some(back.clone()));
                    let _ = tree.update(cx, |tree, cx| tree.name(names, of, back, window, cx));
                }),
            }
        };
        let actions = match &of {
            Subject::Screen(screen) => vec![begins(
                Names::New {
                    parent: within.clone(),
                    holds: Some(screen.id.clone()),
                },
                "new",
                "New group with this screen",
                "folder-plus",
            )],
            Subject::Group(group) => {
                let new = Names::New {
                    parent: Some(group.id.clone()),
                    holds: None,
                };
                let old = Names::Old {
                    group: group.id.clone(),
                    name: group.name.clone(),
                };
                let ungroups = {
                    let (tree, group) = (cx.weak_entity(), group.clone());
                    let computer = computer.id.clone();
                    Rc::new(move |_: &mut Window, cx: &mut App| {
                        let _ = tree.update(cx, |tree, cx| tree.ungroup(&computer, &group, cx));
                    })
                };
                vec![
                    begins(new, "new", "New group inside", "folder-plus"),
                    begins(old, "rename", "Rename", "pencil-line"),
                    Action {
                        id: "ungroup",
                        name: "Ungroup",
                        icon: "ungroup",
                        act: ungroups,
                    },
                ]
            }
        };
        let (chooses, closes) = (cx.weak_entity(), cx.weak_entity());
        Some(TreeMenu {
            opened,
            name: name.clone(),
            actions,
            places,
            within,
            places_first: matches!(of, Subject::Screen(_)),
            choose: Rc::new(move |into, _, cx| {
                let _ = chooses.update(cx, |tree, cx| {
                    tree.move_into(&computer.id, &item, into, true, cx);
                });
            }),
            close: Rc::new(move |gives_back, window, cx| {
                let _ = closes.update(cx, |tree, cx| tree.close_menu(gives_back, window, cx));
            }),
        })
    }
}
