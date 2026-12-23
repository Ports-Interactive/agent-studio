//! What gets ready beside the view of a chat: the videos and sounds its reader comes to next, which then
//! show and play at once. A web view each, so few of them do, and none while the chat moves: a browser
//! that makes one has the display show the window's frames late.
use super::{Of, list::MessageList};
use crate::{
    model::{FileKind, file_kind},
    viewers, web,
};
use gpui_kit::{Context, Task, Window};
use std::{ops::Range, time::Duration};

/// How long the messages lie still before anything beside them gets ready.
const STILL: Duration = Duration::from_millis(250);
/// How many messages on each side of those on screen count as near.
const NEAR: usize = 3;
/// How many videos and sounds are ready at once.
const FEW: usize = 2;

/// The messages at `on_screen` of `count`, then those beside them, the nearest first and of two the one
/// below, as most are read downwards.
fn from_near(on_screen: Range<usize>, count: usize) -> impl Iterator<Item = usize> {
    let (first, end) = (on_screen.start, on_screen.end);
    let beside = (0..NEAR).flat_map(move |away| {
        let below = Some(end + away).filter(|at| *at < count);
        [below, first.checked_sub(away + 1)]
    });
    on_screen.chain(beside.flatten())
}

/// Looks, once the messages lie still, for what is near them.
#[derive(Default)]
pub struct Ahead(Option<Task<()>>);

impl MessageList {
    /// The messages are drawn, perhaps elsewhere than before.
    pub(super) fn look_ahead(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.ahead.0.is_some() {
            return;
        }
        self.ahead.0 = Some(cx.spawn_in(window, async move |list, cx| {
            let mut last = None;
            loop {
                cx.background_executor().timer(STILL).await;
                let still = list.update_in(cx, |list, window, cx| {
                    let now = list.handle().with(|column| column.shown().first().copied());
                    let still = std::mem::replace(&mut last, now) == now;
                    if still {
                        list.get_ready(window, cx);
                    }
                    still
                });
                if still.unwrap_or(true) {
                    break;
                }
            }
            let _ = list.update(cx, |list, _| list.ahead.0 = None);
        }));
    }

    fn get_ready(&self, window: &mut Window, cx: &mut Context<Self>) {
        let on_screen = self.handle().with(|column| column.on_screen());
        // A message that begins above the view shows its last files in it, or right before it.
        let above = match on_screen.len() {
            0 | 1 => on_screen.start,
            _ => on_screen.start + 1,
        };
        let messages = &self.chat().read(cx).messages;
        let plays = |at: &usize| {
            let files = messages[*at].files();
            let mut files = files.iter().flat_map(|group| &group.files);
            files.any(|file| {
                let kind = file_kind(&file.media_type);
                matches!(kind, FileKind::Video | FileKind::Audio)
            })
        };
        let near = from_near(on_screen, messages.len()).filter(plays);
        let near = near.map(|at| (at < above, messages[at].id.clone()));
        let near: Vec<_> = near.collect();
        if near.is_empty() {
            return;
        }
        let mut left = FEW.min(web::has_room_for(cx));
        for (is_above, message) in near {
            if left == 0 {
                break;
            }
            let of = Of {
                chat: self.chat().clone(),
                chat_id: self.id().clone(),
                message,
                last: false,
                read_only: false,
            };
            left -= viewers::get_ready(&of, is_above, left, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_messages_come_first() {
        let near = |on_screen, count| from_near(on_screen, count).collect::<Vec<_>>();
        assert_eq!(near(4..6, 20), [4, 5, 6, 3, 7, 2, 8, 1]);
        assert_eq!(near(0..2, 3), [0, 1, 2]);
        assert_eq!(near(8..10, 10), [8, 9, 7, 6, 5]);
    }
}
