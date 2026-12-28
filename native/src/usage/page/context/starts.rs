//! What a chat of each project starts with, before it has said a word, and below the one chosen what of
//! its files comes then, with certain files, and when it is looked up.
use super::{
    data::{Agent, Flag, Item, Kind, Loads, Look, Off, Project, Start},
    rows::{Shows, by, list, more, shown},
    state::{Column, Files},
    toggle,
    words::{count_of, native, size, sum, tokens},
};
use crate::{
    kit::{Choice, El, el, folder_icon, icon, many, pick, tabs},
    sidebar,
};
use gpui_kit::{App, Entity, SharedString, Window};
use std::cmp::Reverse;

/// How many projects show until all are asked for, and how many files of each kind.
const FEW: usize = 6;
const RULES: usize = 5;
const MEMORIES: usize = 8;

const PARTS: [&str; 4] = ["p-base", "p-skills", "p-instructions", "p-memory"];

/// What the parts of a start are called.
fn names(agent: Agent) -> [&'static str; 4] {
    match agent {
        Agent::Claude => [
            "Claude Code and its tools",
            "Skills",
            "CLAUDE.md",
            "MEMORY.md",
        ],
        Agent::Codex => ["Codex and its tools", "Skills", "AGENTS.md", "Memories"],
    }
}

fn sizes(start: &Start) -> [u64; 4] {
    [
        start.agent.unwrap_or(0),
        start.skills,
        start.instructions,
        start.lists,
    ]
}

/// The projects chats of the agent were held in, the most first, and with none those without a folder.
fn projects(look: &Look, agent: Agent) -> Vec<(SharedString, &Project)> {
    let own = look
        .projects
        .iter()
        .filter(|own| own.start(agent).is_some());
    let mut own: Vec<&Project> = own.collect();
    own.sort_by_key(|own| Reverse((own.used(agent).chats, own.used(agent).last)));
    let mut all: Vec<_> = own.into_iter().map(|own| (own.path.clone(), own)).collect();
    let nowhere = look.nowhere.iter().filter(|own| own.start(agent).is_some());
    all.extend(nowhere.map(|own| (SharedString::default(), own)));
    all
}

/// The colors of a bar with what they mean, and whose starts show.
pub fn legend(files: &Entity<Files>, agent: Agent) -> El {
    let keys = PARTS.into_iter().zip(names(agent));
    let keys = keys.map(|(class, name)| el("span").child(el("i").class(class)).child(name));
    let own = files.clone();
    let list = vec![
        (Agent::Claude, "Claude".into(), None),
        (Agent::Codex, "Codex".into(), None),
    ];
    let agents = tabs("Agent", &agent, list, move |agent, _, cx| {
        own.update(cx, |files, cx| {
            (files.agent, files.project) = (agent, None);
            files.shown.clear();
            cx.notify();
        });
    });
    el("div.cx-legend")
        .children(keys.collect::<Vec<_>>())
        .child(el("span.gap"))
        .child(agents.class("small"))
}

fn bar(start: &Start, most: f64, agent: Agent) -> El {
    let parts = PARTS.into_iter().zip(names(agent)).zip(sizes(start));
    let parts = parts
        .filter(|(_, tokens)| *tokens > 0)
        .map(|((class, name), tokens)| {
            el("i")
                .class(class)
                .title(format!("{name}, {}", size(tokens)))
                .style(format!("width:{}%", tokens as f64 / most * 100.))
        });
    el("span.cx-bar").children(parts.collect::<Vec<_>>())
}

pub fn draw(files: &Entity<Files>, look: &Look, _: &mut Window, cx: &mut App) -> Vec<El> {
    let own = files.read(cx);
    let (agent, chosen) = (own.agent, own.project.clone());
    let all = projects(look, agent);
    let mut drawn = vec![legend(files, agent)];
    let Some((first, _)) = all.first() else {
        drawn.push(el("p.none").child("No chat yet."));
        return drawn;
    };
    let chosen = chosen.filter(|own| all.iter().any(|(path, _)| path == own));
    let chosen = chosen.unwrap_or_else(|| first.clone());
    let most = all
        .iter()
        .filter_map(|(_, own)| own.start(agent))
        .map(Start::all)
        .max();
    let most = most.unwrap_or(1).max(1) as f64 * 1.02;
    let count = shown(own, "starts", FEW);
    // Those without a folder stand at the end, whatever shows of the others.
    let (alone, named): (Vec<_>, Vec<_>) = all.iter().partition(|(path, _)| path.is_empty());
    let icons = sidebar::folder_icons(cx);
    let environment = files.read(cx).at(cx).unwrap_or_default();
    let line = |(path, project): &(SharedString, &Project)| {
        let start = project.start(agent)?;
        let name = match path.is_empty() {
            true => "Chats without a folder".into(),
            false => project.name.clone(),
        };
        let mark = match path.is_empty() {
            true => icon("message-circle", 16.),
            false => {
                // Its folder as chats name it, which a chosen icon goes by.
                let named = project.folders.iter().chain([path]);
                let chosen = named.filter_map(|folder| {
                    let folder = native(folder);
                    icons
                        .of(&super::state::location(&environment, &folder, cx)?)
                        .cloned()
                });
                folder_icon(chosen.into_iter().next().as_ref(), 16.)
            }
        };
        let (own, path) = (files.clone(), path.clone());
        let on = path == chosen;
        let chats = many(project.used(agent).chats, "chat", "chats");
        Some(
            el("button.cx-start")
                .key(SharedString::from(format!("context/start/{path}")))
                .class_if(on, "on")
                .pressed(on)
                .says(format!(
                    "{name}, starts with {}, {chats}",
                    tokens(start.all())
                ))
                .child(mark)
                .child(
                    el("b")
                        .title(format!("{name}, {chats}"))
                        .child(name.clone()),
                )
                .child(bar(start, most, agent))
                .child(el("strong").child(size(start.all())))
                .press(move |_, _, cx| {
                    own.update(cx, |files, cx| {
                        files.project = Some(path.clone());
                        let starts = files.shown.remove("starts");
                        files.shown.clear();
                        files
                            .shown
                            .extend(starts.map(|starts| ("starts".into(), starts)));
                        cx.notify();
                    });
                }),
        )
    };
    let shows: Vec<El> = named
        .iter()
        .take(count)
        .chain(&alone)
        .filter_map(|own| line(own))
        .collect();
    drawn.push(el("div.cx-starts").children(shows));
    drawn.extend(more(
        files,
        "starts",
        (count.min(named.len()), named.len()),
        30,
        " projects",
    ));
    let project = all
        .iter()
        .find(|(path, _)| *path == chosen)
        .map(|(_, own)| *own);
    if let Some(project) = project {
        drawn.push(holds(files, look, project, agent, cx));
    }
    drawn
}

/// Whether a file is told to the chats of the project at `at` of `look`, or of none.
fn is_for(item: &Item, at: Option<usize>, project: &Project) -> bool {
    match (item.project, &item.within) {
        (Some(own), _) => Some(own) == at,
        (None, Some(around)) => {
            // Windows alone names a folder alike in any case.
            let plain = |path: &str| match path.get(1..2) == Some(":") {
                true => path.to_lowercase(),
                false => path.to_owned(),
            };
            let around = format!("{}/", plain(around));
            plain(&project.path).starts_with(&around)
        }
        (None, None) => true,
    }
}

fn holds(files: &Entity<Files>, look: &Look, project: &Project, agent: Agent, cx: &mut App) -> El {
    let at = look
        .projects
        .iter()
        .position(|own| own.path == project.path && !own.path.is_empty());
    let own = look
        .items
        .iter()
        .filter(|item| item.agent == agent && item.account.is_none());
    let own: Vec<&Item> = own.filter(|item| is_for(item, at, project)).collect();
    let order = files.read(cx).order;
    let of = |loads: Loads, skills: bool| {
        let own = own.iter().copied();
        let own = own.filter(|item| item.loads == loads && (item.kind == Kind::Skill) == skills);
        let mut own: Vec<&Item> = own.collect();
        own.sort_by(|a, b| by(order, b, a, look));
        own
    };
    let start = project.start(agent).cloned().unwrap_or_default();
    let heading =
        |name: &'static str, says: String| el("h4").child(name).child(el("small").child(says));
    let mut all = vec![heading("At every start", size(start.own()))];
    let mut begins = of(Loads::Start, false);
    begins.sort_by_key(|item| Reverse(item.tokens));
    let rows = begins.iter().map(|item| {
        // One of the project and one of its user are called the same.
        let shows = Shows {
            project: item.project.is_none(),
            ..Shows::default()
        };
        super::rows::row(files, look, item, shows, cx)
    });
    all.push(el("div.cx-list").children(rows.collect::<Vec<_>>()));
    let skills = of(Loads::Use, true);
    if !skills.is_empty() {
        let open = files.read(cx).open.contains("skills");
        // One that is off is told to no chat.
        let (off, on): (Vec<&Item>, Vec<&Item>) =
            skills.iter().partition(|item| item.off == Some(Off::Off));
        let unused = on.iter().filter(|item| item.has(Flag::Unused)).count();
        let says = [(unused, "never used"), (off.len(), "off")];
        let says = says.iter().filter(|(count, _)| *count > 0);
        let says: Vec<String> = says
            .map(|(count, what)| format!("{count} {what}"))
            .collect();
        let toggles = files.clone();
        all.push(
            el("button.cx-fold")
                .key("context/skills")
                .expanded(open)
                .child(
                    icon("chevron-right", 13.)
                        .class("turn")
                        .class_if(open, "down"),
                )
                .child(icon("sparkles", 15.))
                .child(el("span").child(many(on.len(), "skill", "skills")))
                .child(el("small").child(says.join(", ")))
                .child(el("span.cx-size").child(size(start.skills)))
                .press(move |_, _, cx| toggle(&toggles, "skills", cx)),
        );
        if open {
            all.extend(list(
                files,
                look,
                "skills",
                (&skills, 40),
                Shows::default(),
                cx,
            ));
        }
    }
    let touched = of(Loads::Touch, false);
    if !touched.is_empty() {
        all.push(heading(
            "With certain files",
            format!("{}, {}", count_of(&touched), size(sum(&touched))),
        ));
        all.extend(list(
            files,
            look,
            "rules",
            (&touched, RULES),
            Shows::default(),
            cx,
        ));
    }
    let looked = of(Loads::Look, false);
    if !looked.is_empty() {
        let says = format!("{}, {}", count_of(&looked), size(sum(&looked)));
        all.push(
            heading("When looked up", says)
                .child(el("span.gap"))
                .child(sorts(files, order)),
        );
        all.extend(list(
            files,
            look,
            "memories",
            (&looked, MEMORIES),
            Shows::default(),
            cx,
        ));
    }
    el("div.cx-holds").children(all)
}

fn sorts(files: &Entity<Files>, order: Column) -> El {
    let own = files.clone();
    let list = vec![
        Choice::new(Column::Size, "Largest"),
        Choice::new(Column::Used, "Most read"),
        Choice::new(Column::Last, "Read last"),
    ];
    let sets = move |order: Column, _: &mut Window, cx: &mut App| {
        own.update(cx, |files, cx| {
            files.order = order;
            cx.notify();
        });
    };
    pick("Order", order, list, sets).draw().key("context/order")
}
