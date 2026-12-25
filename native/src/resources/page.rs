//! What this computer is at, as Usage has it: how much of its processor, its memory and its graphics is
//! used and was in the last ten minutes, and which programs, chats and workflows use them.
use super::words::{
    Column, by_column, engine_name, memory, owner_chat, owner_id, owner_name, percent,
    program_order,
};
use crate::{
    kit::{El, el, icon, item, menu_here, svg},
    model::{
        HasModel, Resources,
        resources::{Adapter, Details, OwnerUse, Point, SPAN, Split, Usage, Use},
    },
    reservations, sidebar,
};
use gpui_kit::{
    App, Context, InteractiveElement as _, IntoElement, MouseButton, Render, SharedString, Window,
};
use std::{collections::HashSet, fmt::Write as _};

/// How many programs of one show until all are asked for.
const FIRST: usize = 8;
/// How wide and high a wave is drawn, and how much of that a whole takes.
const WAVE: [f64; 2] = [120., 28.];
const WHOLE: f64 = 26.;
const GB: f64 = 1_073_741_824.;

/// The last ten minutes of something, each reading a share of its whole.
fn wave(history: &[Point], share: impl Fn(&Point) -> Option<f64>) -> El {
    let [wide, high] = WAVE;
    let now = history.last().map_or(0, |last| last.at);
    let mut drawn = String::new();
    let mut run: Vec<(f64, f64)> = Vec::new();
    let mut close = |run: &mut Vec<(f64, f64)>| {
        if let (Some(first), Some(last)) = (run.first().copied(), run.last().copied()) {
            let _ = write!(drawn, "M{:.1} {high}", first.0);
            for (x, y) in run.iter() {
                let _ = write!(drawn, "L{x:.1} {y:.1}");
            }
            let _ = write!(drawn, "L{:.1} {high}Z", last.0);
        }
        run.clear();
    };
    for point in history {
        // One that was not read leaves a gap.
        let Some(share) = share(point) else {
            close(&mut run);
            continue;
        };
        let along = 1. - (now - point.at) as f64 / SPAN as f64;
        run.push((along.max(0.) * wide, high - share.clamp(0., 1.) * WHOLE));
    }
    close(&mut run);
    svg(&format!(
        r#"<svg viewBox="0 0 {wide} {high}" preserveAspectRatio="none"><path d="{drawn}"/></svg>"#
    ))
}

/// How much of the processor, the memory and the graphics is used.
pub fn figures(cx: &mut App) -> El {
    let resources = cx.model().resources.clone();
    let Some(usage) = Resources::read(&resources, cx) else {
        return el("p.none").child("Reads this computer…");
    };
    let history = resources.read(cx).history().clone();
    let most = |of: fn(&Point) -> Option<f64>, says: fn(f64) -> String| {
        let most = history.iter().filter_map(of).fold(0., f64::max);
        format!("At most {} in the last 10 minutes", says(most))
    };
    let own = |split: Split, says: fn(f64) -> String| {
        let others = (split.total - split.studio).max(0.);
        format!(
            "Agent Studio {}, everything else {}",
            says(split.studio),
            says(others)
        )
    };
    let figure = |name: &'static str, value: String, says: [String; 2], wave: El| {
        el("div")
            .key(SharedString::from(format!("computer/{name}")))
            .role("group")
            .says(format!("{name} {value}. {}. {}", says[0], says[1]))
            .title(says.join("\n"))
            .child(el("small").child(name))
            .child(el("b").child(value))
            .child(wave)
    };
    let held = usage.memory;
    let all = if held.total > 0. { held.total } else { 1. };
    let cpu = figure(
        "CPU",
        whole(usage.cpu.total),
        [
            own(usage.cpu, percent),
            most(|point| Some(point.cpu.total), percent),
        ],
        wave(&history, |point| Some(point.cpu.total / 100.)),
    );
    let of_memory = Split {
        total: held.used,
        studio: held.studio,
    };
    let ram = figure(
        "Memory",
        format!("{:.0} of {:.0} GB", held.used / GB, held.total / GB),
        [
            own(of_memory, memory),
            most(|point| Some(point.memory.total), memory),
        ],
        wave(&history, move |point| Some(point.memory.total / all)),
    );
    let gpu = usage.gpu.map(|gpu| {
        figure(
            "Graphics",
            whole(gpu.total),
            [
                own(gpu, percent),
                most(|point| Some(point.gpu?.total), percent),
            ],
            wave(&history, |point| Some(point.gpu?.total / 100.)),
        )
    });
    el("div.figures").child(cpu).child(ram).children(gpu)
}

/// What something takes of the memory, all of a column in one unit but for the least.
fn size(bytes: f64) -> String {
    match bytes / GB {
        0. => "0 GB".into(),
        share if share < 0.05 => "<0.1 GB".into(),
        share => format!("{share:.1} GB"),
    }
}

/// Each GPU by the name its driver gives it: how busy it is, its memory, and each kind of engine at work.
fn graphics(adapters: &[Adapter]) -> Vec<El> {
    let line = |adapter: &Adapter| {
        let mut facts = vec![format!("Agent Studio {}", percent(adapter.studio))];
        if let Some(used) = adapter.memory_used {
            let all = adapter.memory_total.filter(|all| *all > 0.);
            let all = all
                .map(|all| format!(" of {}", memory(all)))
                .unwrap_or_default();
            let own = memory(adapter.studio_memory);
            facts.push(format!(
                "{}{all} of memory, {own} of it Agent Studio’s",
                memory(used)
            ));
        }
        let busy = adapter
            .engines
            .iter()
            .filter(|engine| engine.utilization > 0.);
        facts.extend(busy.map(|engine| {
            format!(
                "{} {}",
                engine_name(&engine.kind),
                percent(engine.utilization)
            )
        }));
        let name = el("span.name")
            .child(el("span").child(adapter.name.clone()))
            .child(el("small").child(facts.join(", ")));
        el("div.line")
            .child(icon("cpu", 16.))
            .child(name)
            .child(el("span.nums").child(percent(adapter.utilization)))
    };
    let lines: Vec<El> = adapters.iter().map(line).collect();
    let head = (!lines.is_empty()).then(|| el("h4").child("Graphics"));
    head.into_iter().chain(lines).collect()
}

/// Who uses what: Agent Studio itself, each chat and what runs for a workflow, and everything else, the
/// most first by the column chosen.
#[derive(Default)]
pub struct Programs {
    sort: Column,
    /// Those whose programs show, and those that show all of them.
    open: HashSet<SharedString>,
    all: HashSet<SharedString>,
}

/// A share as the page has it, in whole percent.
fn whole(share: f64) -> String {
    format!("{}%", share.round())
}

/// What `uses` has of `column`, as a number that is read at a glance.
fn figure_of(column: Column, uses: &Use) -> String {
    match column {
        Column::Cpu => whole(uses.cpu),
        Column::Memory => size(uses.memory),
        Column::Gpu => whole(uses.gpu.unwrap_or(0.)),
    }
}

/// The columns, by the names the page has for them.
const COLUMNS: [(Column, &str); 3] = [
    (Column::Cpu, "CPU"),
    (Column::Memory, "Memory"),
    (Column::Gpu, "Graphics"),
];

fn numbers(uses: &Use) -> Vec<El> {
    let cell = |column: Column| {
        let held = uses
            .gpu_memory
            .filter(|held| column == Column::Gpu && *held > 0.);
        let of_it = held.map(|held| format!(", {} of its memory", memory(held)));
        el("span")
            .title(format!(
                "{}{}",
                column.says(uses),
                of_it.unwrap_or_default()
            ))
            .child(figure_of(column, uses))
    };
    COLUMNS.map(|(column, _)| cell(column)).into()
}

impl Programs {
    fn toggle(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if !self.open.remove(id) {
            self.open.insert(id.clone());
        }
        cx.notify();
    }

    fn owner(&self, owner: &OwnerUse, name: &SharedString, cx: &Context<Self>) -> Vec<El> {
        let id = owner_id(&owner.owner);
        let has_any = !owner.programs.is_empty();
        let open = self.open.contains(&id) && has_any;
        let chat = owner_chat(&owner.owner).cloned();
        let several = (owner.processes > 1).then(|| format!("{} processes", owner.processes));
        let own = cx.weak_entity();
        let toggles = {
            let id = id.clone();
            move |cx: &mut App| {
                let _ = own.update(cx, |own, cx| own.toggle(&id, cx));
            }
        };
        let says = COLUMNS
            .iter()
            .fold(name.to_string(), |says, (column, name)| {
                format!("{says}, {name} {}", figure_of(*column, &owner.uses))
            });
        let (press, menu) = (toggles.clone(), toggles);
        let opens = chat.clone();
        let row = el("button")
            .key(SharedString::from(format!("uses/{id}")))
            .says(says)
            .expanded(open)
            .disabled(!has_any && chat.is_none())
            .child(match several {
                Some(several) => el("span").title(several).child(name.clone()),
                None => el("span").child(name.clone()),
            })
            .children(numbers(&owner.uses))
            // A chat opens, and any other shows its programs, which a chat's menu does.
            .press(move |_, _, cx| match &opens {
                Some(chat) => sidebar::open(chat, cx),
                None => press(cx),
            })
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                let (chat, menu) = (chat.clone(), menu.clone());
                menu_here("programs", event.position)
                    .label("Programs")
                    .open(
                        move |_, _| {
                            let (chat, menu) = (chat.clone(), menu.clone());
                            let opens = chat.map(|chat| {
                                item("Open the chat")
                                    .icon("message-square")
                                    .press(move |_, cx| sidebar::open(&chat, cx))
                                    .into()
                            });
                            let shows = item(if open {
                                "Hide its programs"
                            } else {
                                "Its programs"
                            })
                            .icon("list")
                            .off(!has_any)
                            .press(move |_, cx| menu(cx));
                            opens.into_iter().chain([shows.into()]).collect()
                        },
                        window,
                        cx,
                    );
            });
        let mut rows = vec![row];
        if open {
            rows.extend(self.programs(&id, owner, cx));
        }
        rows
    }

    fn programs(&self, id: &SharedString, owner: &OwnerUse, cx: &Context<Self>) -> Vec<El> {
        let count = owner.programs.len();
        let all = self.all.contains(id);
        let shown = if all { count } else { count.min(FIRST) };
        let order = program_order(&owner.programs, self.sort)
            .into_iter()
            .take(shown);
        let mut rows: Vec<El> = order
            .map(|at| {
                let program = &owner.programs[at];
                let wsl = program
                    .distribution
                    .as_ref()
                    .map(|_| ", WSL")
                    .unwrap_or_default();
                let several = match program.processes {
                    0 | 1 => String::new(),
                    several => format!(" ×{several}"),
                };
                let name =
                    el("span").child(el("small").child(format!("{}{wsl}{several}", program.name)));
                el("div.under").child(name).children(numbers(&program.uses))
            })
            .collect();
        if owner.ended >= 0.1 {
            let name = el("span").child(el("small").child("Ended processes"));
            let ended = [percent(owner.ended), String::new(), String::new()];
            let ended = ended.map(|says| el("span").child(says));
            rows.push(el("div.under").child(name).children(ended));
        }
        if count > FIRST {
            let label = if all {
                "Show fewer".into()
            } else {
                format!("Show all {count}")
            };
            let (own, id) = (cx.weak_entity(), id.clone());
            let more = el("button.under")
                .key(SharedString::from(format!("uses/{id}/more")))
                .child(el("span").child(el("small").child(label)))
                .press(move |_, _, cx| {
                    let _ = own.update(cx, |own, cx| {
                        if !own.all.remove(&id) {
                            own.all.insert(id.clone());
                        }
                        cx.notify();
                    });
                });
            rows.push(more);
        }
        rows
    }

    fn table(&self, details: &Details, cx: &Context<Self>) -> El {
        let owners = details.owners.iter();
        let mut named: Vec<(SharedString, &OwnerUse)> = owners
            .map(|owner| {
                let name = owner_name(&owner.owner, &|id| reservations::title(id, cx));
                let name = if name == "App" {
                    "Agent Studio".into()
                } else {
                    name
                };
                (name, owner)
            })
            .collect();
        named
            .sort_by(|(one, a), (other, b)| by_column(self.sort, (&a.uses, one), (&b.uses, other)));
        let heads = COLUMNS.map(|(column, name)| {
            let own = cx.weak_entity();
            el("button")
                .key(SharedString::from(format!("uses/by {name}")))
                .pressed(self.sort == column)
                .child(name)
                .press(move |_, _, cx| {
                    let _ = own.update(cx, |own, cx| {
                        own.sort = column;
                        cx.notify();
                    });
                })
        });
        let head = el("div.pr-head").child(el("span")).children(heads);
        let rows: Vec<El> = named
            .iter()
            .flat_map(|(name, owner)| self.owner(owner, name, cx))
            .collect();
        el("div.programs").child(head).children(rows)
    }
}

impl Render for Programs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let resources = cx.model().resources.clone();
        let usage: Option<std::rc::Rc<Usage>> = Resources::read(&resources, cx);
        let details = usage.as_ref().and_then(|usage| usage.details.as_ref());
        let section = el("div.sections").key("programs");
        let Some(details) = details else {
            return section;
        };
        section
            .child(el("h4").child("Programs"))
            .child(self.table(details, cx))
            .children(graphics(&details.adapters))
    }
}
