//! Something to choose, by what it is called, wherever its list is drawn.
use gpui_kit::SharedString;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub id: SharedString,
    pub name: SharedString,
    pub detail: Option<SharedString>,
}

impl Choice {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            detail: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}
