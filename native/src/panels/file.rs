//! A file a reply showed, at full size beside its chat: the viewers draw it (viewers), under a header
//! as every panel's.
use super::{
    artifact::close,
    frame::{Room, header},
};
use crate::{
    look::HasLook,
    model::Message,
    ui::{Button, TextStyles, aloud, icon, within_lines},
    viewers,
};
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Entity, FocusHandle, IntoElement, ParentElement,
    SharedString, Styled, div, px,
};

/// The names of its parts, and of itself.
pub const ID: &str = "file-panel";

/// Which file of which message: the group it came in, and its place there.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub message: SharedString,
    pub group: SharedString,
    pub place: usize,
}

impl Shown {
    /// What tells it from anything else its chat shows.
    pub fn id(&self) -> SharedString {
        let Self {
            message,
            group,
            place,
        } = self;
        format!("{message}:file:{group}:{place}").into()
    }

    fn name(&self, message: &Message) -> Option<SharedString> {
        let groups = message.files();
        let group = groups.iter().find(|group| group.id == self.group)?;
        Some(group.files.get(self.place)?.name.clone())
    }
}

pub struct FileViewer {
    chat: SharedString,
    shown: Shown,
    pub title: SharedString,
    view: AnyView,
    /// What closes it, which has the keyboard as it opens.
    pub close: FocusHandle,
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
        let view = viewers::beside(chat, &shown.message, &shown.group, shown.place, cx)?;
        Some(cx.new(|cx| Self {
            chat: chat.clone(),
            shown,
            title,
            view,
            close: cx.focus_handle(),
        }))
    }
}

pub fn draw(viewer: &Entity<FileViewer>, _: Room, cx: &App) -> AnyElement {
    let look = cx.look();
    let own = viewer.read(cx);
    let (chat, shown) = (own.chat.clone(), own.shown.clone());
    let opens = chat.clone();
    let large = Button::icon(
        SharedString::from(format!("{ID}/turn")),
        icon("maximize-2", 17.),
        "Open in modal",
    )
    .on_click(move |_, _, cx| {
        viewers::open_file(&opens, &shown.message, &shown.group, shown.place, cx);
    });
    let closes = Button::icon(
        SharedString::from(format!("{ID}/close")),
        icon("x", 19.),
        "Close file",
    )
    .track_focus(&own.close)
    .on_click(move |_, _, cx| close(&chat, cx));
    let kind = within_lines(look.text_xs, look.text_md, &look)
        .weight(500.)
        .text_color(look.text_muted)
        .child(aloud("File"));
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            header(kind, &own.title, [large, closes], cx)
                .border_b_1()
                .border_color(look.border),
        )
        .child(div().flex_1().min_h(px(0.)).child(own.view.clone()))
        .into_any_element()
}
