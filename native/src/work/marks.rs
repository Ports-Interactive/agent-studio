//! What a call is, by its icon.
use super::visual::Mark;
use crate::{ui::icon, worktrees::git_icon};
use gpui_kit::{AnyElement, App, Hsla, IntoElement};

pub fn drawing(mark: Mark, size: f32, color: Hsla, cx: &App) -> AnyElement {
    if mark == Mark::Git {
        return git_icon(size, color, cx).into_any_element();
    }
    icon(mark.icon(), size).color(color).into_any_element()
}
