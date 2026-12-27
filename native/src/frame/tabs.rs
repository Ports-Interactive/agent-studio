//! The places that are open, as tabs above the page. Whatever is gone to takes the room of the one that
//! shows, as long as nobody asked for a tab of its own or for that one to stay (`Nav`); the middle
//! button closes one, and a drag moves it among the others.
//!
//! The room and their number alone say how wide they are, and never what goes on in one of them. They get
//! as narrow as the sheet has it, and past that they scroll (`moves`): each end counts those out of sight
//! there, and lists them (`out`).
mod moves;
mod out;
mod strip;

use self::moves::{Held, Laid};
use super::{Fit, window_keys};
use crate::{
    composer, customize, frame,
    kit::{self, Child, El, el, ib, icon, item, menu_here, print, standing},
    look::{
        self, HasLook,
        arranged::{Row, SideKind},
    },
    model::{HasModel, Place, Start, Tab},
    panel, screens, sidebar,
    ui::{Drags as _, Mover, made_of},
    workflows,
};
use gpui_kit::{
    App, Context, Entity, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, StyleRefinement,
    Styled as _, Window, px,
};
use std::{cell::RefCell, rc::Rc};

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

/// Goes to a place that is open, and has the keyboard in the message of its chat.
fn open(place: Place, window: &Window, cx: &mut App) {
    let is_chat = place.is_chat();
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(place, cx));
    if is_chat && look::acts(cx).opened && !Fit::of(window).phone() {
        composer::focus(cx);
    }
}

fn close(id: u64, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close_tab(id, cx));
}

pub struct TopTabs {
    scroll: ScrollHandle,
    mover: Option<Mover>,
    laid: Rc<RefCell<Laid>>,
    held: Option<Held>,
    /// How wide the others stay once the pointer closed one, until it leaves them: the next has its × there
    /// then.
    stays: Option<Pixels>,
}

impl TopTabs {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        cx.observe(&model.nav, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.workspace, |_, _, cx| cx.notify())
            .detach();
        Self {
            scroll: ScrollHandle::new(),
            mover: None,
            laid: Rc::default(),
            held: None,
            stays: None,
        }
    }

    /// Closes a tab, with the pointer or without.
    fn close(&mut self, id: u64, by_pointer: bool, cx: &mut Context<Self>) {
        if by_pointer {
            self.stays = Some(self.laid.borrow().strip.wide());
        }
        close(id, cx);
    }

    fn tab(&self, tab: &Tab, on: bool, cx: &mut Context<Self>) -> El {
        let Shows { mark, name, end } = shows(&tab.place, cx);
        let (id, place) = (tab.id, tab.place.clone());
        let (pressed, closed) = (cx.weak_entity(), cx.weak_entity());
        let held = self.held.as_ref();
        let moving = held.is_some_and(|held| held.id == id && held.moved);
        // Told apart are those that go the other way than most: one that stays, or one that passes.
        let row = look::acts(cx).row;
        let stays = tab.stays(row);
        let pinned = stays && row == Row::Same;
        let own = el("button")
            .role("tab")
            .selected(on)
            .title(name.clone())
            .child(mark)
            .child(el("span").child(name.clone()))
            .children(pinned.then(|| icon("pin", 13.).class("tt-pin")))
            .children(end)
            .press(move |press, window, cx| {
                // The press that ends a drag opens nothing.
                let held = pressed.update(cx, |tabs, _| tabs.held.take());
                if held.is_ok_and(|held| held.is_some_and(|held| held.moved)) {
                    return;
                }
                if press.event.click_count() == 2 {
                    let nav = cx.model().nav.clone();
                    nav.update(cx, |nav, cx| nav.used(cx));
                    if place.is_chat() && place != Place::NewChat {
                        let frame = cx.model().frame.clone();
                        frame.update(cx, |frame, cx| {
                            frame.naming = true;
                            cx.notify();
                        });
                    }
                    return;
                }
                open(place.clone(), window, cx);
            });
        let own = match pinned {
            true => own.aria_description("Kept open"),
            false => own,
        };
        el("div.tt-tab")
            .key(("tab", id))
            .class_if(on, "on")
            .class_if(!stays && row != Row::Same, "passing")
            .class_if(moving, "moving")
            // What drags the window lies behind it, and so does what hears the wheel.
            .block_mouse_except_scroll()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |tabs, event: &MouseDownEvent, _, cx| {
                    tabs.held = Some(Held::new(id, event.position.x));
                    cx.notify();
                }),
            )
            .on_mouse_down(MouseButton::Middle, |_, window, cx| {
                // It must not begin to scroll by itself.
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |tabs, _, _, cx| tabs.close(id, true, cx)),
            )
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                tab_menu(id, event.position, window, cx);
            })
            .child(own)
            .child(ib("x", "Close").class("tt-x").key(("close-tab", id)).press(
                move |press, _, cx| {
                    let by_pointer = !press.by_keys();
                    let _ = closed.update(cx, |tabs, cx| tabs.close(id, by_pointer, cx));
                },
            ))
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
        let ids: Vec<u64> = tabs.iter().map(|tab| tab.id).collect();
        let (out, beside, tight) = {
            let laid = self.laid.borrow();
            // Another one is to be seen whole, and takes the room of those that waited for the pointer.
            self.stays = self.stays.filter(|_| ids.len() <= laid.ids.len());
            let strip = &laid.strip;
            (laid.out_of(&ids), strip.beside(), strip.is_tight())
        };
        let drawn: Vec<El> = tabs
            .iter()
            .map(|tab| self.tab(tab, tab.id == now, cx))
            .collect();
        let own = el("div.tt").role("tablist").says("Open").children(drawn);
        let own = match self.stays {
            Some(wide) => own.own("--tab", format!("{}px", wide.as_f32())),
            None => own,
        };
        let (own, mover) = kit::across("open-tabs", &self.scroll, beside, own, window, cx);
        let own = own.laid(self.arranges(ids, now, out.clone(), mover.clone(), cx));
        self.mover = Some(mover);
        let ends = out::Side::BOTH.into_iter().zip(out);
        let ends = ends.filter(|(_, out)| !out.is_empty());
        let ends: Vec<El> = ends
            .map(|(side, out)| out::counted(side, &tabs[out], tight, cx))
            .collect();
        let new = ib("plus", "New tab")
            .class("tt-new")
            .key("new-tab")
            .occlude()
            .press(|_, _, cx| {
                composer::new_chat_in_tab(Start::default(), cx);
            });
        let laid = self.laid.clone();
        el("div.toptabs-in")
            .lies(move |bounds, _, _| laid.borrow_mut().bar = bounds)
            .children(to_list(window, cx))
            .child(
                el("div.tt-strip")
                    .key("tabs-strip")
                    .child(own)
                    .children(ends),
            )
            .child(new)
            .child(el("span.gap"))
            .children(window_keys(window))
            .put(self.follows(cx))
    }
}
