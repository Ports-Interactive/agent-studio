//! How the bars and columns of the reports come in: from their start to their length, once, as they
//! first show.
use crate::{look::HasLook, motion::eased};
use gpui_kit::{App, ElementId, Window};
use std::time::Instant;

/// When what is drawn as `id` first showed.
pub fn first_shown(id: &ElementId, window: &mut Window, cx: &mut App) -> Instant {
    let now = cx.background_executor().now();
    let began = window.use_keyed_state((id.clone(), "grows"), cx, |_, _| now);
    *began.read(cx)
}

/// How far what first showed at `began` has grown since, over `--duration-slow`.
pub fn grown_since(began: Instant, window: &mut Window, cx: &App) -> f32 {
    let look = cx.look();
    let passed = cx
        .background_executor()
        .now()
        .saturating_duration_since(began);
    if cx.reduce_motion() || passed >= look.duration_slow {
        return 1.;
    }
    window.request_animation_frame();
    let share = passed.as_secs_f32() / look.duration_slow.as_secs_f32();
    eased(look.ease_out, share)
}

/// How far what is drawn as `id` has grown since it first showed.
pub fn grown(id: &ElementId, window: &mut Window, cx: &mut App) -> f32 {
    let began = first_shown(id, window, cx);
    grown_since(began, window, cx)
}
