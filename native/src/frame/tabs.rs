//! The places that are open, as tabs above the page. Whatever is gone to takes the room of the one that
//! shows, as long as nobody asked for a tab of its own or for that one to stay (`Nav`); the middle
//! button closes one, and a drag moves it among the others.
//!
//! The room and their number alone say how wide they are, and never what goes on in one of them. They get
//! as narrow as the sheet has it, and past that they scroll (`moves`): each end counts those out of sight
//! there, and lists them (`out`).
mod back;
mod moves;
mod out;
mod strip;

pub use self::back::{Within, go_back, leads_back, leads_out};
use self::moves::{Held, Laid, Stays};
use super::{Fit, mac_buttons, window_keys};
use crate::{
    chat, composer, frame,
    kit::{self, Child, El, Item, Sign, el, ib, icon, item, menu_here, print, signed, standing},
    look::{
        self, HasLook,
        arranged::{Row, SideKind},
    },
    model::{HasModel, Place, Start, Tab, Went},
    panel, screens,
    sidebar::{self, Light},
    ui::{Drags as _, Mover, made_of},
    workflows,
};
use gpui_kit::{
    AccessibleAction, App, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled as _, Window, px,
};
use std::{cell::RefCell, rc::Rc};

/// How a tab shows its place: a mark, a name and what it does, by the light of a chat or a workflow.
struct Shows {
    mark: Child,
    name: SharedString,
    end: Option<Child>,
    light: Option<Light>,
}

/// What a place is called.
fn called(place: &Place, cx: &App) -> SharedString {
    if let Some(id) = workflows::made_at(place, cx) {
        return workflows::name(&id, cx);
    }
    match place {
        Place::Chat(id) => {
            let row = cx.model().workspace.read(cx).row(id);
            row.map_or("Gone".into(), |row| row.title.clone())
        }
        Place::Agent { chat, id } => chat::name_of(chat, id, cx),
        Place::Workflow(id) => workflows::name(id, cx),
        Place::Screen { id, .. } => Some(screens::title(id, cx))
            .filter(|name| !name.is_empty())
            .unwrap_or("Screen".into()),
        Place::Result { chat, id } => panel::result_name(chat, id, cx),
        Place::NewChat => begun(&cx.model().nav.read(cx).page(place), cx),
        Place::Now => "Now".into(),
        Place::Usage => "Usage".into(),
        Place::Settings => "Settings".into(),
    }
}

/// What the new chat `id` is called: by what is written in it.
fn begun(id: &str, cx: &App) -> SharedString {
    let chats = cx.model().next.read(cx).scratches().iter();
    let chat = chats.filter(|chat| chat.filled).find(|chat| chat.id == id);
    chat.map_or("New chat".into(), |chat| chat.title.clone())
}

/// It in a list, as its tab shows it, by its whole name.
fn listed(shown: Shows) -> Item {
    let Shows {
        mark, name, end, ..
    } = shown;
    let words = el("span").child(name.clone()).into();
    let whole = [Some(mark), Some(words), end].into_iter().flatten();
    item(name).whole(whole.collect())
}

fn shows(place: &Place, cx: &mut App) -> Shows {
    let plain = |own: &str, cx: &App| Shows {
        mark: icon(own, 15.).into(),
        name: called(place, cx),
        end: None,
        light: None,
    };
    // A workflow that shows the chat that makes it is still that workflow.
    if let Some(id) = workflows::made_at(place, cx) {
        return shows(&Place::Workflow(id), cx);
    }
    match place {
        Place::Chat(id) => {
            let row = cx.model().workspace.read(cx).row(id).cloned();
            let Some(row) = row else {
                return plain("message-circle", cx);
            };
            let account = cx.own().row.account;
            let used = sidebar::used(&row, &row, cx);
            let account = used.account.filter(|_| account);
            let works_for = chat::works_for(place, cx);
            let mark = match works_for {
                _ if sidebar::is_comparison(id, cx) => icon("columns-3", 15.),
                Some((_, own)) => signed(&used.mark, 16., account, own.sign()),
                None => print(&used.mark, 16., account),
            };
            let light = sidebar::light_of(id, cx);
            Shows {
                mark: mark.into(),
                name: row.title.clone(),
                end: light.draw().map(Into::into),
                light: Some(light),
            }
        }
        Place::Agent { chat, id } => {
            let face = chat::face(chat, id, cx);
            // It works with the account of its chat.
            let row = cx.model().workspace.read(cx).row(chat).cloned();
            let account = row.filter(|_| cx.own().row.account);
            let account = account.and_then(|row| sidebar::used(&row, &row, cx).account);
            let light = face.works.then(Light::works);
            Shows {
                mark: match &face.mark {
                    Some(mark) => signed(mark, 16., account, Sign::Agent).into(),
                    None => icon(Sign::Agent.icon(), 15.).into(),
                },
                name: face.name,
                end: light
                    .as_ref()
                    .and_then(|light| light.draw().map(Into::into)),
                light,
            }
        }
        Place::Workflow(id) => {
            let light = sidebar::flow_light_of(id, cx);
            Shows {
                mark: icon(workflows::icon_of(id, cx), 15.).into(),
                name: called(place, cx),
                end: light.draw().map(Into::into),
                light: Some(light),
            }
        }
        Place::Screen { id, .. } => Shows {
            mark: icon(&screens::icon_of(id, cx), 15.).into(),
            name: called(place, cx),
            end: screens::works(id, cx).then(|| el("i.light.work").into()),
            light: None,
        },
        Place::Result { .. } => plain("app-window", cx),
        Place::NewChat => plain("pencil", cx),
        Place::Now => plain("inbox", cx),
        Place::Usage => plain("chart-column", cx),
        Place::Settings => plain("settings", cx),
    }
}

/// Goes to a place that is open, and has the keyboard in the message of its chat.
fn open(place: Place, window: &Window, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(place.clone(), cx));
    writes_in(&place, window, cx);
}

/// Has the keyboard in the message of the chat at `place`, which was opened.
fn writes_in(place: &Place, window: &Window, cx: &mut App) {
    if place.has_box() && look::acts(cx).opened && !Fit::of(window).phone() {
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
    /// The light of each as they were drawn last.
    lights: Vec<Option<Light>>,
    held: Option<Held>,
    /// The strip goes on under the one that is held with the next frame.
    pulls: bool,
    stays: Option<Stays>,
}

impl TopTabs {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        cx.observe(&model.nav, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.workspace, |_, _, cx| cx.notify())
            .detach();
        // Whoever goes to a place sees its tab, also where that is the one that shows and was scrolled away.
        cx.subscribe(&model.nav, |tabs, _, _: &Went, cx| tabs.seeks(cx))
            .detach();
        Self {
            scroll: ScrollHandle::new(),
            mover: None,
            laid: Rc::default(),
            lights: Vec::new(),
            held: None,
            pulls: false,
            stays: None,
        }
    }

    /// Closes a tab that shows `place`, with the pointer or without. One out of sight hears of a press of
    /// assistive technology twice, and may show the chat its page stood before by then.
    fn close(&mut self, id: u64, place: &Place, by_pointer: bool, cx: &mut Context<Self>) {
        let tabs = cx.model().nav.read(cx).tabs();
        if !tabs.iter().any(|tab| tab.id == id && tab.place == *place) {
            return;
        }
        close(id, cx);
        if by_pointer {
            self.stay(id, cx);
        }
    }

    /// All of them, which are moved as they were drawn while they scroll.
    fn all(&mut self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let nav = cx.model().nav.read(cx);
        let (tabs, now) = (nav.tabs().to_vec(), nav.tab());
        let can_close: Vec<bool> = tabs.iter().map(|tab| nav.can_close(tab)).collect();
        let shown: Vec<Shows> = tabs.iter().map(|tab| shows(&tab.place, cx)).collect();
        let lights: Vec<_> = shown.iter().map(|own| own.light.clone()).collect();
        if lights != self.lights {
            self.lights = lights;
            // What counts those out of sight was drawn with the ones before.
            let own = cx.entity_id();
            window.defer(cx, move |_, cx| cx.notify(own));
        }
        let own = tabs.iter().zip(shown).zip(can_close);
        let own = own.map(|((tab, shown), closes)| self.tab(tab, shown, tab.id == now, closes, cx));
        el("div.tt-all").children(own.collect::<Vec<_>>())
    }

    fn tab(
        &self,
        tab: &Tab,
        shown: Shows,
        on: bool,
        can_close: bool,
        cx: &mut Context<Self>,
    ) -> El {
        let Shows {
            mark, name, end, ..
        } = shown;
        let (id, place) = (tab.id, tab.place.clone());
        let strip = cx.weak_entity();
        let held = self.held.as_ref();
        let moving = held.is_some_and(|held| held.id == id && held.moved);
        // Told apart are those that go the other way than most: one that stays, or one that passes.
        let row = look::acts(cx).row;
        let stays = tab.stays(row);
        let pinned = stays && row == Row::Same;
        let (pressed, goes, told) = (strip.clone(), place.clone(), place.clone());
        let says = format!("Close {name}");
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
                    // The second press held it on its way into sight.
                    let _ = pressed.update(cx, |tabs, cx| tabs.seeks(cx));
                    let nav = cx.model().nav.clone();
                    nav.update(cx, |nav, cx| nav.used(cx));
                    if goes.is_chat() && goes != Place::NewChat {
                        // The field for its name takes the keyboard as it is drawn, which is after the tabs.
                        window.blur(cx);
                        let frame = cx.model().frame.clone();
                        frame.update(cx, |frame, cx| {
                            frame.naming = true;
                            cx.notify();
                        });
                    }
                    return;
                }
                open(goes.clone(), window, cx);
            })
            // Done to the tab itself, over the middle of which may lie what counts the others.
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                open(told.clone(), window, cx);
            });
        let own = match pinned {
            true => own.aria_description("Kept open"),
            false => own,
        };
        let closes = move |by_pointer: bool, cx: &mut App| {
            let _ = strip.update(cx, |tabs, cx| tabs.close(id, &place, by_pointer, cx));
        };
        let (pressed, told, clicked) = (closes.clone(), closes.clone(), closes);
        let own = el("div.tt-tab")
            .key(("tab", id))
            .class_if(on, "on")
            .class_if(!stays && row != Row::Same, "passing")
            .class_if(moving, "moving")
            // What drags the window lies behind it, and what hears the wheel over it.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |tabs, event: &MouseDownEvent, _, cx| {
                    tabs.holds(id, event.position.x, cx);
                }),
            )
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                tab_menu(id, event.position, window, cx);
            })
            .child(own)
            .children(can_close.then(|| {
                ib("x", "Close")
                    .says(says)
                    .class("tt-x")
                    .key(("close-tab", id))
                    // It is no part of the tab to drag that by.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|tabs, _, _, cx| {
                            tabs.stops(cx);
                            cx.stop_propagation();
                        }),
                    )
                    .press(move |press, _, cx| pressed(!press.by_keys(), cx))
                    .on_a11y_action(AccessibleAction::Click, move |_, _, cx| told(false, cx))
            }));
        kit::middle(own, move |_, cx| clicked(true, cx))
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
            let can_close = nav.can_close(tab);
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
                    .off(!can_close)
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

/// What stands first at the top of the page, before the tabs or in its head where none are above: what shows the list
/// where that does not stand at the side, and what goes back, whose other button is its own. A head that moves the window
/// occludes them, as its other controls.
pub fn leading(window: &Window, cx: &App) -> [Option<El>; 2] {
    [to_list(window, cx), back::button(window, cx)]
}

/// The button that shows the list where none stands at the side.
fn to_list(window: &Window, cx: &App) -> Option<El> {
    let fit = Fit::of(window);
    let frame = cx.model().frame.clone();
    if fit.phone() {
        let back = ib("arrow-left", "Back").key("to-list");
        return Some(back.press(move |_, _, cx| {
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
        let beside = mac_buttons::beside_page(window, cx);
        let of = (
            standing(cx),
            fit.wide.to_bits(),
            fit.high.to_bits(),
            window.is_maximized(),
            beside.to_bits(),
        );
        let of = made_of(of);
        let bar = el("div.toptabs").key("tabs");
        let bar = match beside > 0. {
            true => bar.style(format!("padding-left:{beside}px")),
            false => bar,
        };
        bar.drags_window().put(own.clone().cached_while(fills, of))
    }
}

impl Render for TopTabs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("tabs");
        let nav = cx.model().nav.read(cx);
        let now = nav.tab();
        let ids: Vec<u64> = nav.tabs().iter().map(|tab| tab.id).collect();
        let (after, drawn) = {
            let laid = self.laid.borrow();
            // Another one is to be seen whole, and one that closed otherwise leaves its room to all.
            self.stays = self.stays.filter(|own| own.count == ids.len());
            let after = |own: Stays| laid.strip.follows(ids.len(), own.wide, own.past);
            (self.stays.map_or(px(0.), after), laid.draws(ids.len()))
        };
        let ends = out::Side::BOTH.into_iter().zip(drawn.out.clone());
        let ends = ends.filter(|(_, out)| !out.is_empty());
        let ends: Vec<El> = ends
            .map(|(side, out)| {
                let lights = self.lights.get(out.clone()).unwrap_or_default();
                out::counted(side, ids[out].to_vec(), lights, drawn.tight, cx)
            })
            .collect();
        let moving = self.held.as_ref().filter(|held| held.moved);
        let moving = moving.map(|held| held.id);
        let row = el("div.tt-row")
            .own("--count", ids.len().to_string())
            .child(kit::slides_in(
                "tabs/all",
                "tabs-all",
                moving,
                Self::all,
                cx,
            ));
        let row = match self.stays {
            Some(own) => row
                .own("--tab", format!("{}px", own.wide.as_f32()))
                .own("--after", format!("{}px", after.as_f32())),
            None => row,
        };
        let own = el("div.tt").role("tablist").says("Open").child(row);
        let (own, hears, mover) =
            kit::across("open-tabs", &self.scroll, drawn.beside, own, window, cx);
        let own = own.laid(self.arranges(ids, now, (after, drawn), mover.clone(), cx));
        self.mover = Some(mover);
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
            .children(leading(window, cx).into_iter().flatten().map(El::occlude))
            .child(
                el("div.tt-strip")
                    .key("tabs-strip")
                    .child(own)
                    .children(ends)
                    .still(hears),
            )
            .child(new)
            .child(el("span.gap"))
            .children(window_keys(window))
            .put(self.follows(cx))
    }
}
