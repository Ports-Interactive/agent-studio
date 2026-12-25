//! What stands over the composer's text and says something of it: what keeps the next message from
//! going, a chat that was rewound, a Codex goal, the messages that wait and the images attached.
use super::{
    commands,
    images::{Attached, Images, Small},
    queue, send,
    standing::{self, Hint},
    view::Composer,
};
use crate::{
    chat, comparisons, history,
    look::HasLook,
    model::{Provider, settings::QueuedMessage},
    motion::{entering, fading},
    ui::{
        Button, Held, Hinted, Icon, Kind, TextStyles, Touchable, faded, icon, measured, ringed,
        spinner,
    },
    viewers, worktrees,
};
use gpui_kit::{
    AnyElement, App, Bounds, Context, ElementId, IntoElement, ObjectFit, ParentElement, Pixels,
    Role, SharedString, Styled, Window, canvas, div, prelude::*, px,
};

/// `child` as it appears: a fade over `--duration`.
fn arriving(
    id: impl Into<ElementId>,
    child: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let shown = entering(&id.into(), cx.look().duration, window, cx);
    faded(child, shown).into_any_element()
}

/// A line over the composer (`.setup-hint`).
struct Line {
    id: &'static str,
    mark: Icon,
    words: String,
    action: Option<Button>,
    /// It only says how things are.
    quiet: bool,
}

impl Line {
    fn draw(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let (border, ground) = match self.quiet {
            true => (look.border_strong, look.surface_1),
            false => (look.warning_border, look.warning_soft),
        };
        let line = div()
            .id(self.id)
            .role(Role::Status)
            .aria_label(self.words.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(9.))
            .w_full()
            .mb(px(10.))
            .px(px(12.))
            .py(px(8.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_lg)
            .bg(ground)
            .text_color(look.text_secondary)
            .text_size(look.text_sm)
            .leading(look.leading_snug)
            .child(self.mark)
            .child(div().min_w(px(0.)).child(self.words));
        // Its lines are as high as those of the text beside it.
        let action = self.action.map(|action| {
            let action = action.lines(look.leading_snug);
            div().flex_none().ml_auto().child(action)
        });
        let line = line.children(action);
        arriving(self.id, measured(self.id, line), window, cx)
    }
}

impl Composer {
    /// The lines over the composer's box.
    pub(super) fn hints(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(standing) = &self.standing else {
            return Vec::new();
        };
        let look = cx.look();
        let mut lines = Vec::new();
        if let Some(chat) = standing.chat.clone().filter(|_| standing.rewound) {
            let undo = Button::new("undo-rewind", "Undo rewind")
                .kind(Kind::Text)
                .disabled(standing.running.is_some())
                .on_click(move |_, _, cx| history::undo_rewind(&chat, cx));
            let line = Line {
                id: "rewound",
                mark: icon("rewind", 15.).color(look.text_muted),
                words: "Conversation rewound; files unchanged.".into(),
                action: Some(undo),
                quiet: true,
            };
            lines.push(line.draw(window, cx));
        }
        let Some(hint) = standing.hint.clone() else {
            return lines;
        };
        let checks = hint == Hint::Checking;
        let (mark, words, opens) = match hint {
            Hint::Offline(name) => ("laptop", format!("{name} is offline."), None),
            Hint::NoEnvironment => {
                let none = "This computer has no available execution environment.";
                ("laptop", none.into(), None)
            }
            Hint::NoComputer => ("laptop", "Choose a computer.".into(), None),
            Hint::Disconnected => {
                let gone = "Computer offline or relay disconnected.";
                ("laptop", gone.into(), None)
            }
            Hint::Gone => {
                let gone = "This connection is no longer available.";
                ("plug", gone.into(), None)
            }
            Hint::Checking => {
                let checking = "Checking this computer’s CLIs…";
                ("refresh-cw", checking.into(), None)
            }
            Hint::SetUp(provider, connection) => {
                let words = format!("{} needs to be set up.", provider.name());
                ("plug", words, Some(connection))
            }
            Hint::SignIn(name, connection) => {
                ("plug", format!("Sign in to {name}."), Some(connection))
            }
            Hint::Unverified(provider, connection) => {
                let name = Provider::name(provider);
                let words = format!("We couldn't verify your {name} connection.");
                ("plug", words, Some(connection))
            }
        };
        let mark = icon(mark, 15.).color(look.warning).spins(checks);
        let action = opens.map(|connection| {
            Button::new("open-connections", "Open the accounts")
                .kind(Kind::Text)
                .trailing(icon("arrow-right", 13.))
                .on_click(move |_, _, cx| chat::open_connections(connection.clone(), cx))
        });
        let line = Line {
            id: "setup-hint",
            mark,
            words,
            action,
            quiet: false,
        };
        lines.push(line.draw(window, cx));
        lines
    }

    /// A Codex chat's goal, as Codex's own app shows it there (GoalBar.svelte).
    pub(super) fn goal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let goal = self.goal.clone()?;
        let id = self.standing.as_ref()?.chat.clone()?;
        let idle = standing::can_send(&id, cx);
        let state = match &*goal.status {
            "active" => look.accent_text,
            _ => look.text,
        };
        let act = |name: &'static str, action: &'static str| {
            let id = id.clone();
            let button = Button::new(name, name).kind(Kind::Text);
            div()
                .flex_none()
                .child(button.on_click(move |_, _, cx| send::act_on_goal(&id, action, cx)))
        };
        let label = commands::goal_label(&goal.status);
        let bar = div()
            .id("goal")
            .role(Role::Group)
            .aria_label("Goal")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .min_w(px(0.))
            .px(px(10.))
            .py(px(6.))
            .mb(px(6.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_md)
            .bg(look.surface_1)
            .text_color(look.text_muted)
            .sized(look.text_sm, &look)
            .child(icon("target", 14.).color(look.text_muted))
            .child(
                div()
                    .flex_none()
                    .weight(500.)
                    .text_color(state)
                    .child(label),
            )
            .child(
                div()
                    .id("goal-objective")
                    .flex_1()
                    .one_line()
                    .hint(goal.objective.clone())
                    .child(goal.objective.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .font_features(look.interface.with(&[("tnum", 1)]))
                    .child(commands::goal_tokens(&goal)),
            )
            .children((idle && commands::goal_resumes(&goal)).then(|| act("Resume goal", "resume")))
            .children(idle.then(|| act("Clear goal", "clear")));
        Some(measured("goal", bar).into_any_element())
    }

    /// The messages that wait for the chat's reply, the oldest first.
    pub(super) fn waiting(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let standing = self.standing.as_ref()?;
        if standing.queue.is_empty() {
            return None;
        }
        let running = standing.running.is_some();
        let queue = standing.queue.clone().into_iter();
        let rows = queue.map(|item| self.queued(item, running, window, cx));
        let rows: Vec<AnyElement> = rows.collect();
        let list = div()
            .id("queued")
            .role(Role::List)
            .aria_label("Queued messages")
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .mb(px(10.))
            .children(rows);
        Some(measured("queued", list).into_any_element())
    }

    fn queued(
        &self,
        item: QueuedMessage,
        running: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let held = item.held == Some(true);
        let says = match (held, running) {
            (true, _) => "Not sent",
            (_, true) => "After this reply",
            _ => "Queued",
        };
        let (ground, ink) = match held {
            true => (look.warning_soft, look.warning),
            false => (look.accent_soft, look.accent_text),
        };
        let badge = div()
            .flex_none()
            .px(px(7.))
            .rounded(look.radius_full)
            .bg(ground)
            .text_color(ink)
            .text_size(look.text_2xs)
            .weight(600.)
            .line_height(look.text_px(18.))
            .child(says);
        let id = item.id.clone();
        let element = ElementId::from(SharedString::from(format!("queued/{id}")));
        let taking = self.taking.contains(&id);
        let back = Held::new((element.clone(), "back"), None, !taking, window, cx);
        let (ground, ink) = match back.hovered() {
            true => (look.active, look.text),
            false => (look.active.opacity(0.), look.text_muted),
        };
        let ground = fading(&back.id, "background", ground, window, cx);
        let ink = fading(&back.id, "color", ink, window, cx);
        let text = item.text.clone();
        let (preview, spoken) = (queue::preview(&item), format!("{says}: {}", item.text));
        let returns = div()
            .id(back.id.clone())
            .role(Role::Button)
            .aria_label("Return queued message to the composer")
            .touches(&back.touch)
            .track_focus(&back.focus.clone().tab_stop(!taking))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(look.control_px(24.))
            .rounded(look.radius_sm)
            .bg(ground)
            .cursor_pointer()
            .hint("Return to the composer")
            .on_click(cx.listener(move |composer, _, window, cx| {
                composer.take_back(vec![item.clone()], window, cx);
            }))
            .child(icon("x", 13.).color(ink));
        let returns = ringed(returns, &back, look.radius_sm);
        let returns = faded(returns, if taking { 0.45 } else { 1. });
        let row = div()
            .id(element.clone())
            .role(Role::ListItem)
            .aria_label(spoken)
            .flex()
            .items_center()
            .gap(px(8.))
            .min_w(px(0.))
            .py(px(4.))
            .pl(px(10.))
            .pr(px(4.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_md)
            .bg(look.hover)
            .text_color(look.text_secondary)
            .sized(look.text_sm, &look)
            .child(badge)
            .child(
                div()
                    .id((element.clone(), "text"))
                    .flex_1()
                    .one_line()
                    .hint(text)
                    .child(preview),
            )
            .child(returns);
        arriving((element, "row"), row, window, cx)
    }

    /// The images attached, small, each opened large by a click and taken off by its cross.
    pub(super) fn attached(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let images = self.content.images.clone();
        if images.is_empty() {
            return None;
        }
        let images = images.into_iter().enumerate();
        let tiles = images.map(|(at, image)| self.tile(at, image, window, cx));
        let tiles: Vec<AnyElement> = tiles.collect();
        let list = div()
            .id("attached")
            .role(Role::Group)
            .aria_label("Attached images")
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(8.))
            .mb(px(10.))
            .children(tiles);
        Some(measured("attached", list).into_any_element())
    }

    /// An image as large as its place, in its own shape, or nothing where this device lacks it.
    fn picture(small: Small, cx: &App) -> Option<AnyElement> {
        let look = cx.look();
        match small {
            Small::Reading => Some(div().into_any_element()),
            Small::Missing => None,
            Small::Ready(picture) => Some(
                canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<Pixels>, _, window, _| {
                        let place = ObjectFit::Contain.get_bounds(bounds, picture.size(0));
                        // Its place has round corners, which cut one that reaches them.
                        let aside = place.origin - bounds.origin;
                        let rounded = look.radius_sm - aside.x.max(aside.y);
                        let corners = gpui_kit::Corners::all(rounded.max(px(0.)));
                        // One that cannot be drawn leaves its place empty.
                        let _ = window.paint_image(bounds, place, corners, picture, 0, false);
                    },
                )
                .h(px(viewers::ATTACHED_HIGH))
                .w_full()
                .into_any_element(),
            ),
        }
    }

    fn tile(
        &self,
        at: usize,
        image: Attached,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let store = Images::of(cx);
        let small = store.update(cx, |store, cx| store.small(&image, cx));
        let element = ElementId::from(SharedString::from(format!("attached/{}", image.id)));
        let (composer, id) = (cx.entity(), image.id.clone());
        let opens = composer.clone();
        let tile = viewers::attachment(
            element.clone(),
            image.name.clone(),
            Self::picture(small, cx),
            move |_, cx| opens.update(cx, |composer, cx| composer.open_large(at, cx)),
        );
        let tile = tile
            .on_remove(move |_, cx| composer.update(cx, |composer, cx| composer.detach(&id, cx)));
        arriving((element, "tile"), tile, window, cx)
    }

    /// Opens an attached image large, once this computer holds it.
    fn open_large(&mut self, at: usize, cx: &mut Context<Self>) {
        let images = self.content.images.clone();
        let store = Images::of(cx);
        let held = store.update(cx, |store, cx| store.keep(&images, cx));
        cx.spawn(async move |_, cx| {
            // One that could not be kept opens as far as it can be read.
            let _ = held.await;
            cx.update(|cx| {
                let images = images.iter().map(Attached::image).collect();
                viewers::open_image(images, at, cx);
            });
        })
        .detach();
    }

    /// The lines under the text: what the lists say, what goes on, and what went wrong.
    pub(super) fn notices(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = cx.look();
        let mut lines = Vec::new();
        let role = |alert: bool| if alert { Role::Alert } else { Role::Status };
        if let Some((words, alert)) = self.assist.read(cx).notice() {
            let line = div()
                .id("command-notice")
                .role(role(alert))
                .aria_label(words.clone())
                .flex_none()
                .mt(px(6.))
                .text_color(look.text_muted)
                .text_size(look.text_sm)
                .leading(look.leading_normal)
                .child(words);
            lines.push(measured("command-notice", line).into_any_element());
        }
        let says = |id, words: SharedString, alert, window: &mut Window, cx: &mut App| {
            let ink = if alert { look.warning } else { look.text_muted };
            let line = div()
                .id(id)
                .role(role(alert))
                .aria_label(words.clone())
                .flex_none()
                .mt(px(8.))
                .text_color(ink)
                .text_size(look.text_sm)
                .leading(look.leading_normal)
                .child(words);
            arriving(id, measured(id, line), window, cx)
        };
        if self.reading > 0 {
            let reading = "Reading images…".into();
            lines.push(says("reading-images", reading, false, window, cx));
        }
        lines.extend(comparisons::notice(window, cx));
        lines.extend(worktrees::notice(window, cx));
        if self.keeping {
            let saving = "Saving images…".into();
            lines.push(says("saving-images", saving, false, window, cx));
        }
        if let Some(trouble) = self.trouble.clone() {
            lines.push(says("composer-trouble", trouble, true, window, cx));
        }
        lines
    }

    /// A spinner in place of an icon, for what is on its way.
    pub(super) fn busy(size: f32, cx: &App) -> AnyElement {
        spinner(size, cx.look().text_muted, cx)
    }
}
