//! Which chats are the workflows' (`chats`, `isolated`, `readOnly` and `workflowOf` in
//! src/lib/workflow-client.svelte.ts, `chatWorkflow` in src/routes/+page.svelte). Every chat a run
//! starts belongs to it: the chat lists and their counts leave it out, it raises no alert of its own
//! and nobody writes in it. A static workflow's assistant and the chat a dynamic one was started in
//! stay the user's to write in, and are left out of the lists too.
use agent_studio_core::workflows::model::{DocKind, Mode, Summary};
use gpui_kit::SharedString;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Debug, Default, PartialEq)]
pub struct Owned {
    /// Those the chat lists and their counts leave out.
    pub all: HashSet<SharedString>,
    /// Those of runs, which alert for them.
    pub isolated: HashSet<SharedString>,
    pub read_only: HashSet<SharedString>,
    /// The workflow or run each chat is shown in: the one whose assistant or orchestrator it is, or,
    /// for a chat a run started, the run's saved workflow, else the run itself.
    pub shown_in: HashMap<SharedString, SharedString>,
    /// The workflow each chat makes or drives: a static one's assistant, or the orchestrator of a
    /// dynamic one the user started.
    pub made: HashMap<SharedString, SharedString>,
    /// The run each chat belongs to, or which writes to it.
    pub runs: HashMap<SharedString, SharedString>,
}

/// What tells whose a chat is.
pub struct Known<'a> {
    /// The store's workflows and runs.
    pub store: Vec<&'a Arc<Summary>>,
    /// Those only the stores used before named, until the one in use has settled.
    pub before: Vec<&'a Arc<Summary>>,
    /// Chats of runs the store does not list yet.
    pub own: &'a HashSet<SharedString>,
    /// Chats known only by their first message, which a workflow sent: none once the store settled.
    pub began: &'a HashSet<SharedString>,
}

impl Owned {
    pub fn new(known: &Known) -> Self {
        let mut owned = Self::default();
        for chat in known.own.iter().chain(known.began) {
            owned.all.insert(chat.clone());
            owned.isolated.insert(chat.clone());
        }
        // Of a chat several runs name, the first says whether it takes anything from the user.
        let mut said: HashSet<SharedString> = HashSet::new();
        for summary in known.store.iter().chain(&known.before) {
            for chat in summary.owned_chats() {
                let chat: SharedString = chat.clone().into();
                owned.all.insert(chat.clone());
                if summary.kind != DocKind::Run {
                    continue;
                }
                owned.isolated.insert(chat.clone());
                let first = said.insert(chat.clone());
                let yours = summary.mode == Some(Mode::Dynamic)
                    && summary.parent.is_none()
                    && summary.chat.as_deref() == Some(&*chat);
                if first && !yours {
                    owned.read_only.insert(chat);
                }
            }
        }
        // The app names only its agents' chats before the store lists them, and the window the chats it
        // gives to workflows, an assistant's among them.
        let workflows = known.store.iter().filter(|summary| !summary.is_run());
        let assistants: HashSet<&str> = workflows
            .filter_map(|workflow| workflow.chat.as_deref())
            .collect();
        let early = known.own.iter().chain(known.began);
        let early = early.filter(|chat| !said.contains(*chat) && !assistants.contains(&***chat));
        owned.read_only.extend(early.cloned());
        for summary in &known.store {
            if let Some(chat) = summary.chat.as_ref().filter(|_| summary.parent.is_none()) {
                let place = owned.made.entry(chat.clone().into());
                place.or_insert_with(|| summary.id.clone().into());
            }
        }
        owned.shown_in.clone_from(&owned.made);
        let listed: HashSet<&str> = known.store.iter().map(|one| one.id.as_str()).collect();
        // The first run that names a chat says whose it is.
        for run in known.store.iter().filter(|summary| summary.is_run()) {
            let id = SharedString::from(run.id.clone());
            let made_from = run.definition_id.as_ref();
            let made_from = made_from
                .filter(|id| run.mode != Some(Mode::Dynamic) && listed.contains(id.as_str()));
            let place = made_from.map_or_else(|| id.clone(), |id| id.clone().into());
            for chat in run.conversations.iter().chain(&run.listed) {
                let chat = SharedString::from(chat.clone());
                if owned.runs.contains_key(&chat) {
                    continue;
                }
                if owned.read_only.contains(&chat) {
                    let shown = owned.shown_in.entry(chat.clone());
                    shown.or_insert_with(|| place.clone());
                }
                owned.runs.insert(chat, id.clone());
            }
        }
        owned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn summary(value: Value) -> Arc<Summary> {
        let mut whole = json!({ "revision": 1, "updatedAt": "t", "title": "x" });
        let fields = value.as_object().unwrap().clone();
        whole.as_object_mut().unwrap().extend(fields);
        Arc::new(serde_json::from_value(whole).unwrap())
    }

    fn owned(
        store: &[Arc<Summary>],
        before: &[Arc<Summary>],
        own: &[&str],
        began: &[&str],
    ) -> Owned {
        let set = |ids: &[&str]| {
            ids.iter()
                .map(|id| SharedString::from(id.to_string()))
                .collect()
        };
        Owned::new(&Known {
            store: store.iter().collect(),
            before: before.iter().collect(),
            own: &set(own),
            began: &set(began),
        })
    }

    fn chats(set: &HashSet<SharedString>) -> Vec<&str> {
        let mut chats: Vec<&str> = set.iter().map(AsRef::as_ref).collect();
        chats.sort_unstable();
        chats
    }

    #[test]
    fn a_runs_chats_are_its_own_and_only_the_ones_you_talk_in_take_messages() {
        let store = [
            summary(
                json!({ "id": "flow", "kind": "definition", "chat": "assistant",
                "conversations": ["assistant"] }),
            ),
            summary(
                json!({ "id": "run", "kind": "run", "mode": "static", "definitionId": "flow",
                "status": "running", "conversations": ["step"], "listed": ["kept"] }),
            ),
            summary(
                json!({ "id": "goal", "kind": "run", "mode": "dynamic", "chat": "orchestrator",
                "conversations": ["orchestrator", "worker"], "listed": ["yours"] }),
            ),
            summary(
                json!({ "id": "child", "kind": "run", "mode": "dynamic", "parent": "goal",
                "chat": "below", "conversations": ["below"] }),
            ),
        ];
        // The window gave the assistant its chat a moment ago.
        let owned = owned(&store, &[], &["starting", "assistant"], &[]);
        assert_eq!(
            chats(&owned.all),
            [
                "assistant",
                "below",
                "kept",
                "orchestrator",
                "starting",
                "step",
                "worker"
            ]
        );
        // An older store lists apart the chats a static run's step kept; those of a dynamic
        // workflow are the user's.
        assert!(!owned.all.contains("yours"));
        assert_eq!(
            chats(&owned.read_only),
            ["below", "kept", "starting", "step", "worker"]
        );
        let shown = |chat: &str| owned.shown_in.get(chat).map(|id| id.to_string());
        assert_eq!(shown("assistant").as_deref(), Some("flow"));
        assert_eq!(
            shown("step").as_deref(),
            Some("flow"),
            "in its saved workflow"
        );
        assert_eq!(shown("orchestrator").as_deref(), Some("goal"));
        assert_eq!(shown("worker").as_deref(), Some("goal"));
        assert_eq!(shown("below").as_deref(), Some("child"));
        assert_eq!(shown("yours"), None);
        assert_eq!(shown("starting"), None);
        let of = |chats: &HashMap<SharedString, SharedString>, chat: &str| {
            chats.get(chat).map(|id| id.to_string()).unwrap_or_default()
        };
        assert_eq!(of(&owned.made, "assistant"), "flow");
        assert_eq!(of(&owned.made, "orchestrator"), "goal");
        assert_eq!(of(&owned.made, "below"), "", "a run started it");
        assert_eq!(of(&owned.runs, "step"), "run");
        assert_eq!(of(&owned.runs, "yours"), "goal", "it writes to it");
        assert_eq!(of(&owned.runs, "assistant"), "");
    }

    #[test]
    fn until_the_store_settles_what_was_known_before_stays_the_workflows() {
        let before = [summary(
            json!({ "id": "goal", "kind": "run", "mode": "dynamic",
            "chat": "orchestrator", "conversations": ["orchestrator", "worker"] }),
        )];
        let owned = owned(&[], &before, &[], &["began"]);
        assert_eq!(chats(&owned.all), ["began", "orchestrator", "worker"]);
        assert_eq!(chats(&owned.read_only), ["began", "worker"]);
        assert!(owned.shown_in.is_empty());
    }
}
