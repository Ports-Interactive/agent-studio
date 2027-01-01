//! The sample worlds the rules are held in, and where in them a tour of the window begins: at the places the pictures
//! have (`pictures/workspaces/places.json`, which `node native/pictures/mock/window.mjs --list` writes), and at every
//! place the app itself names.
use super::stand::{Stand, USUAL};
use crate::{format, identity::VERSION};
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

/// What a device keeps of what its chats' folders and pull requests were read as.
const KEPT: [&str; 2] = [crate::panel::pulls::KEPT, crate::worktrees::kept::KEPT];

/// A chat at rest on a branch of its own, with a pull request.
pub const PULLED: &str = "00000000-0000-4000-8000-000000000044";

/// What the app holds, and the time it is there.
#[derive(Clone)]
pub struct World {
    held: Arc<Value>,
    pub now: format::Millis,
}

/// Where a tour begins, and what is done there first.
#[derive(Clone)]
pub struct Place {
    /// What a fault calls it, and `RULES_AT` finds it by.
    pub name: String,
    pub world: World,
    pub at: Option<String>,
    pub steps: Vec<Vec<Value>>,
    /// What differs from the app's own look and behavior.
    pub look: Option<Value>,
    /// It is one of a window so narrow that its side panel lies over the page.
    pub slim: bool,
}

fn read(name: &str) -> Value {
    let path = format!(
        "{}/pictures/workspaces/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    serde_json::from_str(&text.replace("$version", VERSION)).unwrap()
}

impl World {
    pub fn new(held: Value) -> Self {
        let now = held["now"].as_str().unwrap_or("2026-12-22T15:00:00.000Z");
        let now = format::parse(now).unwrap();
        Self {
            held: Arc::new(held),
            now,
        }
    }

    /// The app's own copy of it.
    pub fn workspace(&self) -> Value {
        (*self.held).clone()
    }

    pub fn part(&self, name: &str) -> Value {
        self.held[name].clone()
    }

    pub fn held(&self) -> &Value {
        &self.held
    }

    /// The same with something changed in it.
    pub fn with(&self, change: impl FnOnce(&mut Value)) -> Self {
        let mut held = self.workspace();
        change(&mut held);
        Self {
            held: Arc::new(held),
            now: self.now,
        }
    }

    /// The design's sample world, which has something of everything.
    pub fn sample() -> Self {
        static SAMPLE: LazyLock<World> = LazyLock::new(|| World::new(read("world")).lived_in());
        SAMPLE.clone()
    }

    /// As its user left it the last time: this device knows the branch of each folder and the pull requests of each chat,
    /// which it reads for the first time but once.
    fn lived_in(self) -> Self {
        let mut stand = Stand::new(&self, None, None, USUAL);
        let chats = self.held["conversations"].as_array().into_iter().flatten();
        for id in chats.filter_map(|chat| chat["id"].as_str()) {
            stand.goes(Some(id));
            stand.rests();
        }
        self.with(|held| {
            for key in KEPT {
                if let Some(kept) = stand.device(key) {
                    held["device"][key] = kept.into();
                }
            }
        })
    }

    /// The same on a device that never read those, as after an update from before it kept them, or for a new chat.
    pub fn unread(&self) -> Self {
        self.with(|held| {
            if let Some(kept) = held["device"].as_object_mut() {
                kept.retain(|key, _| !KEPT.contains(&key.as_str()));
            }
        })
    }

    /// An app that was just installed, on a computer with its two agents signed in.
    pub fn empty() -> Self {
        static EMPTY: LazyLock<World> = LazyLock::new(|| World::sample().with(emptied));
        EMPTY.clone()
    }

    /// With hundreds of whatever the sample world has some of, and as many computers and accounts as nobody has.
    pub fn many() -> Self {
        World::sample().with(|held| {
            for (path, count) in LISTS {
                if let Some(list) = held.pointer_mut(path).and_then(Value::as_array_mut) {
                    grows(list, count);
                }
            }
            // What a run started is its own, and no copy's.
            if let Some(docs) = held["answers"]["workflow_store"]["docs"].as_array_mut() {
                docs.retain(|own| {
                    own["kind"] != "run" || !own["id"].as_str().is_some_and(is_repeated)
                });
            }
            let fleet = &mut held["fleet"];
            for (of, at) in [
                ("environments", "computerId"),
                ("connections", "environmentId"),
            ] {
                let owners = if at == "computerId" {
                    &fleet["computers"]
                } else {
                    &fleet["environments"]
                };
                let ids: Vec<Value> = owners
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|own| own["id"].clone())
                    .collect();
                let all = fleet[of].as_array_mut().into_iter().flatten().enumerate();
                // Each stands by itself, where those it was made after share one.
                for (nth, own) in all.filter(|(_, own)| own["id"].as_str().is_some_and(is_repeated))
                {
                    own[at] = ids[nth % ids.len()].clone();
                    if let Some(fields) = own.as_object_mut() {
                        fields.remove("discoveredOn");
                        fields.remove("distribution");
                        fields.insert("platform".into(), "linux".into());
                    }
                }
            }
        })
    }

    /// With every name and title in it longer than any line has room for, or of one letter.
    pub fn named(&self, long: bool) -> Self {
        self.with(|held| renames(held, "", long))
    }
}

/// The lists of the sample world that its user makes longer, and how long. Every account stands beside every computer.
const LISTS: [(&str, usize); 9] = [
    ("/conversations", 300),
    ("/fleet/computers", 12),
    ("/fleet/environments", 12),
    ("/fleet/accounts", 60),
    ("/fleet/connections", 60),
    ("/inputTemplates", 200),
    ("/answers/workflow_store/docs", 200),
    ("/screens/list", 100),
    ("/feed", 200),
];

/// Nothing but the computer, an account of each agent, and what the app answers of itself.
fn emptied(held: &mut Value) {
    for name in [
        "conversations",
        "kinds",
        "inputTemplates",
        "feed",
        "pins",
        "folderIcons",
        "appSessions",
        "accountColors",
    ] {
        if !held[name].is_null() {
            let nothing = if held[name].is_array() {
                json!([])
            } else {
                json!({})
            };
            held[name] = nothing;
        }
    }
    held["unread"] = json!([]);
    held["screens"] = json!({ "list": [], "groups": [], "jobs": {} });
    held["answers"]["workflow_store"]["docs"] = json!([]);
    let flows = &mut held["answers"]["workflows_state"];
    flows["running"] = 0.into();
    flows["driving"] = json!([]);
    flows["missions"] = json!({});
    held["answers"]["background_work"] = json!([]);
    held["answers"]["work_for_devices"] = json!([]);
    held["answers"]["live_runs"] = json!([]);
}

/// Whether `grows` made the one of this id.
fn is_repeated(id: &str) -> bool {
    id.split('-').count() > 5
}

/// Repeats what is in `list` under names of their own until it has `count`.
fn grows(list: &mut Vec<Value>, count: usize) {
    let own = list.len();
    if own == 0 {
        return;
    }
    for at in own..count {
        let mut next = list[at % own].clone();
        if let Some(id) = next["id"].as_str() {
            next["id"] = format!("{id}-{at}").into();
        }
        for name in ["title", "name"] {
            if let Some(text) = next[name].as_str() {
                next[name] = format!("{text} {at}").into();
            }
        }
        list.push(next);
    }
}

/// A name no line has room for, as agents call the steps of their plans, by the one it has in place of that: names stay
/// apart, and what is found by one stays so.
fn long(name: &str) -> String {
    format!(
        "{name}, with its gaps, its gusts and its nights, wherever a reading is missing, whoever asks for it and \
         WhateverShowsItInOneWordThatIsLongerThanAnyLineHasRoomFor"
    )
}

/// Gives everything a person or an agent named another length: what they call a chat, an account, a computer, a file,
/// a step. What the app goes by, such as the name of a tool or an id, stays.
fn renames(value: &mut Value, at: &str, longer: bool) {
    const NAMES: [&str; 3] = ["title", "caption", "branch"];
    // What is called a name there and is one of a person's.
    const NAMED: [&str; 7] = [
        "accounts",
        "computers",
        "environments",
        "inputTemplates",
        "agents",
        "groups",
        "templates",
    ];
    let named = |text: &str| match longer {
        true => long(text),
        false => text.chars().next().map(String::from).unwrap_or_default(),
    };
    match value {
        Value::Object(fields) => {
            for (name, own) in fields.iter_mut() {
                let is_name = NAMES.contains(&name.as_str())
                    || name == "name" && NAMED.contains(&at)
                    || name == "text" && at == "queuedMessages";
                match own {
                    Value::String(text) if is_name && !text.is_empty() => *text = named(text),
                    _ => renames(own, name, longer),
                }
            }
        }
        Value::Array(all) => all.iter_mut().for_each(|own| renames(own, at, longer)),
        _ => {}
    }
}

/// `more` with what it takes from the sample world in place of what stands for that.
fn resolved(more: &mut Value, sample: &Value) {
    match more {
        Value::Object(fields) => {
            for (sign, list) in [("$world", "conversations"), ("$kinds", "kinds")] {
                if let Some(at) = fields.get(sign).and_then(Value::as_u64) {
                    *more = sample[list][at as usize].clone();
                    return;
                }
            }
            fields.values_mut().for_each(|own| resolved(own, sample));
        }
        Value::Array(all) => all.iter_mut().for_each(|own| resolved(own, sample)),
        Value::String(text) => {
            if let Some(at) = text
                .strip_prefix("$image:")
                .and_then(|at| at.parse::<usize>().ok())
            {
                *more = sample["answers"]["read_tool_output_image"]["$by"][at][1]["data"].clone();
            }
        }
        _ => {}
    }
}

/// Every place a tour begins at.
pub fn places() -> Vec<Place> {
    static PLACES: LazyLock<Vec<Place>> = LazyLock::new(|| {
        let sample = World::sample();
        let mut pictured = read("places");
        let worlds: Vec<World> = pictured["worlds"]
            .as_array_mut()
            .expect("its worlds")
            .iter_mut()
            .map(|more| {
                resolved(more, sample.held());
                let mut more = more.take();
                sample.with(|held| {
                    if let Some(answers) = more["answers"].as_object() {
                        let own = held["answers"].as_object_mut().expect("its answers");
                        own.extend(answers.clone());
                    }
                    let fields = more.as_object_mut().expect("its fields");
                    fields.remove("answers");
                    held.as_object_mut().unwrap().extend(fields.clone());
                })
            })
            .collect();
        let pictured = pictured["places"].as_array().expect("its places").iter();
        let pictured = pictured.map(|own| Place {
            name: own["name"].as_str().unwrap().to_owned(),
            world: worlds[own["world"].as_u64().unwrap() as usize].clone(),
            at: own["place"].as_str().map(str::to_owned),
            steps: serde_json::from_value(own["steps"].clone()).unwrap(),
            look: own.get("look").cloned(),
            slim: own["slim"] == true,
        });
        let all = named(&sample).into_iter().chain(pictured);
        all.chain(others(&sample)).collect()
    });
    PLACES.clone()
}

/// Where the tour begins as well, since neither a picture nor anything in the sample world leads to what is there.
fn others(sample: &World) -> Vec<Place> {
    // A chat at rest whose pull request can be merged, and one with a worktree, in whose folder another works.
    const FORECAST: &str = PULLED;
    const LOGBOOK: &str = "00000000-0000-4000-8000-000000000005";
    const FLOW: &str = "workflow:00000000-0000-4000-8000-000000001952";
    const WIND: &str = "00000000-0000-4000-8000-000000000021";
    let more = sample.with(|held| {
        let chats = held["conversations"].as_array_mut().expect("its chats");
        for chat in chats {
            if chat["id"] == LOGBOOK {
                let folder = chat["location"]["path"].clone();
                chat["worktree"] = json!({ "id": LOGBOOK, "folder": folder, "branch": "one-sheet" });
            }
            if chat["id"] == FORECAST {
                let messages = chat["messages"].as_array_mut().expect("its messages");
                let reply = messages.last_mut().expect("its reply");
                reply["nativeWorkflows"] = json!({ "revision": 1, "runs": [{
                    "id": "wf_1", "taskId": "t1", "runId": "r1", "name": "Compare the services",
                    "status": "complete", "description": "Reads what each says of the same day.",
                    "scriptPath": "C:\\Projects\\tidepool\\.claude\\workflows\\compare.js", "error": "",
                    "phases": [{ "index": 0, "title": "Read" }],
                    "agents": [{ "index": 0, "id": "a1", "label": "Reads the first", "phaseIndex": 0,
                        "model": "claude-sonnet-5-6", "status": "complete", "tokens": 8200, "durationMs": 41_000,
                        "result": "It says so twice a day." }],
                    "tokens": 8200, "durationMs": 43_000,
                }] });
            }
        }
        let asked = held["answers"]["manage_pulls"]["$by"].as_array_mut();
        for answer in asked.expect("its pull requests") {
            let pulls = answer[1].get_mut("pulls").and_then(Value::as_array_mut);
            for pull in pulls.into_iter().flatten() {
                for check in pull["checks"].as_array_mut().into_iter().flatten() {
                    check["standing"] = "passed".into();
                }
            }
        }
    });
    let row = format!("chat:{LOGBOOK}");
    let tab = ["click", "tab/Context"];
    let (plugins, servers) = (["click", "reads/Plugins"], ["click", "reads/Servers"]);
    let empty = World::empty();
    let place = |name: &str, world: &World, at: Option<&str>, steps: &[&[&str]]| {
        let step = |own: &&[&str]| own.iter().map(|part| json!(part)).collect();
        Place {
            name: name.to_owned(),
            world: world.clone(),
            at: at.map(str::to_owned),
            steps: steps.iter().map(step).collect(),
            look: None,
            slim: false,
        }
    };
    let (forecast, logbook) = (Some(FORECAST), Some(LOGBOOK));
    let plugin = ["click", "plugin/review@acme/more"];
    let (new, branches) = (["click", "new-chat"], ["click", "start/branch"]);
    let hidden = sample.with(|held| held["device"]["studio-folder-browser-hidden"] = "1".into());
    let gemini = sample.with(|held| held["preferences"]["lastProvider"] = "gemini".into());
    vec![
        // The folders with those that are hidden, and Customize with something to undo.
        place("hidden", &hidden, None, &[&["click", "place/browse"]]),
        place(
            "taken",
            sample,
            None,
            &[
                &["customize", "row"],
                &["click", "tab/Templates"],
                &["click", "template/row/quiet"],
            ],
        ),
        // A chat one came to from another, which there is a way back to.
        place("gone on", sample, forecast, &[&["click", &row]]),
        // The model new chats begin with, where that is one of another agent's.
        place(
            "gemini",
            &gemini,
            Some("settings/agents"),
            &[&["click", "begins-with"]],
        ),
        // The menu of the branches as it is once a worktree and a branch of the remote were chosen.
        place(
            "apart",
            sample,
            Some(WIND),
            &[
                &new,
                &["click", "start/worktree"],
                &branches,
                &["click", "menu/moon-phases"],
                &branches,
            ],
        ),
        place("mergeable", &more, forecast, &[&["click", "pull/87"]]),
        place("native", &more, forecast, &[]),
        place("word", &more, forecast, &[&["word", "twice a day."]]),
        place("worktree", &more, logbook, &[&["menu", &row]]),
        place("switched", &more, logbook, &[&["click", "branch"]]),
        place("plugin", &more, logbook, &[&tab, &plugins, &plugin]),
        place(
            "session",
            &more,
            logbook,
            &[&tab, &servers, &["click", "servers/more"]],
        ),
        place(
            "flowline",
            &more,
            Some(FLOW),
            &[&["line", "card/n1", "card/n2"]],
        ),
        place(
            "template",
            &more,
            forecast,
            &[
                &["keep", "composer"],
                &["customize", "composer"],
                &["menu", "template/composer/mine"],
            ],
        ),
        Place {
            look: Some(json!({ "engine": "two" })),
            ..place("level", &more, None, &[])
        },
        // Something is chosen there, so there is an original to compare it to.
        Place {
            look: Some(json!({ "engine": "two" })),
            ..place("chosen", &empty, None, &[&["customize", "row"]])
        },
        Place {
            look: Some(json!({ "foot": ["settings", "power"] })),
            ..place("shutdown", &empty, None, &[&["click", "shut-down"]])
        },
    ]
}

/// The places the app itself names, whether the pictures have them or not: a new page of Settings or of Usage is among
/// them, and so is each kind of `Place`, one of each that the sample world has.
pub fn named(world: &World) -> Vec<Place> {
    use crate::model::Place as Kind;
    // One of each kind: a new one has to be named here before the tests build.
    let one = |kind: &Kind| match kind {
        Kind::NewChat | Kind::Chat(_) | Kind::Now | Kind::Settings | Kind::Usage => (),
        Kind::Workflow(_) | Kind::Screen { .. } | Kind::Result { .. } => (),
        Kind::Agent { .. } => (),
    };
    one(&Kind::NewChat);
    let mut all: Vec<Option<String>> = vec![None, Some("now".into())];
    let settings = crate::palette::SETTINGS.iter();
    all.extend(settings.map(|(page, ..)| Some(format!("settings/{page}"))));
    let usage = crate::usage::PAGES.iter();
    all.extend(usage.map(|(page, _)| Some(format!("usage/{page}"))));
    let chats = world.held()["conversations"]
        .as_array()
        .into_iter()
        .flatten();
    // The first chat that is open, and the last that was put away.
    let is_away = |chat: &&Value| chat["archived"] == true;
    let id = |chat: &Value| chat["id"].as_str().map(str::to_owned);
    all.extend(chats.clone().find(|chat| !is_away(chat)).map(id));
    all.extend(chats.clone().rfind(is_away).map(id));
    let started = |own: &Value| own["tool"]["agents"][0]["id"].as_str().map(str::to_owned);
    let page = |chat: &Value| {
        let mut replies = chat["messages"].as_array().into_iter().flatten();
        let mut blocks = |reply: &Value| reply["blocks"].as_array()?.iter().find_map(started);
        let agent = replies.find_map(&mut blocks)?;
        Some(Some(format!("agent:{}/{agent}", chat["id"].as_str()?)))
    };
    all.extend(chats.clone().find_map(page));
    let made = |chat: &Value| {
        let mut messages = chat["messages"].as_array().into_iter().flatten();
        let made = messages.find_map(|message| {
            let id = message["artifacts"][0]["id"].as_str()?;
            Some(format!("made/{}/{id}", message["id"].as_str()?))
        })?;
        Some(Some(format!("result:{}/{made}", chat["id"].as_str()?)))
    };
    all.extend(chats.clone().find_map(made));
    let screen = &world.held()["screens"]["list"][0];
    if let (Some(on), Some(id)) = (screen["environmentId"].as_str(), screen["id"].as_str()) {
        all.push(Some(format!("screen:{on}/{id}")));
    }
    let flows = world.held()["answers"]["workflow_store"]["docs"].as_array();
    let flows = flows.into_iter().flatten();
    let kind = |kind: &'static str| flows.clone().find(move |flow| flow["kind"] == kind);
    for flow in [kind("definition"), kind("run")].into_iter().flatten() {
        all.extend(id(flow).map(|id| Some(format!("workflow:{id}"))));
    }
    if flows.clone().next().is_some() {
        all.push(Some("workflow:new".into()));
    }
    let named = all.into_iter().map(|at| Place {
        name: at.clone().unwrap_or_else(|| "new chat".into()),
        world: world.clone(),
        at,
        steps: Vec::new(),
        look: None,
        slim: false,
    });
    named.collect()
}
