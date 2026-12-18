//! Optional QA geometry and content-free state. Production builds never
//! traverse the library for inspection unless their caller supplied marks.
use super::*;
use serde_json::json;
use std::rc::Rc;

#[derive(Clone, Default)]
pub(super) struct Marks(Option<Rc<dyn Fn(String) -> AnyElement>>);

impl Marks {
    pub fn at(&self, name: &str) -> Option<AnyElement> {
        self.0.as_ref().map(|mark| mark(format!("screen-{name}")))
    }
    pub fn item(&self, kind: &str, i: usize) -> Option<AnyElement> {
        self.0
            .as_ref()
            .map(|mark| mark(format!("screen-{kind}-{i}")))
    }
}

impl Library {
    pub fn inspect(mut self, mark: impl Fn(String) -> AnyElement + 'static) -> Self {
        self.marks = Marks(Some(Rc::new(mark)));
        self
    }

    pub fn report(&self) -> Value {
        if self.marks.0.is_none() {
            return Value::Null;
        }
        let panel = self.model.jobs();
        let rows=self.tree.iter().map(|line|match line{
            Line::Item(r)=>json!({
                "kind":match r.kind{Kind::Computer=>"computer",Kind::Group=>"group",Kind::Screen=>"screen"},
                "depth":r.depth,"online":r.online,"folded":r.folded,"running":r.running,
                "current":r.kind==Kind::Screen && self.current.as_ref().is_some_and(|(c,s)|c==&r.computer&&s==&r.id)
            }),
            Line::Editor(_)=>json!({"kind":"editor"}),
            Line::Note(_)=>json!({"kind":"note"}),
            Line::Error(_,_)=>json!({"kind":"error"}),
        }).collect::<Vec<_>>();
        let actions = self
            .menu
            .as_ref()
            .map(|m| {
                m.items
                    .iter()
                    .map(|a| match &a.action {
                        menu::Action::Divider => "divider",
                        menu::Action::Heading => "heading",
                        menu::Action::Move(_) => "move",
                        menu::Action::New => "new",
                        menu::Action::Rename => "rename",
                        menu::Action::Ungroup => "ungroup",
                        menu::Action::Jobs => "jobs",
                        menu::Action::Chat => "chat",
                        menu::Action::Delete => "delete",
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let dialog = match &self.modal {
            None => "",
            Some(Dialog::Jobs) => "jobs",
            Some(Dialog::Delete(_)) => "delete",
        };
        json!({
            "visible":self.visible,"compact":self.compact,"suspended":self.suspended,
            "rows":rows,"count":self.model.shelves().iter().map(|s|s.screens.len()).sum::<usize>(),
            "groups":self.model.shelves().iter().map(|s|s.groups.len()).sum::<usize>(),
            "editing":self.editor.is_some(),"menu":actions,"dialog":dialog,
            "choice":self.menu.as_ref().map(|m|m.selected),"query":self.search.len(),
            "busy":self.model.shelves().iter().any(|s|s.saving)||panel.is_some_and(|p|p.busy),
            "loading":self.model.shelves().iter().any(|s|s.loading),"opening":self.opening.is_some(),
            "error":self.editor.as_ref().is_some_and(|e|e.error.is_some())
                || matches!(&self.modal,Some(Dialog::Delete(r)) if r.error.is_some())
                || panel.is_some_and(|j|j.list_error.is_some()||j.output_error.is_some()),
            "jobs":panel.map(|j|j.jobs.len()),"running":panel.map(|j|j.running()),
            "output":panel.map(|j|j.cursor()),"selected":panel.and_then(|j|j.jobs.iter().position(|x|Some(&x.id)==j.selected.as_ref())),
        })
    }
}
