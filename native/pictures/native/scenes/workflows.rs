//! Opens a workflow for a picture of the window at it.
use agent_studio_native::workflows;
use gpui_kit::{App, AsyncApp};
use std::time::Duration;

/// Opens the workflow `id` as its row in the sidebar does, or a new one's chat for `new`, once the
/// store is read.
pub fn open(id: String, cx: &mut App) {
    let opens = async move |cx: &mut AsyncApp| {
        while cx.update(|cx| workflows::listed(cx).is_empty()) {
            let soon = cx.background_executor().timer(Duration::from_millis(20));
            soon.await;
        }
        cx.update(|cx| match id.as_str() {
            "new" => workflows::new_chat(cx),
            id => workflows::open(id, cx),
        });
    };
    cx.spawn(opens).detach();
}
