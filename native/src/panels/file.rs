//! A file a reply showed, at full size beside its chat: the viewers draw it (viewers).
use crate::{model::Message, viewers};
use gpui_kit::{AnyView, App, AppContext as _, Entity, SharedString};

/// Which file of which message: the group it came in, and its place there.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub message: SharedString,
    pub group: SharedString,
    pub place: usize,
}

impl Shown {
    fn name(&self, message: &Message) -> Option<SharedString> {
        let groups = message.files();
        let group = groups.iter().find(|group| group.id == self.group)?;
        Some(group.files.get(self.place)?.name.clone())
    }
}

pub struct FileViewer {
    pub shown: Shown,
    pub title: SharedString,
    pub view: AnyView,
    /// It is as high as it asks for, rather than as the room it is given.
    pub small: bool,
}

impl FileViewer {
    /// None where the message has no such file.
    pub fn new(
        chat: &SharedString,
        shown: Shown,
        message: &Message,
        cx: &mut App,
    ) -> Option<Entity<Self>> {
        let title = shown.name(message)?;
        let (group, place) = (&shown.group, shown.place);
        let (view, small) = viewers::beside(chat, &shown.message, group, place, cx)?;
        Some(cx.new(|_| Self {
            shown,
            title,
            view,
            small,
        }))
    }
}
