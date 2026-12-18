//! Optional content-free geometry and transitions for the isolated UI tests.
use super::*;
use serde_json::json;
#[derive(Clone, Default)]
pub(super) struct Marks(Option<Rc<dyn Fn(String) -> AnyElement>>);

impl Marks {
    pub fn at(&self, name: &str) -> Option<AnyElement> {
        self.0.as_ref().map(|mark| mark(format!("repo-{name}")))
    }
    pub fn item(&self, kind: &str, i: usize) -> Option<AnyElement> {
        self.0.as_ref().map(|mark| mark(format!("repo-{kind}-{i}")))
    }
}

impl Repositories {
    pub fn with_probe(mut self, mark: impl Fn(String) -> AnyElement + 'static) -> Self {
        self.marks = Marks(Some(Rc::new(mark)));
        self
    }

    pub fn report(&self, cx: &App) -> Value {
        if self.marks.0.is_none() {
            return Value::Null;
        }
        let dialog = self.controller.dialog();
        let runs = self.scope.as_ref().and_then(|s| s.runs.as_ref());
        let settings = &self.controller.settings;
        let kind = match dialog.map(|d| &d.kind) {
            Some(DialogKind::Switch(s)) if s.discarding => "discard",
            Some(DialogKind::Switch(s)) if s.changes.is_some() => "changes",
            Some(DialogKind::Switch(_)) => "switch",
            Some(DialogKind::Worktree(tree)) if tree.delete => "delete",
            Some(DialogKind::Worktree(_)) => "worktree",
            Some(DialogKind::Comparison(trees)) if trees.apply.is_some() => "apply",
            Some(DialogKind::Comparison(_)) => "remove",
            None => "",
        };
        let list = self
            .grid
            .columns
            .iter()
            .map(|id| {
                let scroll = self.grid.scrolls.get(id);
                json!({
                    "ready":self.grid.stats.get(id).is_some_and(metrics::Stats::ready),
                    "y":scroll.map(|h| f32::from(h.offset().y)),
                    "max":scroll.map(|h| f32::from(h.max_offset().y)),
                })
            })
            .collect::<Vec<_>>();
        json!({
            "picker":self.picker.read(cx).is_open(),
            "overlay":self.overlay_visible(),
            "branches":self.showing.as_ref().map(|repo|repo.branches.len()),
            "other":self.scope.as_ref().is_some_and(|s|s.choice.branch.is_some()),
            "worktree":self.scope.as_ref().is_some_and(Scope::apart),
            "starting":self.scope.as_ref().is_some_and(|s|self.preparing(&s.draft).is_some()),
            "choices":runs.map(|r|r.choices.len()),"runs":runs.map(Runs::total),
            "sequence":runs.is_some_and(|r|r.one_at_a_time),
            "dialog":kind,"pending":dialog.is_some_and(|d|d.busy.is_some()),
            "error":dialog.is_some_and(|d|d.error.is_some()),
            "confirm":dialog.is_some_and(|d|d.enabled(Decision::Confirm)),
            "settings":settings.destination.is_some(),"setting":settings.busy,
            "chosen":settings.destination.as_ref().is_some_and(|d|d.chosen.is_some()),
            "folderError":settings.error.is_some(),
            "expanded":self.grid.expanded,"columns":list,
            "x":f32::from(self.grid.horizontal.offset().x),
            "maxX":f32::from(self.grid.horizontal.max_offset().x),
        })
    }
}
