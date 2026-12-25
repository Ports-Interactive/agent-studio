//! The workflows and their runs as the lists show them: the sidebar's rows, and the runs of each saved
//! workflow for its picker.
use super::{super::Listed, Flows};
use crate::format;
use agent_studio_core::workflows::model::{Mode, RunStatus, Summary};
use gpui_kit::SharedString;
use std::{collections::HashMap, rc::Rc, sync::Arc};

/// The runs of a workflow, the newest first.
pub type Runs = Rc<Vec<Arc<Summary>>>;

/// When a workflow or a run was made.
pub fn made(summary: &Summary) -> &str {
    summary.created_at.as_deref().unwrap_or(&summary.updated_at)
}

/// What starts a run that tries one step alone. An older app shows it as any other.
pub const TRY: &str = "try";

/// Whether a run only tries a step.
pub fn tried(run: &Summary) -> bool {
    run.trigger.as_deref() == Some(TRY)
}

impl Flows {
    /// The runs of each saved workflow, those of one whose runs are as they were in the same list.
    pub(super) fn by_workflow(&self) -> HashMap<SharedString, Runs> {
        let mut runs: HashMap<SharedString, Vec<Arc<Summary>>> = HashMap::new();
        for run in self.summaries.values().filter(|summary| summary.is_run()) {
            if let Some(workflow) = &run.definition_id {
                let of_it = runs.entry(workflow.clone().into()).or_default();
                of_it.push(run.clone());
            }
        }
        let lists = runs.into_iter().map(|(workflow, mut runs)| {
            runs.sort_by(|a, b| made(b).cmp(made(a)));
            let known = self.of_workflow.get(&workflow).filter(|known| {
                known.len() == runs.len() && known.iter().zip(&runs).all(|(a, b)| Arc::ptr_eq(a, b))
            });
            let runs = known.cloned().unwrap_or_else(|| Rc::new(runs));
            (workflow, runs)
        });
        lists.collect()
    }

    /// The saved workflows and the dynamic ones no run started, the newest first
    /// (`listedWorkflows`), each with its latest run in progress.
    pub(super) fn list(&self) -> Vec<Listed> {
        let mut going: HashMap<&str, &Arc<Summary>> = HashMap::new();
        for run in self.summaries.values().filter(|run| run.active()) {
            let Some(of) = run.definition_id.as_deref() else {
                continue;
            };
            let known = going.get(of).and_then(|run| run.created_at.as_deref());
            if !going.contains_key(of) || run.created_at.as_deref() > known {
                going.insert(of, run);
            }
        }
        let mut listed: Vec<&Arc<Summary>> = self
            .summaries
            .values()
            .filter(|summary| {
                !summary.is_run() || summary.mode == Some(Mode::Dynamic) && summary.parent.is_none()
            })
            .collect();
        listed.sort_by(|a, b| made(b).cmp(made(a)));
        let rows = listed.into_iter().map(|summary| {
            let run = match summary.is_run() {
                true => Some(summary),
                false => going.get(summary.id.as_str()).copied(),
            };
            self.row(summary, run)
        });
        rows.collect()
    }

    /// A workflow or run as the sidebar lists it, with `run`, the one of it that goes on.
    pub(in crate::workflows) fn row(
        &self,
        summary: &Summary,
        run: Option<&Arc<Summary>>,
    ) -> Listed {
        let shared = |text: &Option<String>| text.clone().map(SharedString::from);
        let status = run.and_then(|run| run.status);
        let detail = run.map(|run| run.detail.clone()).unwrap_or_default();
        Listed {
            id: summary.id.clone().into(),
            title: summary.title.clone().into(),
            dynamic: summary.mode == Some(Mode::Dynamic),
            status: status.map(RunStatus::word).unwrap_or_default().into(),
            detail: detail.into(),
            asks: run.is_some_and(|run| run.questions > 0),
            began: run
                .and_then(|run| run.created_at.as_deref())
                .and_then(format::parse),
            ended: run
                .and_then(|run| run.ended_at.as_deref())
                .and_then(format::parse),
            definition: shared(&summary.definition_id),
            parent: shared(&summary.parent),
            caller: self.caller(summary),
            chat: shared(&summary.chat),
            chats: summary.owned_chats().map(|id| id.clone().into()).collect(),
            background: self.background(summary),
        }
    }

    /// Whether a run works in the background for the chat or run that started it. A store older than
    /// 2026-12-01 leaves that out of its summaries: a run that is shown answers from its own copy,
    /// any other by whether another run started it.
    pub fn background(&self, summary: &Summary) -> bool {
        if !summary.is_run() {
            return false;
        }
        let run = || self.docs.get(&*summary.id).and_then(|doc| doc.body.run());
        summary
            .background
            .unwrap_or_else(|| run().map_or(summary.parent.is_some(), |run| run.background()))
    }

    /// The chat whose agent started a run. A store older than 2026-12-20 leaves that out of its
    /// summaries: a run that is shown answers from its own copy.
    pub(in crate::workflows) fn caller(&self, summary: &Summary) -> Option<SharedString> {
        if !summary.is_run() {
            return None;
        }
        let run = || self.docs.get(&*summary.id).and_then(|doc| doc.body.run());
        let caller = summary.caller.clone();
        let caller = caller.or_else(|| Some(run()?.caller()?.to_owned()));
        caller.map(Into::into)
    }
}
