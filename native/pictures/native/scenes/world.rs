//! The app behind a window over a sample world, with all that has to answer there, and the place it opens at. The
//! pictures stand on it, the checks in a real window, and the tests of the owner's rules (../../../src/rules).
use super::{screens, workflows};
use agent_studio_native::{
    format, frame,
    model::{HasModel, Model, Place, staged::Staged},
    now::{self, News, Of},
    settings, sidebar,
};
use gpui_kit::App;
use serde_json::{Value, json};

/// An app that holds `workspace` at the time `now`, whose computers answer as the world tells.
pub fn stage(mut workspace: Value, now: format::Millis, cx: &mut App) -> Staged {
    settings::Played::stand_in(&workspace["answers"], cx);
    let told = workspace["told"].take();
    let given = workspace["answers"]["read_context"].clone();
    let screens = workspace["screens"].take();
    let staged = Model::stage(workspace, now, cx);
    if screens["list"].is_array() {
        screens::answers(&staged, screens);
    }
    if told.is_object() {
        answers(told, given, &staged);
    }
    staged
}

/// Opens on `place` as the app does on one: nobody was anywhere before.
pub fn opens_at(place: Option<&str>, cx: &mut App) {
    let place = named(place, cx);
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.turns(place, cx));
}

/// Goes to `place`, as its reader does.
pub fn go(place: Option<&str>, cx: &mut App) {
    let place = named(place, cx);
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(place, cx));
}

/// The place the pictures call `place`, with its page chosen: a chat by its id, or a page, as `usage/costs`, `workflow:new`
/// or `now`. Without one it is a new chat.
fn named(place: Option<&str>, cx: &mut App) -> Place {
    match place {
        None => Place::NewChat,
        Some("settings") => Place::Settings,
        Some("usage") => Place::Usage,
        Some("now") => Place::Now,
        // A page of Usage or of Settings, as `usage/costs`.
        Some(place) => match place.split_once(['/', ':']) {
            Some(("usage", page)) => {
                frame::go_usage(page.to_owned(), cx);
                Place::Usage
            }
            Some(("settings", page)) => {
                frame::go_setting(page.to_owned(), cx);
                Place::Settings
            }
            Some(("workflow", id)) => {
                workflows::open(id.to_owned(), cx);
                Place::NewChat
            }
            // The page of a sub-agent, as `agent:<its chat>/<its id>`.
            Some(("agent", of)) => {
                let (chat, id) = of.split_once('/').unwrap_or((of, ""));
                Place::Agent {
                    chat: chat.to_owned().into(),
                    id: id.to_owned().into(),
                }
            }
            // A screen, as `screen:<its computer>/<its id>`.
            Some(("screen", of)) => {
                let (environment, id) = of.split_once('/').unwrap_or((of, ""));
                Place::Screen {
                    environment: environment.to_owned().into(),
                    id: id.to_owned().into(),
                }
            }
            // A page an agent made, as `result:<its chat>/<what the side panel knows it by>`.
            Some(("result", of)) => {
                let (chat, id) = of.split_once('/').unwrap_or((of, ""));
                Place::Result {
                    chat: chat.to_owned().into(),
                    id: id.to_owned().into(),
                }
            }
            _ => Place::Chat(place.to_owned().into()),
        },
    }
}

/// Has the window that was just made know which chats are `unread`, and what `feed` tells of.
pub fn tells(unread: Value, feed: &Value, cx: &mut App) {
    let unread = serde_json::from_value(unread).unwrap_or_default();
    let watch = sidebar::pending_watch(cx);
    watch.update(cx, |watch, cx| watch.holds_unread(unread, cx));
    let news = feed.as_array().into_iter().flatten();
    let news = news.filter_map(|own| {
        Some(News {
            at: format::parse(own["at"].as_str()?)?,
            icon: own["icon"].as_str()?.to_owned().leak(),
            of: Of::Chat(own["chat"].as_str()?.to_owned().into()),
            says: own["says"].as_str()?.to_owned().into(),
        })
    });
    let news = news.collect();
    now::feed(cx).update(cx, |feed, cx| feed.hold(news, cx));
}

/// Has the sample world answer what the message box asks its computers: their folders, the branches of
/// their repositories, an agent's commands beside what else it is `given`, and the files of a project.
fn answers(told: Value, given: Value, staged: &Staged) {
    let of = told.clone();
    staged.answers("list_folders", move |asked| {
        let path = asked["path"].as_str().unwrap_or_default();
        let environment = &of["folders"][asked["environmentId"].as_str().unwrap_or_default()];
        let first = if environment.get("C:").is_some() {
            "C:\\Projects"
        } else {
            "/home/me"
        };
        let first = if environment.get(first).is_some() {
            first
        } else {
            "/srv"
        };
        let path = if path.is_empty() { first } else { path };
        let none = json!({ "path": path, "entries": [] });
        Ok(environment.get(path).cloned().unwrap_or(none))
    });
    let of = told.clone();
    staged.answers("manage_repository", move |asked| {
        let request = &asked["request"];
        let path = request["path"].as_str().unwrap_or_default();
        Ok(match request["op"].as_str() {
            Some("switch") => json!({ "result": "done" }),
            Some("inspect") => json!({ "files": 2, "commits": 1, "kept": false }),
            Some("create") => {
                let name = request["name"].as_str().unwrap_or_default();
                json!({ "path": format!("C:\\Projects\\worktrees\\{name}"),
                    "branch": format!("agent-studio/{name}"), "base": request["branch"] })
            }
            Some("branch" | "remove") => Value::Null,
            _ => of["repositories"][path].clone(),
        })
    });
    let of = told.clone();
    staged.answers("read_context", move |asked| {
        let mut given = given.as_object().cloned().unwrap_or_default();
        given.entry("entries").or_insert_with(|| json!([]));
        given.insert(
            "provider".into(),
            asked["provider"].as_str().unwrap_or("claude").into(),
        );
        given.insert("commands".into(), of["commands"].clone());
        Ok(Value::Object(given))
    });
    staged.answers("search_mentions", move |asked| {
        let query = asked["query"].as_str().unwrap_or_default().to_lowercase();
        let all = told["mentions"].as_array().cloned().unwrap_or_default();
        let holds = |own: &Value| {
            own["name"]
                .as_str()
                .is_some_and(|name| name.to_lowercase().contains(&query))
        };
        let found: Vec<Value> = all.into_iter().filter(holds).collect();
        Ok(json!({ "entries": found }))
    });
}
