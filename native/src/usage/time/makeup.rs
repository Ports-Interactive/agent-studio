//! TimeMakeup.svelte: what a stretch of time was made of, a bar in as many parts as it had, each as
//! long as its share, by who spent it.
use super::{kinds::Makeup, words};
use crate::{
    look::HasLook,
    ui::{Hinted, part},
    usage::{
        growing::{first_shown, grown_since},
        words::reply_time,
    },
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, Role, SharedString, Styled,
    Window, div, prelude::*, px, relative,
};
use std::time::Instant;

#[derive(IntoElement)]
pub struct MakeupBar {
    id: ElementId,
    makeup: Makeup,
    scale: f64,
    tall: bool,
    since: Option<Instant>,
}

/// The bar of `makeup`, which takes `scale` of its track: a row's share beside the longest row's.
pub fn makeup_bar(id: impl Into<ElementId>, makeup: Makeup, scale: f64) -> MakeupBar {
    MakeupBar {
        id: id.into(),
        makeup,
        scale,
        tall: false,
        since: None,
    }
}

impl MakeupBar {
    pub fn tall(mut self) -> Self {
        self.tall = true;
        self
    }

    /// It grows since then, rather than since it first showed.
    pub fn since(mut self, began: Instant) -> Self {
        self.since = Some(began);
        self
    }
}

impl RenderOnce for MakeupBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self {
            id,
            makeup,
            scale,
            tall,
            since,
        } = self;
        let high = px(if tall { 12. } else { 6. });
        let began = since.unwrap_or_else(|| first_shown(&id, window, cx));
        let share = scale.clamp(0., 1.) as f32 * grown_since(began, window, cx);
        let count = makeup.len();
        let said = match words::makeup(&makeup) {
            said if said.is_empty() => "Not recorded".into(),
            said => said,
        };
        let parts = makeup.iter().enumerate().map(|(at, made)| {
            let (first, last) = (at == 0, at + 1 == count);
            let round = |end: bool| if end { high / 2. } else { px(2.) };
            let title = format!(
                "{} · {} · {}",
                made.family.name(),
                reply_time(made.ms),
                words::share(made.share)
            );
            let mut part = div()
                .id(part(&id, SharedString::from(made.family.name())))
                .hint(title)
                .h_full()
                .min_w(px(2.))
                .rounded_l(round(first))
                .rounded_r(round(last))
                .bg(made.family.color(&look));
            let style = part.style();
            style.flex_grow = Some(made.ms as f32);
            style.flex_shrink = Some(1.);
            style.flex_basis = Some(px(0.).into());
            part.into_any_element()
        });
        let parts: Vec<AnyElement> = parts.collect();
        div()
            .id(id.clone())
            .role(Role::Image)
            .aria_label(said)
            .w_full()
            .h(high)
            .rounded(high / 2.)
            .bg(look.meter_track)
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .h_full()
                    .w(relative(share))
                    .min_w(px(3.))
                    .children(parts),
            )
    }
}
