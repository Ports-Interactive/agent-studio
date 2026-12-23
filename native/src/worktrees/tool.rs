//! ChatStart.svelte: where a new chat in a git repository starts, one button of the composer's row that
//! opens the branches with Worktree below them, and in its place the worktree a chat works in.
use super::starts::{Known, Starts};
use crate::{
    look::HasLook,
    model::{HasModel, Location},
    ui::{Button, Hinted, Kind, TextStyles, checkbox, icon, picker},
};
use gpui_kit::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Role, SharedString, Styled,
    Window, div, prelude::*, px,
};

/// Reads the shown folder's repository again as its user comes back to the window: it may have
/// become one, or been put on another branch meanwhile.
struct Returns;

impl Returns {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                Starts::of(cx).update(cx, |starts, cx| starts.read_shown(cx));
            }
        })
        .detach();
        Self
    }
}

pub(super) fn tool(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let starts = Starts::of(cx);
    window.use_keyed_state("worktrees-returns", cx, Returns::new);
    if let Some((folder, known)) = starts.read(cx).repository(cx) {
        return Some(branches(&starts, &folder, known, cx));
    }
    let model = cx.model();
    let chat = model.next.read(cx).chat(cx)?;
    let row = model.workspace.read(cx).row(&chat)?;
    let branch = row.worktree.as_ref()?.branch.clone();
    let path = row.location.as_ref().map(|location| location.path.clone());
    Some(works_in(branch, path.unwrap_or_default(), cx))
}

/// Where a chat starts, named on hover: the branch, or the commit of a folder on none.
fn title(apart: bool, branch: Option<&SharedString>, commit: &SharedString) -> String {
    match (apart, branch) {
        (true, _) => format!("Worktree from {}", branch.unwrap_or(commit)),
        (false, Some(branch)) => format!("Branch · {branch}"),
        (false, None) => format!("Commit · {commit}"),
    }
}

fn branches(starts: &Entity<Starts>, folder: &Location, known: Known, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let repository = known.repository;
    let branch = repository.starting(Starts::branch(cx).as_deref()).cloned();
    let apart = Starts::apart(folder, cx);
    let disabled = Starts::preparing(cx).is_some();
    let commit = repository.commit.clone().unwrap_or_default();
    let title = title(apart, branch.as_ref(), &commit);
    let other = branch.is_some() && branch != repository.current;
    let mark = if apart { "folder-git-2" } else { "git-branch" };
    let (notes, room) = (known.notes, look.text_px(96.));
    let read = starts.clone();
    let choices = picker(
        "branch",
        "Branch",
        known.options,
        branch.unwrap_or_default(),
    )
    .heading("Find a branch")
    .hint(title)
    .searchable()
    .icon_only()
    .icon(icon(mark, 16.))
    .accent(apart || other)
    .width(look.text_px(380.))
    .placeholder(commit)
    .empty("No branches")
    .disabled(disabled)
    .aside(move |name, _, cx| {
        let (look, note) = (cx.look(), notes.get(name)?.clone());
        let down = look.baseline(look.text_md) - look.baseline(look.text_xs);
        let note = div()
            .h(look.line(look.text_md))
            .pt(down)
            .sized(look.text_xs, &look)
            .text_color(look.text_muted)
            .whitespace_nowrap()
            .child(note);
        Some((note.into_any_element(), room))
    })
    .footer(
        checkbox("worktree", "Worktree", apart)
            .disabled(disabled)
            .fills()
            .on_change(|apart, _, cx| Starts::choose_worktree(apart, cx)),
    )
    .on_open(move |_, cx| read.update(cx, |starts, cx| starts.read_shown(cx)))
    .on_change(|branch, _, cx| Starts::choose_branch(branch.clone(), cx));
    div().flex_none().child(choices).into_any_element()
}

/// The worktree a chat works in, which no longer changes: quiet, its branch and folder named on
/// hover (`.composer-worktree`).
fn works_in(branch: SharedString, path: SharedString, cx: &App) -> AnyElement {
    let look = cx.look();
    let name = SharedString::from(format!("Worktree · {branch}"));
    let mark = div()
        .id("worktree")
        .role(Role::Image)
        .aria_label(name.clone())
        .hint(format!("{name}\n{path}"))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(look.control_md)
        .child(icon("folder-git-2", 16.).color(look.text_faint));
    crate::ui::measured("worktree", mark).into_any_element()
}

/// What is being prepared for the new chat shown, for the composer to say above its tools.
pub(super) fn notice(cx: &mut App) -> Option<AnyElement> {
    let look = cx.look();
    let preparing = Starts::preparing(cx)?;
    let stop = preparing.can_stop.then(|| {
        Button::new("stop-start", "Cancel")
            .kind(Kind::Text)
            .on_click(|_, _, cx| Starts::of(cx).update(cx, |starts, cx| starts.give_up(cx)))
    });
    let line = look.text_sm * look.leading_normal;
    let said = div()
        .id("start")
        .role(Role::Status)
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(8.))
        .min_h(if preparing.can_stop {
            line + px(6.)
        } else {
            line
        })
        .text_size(look.text_sm)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(preparing.status)
        .children(stop);
    Some(said.into_any_element())
}
