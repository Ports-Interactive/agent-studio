//! Opt-in hit geometry for the disposable desktop and browser journeys.
//! Keys are fixed or positional. Do not expose document IDs, names,
//! configuration, errors, answers, destinations or conversation text.
use super::*;
use std::rc::Rc;

#[derive(Clone, Default)]
pub(super) struct Marks(Option<Rc<dyn Fn(String) -> AnyElement>>);
impl Marks {
    pub fn at(&self, name: &'static str) -> Option<AnyElement> {
        self.0.as_ref().map(|mark| mark(format!("flow-{name}")))
    }
    pub fn item(&self, kind: &'static str, i: usize) -> Option<AnyElement> {
        self.0.as_ref().map(|mark| mark(format!("flow-{kind}-{i}")))
    }
    pub fn link(&self, card: usize, row: usize) -> Option<AnyElement> {
        self.0
            .as_ref()
            .map(|mark| mark(format!("flow-worker-link-{card}-{row}")))
    }
    pub fn picker(&self, picker: Picker) -> Picker {
        if let Some(mark) = self.0.clone() {
            picker.inspect_options(move |i, _| mark(format!("flow-option-{i}")))
        } else {
            picker
        }
    }
    pub fn form(&self, form: Interview) -> Interview {
        if let Some(mark) = self.0.clone() {
            form.inspect(move |id| mark(format!("flow-{id}")))
        } else {
            form
        }
    }
}

impl Workflows {
    pub fn inspect(
        mut self,
        mark: impl Fn(String) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        self.marks = Marks(Some(Rc::new(mark)));
        self.surface.update(cx, |s, _| s.marks = self.marks.clone());
        self.conversion
            .update(cx, |s, _| s.marks = self.marks.clone());
        self.sidebar.update(cx, |s, _| s.marks = self.marks.clone());
        self
    }
    pub fn report(&self) -> Value {
        if self.marks.0.is_none() {
            return Value::Null;
        }
        let draft = self.drafts.get(&self.page.id);
        let run = self.data.as_ref().map(|d| &d.run);
        let screen_choices = self
            .page
            .pane
            .selected()
            .and_then(|key| draft?.node(key))
            .filter(|n| matches!(n.kind.as_str(), "screenData" | "screenAction"))
            .and_then(|n| {
                self.catalog
                    .screens
                    .get(n.config["environmentId"].as_str()?)
            })
            .map_or(0, Vec::len);
        let state = match run.map(|r| r.status.as_str()) {
            Some("completed") => "completed",
            Some("paused") => "paused",
            Some("running") => "running",
            Some("failed") => "failed",
            Some("cancelled") => "cancelled",
            Some("stopped") => "stopped",
            Some(_) => "other",
            None => "",
        };
        let panel = match self.page.pane {
            Pane::Closed => "closed",
            Pane::Step(_) => "step",
            Pane::Definition => "definition",
            Pane::History(_) => "history",
        };
        json!({
            "visible":self.page.visible,"chat":self.chat_open(),"scratch":self.is_draft(),"binding":self.binding(),
            "count":self.registry.index.summaries.len(),
            "editing":draft.is_some(),
            "steps":draft.map(|d|d.body.graph.nodes.len()),
            "links":draft.map(|d|d.body.graph.edges.len()),
            "issues":self.issues.len(),
            "screenChoices":screen_choices,
            "pending":self.busy(),
            "revision":draft.map(|d|d.revision),
            "panel":panel,
            "modal":self.modal.is_some(),
            "error":!self.error.is_empty()||!self.service_error.is_empty()||draft.is_some_and(|d|d.error.is_some()),
            "status":state,
            "dynamic":run.is_some_and(|r|r.mode=="dynamic"),
            "activations":run.map_or(0,|r|r.activations.len()),
            "entries":self.data.as_ref().map_or(0,|d|d.count(self.page.pane.selected())),
            "questions":run.map_or(0,|r|r.questions.iter().filter(|q|q.status=="pending").count()),
            "answers":run.map_or(0,|r|r.questions.iter().filter(|q|q.status=="answered").count()),
        })
    }
}
