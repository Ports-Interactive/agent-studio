//! Stable option IDs, ordered search and keyboard navigation. Filtering keeps
//! indices into the full source list. It does not clone glyphs or previews.
use gpui_kit::SharedString;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: SharedString,
    pub name: SharedString,
    pub detail: Option<SharedString>,
    pub title: Option<SharedString>,
    pub icon: Option<&'static str>,
    pub mark: Option<SharedString>,
    pub color: Option<u32>,
    pub font: Option<SharedString>,
    pub attention: bool,
    pub disabled: bool,
}
impl Choice {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            detail: None,
            title: None,
            icon: None,
            mark: None,
            color: None,
            font: None,
            attention: false,
            disabled: false,
        }
    }
    pub fn detail(mut self, value: impl Into<SharedString>) -> Self {
        self.detail = Some(value.into());
        self
    }
    pub fn title(mut self, value: impl Into<SharedString>) -> Self {
        self.title = Some(value.into());
        self
    }
    pub fn icon(mut self, value: &'static str) -> Self {
        self.icon = Some(value);
        self
    }
    pub fn mark(mut self, value: impl Into<SharedString>) -> Self {
        self.mark = Some(value.into());
        self
    }
    pub fn color(mut self, rgb: u32) -> Self {
        self.color = Some(rgb);
        self
    }
    pub fn font(mut self, value: impl Into<SharedString>) -> Self {
        self.font = Some(value.into());
        self
    }
    pub fn attention(mut self, value: bool) -> Self {
        self.attention = value;
        self
    }
    pub fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }
}

pub(super) type Typed = Rc<dyn Fn(&str) -> Option<Choice>>;

#[derive(Default)]
pub(super) struct Options {
    choices: Vec<Choice>,
    names: Vec<String>,
    pub selected: Option<Choice>,
    visible: Vec<usize>,
    typed: Option<Choice>,
    pub highlight: Option<usize>,
    has_details: bool,
}

impl Options {
    pub fn set(&mut self, options: Vec<Choice>, selected: &str, fallback: bool) {
        self.has_details = options.iter().any(|c| c.detail.is_some());
        self.names = options.iter().map(|c| c.name.to_lowercase()).collect();
        self.choices = options;
        self.select(selected, fallback);
    }
    pub fn select(&mut self, selected: &str, fallback: bool) {
        self.selected = self
            .choices
            .iter()
            .find(|c| c.id.as_ref() == selected)
            .or_else(|| if fallback { self.choices.first() } else { None })
            .cloned();
    }
    pub fn filter(&mut self, filter: &str, typed: Option<&Typed>, focus: Option<&str>) {
        self.visible.clear();
        self.typed = None;
        let value = filter.trim();
        if value.is_empty() {
            self.visible.extend(0..self.choices.len());
        } else {
            let needle = value.to_lowercase();
            let mut contains = Vec::new();
            let mut exact = false;
            for (index, name) in self.names.iter().enumerate() {
                if name.starts_with(&needle) {
                    self.visible.push(index);
                    exact |= *name == needle;
                } else if name.contains(&needle) {
                    contains.push(index);
                }
            }
            self.visible.extend(contains);
            if !exact
                && let Some(typed) = typed.and_then(|make| make(value))
                && !self.choices.iter().any(|c| c.id == typed.id)
            {
                self.typed = Some(typed);
            }
        }
        self.highlight = focus
            .and_then(|id| {
                (0..self.len()).find(|&i| {
                    self.get(i)
                        .is_some_and(|c| c.id.as_ref() == id && !c.disabled)
                })
            })
            .or_else(|| self.next_from(0, true));
    }
    pub fn len(&self) -> usize {
        self.visible.len() + usize::from(self.typed.is_some())
    }
    pub fn has_details(&self) -> bool {
        self.has_details
            || self
                .typed
                .as_ref()
                .is_some_and(|choice| choice.detail.is_some())
    }
    pub fn get(&self, index: usize) -> Option<&Choice> {
        if index == self.visible.len() {
            self.typed.as_ref()
        } else {
            self.visible.get(index).map(|&i| &self.choices[i])
        }
    }
    pub fn current(&self) -> Option<&Choice> {
        self.highlight.and_then(|i| self.get(i))
    }
    fn next_from(&self, index: usize, forward: bool) -> Option<usize> {
        if forward {
            (index..self.len()).find(|&i| self.get(i).is_some_and(|c| !c.disabled))
        } else {
            (0..=index.min(self.len().saturating_sub(1)))
                .rev()
                .find(|&i| self.get(i).is_some_and(|c| !c.disabled))
        }
    }
    pub fn step(&mut self, key: &str) {
        let at = self.highlight.unwrap_or(0);
        let last = self.len().saturating_sub(1);
        self.highlight = match key {
            "home" => self.next_from(0, true),
            "end" => self.next_from(last, false),
            "up" if at > 0 => self.next_from(at - 1, false).or(self.highlight),
            "down" => self.next_from(at + 1, true).or(self.highlight),
            "pageup" => self
                .next_from(at.saturating_sub(8), false)
                .or_else(|| self.next_from(0, true)),
            "pagedown" => self
                .next_from((at + 8).min(last), true)
                .or_else(|| self.next_from(last, false)),
            _ => self.highlight,
        };
    }
    pub fn typeahead(&mut self, query: &str) {
        if let Some(found) = self
            .visible
            .iter()
            .position(|&i| !self.choices[i].disabled && self.names[i].starts_with(query))
        {
            self.highlight = Some(found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Options, Rc, Typed};
    fn fixture() -> Options {
        let mut value = Options::default();
        value.set(
            vec![
                Choice::new("a", "Ballad"),
                Choice::new("b", "Alabaster").disabled(true),
                Choice::new("c", "Altair"),
                Choice::new("d", "Calliope").detail("Detail"),
            ],
            "d",
            true,
        );
        value.filter("", None, Some("d"));
        value
    }
    fn typed() -> Typed {
        Rc::new(|s| Some(Choice::new(s.to_lowercase(), s.to_owned())))
    }
    #[test]
    fn leading_matches_precede_substrings_and_typed_text_is_deduplicated() {
        let mut list = fixture();
        let typed = typed();
        list.filter(" Al ", Some(&typed), None);
        let ids: Vec<_> = (0..list.len())
            .map(|i| list.get(i).unwrap().id.as_ref())
            .collect();
        assert_eq!(ids, ["b", "c", "a", "d", "al"]);
        assert_eq!(list.current().unwrap().id.as_ref(), "c");
        list.filter("altair", Some(&typed), None);
        assert_eq!(list.len(), 1);
        list.filter("a", Some(&typed), None);
        assert_eq!(list.len(), 4);
        list.filter("Árvore", Some(&typed), None);
        assert_eq!(list.current().unwrap().name.as_ref(), "Árvore");
        list.filter("?", None, None);
        assert!(list.current().is_none());
        for k in ["down", "home", "end", "up", "pageup", "pagedown"] {
            list.step(k);
            assert!(list.current().is_none());
        }
    }
    #[test]
    fn arrows_clamp_skip_disabled_and_preserve_selected_id() {
        let mut list = fixture();
        for (key, id) in [
            ("down", "d"),
            ("home", "a"),
            ("up", "a"),
            ("down", "c"),
            ("up", "a"),
            ("end", "d"),
            ("pageup", "a"),
            ("pagedown", "d"),
        ] {
            list.step(key);
            assert_eq!(list.current().unwrap().id.as_ref(), id);
        }
        list.typeahead("al");
        assert_eq!(list.current().unwrap().id.as_ref(), "c");
        assert_eq!(list.selected.as_ref().unwrap().id.as_ref(), "d");
        list.select("missing", false);
        assert!(list.selected.is_none());
        list.select("missing", true);
        assert_eq!(list.selected.as_ref().unwrap().id.as_ref(), "a");
    }
    #[test]
    fn all_matching_rows_remain_reachable() {
        let mut list = Options::default();
        list.set(
            (0..50001)
                .map(|i| Choice::new(i.to_string(), format!("Team {i}")))
                .collect(),
            "50000",
            false,
        );
        list.filter("team", None, Some("50000"));
        assert_eq!(list.len(), 50001);
        assert_eq!(list.highlight, Some(50000));
        list.step("pageup");
        assert_eq!(list.current().unwrap().id.as_ref(), "49992");
    }
}
