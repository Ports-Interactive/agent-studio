//! Asks before the worktrees of finished chats go, with how many of each project and what that frees.
use super::held::{Overview, Project};
use crate::{
    format,
    kit::{cancel, dialog, el, go, many, shut_dialog, tell},
    model::HasModel,
};
use gpui_kit::{App, AppContext as _, Context, FocusHandle, IntoElement, Render, Window};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

const CLEAN: &str = "clean-worktrees";

struct Clean {
    told: Overview,
    first: FocusHandle,
}

#[derive(Deserialize)]
struct Cleaned {
    removed: usize,
    bytes: u64,
    left: usize,
}

/// Asks, by what is known of them now.
pub(super) fn ask(told: Overview, window: &mut Window, cx: &mut App) {
    let first = cx.focus_handle().tab_stop(true);
    let view = cx.new(|_| Clean { told, first });
    crate::kit::open_dialog(CLEAN, view, window, cx);
}

/// Has them go, and nothing that was not told of. That takes a while, and says so once it is over.
fn run(told: &Overview, cx: &mut App) {
    let client = &cx.model().client;
    let asked = json!({ "request": { "op": "clean", "worktrees": told.named() } });
    let cleaned = client.call::<Cleaned>("manage_worktrees", asked);
    cx.spawn(async move |cx| {
        let cleaned = cleaned.await;
        cx.update(|cx| {
            let says = match cleaned {
                Err(why) => why,
                Ok(cleaned) => {
                    let removed = many(cleaned.removed, "worktree", "worktrees");
                    let mut says = format!("{removed} removed.");
                    if cleaned.bytes > 0 {
                        let free = format::bytes(cleaned.bytes);
                        says.push_str(&format!(" {free} are free again."));
                    }
                    if cleaned.left > 0 {
                        says.push_str(&format!(" {} still in use.", cleaned.left));
                    }
                    says
                }
            };
            tell(says, cx);
        });
    })
    .detach();
}

impl Render for Clean {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| shut_dialog(CLEAN, cx);
        let (count, _) = self.told.finished();
        let line = |project: &Arc<Project>| {
            let of = project.finished().count();
            let frees: u64 = project.finished().map(super::held::Tree::frees).sum();
            let folder = super::list::folder(project);
            let words = el("span.name")
                .child(el("span").child(project.name.clone()))
                .child(el("small").child(format!("{of} of {}", project.worktrees.len())));
            el("div.line")
                .key(project.key())
                .child(super::list::icon_of(folder.as_ref(), 17., cx))
                .child(words)
                .children((frees > 0).then(|| el("small").child(format::bytes(frees))))
        };
        let projects = self.told.projects.iter();
        let projects = projects.filter(|project| project.finished().next().is_some());
        let lines: Vec<_> = projects.map(line).collect();
        let mut says = "Their chats are in History, and nothing of their work is lost.".to_owned();
        let (chats, bytes) = self.told.stays();
        if chats > 0 {
            let with = many(chats, "chat", "chats");
            let size = format::bytes(bytes);
            says.push_str(&format!(" {size} that git ignores stay with {with}."));
        }
        if !self.told.agreed {
            says.push_str(" From now on they go by themselves, a day after their chat was used.");
        }
        let yes = go("Remove").key("clean/yes").focused_by(&self.first);
        let told = self.told.clone();
        let yes = yes.press(move |_, _, cx| {
            shut_dialog(CLEAN, cx);
            run(&told, cx);
        });
        let title = format!("Remove {}?", many(count, "worktree", "worktrees"));
        dialog(CLEAN, title)
            .size("small")
            .on_close(close)
            .first(&self.first)
            .children(lines)
            .child(el("p").role("paragraph").says(says.clone()).child(says))
            .foot(cancel("Cancel", close).key("clean/no"))
            .foot(yes)
            .draw(window, cx)
    }
}
