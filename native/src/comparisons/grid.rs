//! ComparisonView.svelte: a comparison's runs side by side in the chat's place. The task stands once at
//! the top, then a column per run: its model, how it stands, its time, tokens, cost and changed
//! files beside Pick (grid/heading.rs), and the run's own messages as its chat shows them, live while
//! it runs.
mod heading;

use super::{
    dialog::{self, Doing},
    list,
    names::{Named, named},
    numbers::{Numbers, Standing, counted_of, stamp},
    send,
    stack::{Kept, Stack},
};
use crate::{
    chat,
    client::Host,
    format,
    look::HasLook,
    model::{
        Chat, HasModel, Provider, folder_name,
        names::reply_model_name,
        settings::{Comparison, ComparisonRun},
    },
    ui::{Button, Kind, ModelMark, TextStyles, icon, layered, measured, scroll_box},
};
use gpui_kit::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Point, Render, Role,
    ScrollHandle, SharedString, Styled, Subscription, Task, Window, div, prelude::*, px, relative,
};
use serde_json::Value;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// The least a run's column is wide.
const COLUMN: f32 = 360.;
/// A task longer than this, or of more lines, opens whole only when asked.
const LONG: (usize, usize) = (240, 3);

/// What the view keeps of a run from frame to frame.
struct Run {
    chat: Entity<Chat>,
    messages: Rc<RefCell<Kept>>,
    /// Which state of its messages the numbers are of.
    stamp: Option<u64>,
    numbers: Option<Numbers>,
    _counting: Option<Task<()>>,
}

pub(super) struct Grid {
    comparison: SharedString,
    runs: HashMap<SharedString, Run>,
    task_open: bool,
    scroll: ScrollHandle,
    _hears: [Subscription; 2],
}

/// A run as its column draws it.
struct Column {
    run: ComparisonRun,
    chat: Option<Entity<Chat>>,
    named: Named,
    /// Its number among runs of the same model, reasoning and account.
    repeat: Option<usize>,
    picked: bool,
}

impl Grid {
    pub fn new(comparison: SharedString, cx: &mut Context<Self>) -> Self {
        let workspace = cx.model().workspace.clone();
        let hears = [
            cx.observe(&workspace, |grid, _, cx| {
                grid.follow(cx);
                cx.notify();
            }),
            chat::follow(cx),
        ];
        let mut grid = Self {
            comparison,
            runs: HashMap::new(),
            task_open: false,
            scroll: ScrollHandle::new(),
            _hears: hears,
        };
        grid.follow(cx);
        grid
    }

    /// What the run `chat` used and changed, once that was worked out.
    #[cfg(test)]
    pub fn numbers_of(&self, chat: &str) -> Option<Numbers> {
        self.runs.get(chat)?.numbers
    }

    fn comparison(&self, cx: &App) -> Option<Comparison> {
        let settings = cx.model().workspace.read(cx).settings();
        let mut list = settings.comparisons.iter();
        list.find(|it| it.id == self.comparison).cloned()
    }

    /// Holds the chat of every run whole while this shows, but for those that were deleted.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let runs = self.comparison(cx).map(|it| it.runs).unwrap_or_default();
        let workspace = cx.model().workspace.clone();
        let there = |id: &SharedString, cx: &App| workspace.read(cx).row(id).is_some();
        self.runs.retain(|id, _| {
            let runs = runs.iter().any(|run| run.conversation_id == *id);
            runs && there(id, cx)
        });
        for run in runs {
            let id = run.conversation_id;
            if self.runs.contains_key(&id) {
                continue;
            }
            let held = workspace.update(cx, |workspace, cx| workspace.hold(&id, cx));
            let Some(chat) = held else { continue };
            let of = id.clone();
            cx.observe(&chat, move |grid, _, cx| {
                grid.count(&of, cx);
                cx.notify();
            })
            .detach();
            let held = Run {
                chat,
                messages: Rc::default(),
                stamp: None,
                numbers: None,
                _counting: None,
            };
            self.runs.insert(id.clone(), held);
            self.count(&id, cx);
        }
    }

    /// Works out what a run used and changed again once that is another, away from the window's
    /// thread.
    fn count(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let Some(run) = self.runs.get_mut(id) else {
            return;
        };
        let chat = run.chat.read(cx);
        let now = stamp(&chat.messages);
        if run.stamp == Some(now) {
            return;
        }
        run.stamp = Some(now);
        let (provider, of) = (chat.settings.provider, counted_of(&chat.messages));
        let counted = cx.background_spawn(async move { Numbers::count(provider, &of) });
        let id = id.clone();
        run._counting = Some(cx.spawn(async move |grid, cx| {
            let numbers = counted.await;
            let _ = grid.update(cx, |grid, cx| {
                if let Some(run) = grid.runs.get_mut(&id) {
                    run.numbers = Some(numbers);
                    cx.notify();
                }
            });
        }));
    }

    /// What the run `id` said and did, but for the task, which stands above them all.
    fn messages(&self, id: &SharedString, cx: &mut App) -> Option<Stack> {
        let run = self.runs.get(id)?;
        let messages = run.chat.read(cx).messages.iter().enumerate().skip(1);
        Some(Stack {
            shown: messages
                .map(|(at, message)| (at, message.id.clone()))
                .collect(),
            messages: chat::beside(&run.chat, cx),
            kept: run.messages.clone(),
        })
    }

    /// The runs in order, those that are the same numbered.
    fn columns(&self, comparison: &Comparison, cx: &mut Context<Self>) -> Vec<Column> {
        let mut columns: Vec<Column> = Vec::new();
        for run in &comparison.runs {
            let held = self.runs.get(&run.conversation_id);
            let chat = held.map(|held| held.chat.clone());
            let named = match &chat {
                Some(chat) => {
                    let chat = chat.read(cx);
                    let reply = chat.messages.iter().find(|message| message.is_reply());
                    let model = reply.map(reply_model_name);
                    let own = reply.and_then(|reply| reply.settings.as_deref());
                    let settings = own.unwrap_or(&chat.settings).clone();
                    named(&settings, model, cx)
                }
                None => Named {
                    label: "Deleted run".into(),
                    mark: ModelMark::of(Provider::Claude, ""),
                    account: None,
                },
            };
            columns.push(Column {
                run: run.clone(),
                picked: comparison.picked.as_ref() == Some(&run.conversation_id),
                chat,
                named,
                repeat: None,
            });
        }
        let keys: Vec<(SharedString, Option<SharedString>)> = columns
            .iter()
            .map(|column| {
                let chat = column.chat.as_ref().map(|chat| chat.read(cx));
                let connection = chat.and_then(|chat| chat.settings.connection_id.clone());
                (column.named.label.clone(), connection)
            })
            .collect();
        for (at, column) in columns.iter_mut().enumerate() {
            let same = |known: &&(_, _)| **known == keys[at];
            if keys.iter().filter(same).count() > 1 {
                column.repeat = Some(keys[..=at].iter().filter(same).count());
            }
        }
        columns
    }

    fn pick(&self, run: Option<&SharedString>, cx: &mut App) {
        let workspace = cx.model().workspace.clone();
        let picked = run.map(|run| Value::from(run.to_string()));
        let now = format::now();
        workspace.update(cx, |workspace, cx| {
            let fields = [("picked", picked)];
            workspace.change_settings(|raw| list::change(raw, &self.comparison, now, &fields), cx);
        });
    }

    /// What the runs are of, and what can be done with the one picked.
    fn header(&self, comparison: &Comparison, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        // The window's title names the comparison; its heading is for assistive technology.
        let lead = list::lead(comparison);
        let title = lead.and_then(|lead| cx.model().workspace.read(cx).row(lead));
        let title = title.map(|row| row.title.clone()).unwrap_or_default();
        let folder = comparison.location.as_ref().filter(|it| it.has_folder());
        let runs = format!("{} runs", comparison.runs.len());
        let folder = folder.map(|folder| folder_name(&folder.path).to_owned());
        let turns = comparison.one_at_a_time == Some(true);
        let turns = turns.then(|| "One at a time".to_owned());
        let said: Vec<String> = [Some(runs), folder, turns].into_iter().flatten().collect();
        // Only the computer that made the worktrees can apply or remove them.
        let made_here = comparison.location.as_ref().is_some_and(|location| {
            let workspace = cx.model().workspace.read(cx);
            workspace.host_of_environment(&location.environment_id) == Host::Here
        });
        let stand = comparison.isolation == "worktree" && comparison.removed.is_none() && made_here;
        let opens = |doing: Doing, comparison: &Comparison| {
            let comparison = comparison.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                dialog::open(doing, &comparison, cx)
            }
        };
        let applied = comparison.applied.is_some().then(|| {
            let mark = icon("check", 14.).color(look.success);
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .sized(look.text_sm, &look)
                .text_color(look.success)
                .child(mark)
                .child("Applied")
        });
        let apply = (stand && comparison.picked.is_some()).then(|| {
            Button::new("apply", "Apply to folder").on_click(opens(Doing::Apply, comparison))
        });
        let remove = stand.then(|| {
            Button::icon("remove-worktrees", icon("trash", 16.), "Remove worktrees")
                .on_click(opens(Doing::Remove, comparison))
        });
        let header = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(16.))
            .gap_y(px(8.))
            .px(px(14.))
            .py(px(10.))
            .border_b_1()
            .border_color(look.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w(px(0.))
                    .text_color(look.text_muted)
                    .child(
                        div()
                            .id("comparison-title")
                            .role(Role::Heading)
                            .aria_label(title)
                            .child(icon("columns-3", 16.).color(look.text_muted)),
                    )
                    .child(
                        div()
                            .sized(look.text_sm, &look)
                            .whitespace_nowrap()
                            .child(said.join(" · ")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .children(applied)
                    .children(apply)
                    .children(remove),
            );
        measured("comparison-header", header)
    }

    /// The task every run was sent, once.
    fn task(&self, lead: Option<&Entity<Chat>>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let chat = lead?.read(cx);
        let message = chat.messages.first()?;
        let (text, images) = (message.text().trim().to_owned(), message.images.len());
        if text.is_empty() && images == 0 {
            return None;
        }
        let long = text.chars().count() > LONG.0 || text.lines().count() > LONG.1;
        let shown = match images {
            0 => text,
            images => {
                let between = if text.is_empty() { "" } else { " · " };
                let noun = if images == 1 { "image" } else { "images" };
                format!("{text}{between}{images} {noun}")
            }
        };
        let open = self.task_open;
        let more = long.then(|| {
            Button::new("task-more", if open { "Show less" } else { "Show all" })
                .kind(Kind::Text)
                .expanded(open)
                .on_click(cx.listener(move |grid, _, _, cx| {
                    grid.task_open = !open;
                    cx.notify();
                }))
        });
        let task = div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(12.))
            .px(px(14.))
            .py(px(10.))
            .border_b_1()
            .border_color(look.border)
            .bg(look.surface_1)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(look.text_sm)
                    .leading(look.leading_normal)
                    .text_color(look.text)
                    .when(!open, |text| text.line_clamp(LONG.1).text_ellipsis())
                    .child(shown),
            )
            .children(more);
        Some(measured("comparison-task", task).into_any_element())
    }

    /// The column of the run at `at` of `count`, all of one width.
    fn column(
        &mut self,
        at: usize,
        count: usize,
        column: Column,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = column.run.conversation_id.clone();
        let standing = match &column.chat {
            Some(chat) => Standing::of(&chat.read(cx).messages),
            None => Standing::Waiting,
        };
        let name = match column.repeat {
            Some(repeat) => format!("{} #{repeat}", column.named.label),
            None => column.named.label.to_string(),
        };
        let header = self.run_header(at, &column, standing, window, cx);
        // Its heading stays in view as the columns are scrolled, over what goes beneath it.
        let stuck = (-self.scroll.offset().y).max(px(0.));
        let messages = self.messages(&id, cx);
        let waits = (standing == Standing::Waiting).then(|| {
            let start = column.chat.is_some().then(|| {
                Button::new(SharedString::from(format!("run-{at}/start")), "Start now")
                    .leading(icon("play", 14.))
                    .gap(px(6.))
                    .on_click(move |_, _, cx| send::start_waiting(&id, cx))
            });
            let waits = div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(16.))
                .sized(look.text_sm, &look)
                .text_color(look.text_muted)
                .child("Waiting")
                .children(start);
            measured(format!("run-{at}-waiting"), waits)
        });
        let drawn = div()
            .id(SharedString::from(format!("run-{at}")))
            .role(Role::Article)
            .aria_label(name)
            .flex()
            // What is drawn last lies over the rest: the heading, which stands first.
            .flex_col_reverse()
            .flex_none()
            .w(relative(1. / count as f32))
            .when(at + 1 < count, |this| {
                this.border_r_1().border_color(look.border)
            })
            .when(column.picked, |this| this.bg(look.accent_soft))
            .child(
                div()
                    .flex_auto()
                    .min_w(px(0.))
                    .pt(px(4.))
                    .px(px(14.))
                    .pb(px(24.))
                    .children(messages)
                    .children(waits),
            )
            .child(
                div()
                    .flex_none()
                    .relative()
                    .top(stuck)
                    .child(measured(format!("run-{at}-header"), header)),
            );
        measured(format!("run-{at}"), drawn).into_any_element()
    }
}

impl Render for Grid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let whole = div()
            .id("comparison")
            .role(Role::Region)
            .aria_label("Comparison")
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .min_w(px(0.))
            .min_h(px(0.));
        // It may be deleted while it shows, just before the window goes elsewhere.
        let Some(mut comparison) = self.comparison(cx) else {
            return whole;
        };
        if comparison.removed.is_some() {
            for run in &mut comparison.runs {
                run.branch = None;
            }
        }
        let columns = self.columns(&comparison, cx);
        let lead = columns.first().and_then(|column| column.chat.clone());
        let count = columns.len();
        let drawn: Vec<AnyElement> = columns
            .into_iter()
            .enumerate()
            .map(|(at, column)| self.column(at, count, column, window, cx))
            .collect();
        let grid = div()
            .flex()
            .flex_none()
            .w_full()
            .min_w(px(COLUMN * count as f32))
            .min_h_full()
            .children(drawn);
        let runs = scroll_box("comparison-runs")
            .both_ways()
            .track(&self.scroll)
            .flex_1()
            .min_h(px(0.))
            .child(grid);
        // What stands above them is on no layer, whether or not they are on one.
        let scrolls = self.scroll.max_offset() != Point::default();
        whole
            .child(self.header(&comparison, cx))
            .children(self.task(lead.as_ref(), cx))
            .child(match scrolls {
                true => layered(runs).into_any_element(),
                false => runs.into_any_element(),
            })
    }
}
