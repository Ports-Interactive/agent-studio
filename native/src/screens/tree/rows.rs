//! The tree as it is drawn: each computer with its groups, a group with what it holds, and the screens,
//! in the measures of the sidebar's other lists (`.computer-group-row`, `.folder-group-row` and
//! `.conversation-item` in styles.css).
use super::{
    Item, Laid, Subject, Tree, Zone, fold_of,
    naming::Names,
    parts::{Heading, Lifted, heading_row, new_group, notes, takes},
};
use crate::{
    look::HasLook,
    model::{HasModel, Place},
    motion::fading,
    screens::{
        calls::Listed,
        groups::Node,
        shelves::{Shelves, Shown},
    },
    ui::{
        Held, Hinted, TextStyles, Touchable, asks_menu, cut, icon, part, pointed, ringed, spinner,
        touch,
    },
};
use gpui_kit::{
    AnyElement, App, BoxShadow, Context, CursorStyle, Div, FocusHandle, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render, Role,
    SharedString, Styled, Window, canvas, div, point, prelude::*, px,
};
use std::rc::Rc;

/// How far in what a group holds stands.
const INDENT: f32 = 16.;

/// What a computer's heading is called among the things of the tree.
pub fn computer_key(id: &str) -> SharedString {
    format!("computer:{id}").into()
}

impl Tree {
    /// What `item` is drawn in: over the others while it is moved.
    fn placed(&self, item: &Item, drawn: Div, cx: &App) -> AnyElement {
        let Some(by) = self.moved(item, cx) else {
            return drawn.into_any_element();
        };
        let look = cx.look();
        let held = self.drag.is_some();
        let edge = BoxShadow {
            color: look.border_strong,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: false,
        };
        let drawn = drawn.when(held, |drawn| {
            // The last is drawn over the others.
            let mut shadows = look.shadow_md.clone();
            shadows.push(edge);
            drawn
                .rounded(look.radius_sm)
                .bg(look.surface_overlay)
                .shadow(shadows)
        });
        let child = Some(drawn.into_any_element());
        Lifted { child, by }.into_any_element()
    }

    /// Whether the pointer points at `item`, or at what cannot be carried, which lies `under` it: it
    /// holds on to what it carries, and points at nothing else meanwhile.
    fn points_at(&self, item: Option<&Item>, under: bool) -> bool {
        match &self.drag {
            Some(drag) => item == Some(&drag.press.item),
            None => under,
        }
    }

    /// Whether what is dragged would land in `group` of `computer`.
    fn lands_in(&self, computer: &str, group: Option<&SharedString>) -> bool {
        self.drag.as_ref().is_some_and(|drag| {
            drag.press.computer == computer && drag.over.as_ref().map(Option::as_ref) == Some(group)
        })
    }

    /// The field that names a group, where it stands.
    fn field(&self, label: String, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let naming = self.naming.as_ref()?;
        let escapes = cx.listener(|tree, _: &(), window, cx| tree.stop_naming(true, window, cx));
        Some(naming.draw(
            label,
            move |window, cx| escapes(&(), window, cx),
            window,
            cx,
        ))
    }

    fn names_new_in(&self, computer: &str, parent: Option<&SharedString>) -> bool {
        let naming = self.naming.as_ref();
        naming.is_some_and(|naming| naming.is_new_in(computer, parent))
    }

    /// Gives what stands for `of` what its menu and a drag need.
    fn handles(
        &self,
        row: gpui_kit::Stateful<Div>,
        of: Subject,
        shown: &Rc<Shown>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let (asked, by_key) = ((of.clone(), shown.clone()), (of.clone(), shown.clone()));
        let (item, pressed) = (of.item(), shown.clone());
        row.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |tree, event: &MouseDownEvent, _, cx| {
                tree.pressed(item.clone(), &pressed, event, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |tree, event: &MouseDownEvent, window, cx| {
                let (of, shown) = (asked.0.clone(), &asked.1);
                tree.open_menu(of, shown, Some(pointed(event.position)), window, cx);
                cx.stop_propagation();
            }),
        )
        .on_key_down(cx.listener(move |tree, event: &KeyDownEvent, window, cx| {
            if asks_menu(event) {
                tree.open_menu(by_key.0.clone(), &by_key.1, None, window, cx);
                cx.stop_propagation();
            }
        }))
    }

    fn screen(
        &mut self,
        screen: &Listed,
        shown: &Rc<Shown>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let place = cx.model().nav.read(cx).place();
        let current = matches!(place, Place::Screen { id, .. } if *id == screen.id);
        let item = Item::Screen(screen.id.clone());
        let key = item.key();
        let handle = self.handle(&key, cx);
        let held = Held::new(key.clone(), Some(&handle), true, window, cx);
        let hovered = self.points_at(Some(&item), held.hovered());
        let ground = match (current, hovered) {
            (true, _) => look.selected,
            (_, true) => look.hover,
            _ => look.hover.opacity(0.),
        };
        let ground = fading(&held.id, "background", ground, window, cx);
        let ink = match current || hovered {
            true => look.text,
            false => look.text_secondary,
        };
        let ink = fading(&held.id, "color", ink, window, cx);
        let running = (screen.running > 0).then(|| format!("{} running", screen.running));
        let says = [
            Some(screen.title.to_string()),
            Some(screen.description.to_string()),
            Some(screen.folder_name().to_owned()),
            running.clone(),
        ];
        let says = says.into_iter().flatten().filter(|part| !part.is_empty());
        let mark = icon("layout-dashboard", 13.).color(match current {
            true => look.accent_strong,
            false => look.text_faint,
        });
        let bar = || {
            div()
                .absolute()
                .left_0()
                .top(gpui_kit::relative(0.5))
                .mt(px(-8.))
                .w(px(3.))
                .h(px(16.))
                .rounded_full()
                .bg(look.accent_strong)
        };
        let row = div()
            .id(held.id.clone())
            .touches(&held.touch)
            .track_focus(&handle)
            .role(Role::Button)
            .aria_label(match &running {
                Some(running) => format!("{}, {running}", screen.title),
                None => screen.title.to_string(),
            })
            .when(current, |row| row.aria_selected(true))
            .hint(says.collect::<Vec<_>>().join(" · "))
            .relative()
            .w_full()
            .h((look.line(look.text_base) + px(10.)).max(px(30.)))
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(15.) + look.control_px(14.))
            .pr(px(10.))
            .rounded(look.radius_sm)
            .bg(ground)
            .text_color(ink)
            .sized(look.text_base, &look)
            .weight(if current { 500. } else { 400. })
            .cursor_pointer()
            .on_click({
                let screen = screen.clone();
                cx.listener(move |tree, _, _, cx| tree.open_screen(&screen, cx))
            })
            .when(current, |row| row.child(bar()))
            .child(
                div()
                    .absolute()
                    .left(px(10.))
                    .top(gpui_kit::relative(0.5))
                    .mt(-look.control_px(6.5))
                    .child(mark),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(cut(screen.title.clone())),
            )
            .when(running.is_some(), |row| {
                row.child(spinner(12., look.accent_strong, cx))
            });
        let row = self.handles(row, Subject::Screen(screen.clone()), shown, cx);
        let row = ringed(row, &held, look.radius_sm);
        let noted = notes(&self.laid, move |laid, bounds, _| {
            laid.rows.insert(key, bounds);
        });
        let whole = div()
            .relative()
            .flex()
            .child(div().flex_1().min_w(px(0.)).child(row));
        self.placed(&item, whole.child(noted), cx)
    }

    /// The screens under a heading, a hair apart.
    fn screens(
        &mut self,
        screens: &[Listed],
        below: f32,
        shown: &Rc<Shown>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let rows = screens.iter();
        let rows: Vec<_> = rows
            .map(|screen| self.screen(screen, shown, window, cx))
            .collect();
        (!rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .mt(px(1.))
                .mb(px(below))
                .children(rows)
                .into_any_element()
        })
    }

    fn group(
        &mut self,
        node: &Node,
        first: bool,
        shown: &Rc<Shown>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let computer = shown.section.computer.id.clone();
        let group = node.group.clone();
        let item = Item::Group(group.id.clone());
        let key = item.key();
        let fold = fold_of(&computer, Some(&group.id));
        let expanded = self.searches() || !self.is_folded(&fold);
        let names = self.naming.as_ref();
        let names = names.is_some_and(|naming| naming.renames(&group.id));
        let heading = if names {
            let field = self.field(format!("Rename {}", group.name), window, cx);
            div().relative().flex().items_center().children(field)
        } else {
            self.group_heading(node, &key, &fold, expanded, shown, window, cx)
        };
        let id = group.id.clone();
        let zone = {
            let (computer, group) = (computer.clone(), Some(id.clone()));
            notes(&self.laid, move |laid, _, bounds| {
                laid.zones.push(Zone {
                    computer,
                    group,
                    bounds,
                });
            })
        };
        let within = expanded.then(|| {
            let names = self.names_new_in(&computer, Some(&id));
            let field = names.then(|| {
                let label = format!("New group in {}", group.name);
                self.field(label, window, cx)
            });
            let groups = node.groups.iter().enumerate();
            let groups: Vec<_> = groups
                .map(|(at, node)| self.group(node, at == 0, shown, window, cx))
                .collect();
            let screens = self.screens(&node.screens, 2., shown, window, cx);
            div()
                .ml(px(INDENT))
                .children(field.flatten())
                .children(groups)
                .children(screens)
        });
        let lands = self.lands_in(&computer, Some(&id));
        let whole = div().relative().when(!first, |whole| whole.mt(px(1.)));
        let whole = takes(whole, lands, cx)
            .child(zone)
            .child(heading)
            .children(within);
        div()
            .id(part(&key.into(), "held"))
            .role(Role::Group)
            .aria_label(group.name.clone())
            .child(self.placed(&item, whole, cx))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn group_heading(
        &mut self,
        node: &Node,
        key: &SharedString,
        fold: &SharedString,
        expanded: bool,
        shown: &Rc<Shown>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let group = &node.group;
        let handle = self.handle(key, cx);
        let held = Held::new(key.clone(), Some(&handle), true, window, cx);
        let new = part(&held.id, "new");
        let over_new = touch(&new, window, cx).read(cx).hovered;
        let own = self.points_at(Some(&Item::Group(group.id.clone())), held.hovered());
        let hovered = own || self.points_at(None, over_new && shown.is_usable());
        let radius = cx.look().radius_sm;
        let ring = Held::new(key.clone(), Some(&handle), true, window, cx);
        let heading = Heading {
            held,
            name: group.name.clone(),
            hint: node.path.join(" › ").into(),
            expanded,
            own,
            hovered,
            group: true,
            offline: false,
        };
        let toggle = heading.draw(window, cx).on_click({
            let fold = fold.clone();
            cx.listener(move |tree, _, _, cx| tree.fold(&fold, cx))
        });
        let toggle = self.handles(toggle, Subject::Group(group.clone()), shown, cx);
        let button = shown.is_usable().then(|| {
            let of = [
                shown.section.computer.id.clone(),
                group.environment_id.clone(),
            ];
            let parent = Some(group.id.clone());
            let begins = self.begins(
                Names::New {
                    parent,
                    holds: None,
                },
                of,
                cx,
            );
            let name = format!("New group in {}", group.name);
            new_group(new, name, [hovered || !expanded, true], begins, window, cx)
        });
        let key = key.clone();
        let noted = notes(&self.laid, move |laid, bounds, _| {
            laid.rows.insert(key, bounds);
        });
        heading_row(ringed(toggle, &ring, radius), button).child(noted)
    }

    /// What New group does for `names`.
    fn begins(
        &self,
        names: Names,
        of: [SharedString; 2],
        cx: &Context<Self>,
    ) -> impl Fn(FocusHandle, &mut Window, &mut App) + use<> {
        let tree = cx.weak_entity();
        move |back, window, cx| {
            let (names, of) = (names.clone(), of.clone());
            let _ = tree.update(cx, |tree, cx| tree.name(names, of, Some(back), window, cx));
        }
    }

    fn computer(
        &mut self,
        shown: &Rc<Shown>,
        first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let computer = shown.section.computer.clone();
        let key = computer_key(&computer.id);
        let fold = fold_of(&computer.id, None);
        let expanded = self.searches() || !self.is_folded(&fold);
        let handle = self.handle(&key, cx);
        let held = Held::new(key.clone(), Some(&handle), true, window, cx);
        let ring = Held::new(key.clone(), Some(&handle), true, window, cx);
        let new = part(&held.id, "new");
        let grows = shown.environment.clone().filter(|_| shown.groups);
        let over_new = grows.is_some() && touch(&new, window, cx).read(cx).hovered;
        let own = self.points_at(None, held.hovered());
        let hovered = own || self.points_at(None, over_new);
        let radius = cx.look().radius_sm;
        let heading = Heading {
            held,
            name: computer.name.clone(),
            hint: computer.name.clone(),
            expanded,
            own,
            hovered,
            group: false,
            offline: !shown.online,
        };
        let folds = fold.clone();
        let toggle = heading
            .draw(window, cx)
            .on_click(cx.listener(move |tree, _, _, cx| tree.fold(&folds, cx)));
        let button = grows.map(|environment| {
            let names = Names::New {
                parent: None,
                holds: None,
            };
            let begins = self.begins(names, [computer.id.clone(), environment], cx);
            let name = format!("New group on {}", computer.name);
            let shows = [hovered || !expanded, shown.online];
            new_group(new, name, shows, begins, window, cx)
        });
        let noted = notes(&self.laid, {
            let key = key.clone();
            move |laid, bounds, _| {
                laid.rows.insert(key, bounds);
            }
        });
        let heading = heading_row(ringed(toggle, &ring, radius), button).child(noted);
        let zone = {
            let computer = computer.id.clone();
            notes(&self.laid, move |laid, _, bounds| {
                laid.zones.push(Zone {
                    computer,
                    group: None,
                    bounds,
                });
            })
        };
        let names = expanded && self.names_new_in(&computer.id, None);
        let field = names.then(|| {
            let label = format!("New group on {}", computer.name);
            self.field(label, window, cx)
        });
        let nodes = shown.section.groups.iter().enumerate();
        let groups: Vec<_> = nodes
            .filter(|_| expanded)
            .map(|(at, node)| self.group(node, at == 0, shown, window, cx))
            .collect();
        let screens = shown.section.screens.iter().filter(|_| expanded).cloned();
        let screens: Vec<Listed> = screens.collect();
        let screens = self.screens(&screens, 4., shown, window, cx);
        let lands = self.lands_in(&computer.id, None);
        let whole = div().relative().when(!first, |whole| whole.mt(px(14.)));
        let whole = takes(whole, lands, cx)
            .child(zone)
            .child(heading)
            .children(field.flatten())
            .children(groups)
            .children(screens);
        div()
            .id(part(&key.into(), "screens"))
            .role(Role::Group)
            .aria_label(format!("{} screens", computer.name))
            .child(whole)
            .into_any_element()
    }
}

impl Render for Tree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shelves = Shelves::of(cx);
        let sections = shelves.read(cx).tree(&self.search, cx);
        self.drag_on(window, cx);
        *self.laid.borrow_mut() = Laid::default();
        let sections = sections.into_iter().map(Rc::new).enumerate();
        let sections: Vec<_> = sections
            .map(|(at, shown)| self.computer(&shown, at == 0, window, cx))
            .collect();
        let menu = self.offered(window, cx);
        let tree = cx.entity();
        let follows = canvas(
            |_, _, _| {},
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
        let settles = cx.weak_entity();
        let wants = self.wanted.is_some();
        let settle = canvas(
            move |_, window, cx| {
                if wants {
                    let settles = settles.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = settles.update(cx, |tree, cx| tree.settle(window, cx));
                    });
                }
            },
            |_, _, _, _| {},
        );
        div()
            .relative()
            .children(sections)
            .child(follows.absolute())
            .child(settle.absolute())
            .children(menu)
    }
}
