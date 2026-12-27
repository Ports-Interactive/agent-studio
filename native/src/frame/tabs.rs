//! The places that are open, as tabs above the page. Whatever is gone to takes the room of the one that
//! shows, as long as nobody asked for a tab of its own or for that one to stay (`Nav`); the middle
//! button closes one, and a drag moves it among the others.
use super::{Fit, window_keys};
use crate::{
    composer, customize, frame,
    kit::{Child, El, el, ib, icon, item, menu_here, print, standing},
    look::{
        self, HasLook,
        arranged::{Row, SideKind},
    },
    model::{HasModel, Place, Start, Tab},
    panel, screens, sidebar,
    ui::{Drags as _, made_of},
    workflows,
};
use gpui_kit::{
    App, Bounds, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled as _, Window, canvas, px,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// How a tab shows its place: a mark, a name and what it does.
struct Shows {
    mark: Child,
    name: SharedString,
    end: Option<Child>,
}

fn shows(place: &Place, cx: &mut App) -> Shows {
    let plain = |name: &str, own: &str| Shows {
        mark: icon(own, 15.).into(),
        name: name.to_owned().into(),
        end: None,
    };
    // A workflow that shows the chat that makes it is still that workflow.
    if let Some(id) = workflows::made_at(place, cx) {
        return shows(&Place::Workflow(id), cx);
    }
    match place {
        Place::Chat(id) => {
            let row = cx.model().workspace.read(cx).row(id).cloned();
            let Some(row) = row else {
                return plain("Gone", "message-circle");
            };
            let account = cx.own().row.account;
            let used = sidebar::used(&row, &row, cx);
            let mark = match sidebar::is_comparison(id, cx) {
                true => icon("columns-3", 15.),
                false => print(&used.mark, 16., used.account.filter(|_| account)),
            };
            let end = sidebar::light_of(id, cx).draw();
            Shows {
                mark: mark.into(),
                name: row.title.clone(),
                end: end.map(Into::into),
            }
        }
        Place::Workflow(id) => Shows {
            mark: icon(workflows::icon_of(id, cx), 15.).into(),
            name: workflows::name(id, cx),
            end: sidebar::flow_light_of(id, cx).draw().map(Into::into),
        },
        Place::Screen { id, .. } => Shows {
            mark: icon(&screens::icon_of(id, cx), 15.).into(),
            name: Some(screens::title(id, cx))
                .filter(|name| !name.is_empty())
                .unwrap_or("Screen".into()),
            end: screens::works(id, cx).then(|| el("i.light.work").into()),
        },
        Place::Result { chat, id } => plain(&panel::result_name(chat, id, cx), "app-window"),
        Place::NewChat => {
            let next = cx.model().next.read(cx);
            let title = next
                .scratch()
                .filter(|draft| draft.filled)
                .map(|draft| draft.title.clone());
            plain(title.as_deref().unwrap_or("New chat"), "pencil")
        }
        Place::Now => plain("Now", "inbox"),
        Place::Usage => plain("Usage", "chart-column"),
        Place::Settings => plain("Settings", "settings"),
    }
}

pub struct TopTabs {
    scroll: ScrollHandle,
    /// Where each tab lies, by its id.
    lies: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    /// The tab that is held, where that began, and whether it moved.
    held: Option<(u64, Pixels, bool)>,
    /// The one that was brought into view last.
    seen: Option<(u64, usize)>,
}

impl TopTabs {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        cx.observe(&model.nav, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.workspace, |_, _, cx| cx.notify())
            .detach();
        Self {
            scroll: ScrollHandle::new(),
            lies: Rc::default(),
            held: None,
            seen: None,
        }
    }

    fn close(id: u64, cx: &mut App) {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.close_tab(id, cx));
    }

    fn tab(&self, tab: &Tab, on: bool, cx: &mut Context<Self>) -> El {
        let Shows { mark, name, end } = shows(&tab.place, cx);
        let (id, place) = (tab.id, tab.place.clone());
        let opens = place.clone();
        let own = cx.weak_entity();
        let moving = self
            .held
            .is_some_and(|(held, _, moved)| held == id && moved);
        // Told apart are those that go the other way than most: one that stays, or one that passes.
        let row = look::acts(cx).row;
        let stays = tab.stays(row);
        let pinned = stays && row == Row::Same;
        let open = el("button")
            .role("tab")
            .selected(on)
            .title(name.clone())
            .child(mark)
            .child(el("span").child(name.clone()))
            .children(pinned.then(|| icon("pin", 13.).class("tt-pin")))
            .children(end)
            .press(move |press, window, cx| {
                // The press that ends a drag opens nothing.
                let dragged = own.update(cx, |tabs, _| tabs.held.take().is_some_and(|held| held.2));
                if dragged.unwrap_or(false) {
                    return;
                }
                let nav = cx.model().nav.clone();
                if press.event.click_count() == 2 {
                    nav.update(cx, |nav, cx| nav.used(cx));
                    if opens.is_chat() && opens != Place::NewChat {
                        let frame = cx.model().frame.clone();
                        frame.update(cx, |frame, cx| {
                            frame.naming = true;
                            cx.notify();
                        });
                    }
                    return;
                }
                let place = opens.clone();
                let is_chat = place.is_chat();
                nav.update(cx, |nav, cx| nav.go(place, cx));
                if is_chat && look::acts(cx).opened && !Fit::of(window).phone() {
                    composer::focus(cx);
                }
            });
        let open = match pinned {
            true => open.aria_description("Kept open"),
            false => open,
        };
        let lies = self.lies.clone();
        el("div.tt-tab")
            .key(("tab", id))
            .class_if(on, "on")
            .class_if(!stays && row != Row::Same, "passing")
            .class_if(moving, "moving")
            .lies(move |bounds, _, _| {
                lies.borrow_mut().insert(id, bounds);
            })
            // What drags the window lies behind it.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |tabs, event: &MouseDownEvent, _, cx| {
                    tabs.held = Some((id, event.position.x, false));
                    cx.notify();
                }),
            )
            .on_mouse_down(MouseButton::Middle, |_, window, cx| {
                // It must not begin to scroll by itself.
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_up(MouseButton::Middle, move |_, _, cx| Self::close(id, cx))
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                tab_menu(id, event.position, window, cx);
            })
            .child(open)
            .child(
                ib("x", "Close")
                    .class("tt-x")
                    .key(("close-tab", id))
                    .press(move |_, _, cx| {
                        Self::close(id, cx);
                    }),
            )
    }

    /// Follows the pointer while a tab is held: it changes places with those it passes.
    fn follows(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (own, lies) = (cx.weak_entity(), self.lies.clone());
        let held = self.held.is_some();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                if !held {
                    return;
                }
                let tabs = own.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if !phase.capture() {
                        return;
                    }
                    let at = event.position.x;
                    let _ = tabs.update(cx, |tabs, cx| {
                        let Some((id, from, moved)) = tabs.held else {
                            return;
                        };
                        if !moved && (at - from).abs() < px(5.) {
                            return;
                        }
                        tabs.held = Some((id, from, true));
                        let lies = lies.borrow();
                        let over = lies.iter().find(|(other, own)| {
                            **other != id && at >= own.left() && at <= own.right()
                        });
                        let Some((over, own)) = over else {
                            return cx.notify();
                        };
                        // Only past the middle of the other, so that the two do not change back and forth.
                        let after = lies.get(&id).is_some_and(|held| held.left() < own.left());
                        let past = if after {
                            at > own.center().x
                        } else {
                            at < own.center().x
                        };
                        if past {
                            let nav = cx.model().nav.clone();
                            nav.update(cx, |nav, cx| nav.move_tab(id, *over, cx));
                        }
                        cx.notify();
                    });
                });
                let tabs = own.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    // The press that comes of it is heard first.
                    let tabs = tabs.clone();
                    window.defer(cx, move |_, cx| {
                        let _ = tabs.update(cx, |tabs, cx| {
                            if tabs.held.take().is_some() {
                                cx.notify();
                            }
                        });
                    });
                });
            },
        )
        .absolute()
    }
}

/// What can be done with a tab.
fn tab_menu(id: u64, at: gpui_kit::Point<Pixels>, window: &mut Window, cx: &mut App) {
    menu_here("tab", at).label("Tab").open(
        move |_, cx| {
            let row = look::acts(cx).row;
            let nav = cx.model().nav.read(cx);
            let Some(tab) = nav.tabs().iter().find(|tab| tab.id == id) else {
                return Vec::new();
            };
            let (stays, alone) = (tab.stays(row), nav.tabs().len() < 2);
            let does = |act: fn(&mut crate::model::Nav, u64, &mut Context<crate::model::Nav>)| {
                move |_: &mut Window, cx: &mut App| {
                    let nav = cx.model().nav.clone();
                    nav.update(cx, |nav, cx| act(nav, id, cx));
                }
            };
            let keep = item(if stays { "Kept open" } else { "Keep open" }).icon("pin");
            let keep = if stays { keep.on(true) } else { keep };
            vec![
                keep.press(does(crate::model::Nav::toggle_kept)).into(),
                item("Close")
                    .icon("x")
                    .keys(frame::keys::of(frame::keys::Does::Close, cx))
                    .press(does(crate::model::Nav::close_tab))
                    .into(),
                item("Close the others")
                    .icon("layers")
                    .off(alone)
                    .press(does(crate::model::Nav::close_others))
                    .into(),
                el("hr").into(),
                item("No tabs above")
                    .icon("eye")
                    .press(|_, cx| look::set("top.tabs", false, cx))
                    .into(),
            ]
        },
        window,
        cx,
    );
}

/// The button that shows the list where none stands at the side.
pub fn to_list(window: &Window, cx: &App) -> Option<El> {
    let fit = Fit::of(window);
    let frame = cx.model().frame.clone();
    if fit.phone() {
        return Some(ib("arrow-left", "Back").press(move |_, _, cx| {
            frame.update(cx, |frame, cx| {
                frame.deep = false;
                cx.notify();
            });
        }));
    }
    let on = frame.read(cx).drawer;
    (cx.own().side.kind == SideKind::Hidden).then(|| {
        ib("menu", "Chats")
            .key("to-list")
            .class_if(on, "is-on")
            .occlude()
            .press(move |_, _, cx| {
                frame.update(cx, |frame, cx| {
                    frame.drawer = !frame.drawer;
                    cx.notify();
                });
            })
    })
}

impl TopTabs {
    /// The bar they stand in, in which they are drawn again only as something of them changes.
    pub fn bar(own: &Entity<Self>, window: &Window, cx: &App) -> El {
        let fills = StyleRefinement::default()
            .flex()
            .flex_1()
            .h_full()
            .min_w(px(0.));
        let fit = Fit::of(window);
        let of = (
            standing(cx),
            fit.wide.to_bits(),
            fit.high.to_bits(),
            window.is_maximized(),
        );
        let of = made_of(of);
        customize::part(el("div.toptabs").key("tabs"), "tabs", 0, true)
            .drags_window()
            .put(own.clone().cached_while(fills, of))
    }
}

impl Render for TopTabs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("tabs");
        let nav = cx.model().nav.read(cx);
        let (tabs, now) = (nav.tabs().to_vec(), nav.tab());
        self.lies
            .borrow_mut()
            .retain(|id, _| tabs.iter().any(|tab| tab.id == *id));
        // The one that shows comes into view as it does, or as others come.
        if self.seen != Some((now, tabs.len())) {
            self.seen = Some((now, tabs.len()));
            if let Some(at) = tabs.iter().position(|tab| tab.id == now) {
                self.scroll.scroll_to_item(at);
            }
        }
        let drawn: Vec<El> = tabs
            .iter()
            .map(|tab| self.tab(tab, tab.id == now, cx))
            .collect();
        let new = ib("plus", "New tab")
            .key("new-tab")
            .occlude()
            .press(|_, _, cx| {
                composer::new_chat_in_tab(Start::default(), cx);
            });
        let own = el("div.tt")
            .role("tablist")
            .says("Open")
            .scrolls(&self.scroll);
        el("div.toptabs-in")
            .children(to_list(window, cx))
            .child(own.children(drawn).child(new))
            .child(el("span.gap"))
            .children(window_keys(window))
            .put(self.follows(cx))
    }
}
