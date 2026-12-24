//! What can be done with the chat the window shows (ToolbarActions.svelte): a row of icons, which a
//! narrow chat folds into a menu under one.
use super::Shape;
use crate::{
    chat::{ChatPage, instructions},
    comparisons, context, history,
    look::HasLook,
    model::{HasModel, Status},
    motion::entering,
    sidebar,
    ui::{Button, faded, icon, layered, measured},
    usage,
    workflows::{self, MenuAt, MenuItem, OpenedMenu},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, KeyUpEvent, MouseDownEvent, ParentElement, Pixels, Point,
    SharedString, Styled, Window, div, px,
};

/// What the actions keep.
pub struct Actions {
    /// They were folded into a menu as they were last drawn, and it is open.
    folded: bool,
    open: bool,
    /// The button they are folded under, which has the keyboard once one of them was chosen.
    button: FocusHandle,
    /// Where the press was that closed the menu: the button's own click opens it no more.
    left: Option<Point<Pixels>>,
    /// The kinds Make a workflow offers, while they show.
    kinds: Option<Entity<OpenedMenu>>,
    /// The list of Sub-chats is open, which is gathered only then.
    pub(super) related: bool,
}

impl Actions {
    pub fn new(cx: &App) -> Self {
        Self {
            folded: false,
            open: false,
            button: cx.focus_handle(),
            left: None,
            kinds: None,
            related: false,
        }
    }

    pub fn close(&mut self) {
        (self.open, self.kinds, self.related) = (false, None, false);
    }

    /// Whether one of them opened something of its own, which a press beside it closes first.
    fn has_opened(&self) -> bool {
        self.kinds.is_some() || self.related
    }
}

/// One of the actions.
struct Action {
    drawn: AnyElement,
    /// It opens a menu of its own, which takes the keyboard.
    opens: bool,
}

impl<E: IntoElement> From<E> for Action {
    fn from(drawn: E) -> Self {
        Self {
            drawn: drawn.into_any_element(),
            opens: false,
        }
    }
}

impl ChatPage {
    pub(super) fn actions(
        &mut self,
        shape: Shape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let badge = context::badge(cx);
        let folds = shape.folds(look.text_md);
        let gap = if shape.narrow { px(0.) } else { px(2.) };
        if std::mem::replace(&mut self.actions.folded, folds) != folds {
            // A list one of them opened went with the button it hung from.
            self.actions.related = false;
        }
        if !folds {
            self.actions.open = false;
            let items = self.action_buttons(shape, cx).into_iter();
            let row = div().flex().gap(gap).children(items.map(|item| item.drawn));
            return measured("actions", row).into_any_element();
        }
        let open = self.actions.open;
        let toggle = cx.listener(|page: &mut Self, event: &ClickEvent, _, cx| {
            let left = page.actions.left.take();
            let same = match event {
                ClickEvent::Mouse(mouse) => left == Some(mouse.down.position),
                _ => false,
            };
            if !same {
                page.actions.open = !page.actions.open;
                page.actions.related = false;
                cx.notify();
            }
        });
        let dot = badge.as_ref().map(|badge| {
            let color = if badge.cut { look.danger } else { look.warning };
            div()
                .absolute()
                .top(px(6.))
                .right(px(5.))
                .size(px(7.))
                .rounded_full()
                .bg(color)
        });
        let button = Button::icon("actions", icon("ellipsis", 21.), "Conversation actions")
            .track_focus(&self.actions.button)
            .expanded(open)
            .on_click(toggle);
        let menu = open.then(|| {
            let items = self.action_buttons(shape, cx);
            let shown = entering(&"actions/menu".into(), look.duration_fast, window, cx);
            let away = cx.listener(|page: &mut Self, event: &MouseDownEvent, _, cx| {
                if page.actions.has_opened() {
                    return;
                }
                page.actions.left = Some(event.position);
                page.actions.open = false;
                cx.notify();
            });
            // What one opens gives the keyboard back to the button, which stays in sight.
            let button = self.actions.button.clone();
            let chosen = move |window: &mut Window, cx: &mut App| {
                let button = button.clone();
                window.defer(cx, move |window, cx| button.focus(window, cx));
            };
            let items = items.into_iter().map(|item| {
                if item.opens {
                    return item.drawn;
                }
                let (pressed, keyed) = (chosen.clone(), chosen.clone());
                div()
                    .capture_any_mouse_up(move |_, window, cx| pressed(window, cx))
                    .capture_key_up(move |event: &KeyUpEvent, window, cx| {
                        if ["enter", "space"].contains(&event.keystroke.key.as_str()) {
                            keyed(window, cx);
                        }
                    })
                    .child(item.drawn)
                    .into_any_element()
            });
            let menu = div()
                .id("actions-menu")
                .occlude()
                .on_mouse_down_out(away)
                .grid()
                .grid_cols_max_content(3)
                .gap(px(2.))
                .p(px(6.))
                .bg(look.surface_overlay)
                .border_1()
                .border_color(look.border_strong)
                .rounded(look.radius_xl)
                .shadow(look.shadow_lg.clone())
                .children(items.collect::<Vec<_>>());
            // As wide as three of them ask for, and not as what it hangs from.
            div()
                .absolute()
                .right_0()
                .top(look.control_md + px(6.))
                .w(look.control_md * 5.)
                .flex()
                .justify_end()
                .child(gpui_kit::deferred(
                    faded(layered(measured("actions/menu", menu)), shown).reaching(px(60.)),
                ))
        });
        div()
            .relative()
            .on_key_down(cx.listener(|page: &mut Self, event: &KeyDownEvent, _, cx| {
                if page.actions.open && event.keystroke.key == "escape" {
                    page.actions.open = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(button)
            .children(dot)
            .children(menu)
            .into_any_element()
    }

    /// The actions of what the window shows, in their order.
    fn action_buttons(&mut self, shape: Shape, cx: &mut Context<Self>) -> Vec<Action> {
        let look = cx.look();
        let model = cx.model().clone();
        let chat = model.nav.read(cx).chat().cloned();
        let row = chat.as_ref();
        let row = row.and_then(|id| model.workspace.read(cx).row(id)).cloned();
        let read_only = chat.as_ref().is_some_and(|id| workflows::read_only(id, cx));
        let running = row.as_ref().is_some_and(|row| row.running().is_some());
        let mut items: Vec<Action> = Vec::new();
        if let (Some(id), Some(row)) = (&chat, &row) {
            // A workflow's chat stays with its workflow.
            if !read_only && !shape.card {
                if !row.archived {
                    let id = id.clone();
                    let archive = Button::icon("archive", icon("archive", 16.), "Move to history")
                        .disabled(running)
                        .on_click(move |_, _, cx| _ = sidebar::archive(&id, cx));
                    items.push(archive.into());
                }
                items.push(self.snooze_button(id, running, cx).into());
                items.push(self.pin_button(id, cx).into());
            }
            if !read_only
                && !shape.card
                && let Some(can) = workflows::convertible(id, cx)
            {
                items.push(Action {
                    drawn: self.workflow_button(id, can, cx),
                    opens: true,
                });
            }
            let replied = row.messages > 0
                && self.ended.unwrap_or_else(|| {
                    let latest = row.latest_reply();
                    latest.is_some_and(|reply| reply.status != Status::Running)
                });
            if !read_only {
                let copied = history::is_busy(id, cx);
                let id = id.clone();
                let fork = Button::icon("fork", icon("git-fork", 16.), "Fork conversation")
                    .disabled(!replied || copied)
                    .on_click(move |_, _, cx| history::fork(&id, None, cx));
                items.push(fork.into());
            }
            if self.has_related(id, cx) {
                items.push(Action {
                    drawn: self.related_button(id, cx),
                    opens: true,
                });
            }
            if replied {
                let id = id.clone();
                let report = Button::icon("time", icon("chart-no-axes-gantt", 16.), "Time report")
                    .on_click(move |_, _, cx| usage::time_report(&id, None, cx));
                items.push(report.into());
            }
        }
        let badge = context::badge(cx);
        let says = match &badge {
            Some(badge) => format!("Model context · {}", badge.note),
            None => "Model context".into(),
        };
        let has_place = chat.is_some() || model.next.read(cx).location(cx).is_some();
        let dot = badge.map(|badge| {
            let color = if badge.cut { look.danger } else { look.warning };
            div()
                .absolute()
                .top(px(5.))
                .right(px(5.))
                .size(px(7.))
                .rounded_full()
                .bg(color)
        });
        let about = Button::icon("context", icon("book-open", 16.), says)
            .disabled(!has_place)
            .on_click(|_, _, cx| context::open(cx));
        items.push(div().relative().child(about).children(dot).into());
        let instructions = Button::icon(
            "instructions",
            icon("sliders-horizontal", 16.),
            "Chat instructions",
        )
        .disabled(running || read_only)
        .on_click(instructions::open);
        items.push(instructions.into());
        items
    }

    /// Whether the chat shown has a reply that ended, where it is held whole.
    pub(in crate::chat) fn has_ended_reply(&self, cx: &App) -> Option<bool> {
        let chat = self.shown_chat(cx)?.read(cx);
        let mut messages = chat.messages.iter();
        Some(messages.any(|message| message.is_reply() && !message.is_running()))
    }

    fn snooze_button(&self, id: &SharedString, running: bool, cx: &App) -> AnyElement {
        let snoozed = sidebar::snoozed(id, cx).is_some();
        let says = match snoozed {
            true => "Cancel snooze",
            false => "Snooze until the app restarts",
        };
        let id = id.clone();
        Button::icon("snooze", icon("alarm-clock", 16.), "Snooze")
            .hint(says)
            .pressed(snoozed)
            .accent()
            .disabled(running)
            .on_click(move |_, _, cx| match snoozed {
                true => sidebar::end_snooze(&id, cx),
                false => sidebar::snooze(&id, cx),
            })
            .into_any_element()
    }

    fn pin_button(&self, id: &SharedString, cx: &App) -> AnyElement {
        let pinned = sidebar::pinned(id, cx);
        let id = id.clone();
        Button::icon("pin", icon("pin", 16.), "Pin")
            .hint(if pinned { "Unpin" } else { "Pin" })
            .pressed(pinned)
            .accent()
            .on_click(move |_, _, cx| sidebar::pin(&id, cx))
            .into_any_element()
    }

    /// Make a workflow, with the two kinds in a menu under it.
    fn workflow_button(
        &mut self,
        id: &SharedString,
        can: workflows::Convertible,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let make = |dynamic: bool| {
            let id = id.clone();
            move |_: &mut Window, cx: &mut App| workflows::from_chat(&id, dynamic, cx)
        };
        let items = vec![
            MenuItem::new("Static", "workflow", make(false)),
            MenuItem::new("Dynamic", "target", make(true)).disabled(!can.dynamic),
        ];
        let (open, offers) = (self.actions.kinds.is_some(), items.clone());
        let toggles = cx.listener(move |page: &mut Self, _: &ClickEvent, window, cx| {
            let kinds = (!open).then(|| cx.new(|cx| OpenedMenu::new(&offers, window, cx)));
            page.actions.kinds = kinds;
            cx.notify();
        });
        let button = Button::icon("make-workflow", icon("workflow", 16.), "Make a workflow")
            .expanded(open)
            .disabled(can.busy)
            .on_click(toggles);
        let shown = self.actions.kinds.clone().map(|shown| {
            let close = cx.processor(|page: &mut Self, (), _, cx| {
                page.actions.kinds = None;
                cx.notify();
            });
            // 170 wide with the edges around them.
            workflows::menu(
                "make-workflow/menu",
                "Make a workflow",
                &shown,
                items,
                1,
                MenuAt::UnderEnd,
                move |window, cx| close((), window, cx),
            )
            .least(px(156.))
        });
        let around = div().relative().child(button);
        around.children(shown).into_any_element()
    }

    /// Goes back to the comparison the chat shown is a run of.
    pub(in crate::chat) fn open_comparison(id: &SharedString, cx: &mut App) {
        comparisons::open(id, cx);
    }
}
