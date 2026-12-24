//! Where the sidebar shows the chats workflows start (src/lib/subchats.ts). Every chat a run starts
//! belongs to the run and stays out of the chat lists, so each run in progress lists its chats under
//! the row it works for instead: in the Agent mode under the chat of the user's whose agent started
//! it, else under its own row atop the Active tab; in the Workflow mode under its workflow's row. A
//! run another run started, or one a run's own chat started, works for that run, and its chats go
//! with that run's. Which of them show there now is `lines.rs`'s to say.
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

/// A run in progress under the row of the chat it works for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Working {
    pub run: SharedString,
    /// Its chats, and those of the runs that work for it, in the order their agents started.
    pub chats: Vec<SharedString>,
}

/// A run in progress, as placing reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedRun {
    pub id: SharedString,
    pub dynamic: bool,
    /// The run that started it.
    pub parent: Option<SharedString>,
    /// The chat whose agent started it.
    pub caller: Option<SharedString>,
    /// A static run's saved workflow.
    pub definition: Option<SharedString>,
    /// A dynamic workflow's orchestrator chat, which its own row opens.
    pub chat: Option<SharedString>,
    pub created_at: SharedString,
    /// Its chats, in the order its agents started.
    pub chats: Vec<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    /// The runs no other run works for, the oldest first: those the Workflow tab counts.
    pub roots: Vec<SharedString>,
    /// Agent mode: what works under each chat of the user's.
    pub by_chat: HashMap<SharedString, Vec<Working>>,
    /// The runs no other run works for that lie under a chat of the user's.
    pub placed: Vec<SharedString>,
    /// Agent mode: the runs no chat of the user's started, which lead the Active tab.
    pub atop: Vec<SharedString>,
    /// The chats under each of those runs' rows.
    pub by_run: HashMap<SharedString, Vec<SharedString>>,
    /// Workflow mode: the chats under each workflow's row, each once.
    pub by_workflow: HashMap<SharedString, Vec<SharedString>>,
}

/// What placing asks of the chats and the workflows.
pub struct Known<'a> {
    /// Whether a chat is one of the user's, which the chat lists show.
    pub yours: &'a dyn Fn(&str) -> bool,
    /// Whether the workspace holds a chat yet: one still syncing has no row to show.
    pub held: &'a dyn Fn(&str) -> bool,
    /// The chat whose row one of the user's lies under, or itself.
    pub row: &'a dyn Fn(&SharedString) -> SharedString,
    /// The Workflow mode's rows, by the chat each opens.
    pub rows: &'a HashMap<SharedString, Option<SharedString>>,
}

/// The runs by the run each works for, and those that work for none.
struct Trees<'a> {
    roots: Vec<&'a PlacedRun>,
    children: HashMap<&'a str, Vec<&'a PlacedRun>>,
}

impl<'a> Trees<'a> {
    fn new(runs: &'a [PlacedRun]) -> Self {
        let known: HashSet<&str> = runs.iter().map(|run| run.id.as_ref()).collect();
        let mut owner: HashMap<&str, &str> = HashMap::new();
        for run in runs {
            for chat in &run.chats {
                owner.entry(chat).or_insert(&run.id);
            }
        }
        // The run each one works for: the run that started it, else the run whose chat started it.
        let mut over: HashMap<&str, &str> = HashMap::new();
        for run in runs {
            let parent = run.parent.as_deref().filter(|id| known.contains(id));
            let up = parent.or_else(|| owner.get(run.caller.as_deref()?).copied());
            if let Some(up) = up.filter(|up| *up != run.id.as_ref()) {
                over.insert(&run.id, up);
            }
        }
        // A chain that comes back to where it began works for no one there.
        for run in runs {
            let mut seen = HashSet::from([run.id.as_ref()]);
            let mut at = over.get(run.id.as_ref()).copied();
            while let Some(up) = at.filter(|up| seen.insert(up)) {
                at = over.get(up).copied();
            }
            if at == Some(run.id.as_ref()) {
                over.remove(run.id.as_ref());
            }
        }
        let mut by_age: Vec<&PlacedRun> = runs.iter().collect();
        by_age.sort_by_key(|run| (&run.created_at, &run.id));
        let mut trees = Self {
            roots: Vec::new(),
            children: HashMap::new(),
        };
        for run in by_age {
            match over.get(run.id.as_ref()) {
                Some(up) => trees.children.entry(up).or_default().push(run),
                None => trees.roots.push(run),
            }
        }
        trees
    }

    fn below(&self, run: &PlacedRun) -> &[&'a PlacedRun] {
        self.children
            .get(run.id.as_ref())
            .map_or(&[], Vec::as_slice)
    }

    /// A run and the runs working for it, each before those it started.
    fn tree(&self, run: &'a PlacedRun, order: &mut Vec<&'a PlacedRun>) {
        order.push(run);
        for child in self.below(run) {
            self.tree(child, order);
        }
    }
}

fn chats_of(runs: &[&PlacedRun], skip: Option<&SharedString>, known: &Known) -> Vec<SharedString> {
    let mut seen = HashSet::new();
    let chats = runs.iter().flat_map(|run| &run.chats);
    chats
        .filter(|chat| Some(*chat) != skip && (known.held)(chat) && seen.insert(*chat))
        .cloned()
        .collect()
}

/// Places the chats of the runs in progress under the rows they work for.
pub fn place(runs: &[PlacedRun], known: &Known) -> Places {
    let trees = Trees::new(runs);
    let mut places = Places::default();
    for root in &trees.roots {
        let mut tree = Vec::new();
        trees.tree(root, &mut tree);
        if let Some(caller) = root.caller.as_ref().filter(|chat| (known.yours)(chat)) {
            places.placed.push(root.id.clone());
            let working = Working {
                run: root.id.clone(),
                chats: chats_of(&tree, None, known),
            };
            let under = places.by_chat.entry((known.row)(caller)).or_default();
            under.push(working);
        } else {
            places.atop.push(root.id.clone());
            // Its row opens a dynamic workflow's orchestrator, which is not listed again below it.
            let own = root.chat.as_ref().filter(|_| root.dynamic);
            let chats = chats_of(&tree, own, known);
            places.by_run.insert(root.id.clone(), chats);
        }
        workflow_places(root, None, &trees, known, &mut places.by_workflow);
        places.roots.push(root.id.clone());
    }
    places
}

/// The Workflow mode lists saved workflows and dynamic workflows of their own: a run lists its
/// chats under its own row there, and a run with none under the row of the nearest run it works for
/// that has one. A chat a step keeps for its pull request in every run about it is there once.
fn workflow_places(
    run: &PlacedRun,
    home: Option<&SharedString>,
    trees: &Trees,
    known: &Known,
    places: &mut HashMap<SharedString, Vec<SharedString>>,
) {
    let own = if run.dynamic {
        Some(&run.id)
    } else {
        run.definition.as_ref()
    };
    let row = own.filter(|row| known.rows.contains_key(*row)).or(home);
    if let Some(row) = row {
        let opens = known.rows.get(row).and_then(Option::as_ref);
        let list = places.entry(row.clone()).or_default();
        for chat in chats_of(&[run], opens, known) {
            if !list.contains(&chat) {
                list.push(chat);
            }
        }
    }
    for child in trees.below(run) {
        workflow_places(child, row, trees, known, places);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run in progress, started in second `at` of a minute.
    fn run(id: &str, at: u8, chats: &[&str]) -> PlacedRun {
        PlacedRun {
            id: id.to_owned().into(),
            created_at: format!("2026-12-20T10:00:0{at}.000Z").into(),
            chats: chats.iter().map(|chat| (*chat).to_owned().into()).collect(),
            ..PlacedRun::default()
        }
    }

    fn some(id: &str) -> Option<SharedString> {
        Some(id.to_owned().into())
    }

    fn placed(runs: &[PlacedRun], rows: &[(&str, Option<&str>)]) -> Places {
        let rows = rows.iter().map(|(row, chat)| {
            let chat = chat.map(|chat| chat.to_owned().into());
            ((*row).to_owned().into(), chat)
        });
        let known = Known {
            yours: &|id| id.starts_with("mine"),
            held: &|id| !id.starts_with("syncing"),
            row: &|id| {
                if id == "mine-review" {
                    "mine-game".into()
                } else {
                    id.clone()
                }
            },
            rows: &rows.collect(),
        };
        place(runs, &known)
    }

    fn working(run: &str, chats: &[&str]) -> Working {
        let chats = chats.iter().map(|chat| (*chat).to_owned().into());
        Working {
            run: run.to_owned().into(),
            chats: chats.collect(),
        }
    }

    fn called(run: PlacedRun, caller: &str) -> PlacedRun {
        PlacedRun {
            caller: some(caller),
            ..run
        }
    }

    #[test]
    fn the_chats_of_a_run_lie_under_the_chat_that_started_it() {
        let places = placed(
            &[
                called(run("art", 1, &["sword", "shield"]), "mine-game"),
                called(run("more-art", 2, &["helmet"]), "mine-game"),
            ],
            &[],
        );
        assert_eq!(
            places.by_chat["mine-game"],
            [
                working("art", &["sword", "shield"]),
                working("more-art", &["helmet"])
            ]
        );
        // The Workflow tab counts them all the same.
        assert_eq!(places.roots, ["art", "more-art"]);
        assert!(places.atop.is_empty());
        assert_eq!(places.placed, ["art", "more-art"]);
        // Chats still on their way have no row, and one a started chat's agent started lies under
        // the chat that one does.
        let waiting = placed(
            &[
                called(run("arriving", 1, &["syncing-1"]), "mine-game"),
                called(run("reviewed", 2, &["finder"]), "mine-review"),
            ],
            &[],
        );
        assert_eq!(
            waiting.by_chat["mine-game"],
            [working("arriving", &[]), working("reviewed", &["finder"])]
        );
        assert_eq!(waiting.by_chat.len(), 1);
    }

    #[test]
    fn runs_no_chat_of_yours_started_lead_the_active_tab() {
        let goal = PlacedRun {
            dynamic: true,
            chat: some("boss"),
            ..run("goal", 2, &["boss", "worker"])
        };
        let runs = [
            run("yours", 1, &["step"]),
            goal,
            called(run("assisted", 3, &["other"]), "assistant"),
        ];
        let places = placed(&runs, &[]);
        assert_eq!(places.atop, ["yours", "goal", "assisted"]);
        assert_eq!(places.by_run["yours"], ["step"]);
        assert_eq!(places.by_run["goal"], ["worker"]);
        assert_eq!(places.by_run["assisted"], ["other"]);
        assert!(places.by_chat.is_empty());
    }

    #[test]
    fn a_run_works_for_the_one_that_started_it() {
        let child = PlacedRun {
            parent: some("parent"),
            ..run("child", 2, &["inner"])
        };
        let spawned = PlacedRun {
            dynamic: true,
            chat: some("lead"),
            ..called(run("spawned", 3, &["lead"]), "outer")
        };
        let parent = called(run("parent", 1, &["outer"]), "mine-game");
        let places = placed(&[child, parent, spawned], &[]);
        assert_eq!(places.roots, ["parent"]);
        assert_eq!(
            places.by_chat["mine-game"],
            [working("parent", &["outer", "inner", "lead"])]
        );
        // One whose parent ended counts as one of its own.
        let orphan = PlacedRun {
            parent: some("ended"),
            ..run("orphan", 1, &["a"])
        };
        assert_eq!(placed(&[orphan], &[]).atop, ["orphan"]);
        // A chain that comes back to where it began is broken.
        let looped = placed(
            &[
                called(run("a", 1, &["a-chat"]), "b-chat"),
                called(run("b", 2, &["b-chat"]), "a-chat"),
            ],
            &[],
        );
        assert_eq!(looped.roots.len(), 1);
        assert_eq!(looped.by_run[&looped.roots[0]].len(), 2);
    }

    #[test]
    fn the_workflow_mode_lists_each_run_under_its_workflow() {
        let of = |run: PlacedRun, definition: &str| PlacedRun {
            definition: some(definition),
            ..run
        };
        let dynamic = |run: PlacedRun, parent: Option<&str>, chat: &str| PlacedRun {
            dynamic: true,
            parent: parent.map(|parent| parent.to_owned().into()),
            chat: some(chat),
            ..run
        };
        let called_art = PlacedRun {
            parent: some("goal"),
            ..of(run("called", 5, &["painter"]), "art")
        };
        let runs = [
            called(of(run("first", 1, &["pr-1"]), "reviews"), "mine-game"),
            of(run("again", 2, &["pr-1", "pr-2"]), "reviews"),
            dynamic(run("goal", 3, &["boss", "worker"]), None, "boss"),
            dynamic(
                run("nested", 4, &["inner-boss", "inner-worker"]),
                Some("goal"),
                "inner-boss",
            ),
            called_art,
        ];
        let rows = [
            ("reviews", Some("assistant")),
            ("art", None),
            ("goal", Some("boss")),
        ];
        let places = placed(&runs, &rows);
        assert_eq!(places.by_workflow["reviews"], ["pr-1", "pr-2"]);
        assert_eq!(
            places.by_workflow["goal"],
            ["worker", "inner-boss", "inner-worker"]
        );
        assert_eq!(places.by_workflow["art"], ["painter"]);
    }
}
