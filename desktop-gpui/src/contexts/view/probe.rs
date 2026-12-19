use super::*;
impl Contexts {
    /// Test-only geometry. Never publish model, source, prompt, OAuth or
    /// evaluation values into a browser global or the native probe stream.
    pub fn inspect(mut self, mark: impl Fn(String) -> AnyElement + 'static) -> Self {
        self.mark = Some(Rc::new(mark));
        self
    }
    pub(super) fn at(&self, id: &str) -> Option<AnyElement> {
        self.mark.as_ref().map(|mark| mark(format!("context-{id}")))
    }
    pub fn report(&self) -> Value {
        if self.mark.is_none() {
            return Value::Null;
        }
        let s = &self.state;
        let count = self.peek().map(|inventory| inventory.entries.len());
        let selected = self.peek().map(|inventory| {
            inventory
                .entries
                .iter()
                .filter(|entry| Some(entry.kind) == s.tab.kind() && entry.matches(&self.query))
                .count()
        });
        json!({
            "visible":self.open(),"shared":self.shared.is_some(),"changed":self.shared.as_ref().is_some_and(|d|d.state.changed()),
            "saving":self.shared.as_ref().is_some_and(|d|d.saving),
            "tab":self.tab().map(|t|t.title()),"busy":self.loading()||s.native.busy||s.plugins.busy||s.servers.busy,
            "error":self.shared.as_ref().is_some_and(|d|!d.error.is_empty()) || !s.error.is_empty()||!s.native.error.is_empty()||!s.plugins.error.is_empty()||!s.servers.error.is_empty()||!self.copy_error.is_empty(),
            "count":count,"selected":selected,"warnings":self.warnings().len(),"cut":self.badge()==Some(Badge::Cut),
            "badge":self.badge().map(Badge::description),
            "cuts":self.warnings().iter().filter_map(|w|w.cut.map(|cut|cut.text())).collect::<Vec<_>>(),
            "prompt":s.native.prompt.as_ref().map(|p|p.blocks.len()),"expanded":s.native.expanded.len(),
            "builtIns":s.plugins.result.as_ref().map(|r|r.plugins.iter().filter(|p|p.built_in).map(|p|p.enabled).collect::<Vec<_>>()),
            "plugins":s.plugins.result.as_ref().map(|r|r.plugins.len()),"details":s.plugins.details.is_some(),
            "skills":self.peek().map(|r|r.entries.iter().filter(|e|e.kind==Kind::Skills && e.status==Status::Reported).count()),
            "evaluating":s.plugins.evaluation.is_some(),"confirm":!self.edit.confirming.is_empty(),
            "signedInFlow":s.servers.pending().is_some(),"callback":s.servers.callback,
            "servers":s.servers.result.as_ref().map(|r|r.servers.len()),"logout":!s.servers.logout.is_empty(),
            "copied":self.copied.is_some(),"scroll":f32::from(self.scroll.offset().y)
        })
    }
}
