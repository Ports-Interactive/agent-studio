//! What the window asks the computer that keeps a screen, and what that answers (the core's screens.rs,
//! src/lib/screens.ts): what there is, how it is grouped, its page, its jobs and what they print.
use crate::{
    kit::has_icon,
    model::{HasModel, folder_name},
};
use futures::future::BoxFuture;
use gpui_kit::{App, SharedString};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// A screen as its computer lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Listed {
    pub id: SharedString,
    pub revision: u64,
    pub title: SharedString,
    pub description: SharedString,
    /// The icon lists show it by, where its chat gave it one.
    pub icon: Option<SharedString>,
    /// Where its commands run.
    pub environment_id: SharedString,
    /// The folder they run in, as its chat names it and as their shell reaches it.
    pub project: SharedString,
    pub folder: SharedString,
    /// The chat that made it.
    pub conversation_id: SharedString,
    /// When a chat saved it last.
    pub updated_at: SharedString,
    /// How many of its jobs run now.
    pub running: usize,
    /// The group it is filed in.
    pub group: Option<SharedString>,
}

impl Listed {
    /// The icon it is shown by, one that is there.
    pub fn glyph(&self) -> &str {
        let own = self.icon.as_deref();
        own.filter(|icon| has_icon(icon))
            .unwrap_or("layout-dashboard")
    }

    /// Its folder in a word (`screenFolderName`).
    pub fn folder_name(&self) -> &str {
        match &*self.project {
            "" => "Standalone",
            path => folder_name(path),
        }
    }
}

/// A screen with its page.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Detail {
    #[serde(flatten)]
    pub listed: Listed,
    pub html: String,
}

/// A group of screens, which holds those of one environment.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Group {
    pub id: SharedString,
    pub environment_id: SharedString,
    pub name: SharedString,
    /// The group it is in.
    pub parent: Option<SharedString>,
}

/// What a computer keeps. One of a release before groups tells of none.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub screens: Vec<Listed>,
    pub groups: Option<Vec<Group>>,
}

/// How a computer's screens are grouped, as each change of it answers.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Grouped {
    pub groups: Vec<Group>,
    /// The group of each screen that is in one, by the screen's id.
    pub members: HashMap<SharedString, SharedString>,
    /// The one the change made.
    pub group: Option<Group>,
}

/// A change of how screens are grouped.
#[derive(Clone, Debug, PartialEq)]
pub enum Regroup {
    Create {
        environment: SharedString,
        name: SharedString,
        parent: Option<SharedString>,
    },
    Rename {
        group: SharedString,
        name: SharedString,
    },
    MoveGroup {
        group: SharedString,
        parent: Option<SharedString>,
    },
    Delete {
        group: SharedString,
    },
    MoveScreen {
        id: SharedString,
        group: Option<SharedString>,
    },
}

impl Regroup {
    pub fn request(&self) -> Value {
        let mut request = match self {
            Self::Create {
                environment, name, ..
            } => json!({ "op": "createGroup", "environmentId": environment, "name": name }),
            Self::Rename { group, name } => {
                json!({ "op": "renameGroup", "group": group, "name": name })
            }
            Self::MoveGroup { group, .. } => json!({ "op": "moveGroup", "group": group }),
            Self::Delete { group } => json!({ "op": "deleteGroup", "group": group }),
            Self::MoveScreen { id, .. } => json!({ "op": "moveScreen", "id": id }),
        };
        let (name, into) = match self {
            Self::Create { parent, .. } | Self::MoveGroup { parent, .. } => ("parent", parent),
            Self::MoveScreen { group, .. } => ("group", group),
            Self::Rename { .. } | Self::Delete { .. } => return request,
        };
        if let Some(into) = into {
            request[name] = into.to_string().into();
        }
        request
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Running,
    #[default]
    Done,
    Stopped,
    /// The app ended while it ran.
    Interrupted,
    Failed,
}

/// A command a screen runs on its computer, with how it ended.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Job {
    pub id: SharedString,
    pub label: SharedString,
    pub params: Map<String, Value>,
    /// Another place of its computer it runs in.
    #[serde(rename = "where")]
    pub place: Option<SharedString>,
    /// It stays until a page forgets it, rather than until one has its end.
    pub keep: bool,
    pub state: JobState,
    pub started_at: SharedString,
    pub exit_code: Option<i64>,
    pub timed_out: bool,
    pub duration_ms: Option<f64>,
    /// Why it never ran.
    pub error: Option<SharedString>,
    /// How much is kept of what it printed, where its computer tells.
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    #[default]
    Stdout,
    Stderr,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Chunk {
    pub stream: Stream,
    pub text: String,
}

/// What a job printed from where its reader stopped, in the order its streams did.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Printed {
    pub chunks: Vec<Chunk>,
    /// Where it goes on from.
    pub next: u64,
    pub job: Job,
}

/// Asks the computer the environment runs on for what `request` says, which names a screen by its id
/// alone.
pub fn ask<T: DeserializeOwned + Send + 'static>(
    environment: &str,
    request: Value,
    cx: &App,
) -> BoxFuture<'static, Result<T, String>> {
    let workspace = cx.model().workspace.read(cx);
    let host = workspace.host_of_environment(environment);
    let asked = json!({ "environmentId": environment, "request": request });
    workspace.client().at(&host, "manage_screen", asked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_named_by_its_last_part() {
        let named = |project: &str| {
            let screen = Listed {
                project: project.to_owned().into(),
                ..Listed::default()
            };
            screen.folder_name().to_owned()
        };
        assert_eq!(named(""), "Standalone");
        assert_eq!(named("C:\\Projects\\studio"), "studio");
        assert_eq!(named("/home/me/edvisor/"), "edvisor");
        assert_eq!(named("/"), "/");
    }

    #[test]
    fn a_change_of_groups_names_only_what_it_says() {
        let create = Regroup::Create {
            environment: "here".into(),
            name: "Builds".into(),
            parent: None,
        };
        let asked = json!({ "op": "createGroup", "environmentId": "here", "name": "Builds" });
        assert_eq!(create.request(), asked);
        let filed = Regroup::MoveScreen {
            id: "a".into(),
            group: Some("g".into()),
        };
        let asked = json!({ "op": "moveScreen", "id": "a", "group": "g" });
        assert_eq!(filed.request(), asked);
        let top = Regroup::MoveGroup {
            group: "g".into(),
            parent: None,
        };
        assert_eq!(top.request(), json!({ "op": "moveGroup", "group": "g" }));
    }

    #[test]
    fn a_computer_of_an_earlier_release_is_read_too() {
        let kept: Kept = serde_json::from_value(json!({ "screens": [{
            "id": "a", "revision": 2, "title": "Builds", "environmentId": "here",
            "conversationId": "c", "commands": 1,
        }] }))
        .unwrap();
        assert_eq!(kept.screens[0].running, 0);
        assert!(kept.groups.is_none());
        let job: Job = serde_json::from_value(json!({
            "id": "j", "label": "build", "keep": true, "state": "interrupted",
            "startedAt": "2026-10-30T12:00:00.000Z", "exitCode": null,
        }))
        .unwrap();
        assert_eq!((job.state, job.exit_code), (JobState::Interrupted, None));
    }
}
