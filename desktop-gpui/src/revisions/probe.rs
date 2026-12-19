//! Geometry for the explicitly isolated test profile. No prompt text, paths,
//! transcript metadata, connection identifiers or provider output.
use super::*;
use serde_json::json;

#[derive(Default)]
pub(super) struct Marks(Option<Rc<dyn Fn(String) -> AnyElement>>);

impl Marks {
    pub fn at(&self, id: &str) -> Option<AnyElement> {
        self.0.as_ref().map(|mark| mark(format!("revision-{id}")))
    }
    pub fn item(&self, kind: &str, index: usize) -> Option<AnyElement> {
        self.0
            .as_ref()
            .map(|mark| mark(format!("revision-{kind}-{index}")))
    }
}
impl Revisions {
    pub fn with_probe(mut self, mark: impl Fn(String) -> AnyElement + 'static) -> Self {
        self.marks = Marks(Some(Rc::new(mark)));
        self
    }
    pub fn report(&self, cx: &App) -> Value {
        if self.marks.0.is_none() {
            return Value::Null;
        }
        match &self.dialog {
            Some(Dialog::Rewind(d)) => json!({
                "dialog":"rewind","busy":d.busy,"error":d.error.is_some(),
                "picker":self.picker.read(cx).is_open(),"count":d.options.len(),
                "selected":d.options.iter().position(|entry|entry.id==d.selected)
            }),
            Some(Dialog::Files(d)) => json!({
                "dialog":"undo","busy":d.pending.is_some(),"error":d.error.is_some(),
                "count":d.files.len(),"undone":d.undone,
            }),
            Some(Dialog::Imports(d)) => {
                let c = &d.catalog;
                let progress = c.progress();
                json!({"dialog":"import","device":d.device,"busy":c.busy(),"loading":c.loading(),"error":c.failures().next().is_some(),
                    "count":c.visible().len(),"studio":c.studio(),"selected":c.selected(),"saved":progress.saved,
                    "done":progress.done,"total":progress.total,"stopping":progress.stopping,
                    "picker":self.account.read(cx).is_open()})
            }
            None => json!({"dialog":""}),
        }
    }
}
