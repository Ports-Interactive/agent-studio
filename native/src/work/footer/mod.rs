//! What stands under a reply (ReplyFooter.svelte): how long it took and what it used, the files it
//! edited and the memories, its plan, Claude Code's own workflows, and the sub-agents and the
//! background work that still run. Each opens a panel of its own below the row, one at a time. Under
//! that, what can be done with the reply.
mod actions;
mod edited;
mod files;
mod plan;
mod running;
mod usage;
mod workflow;

pub use actions::compaction_row;
pub use edited::{Parted, let_go, of_chat as edits_of_chat, of_reply as edits_of_reply};
pub use files::lists_whole_chat;
pub use running::{Aside, asides};

use super::{
    lane::Lane,
    marks::{figures, told, words},
    moves, opened,
    pieces::version,
    plan::{native_label, progress},
    times::{self, Total, running_time},
};
use crate::{
    chat::{Of, Piece},
    comparisons, format,
    look::{HasLook, Tokens},
    model::{HasModel, Message},
    motion::{fading, moving},
    ui::{Held, Hinted, TextStyles, Touchable, icon, measured, ringed, scroll_box},
    usage::{self as spent, Spend},
};
use gpui_kit::{
    AnyElement, App, Div, Hsla, IntoElement, ParentElement, Role, SharedString, Stateful, Styled,
    Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// Where the panel that shows is kept, among what is open of the message.
const PANEL: &str = "footer";

/// Something the row opens.
#[derive(Clone, Debug, PartialEq)]
enum Section {
    Usage,
    Files,
    Memories,
    Plan,
    /// One of Claude Code's workflows, by its id.
    Workflow(SharedString),
    Subagents,
    Background,
}

impl Section {
    fn name(&self) -> SharedString {
        match self {
            Self::Usage => "usage".into(),
            Self::Files => "files".into(),
            Self::Memories => "memory".into(),
            Self::Plan => "plan".into(),
            Self::Workflow(id) => format!("workflow:{id}").into(),
            Self::Subagents => "subagents".into(),
            Self::Background => opened::BACKGROUND.into(),
        }
    }
}

/// What the footer shows of its reply.
struct Shows {
    of: Of,
    /// The running reply's work, or the finished one's.
    lane: Rc<Lane>,
}

/// The footer of a reply: its row, the panel that is open, and what can be done with the reply.
pub fn footer(of: &Of, cx: &mut App) -> Vec<Piece> {
    let _ = opened::opened(cx).read(cx);
    let Some(work) = super::kept::work(of, cx) else {
        return Vec::new();
    };
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    if !message.is_reply() || message.compact {
        return Vec::new();
    }
    let lane = Lane::new(of, &work, "footer".into(), message.is_running(), None);
    let shows = Rc::new(Shows {
        of: of.clone(),
        lane,
    });
    let sections = shows.sections(cx);
    let open = opened::shows(&of.message, PANEL, cx);
    let open = open.and_then(|open| sections.iter().find(|section| section.name() == open));
    let open = open.cloned();
    // The row can wrap otherwise as what it says changes.
    let changes = of.read(cx).map_or(0, |message| message.changes);
    let generation = opened::generation(&of.message, cx);
    let made_of = version((changes, generation, sections.len()));
    let row = shows.clone();
    let draw = move |window: &mut Window, cx: &mut App| row.row(window, cx);
    let mut pieces = vec![Piece::new(of.key("footer"), made_of, draw).margins(12., 0.)];
    if let Some(section) = open {
        pieces.extend(shows.panel(&section, version((changes, generation)), cx));
    }
    pieces.extend(actions::actions(of, cx));
    pieces
}

impl Shows {
    fn message<'a>(&self, cx: &'a App) -> Option<&'a Message> {
        self.lane.message(cx)
    }

    /// Everything the row can open now.
    fn sections(&self, cx: &mut App) -> Vec<Section> {
        let ended = self
            .message(cx)
            .is_some_and(|message| !message.is_running());
        let mut sections = Vec::new();
        if ended {
            sections.extend([Section::Usage, Section::Files]);
            if !edited::of_reply(&self.of, cx).memories.files.is_empty() {
                sections.push(Section::Memories);
            }
        }
        let Some(message) = self.message(cx) else {
            return sections;
        };
        if progress(message).is_some() {
            sections.push(Section::Plan);
        }
        let runs = message
            .native_workflows
            .iter()
            .flat_map(|flows| &flows.runs);
        sections.extend(runs.map(|run| Section::Workflow(run.id.clone())));
        if !running::agents(&self.of, cx).is_empty() {
            sections.push(Section::Subagents);
        }
        if !running::asides(&self.of, cx).is_empty() {
            sections.push(Section::Background);
        }
        sections
    }

    /// What the reply used and cost. A run beside others leaves its share of the limits out, as it
    /// does what its chat took: their headings tell the runs apart.
    fn spend(&self, cx: &App) -> Spend {
        let chat = self.of.chat.read(cx);
        let spend = self
            .message(cx)
            .map(|message| spent::spend(chat, message, cx));
        let mut spend = spend.unwrap_or_default();
        if comparisons::stands_beside(&self.of.chat_id, cx) {
            spend.limits.clear();
        }
        spend
    }

    /// What the chat's replies through this one took together.
    fn total(&self, cx: &App) -> Option<Total> {
        let total = times::total(&self.of.chat.read(cx).messages, &self.of.message);
        total.filter(|_| !comparisons::stands_beside(&self.of.chat_id, cx))
    }

    fn row(self: &Rc<Self>, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let Some(message) = self.message(cx) else {
            return div().into_any_element();
        };
        let (runs, status) = (message.is_running(), message.status);
        let plan = progress(message);
        let flows = message
            .native_workflows
            .iter()
            .flat_map(|flows| &flows.runs);
        let flows: Vec<(SharedString, SharedString, &'static str)> = flows
            .map(|run| {
                let name = Some(run.name.clone()).filter(|name| !name.is_empty());
                let name = name.unwrap_or("Claude workflow".into());
                (run.id.clone(), name, native_label(run.status, status))
            })
            .collect();
        let mut row: Vec<AnyElement> = Vec::new();
        if runs {
            row.push(self.running_time(cx));
        } else {
            row.push(self.time(window, cx));
            let parted = edited::of_reply(&self.of, cx);
            let count = match (parted.files.files.len(), parted.files.recorded) {
                (0, false) => "—".to_owned(),
                (count, _) => count.to_string(),
            };
            let toggle =
                Toggle::new(Section::Files, "file-code-corner", "Files edited").count(count);
            row.push(self.toggle(toggle, window, cx));
            let memories = parted.memories.files.len();
            if memories > 0 {
                let toggle = Toggle::new(Section::Memories, "brain", "Memories");
                let toggle = toggle.count(memories.to_string());
                row.push(self.toggle(toggle, window, cx));
            }
        }
        if let Some(plan) = plan {
            let told = plan.told("step");
            let hint = match &plan.current {
                Some(current) => format!("{told}: {current}"),
                None => told,
            };
            let toggle = Toggle::new(Section::Plan, "list-checks", plan.title.clone())
                .count(format!("{}/{}", plan.count, plan.total))
                .current(plan.current)
                .hint(hint);
            row.push(self.toggle(toggle, window, cx));
        }
        for (id, name, label) in flows {
            let toggle = Toggle::new(Section::Workflow(id), "workflow", name)
                .count(label)
                .hint("Native Claude workflow");
            row.push(self.toggle(toggle, window, cx));
        }
        let agents = running::agents(&self.of, cx).len();
        if agents > 0 {
            let hint = match agents {
                1 => "1 sub-agent running".to_owned(),
                agents => format!("{agents} sub-agents running"),
            };
            let toggle = Toggle::new(Section::Subagents, "bot", "Sub-agents")
                .count(agents.to_string())
                .hint(hint);
            row.push(self.toggle(toggle, window, cx));
        }
        let asides = running::asides(&self.of, cx).len();
        if asides > 0 {
            let toggle = Toggle::new(Section::Background, "layers", "Background work")
                .count(asides.to_string())
                .hint(format!("{asides} running in the background"));
            row.push(self.toggle(toggle, window, cx));
        }
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(6.))
            .gap_y(px(2.))
            .ml(px(-6.))
            .sized(look.text_xs, &look)
            .text_color(look.text_muted)
            .children(row)
            .into_any_element()
    }

    /// How long a running reply has taken, which the row of its chat in the sidebar counts by the
    /// same clock.
    fn running_time(&self, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let began = self
            .message(cx)
            .and_then(|message| format::parse(&message.created_at));
        let said: SharedString = match began {
            Some(began) => running_time(cx.clock() - began).into(),
            None => "Elapsed time unavailable".into(),
        };
        let line = room(&look)
            .id(self.of.key("footer/time"))
            .role(Role::Timer)
            .aria_label("Current reply elapsed time")
            .aria_value(said.clone())
            .whitespace_nowrap()
            .font_features(figures(&look))
            .child(icon("clock-3", 13.).color(look.text_muted))
            .child(said);
        measured(self.of.key("footer/time"), line).into_any_element()
    }

    /// How long a reply took, the chat's replies through it together, and its share of the
    /// account's limits.
    fn time(self: &Rc<Self>, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let Some(message) = self.message(cx) else {
            return div().into_any_element();
        };
        let elapsed = message.duration_ms.map(format::reply_time);
        let elapsed = elapsed.unwrap_or("Time not recorded".into());
        let total = self.total(cx).map(|total| match total_words(total) {
            Some(total) => format!("{total} total"),
            None => "Total time not recorded".to_owned(),
        });
        let limits = self.spend(cx).limits;
        let mut says = elapsed.clone();
        for part in total.iter().cloned().chain(
            limits
                .iter()
                .map(|limit| format!("{} {}", limit.label, limit.share)),
        ) {
            says.push_str(&format!(", {part}"));
        }
        let quiet = look.text_faint;
        let toggle = Toggle {
            says: Some(format!("Reply time, usage and cost: {says}").into()),
            draw: Some(Box::new(move |line: Div, _: Hsla| {
                line.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(10.))
                        .gap_y(px(4.))
                        .whitespace_nowrap()
                        .child(elapsed)
                        .children(total.map(|total| {
                            div()
                                .id("total")
                                .text_color(quiet)
                                .hint("Recorded AI time in this conversation through this reply")
                                .child(total)
                        }))
                        .children(limits.into_iter().enumerate().map(|(at, limit)| {
                            let across = match limit.windows {
                                0 | 1 => String::new(),
                                windows => format!(" across {windows} windows"),
                            };
                            div()
                                .id(("limit", at))
                                .text_color(quiet)
                                .hint(format!("{} limit used{across}", limit.label))
                                .child(format!("{} {}", limit.label, limit.share))
                        })),
                )
            })),
            ..Toggle::new(Section::Usage, "", "")
        };
        self.toggle(toggle, window, cx)
    }

    /// Opens a panel under the row, in place of the one that shows, or closes it.
    fn toggle(self: &Rc<Self>, toggle: Toggle, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let name = toggle.section.name();
        let open = opened::shows(&self.of.message, PANEL, cx).as_ref() == Some(&name);
        let id = self.of.key(format_args!("footer/{name}-toggle"));
        let held = Held::new(id, None, true, window, cx);
        let id = held.id.clone();
        let lit = open || held.hovered();
        let (ground, color) = match lit {
            true => (look.hover, look.text),
            false => (gpui_kit::transparent_black(), look.text_muted),
        };
        let ground = fading(&id, "background", ground, window, cx);
        let color = fading(&id, "color", color, window, cx);
        let turned = if open { 0.5 } else { 0. };
        let (over, curve) = (look.duration, look.ease_out);
        let turned = moving(&id, "arrow", turned, over, curve, window, cx);
        let mut says = toggle
            .says
            .clone()
            .unwrap_or(toggle.label.clone())
            .to_string();
        for more in [toggle.count.clone(), toggle.current.clone()]
            .into_iter()
            .flatten()
        {
            says.push_str(&format!(", {more}"));
        }
        let line = room(&look).min_w(px(0.)).max_w_full().child(
            icon("chevron-down", 13.)
                .color(look.text_faint)
                .turned(turned),
        );
        let line = match toggle.draw {
            Some(draw) => draw(line.font_features(figures(&look)), color),
            None => toggle_words(line, &toggle, color, &look),
        };
        let shows = self.clone();
        let button = base::Button::new(id)
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(says)
            .aria_expanded(open)
            .relative()
            .block()
            .max_w_full()
            .rounded(look.radius_sm)
            .bg(ground)
            .text_color(color)
            .cursor_pointer()
            .when_some(toggle.hint, |this, hint| this.hint(hint))
            .on_click(move |_, _, cx| {
                let what = (!open).then(|| name.clone());
                opened::show(&shows.of, &PANEL.into(), what, cx);
            })
            .child(line);
        ringed(button, &held, look.radius_sm).into_any_element()
    }

    fn panel(self: &Rc<Self>, section: &Section, made_of: u64, cx: &mut App) -> Vec<Piece> {
        match section {
            Section::Files => files::pieces(self, false, made_of, cx),
            Section::Memories => files::pieces(self, true, made_of, cx),
            section => {
                let (shows, section) = (self.clone(), section.clone());
                let own = self.clone();
                let flow = match &section {
                    Section::Workflow(id) => Some(id.clone()),
                    _ => None,
                };
                let name = self.of.key(format_args!("footer/{}", section.name()));
                let draw = move |window: &mut Window, cx: &mut App| {
                    let panel = match &section {
                        Section::Usage => usage::panel(&shows, window, cx),
                        Section::Plan => plan::panel(&shows, window, cx),
                        Section::Workflow(id) => workflow::panel(&shows, id, window, cx),
                        Section::Subagents => running::agents_panel(&shows, window, cx),
                        _ => running::asides_panel(&shows, cx),
                    };
                    appearing(&shows.of, panel, window, cx)
                };
                let piece = Piece::new(name, made_of, draw);
                vec![match flow {
                    Some(id) => piece.says(move |cx| workflow::said(&own, &id, cx)),
                    None => piece,
                }]
            }
        }
    }
}

/// A panel fades in each time its toggle shows it.
fn appearing(of: &Of, panel: AnyElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let since = opened::shows_since(&of.message, PANEL, cx);
    moves::revealed(since, panel, window, cx)
}

/// The box a panel of the footer stands in, as wide as the reply (`.progress-panel`).
fn boxed(look: &Tokens) -> Div {
    div()
        .w_full()
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.surface_1)
        .text_color(look.text_secondary)
        .sized(look.text_sm, look)
}

/// The most a panel is high, its borders with it.
const HIGHEST: f32 = 300.;

/// A panel below the row, `called` as its toggle is, which scrolls when it holds more than it shows.
fn panel(
    name: SharedString,
    called: impl Into<SharedString>,
    content: impl IntoElement,
    look: &Tokens,
) -> AnyElement {
    let scrolls = scroll_box(name.clone()).flex_auto().min_h(px(0.));
    let panel = boxed(look)
        .id("panel")
        .role(Role::Region)
        .aria_label(called)
        .flex()
        .flex_col()
        .max_h(px(HIGHEST))
        .child(scrolls.child(content));
    div()
        .w_full()
        .pt(px(6.))
        .child(measured(name, panel))
        .into_any_element()
}

/// One of the row's own rooms.
fn room(look: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_h(px(26.))
        .pl(px(6.))
        .pr(px(8.))
        .py(px(3.))
        .sized(look.text_xs, look)
}

fn total_words(total: Total) -> Option<String> {
    let ms = total.ms?;
    let least = if total.missing > 0 { "≥ " } else { "" };
    Some(format!("{least}{}", format::reply_time(ms)))
}

type DrawsToggle = Box<dyn FnOnce(Div, Hsla) -> Div>;

/// Something of the row that opens a panel.
struct Toggle {
    section: Section,
    icon: &'static str,
    label: SharedString,
    count: Option<SharedString>,
    /// The step a plan is at.
    current: Option<SharedString>,
    hint: Option<SharedString>,
    says: Option<SharedString>,
    draw: Option<DrawsToggle>,
}

impl Toggle {
    fn new(section: Section, icon: &'static str, label: impl Into<SharedString>) -> Self {
        Self {
            section,
            icon,
            label: label.into(),
            count: None,
            current: None,
            hint: None,
            says: None,
            draw: None,
        }
    }

    fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }

    fn current(mut self, current: Option<SharedString>) -> Self {
        self.current = current;
        self
    }

    fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// What a toggle says, its label cut short where it names something of the user's.
fn toggle_words(line: Div, toggle: &Toggle, color: Hsla, look: &Tokens) -> Div {
    let named = !matches!(toggle.section, Section::Files | Section::Memories);
    // As wide as 14 letters, and 22 of a step.
    let size = look.text_xs;
    line.whitespace_nowrap()
        .child(icon(toggle.icon, 13.).color(color))
        .child(
            div()
                .when(named, |this| this.max_w(size * 14.).one_line())
                .child(toggle.label.clone()),
        )
        .children(toggle.count.clone().map(|count| {
            div()
                .flex_none()
                .font_features(figures(look))
                .text_color(look.text_secondary)
                .child(count)
        }))
        .children(toggle.current.clone().map(|current| {
            div()
                .max_w(size * 22.)
                .one_line()
                .text_color(look.text_faint)
                .child(current)
        }))
}

/// A quiet line of a panel's.
fn quiet(said: impl Into<SharedString>, look: &Tokens) -> Stateful<Div> {
    let said = said.into();
    told(div(), said.clone())
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(said)
}

/// A mark and words at the end of a panel's row.
fn small(look: &Tokens) -> Div {
    words(look.text_xs, look.text_muted, look)
        .gap(px(6.))
        .font_features(figures(look))
}
