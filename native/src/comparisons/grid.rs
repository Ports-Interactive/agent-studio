//! A comparison's runs side by side in the chat's place. The task stands once at the top, then a column
//! per run: its model, its time, cost and changed files beside Pick, and the run's own messages as its
//! chat shows them, live while it runs.

use super::{
    dialog::{self, Doing},
    draft::Comparing,
    list,
    names::{Named, named},
    numbers::{Numbers, Standing, counted_of, spent, stamp},
    send,
    stack::{Kept, Stack},
};
use crate::{
    chat,
    client::Host,
    format,
    kit::{El, el, go, ib, many, print, scrolled, sideways, soft, time},
    model::{
        Chat, HasModel, Provider, Status, folder_name,
        names::reply_model_name,
        settings::{Comparison, ComparisonRun},
    },
    panel::{Line, scale_of, time_bar},
    ui::ModelMark,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window,
};
use serde_json::Value;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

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
                    model: "Deleted run".into(),
                    level: SharedString::default(),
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

    /// Whether this computer made the worktrees of the runs and has them still: it alone can apply what is
    /// in them, or remove them.
    fn stand(comparison: &Comparison, cx: &App) -> bool {
        let made_here = comparison.location.as_ref().is_some_and(|location| {
            let workspace = cx.model().workspace.read(cx);
            workspace.host_of_environment(&location.environment_id) == Host::Here
        });
        comparison.isolation == "worktree" && comparison.removed.is_none() && made_here
    }

    /// What can be done with it as a whole, which stands in its head.
    pub fn acts(comparison: &Comparison, cx: &App) -> Vec<El> {
        let applied = comparison
            .applied
            .is_some()
            .then(|| el("small").key("applied").child("Applied"));
        let whole = comparison.clone();
        let removes = Self::stand(comparison, cx).then(|| {
            ib("trash", "Remove the worktrees")
                .key("remove-worktrees")
                .press(move |_, _, cx| dialog::open(Doing::Remove, &whole, cx))
        });
        applied.into_iter().chain(removes).collect()
    }

    /// The task every run was sent, once.
    fn task(&self, lead: Option<&Entity<Chat>>, cx: &mut Context<Self>) -> El {
        let line = el("p.compare-asked").key("comparison-task");
        let message = lead.and_then(|lead| lead.read(cx).messages.first());
        let Some(message) = message else {
            return line;
        };
        let (text, images) = (message.text().trim().to_owned(), message.images.len());
        let long = text.chars().count() > LONG.0 || text.lines().count() > LONG.1;
        let images = (images > 0).then(|| el("small").child(many(images, "image", "images")));
        let open = self.task_open;
        let own = cx.weak_entity();
        let more = long.then(|| {
            el("button.link")
                .key("task-more")
                .expanded(open)
                .child(if open { "Show less" } else { "Show all" })
                .press(move |_, _, cx| {
                    let _ = own.update(cx, |grid, cx| {
                        grid.task_open = !open;
                        cx.notify();
                    });
                })
        });
        line.child(el("span").class_if(long && !open, "short").child(text))
            .children(images)
            .children(more)
    }

    /// What a run took, cost and changed.
    fn facts(&self, column: &Column, cx: &mut Context<Self>) -> Option<El> {
        let chat = column.chat.as_ref()?;
        let runs = chat.read(cx).running().is_some();
        // Only what still runs is drawn again as time passes.
        let now = if runs { cx.clock() } else { 0 };
        let took = time(spent(&chat.read(cx).messages, now) / 1000.);
        let numbers = self.runs.get(&column.run.conversation_id)?.numbers;
        let tokens = numbers.map(|numbers| format!("{} tokens", numbers.tokens()));
        let fact =
            |name: &'static str, value: El| el("div").child(el("dt").child(name)).child(value);
        let cost = numbers.map(|numbers| numbers.cost()).unwrap_or_default();
        let cost = el("dd").title(tokens.unwrap_or_default()).child(cost);
        let (files, added, removed) = numbers.map(|numbers| numbers.files()).unwrap_or_default();
        let lines = (added + removed > 0).then(|| el("b.add").child(format!("+{added}")));
        let files = el("dd")
            .title(format!("+{added} −{removed}"))
            .child(files.to_string())
            .children(lines);
        let list = el("dl.compare-facts")
            .child(fact("Time", el("dd").child(took)))
            .child(fact("Cost", cost))
            .child(fact("Files", files));
        Some(list)
    }

    /// The time of a run's last reply.
    fn line(column: &Column, cx: &mut App) -> Option<Line> {
        let chat = column.chat.as_ref()?;
        let now = if chat.read(cx).running().is_some() {
            cx.clock()
        } else {
            0
        };
        let messages = &chat.read(cx).messages;
        let reply = messages.iter().rev().find(|message| message.is_reply())?;
        Some(Line::of(reply, now))
    }

    /// The column of a run: what it is and came to, what it said, and what can be done with it. The time
    /// of all of them is told on lines `scale` milliseconds long.
    #[allow(
        clippy::too_many_arguments,
        reason = "each says one thing of the column"
    )]
    fn column(
        &mut self,
        at: usize,
        column: Column,
        line: Option<Line>,
        scale: f64,
        comparison: &Comparison,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> El {
        let id = column.run.conversation_id.clone();
        let key = |part: &str| SharedString::from(format!("run-{at}{part}"));
        let standing = match &column.chat {
            Some(chat) => Standing::of(&chat.read(cx).messages),
            None => Standing::Waiting,
        };
        let repeat = column.repeat.map(|repeat| format!("#{repeat}"));
        let told = match standing {
            // The light and the button to pick it say these.
            Standing::Is(Status::Running | Status::Complete) => None,
            other => Some(other.name().to_owned()),
        };
        let level = Some(column.named.level.to_string()).filter(|level| !level.is_empty());
        let level: Vec<String> = [level, repeat, told].into_iter().flatten().collect();
        let account = column.named.account.as_ref();
        let branch = column
            .run
            .branch
            .as_ref()
            .filter(|_| comparison.removed.is_none());
        let title = [account.map(|account| &account.name), branch];
        let title: Vec<&str> = title
            .into_iter()
            .flatten()
            .map(|own| own.as_ref())
            .collect();
        let name = el("span.name")
            .title(title.join("\n"))
            .child(el("span").child(column.named.model.clone()))
            .child(el("small").child(level.join(", ")));
        let picked = column.picked;
        let running = standing == Standing::Is(Status::Running);
        let choose = match running {
            true => el("i.light.work").key(key("-running")),
            false => {
                let (grid, own) = (cx.weak_entity(), id.clone());
                let button = if picked { go("Picked") } else { soft("Pick") };
                button
                    .class("small")
                    .key(key("/pick"))
                    .pressed(picked)
                    .disabled(standing == Standing::Waiting)
                    .press(move |_, _, cx| {
                        let _ = grid.update(cx, |grid, cx| {
                            grid.pick((!picked).then_some(&own), cx);
                        });
                    })
            }
        };
        let header = el("header")
            .key(key("-header"))
            .child(print(
                &column.named.mark,
                20.,
                account.map(|account| account.color),
            ))
            .child(name)
            .child(choose);
        let messages = self.messages(&id, cx);
        let waits = (standing == Standing::Waiting && column.chat.is_some()).then(|| {
            let own = id.clone();
            let starts = soft("Start now")
                .class("small")
                .key(key("/start"))
                .press(move |_, _, cx| send::start_waiting(&own, cx));
            el("div.acts")
                .key(key("-waiting"))
                .child("Waits for the one before it.")
                .child(starts)
        });
        let said = el("div.scroll.compare-in").key(key("-said"));
        let said = match messages {
            Some(messages) => said.put(messages),
            None => said,
        };
        let said = scrolled(key("-scroll"), said.children(waits), window, cx);
        let opens = column.chat.is_some().then(|| {
            soft("Open chat")
                .class("small")
                .key(key("/open"))
                .press(move |_, _, cx| Comparing::open_run(&id, cx))
        });
        let applies = (picked && Self::stand(comparison, cx)).then(|| {
            let folder = comparison.location.as_ref();
            let folder = folder
                .map(|folder| folder_name(&folder.path))
                .unwrap_or_default();
            let whole = comparison.clone();
            go(format!("Apply to {folder}"))
                .class("small")
                .key("apply")
                .press(move |_, _, cx| dialog::open(Doing::Apply, &whole, cx))
        });
        el("section")
            .key(key(""))
            .role("article")
            .says(column.named.label.clone())
            .class_if(picked, "picked")
            .child(header)
            .children(self.facts(&column, cx))
            .children(line.map(|line| {
                time_bar(key("-time"), &line)
                    .scale(scale)
                    .tall()
                    .draw(window, cx)
            }))
            .child(said)
            .child(el("footer").children(opens).children(applies))
    }
}

impl Render for Grid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let whole = el("div.compare")
            .key("comparison")
            .role("region")
            .says("Comparison");
        // It may be deleted while it shows, just before the window goes elsewhere.
        let Some(comparison) = self.comparison(cx) else {
            return whole;
        };
        let columns = self.columns(&comparison, cx);
        let lead = columns.first().and_then(|column| column.chat.clone());
        // One scale for all, so that one sees at a glance who took how long, and with what.
        let lines: Vec<Option<Line>> = columns.iter().map(|own| Self::line(own, cx)).collect();
        let longest = lines
            .iter()
            .flatten()
            .fold(20_000., |most: f64, line| most.max(line.took));
        let short = [30_000., 45_000.]
            .into_iter()
            .find(|scale| *scale >= longest);
        let scale = short.unwrap_or_else(|| scale_of(longest / 1.04));
        let drawn: Vec<El> = columns
            .into_iter()
            .zip(lines)
            .enumerate()
            .map(|(at, (column, line))| {
                self.column(at, column, line, scale, &comparison, window, cx)
            })
            .collect();
        let task = self.task(lead.as_ref(), cx);
        let columns = el("div.compare-cols")
            .key("comparison-runs")
            .children(drawn);
        let columns = sideways("comparison-scroll", columns, window, cx);
        whole.child(task).child(columns)
    }
}
