use super::*;
use serde_json::{Value, json};

impl Reports {
    /// Opt-in geometry collection for the native / browser QA drivers only.
    pub fn inspect(
        mut self,
        mark: impl Fn(String) -> AnyElement + 'static,
        _cx: &mut Context<Self>,
    ) -> Self {
        self.mark = Some(Rc::new(mark));
        self
    }

    pub(super) fn at(&self, name: &str) -> Option<AnyElement> {
        self.mark
            .as_ref()
            .map(|mark| mark(format!("report-{name}")))
    }
    pub(super) fn item(&self, name: &str, i: usize) -> Option<AnyElement> {
        self.mark
            .as_ref()
            .map(|mark| mark(format!("report-{name}-{i}")))
    }

    pub fn report(&self) -> Value {
        if self.mark.is_none() {
            return Value::Null;
        }
        let cost=self.cost.data.as_ref().map(|r|json!({
            "range":r.choices.range.name(),"measure":r.measure_name,"rate":r.choices.rate,
            "split":r.split,"tiles":r.tiles.iter().map(|t|cost_text(t.value,t.measure)).collect::<Vec<_>>(),
            "accounts":r.accounts.len(),"models":r.models.len(),"total":r.total.usd,
            "account":r.choices.account,"model":r.choices.model,"columns":r.columns.len(),"normal":r.normal,
            "reading":self.charts.reading(r),
        }));
        let time=self.time.active().map(|r|json!({
            "whole":self.time.scope.is_none(),"ms":r.ms,"replies":r.replies,
            "timeline":r.timeline.as_ref().map(Vec::len),"steps":r.steps.len(),"notes":r.notes.len(),
            "notesShown":self.time.by_note,"ran":r.ran.len(),"written":r.written.len(),
            "agents":r.agents.len(),"commands":r.commands.len(),"parts":r.parts.len(),
            "expanded":self.time.expanded,"copy":self.time.copy_status,"hover":self.time.reading(),
        }));
        json!({"page":format!("{:?}",self.page),"cost":cost,"time":time,"error":self.error.as_deref().or(self.time.error()),
            "busy":self.cost.pending.is_some()||self.time.busy(),
            "scroll":f32::from(self.scroll.offset().y),"width":self.width})
    }
}
