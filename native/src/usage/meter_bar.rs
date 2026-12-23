//! `.usage-meter`: a thin bar of how much of a limit, or of a context, was used. The share even use
//! recommends lies under the fill, or over it once more than that was used, and the open chat's part
//! of what was used is striped over the fill's end.
use super::stripes::{Ends, Stripes, snapped};
use crate::look::{HasLook, Tokens};
use gpui_kit::{
    App, Bounds, Hsla, IntoElement, Pixels, RenderOnce, Styled, Window, canvas, fill, px, relative,
};

/// The lines of a bar whose share is not known.
const UNMEASURED: Stripes = Stripes {
    angle: 110.,
    on: 4.,
    period: 8.,
};
/// The lines of the open chat's part.
const CHAT: Stripes = Stripes {
    angle: -45.,
    on: 1.5,
    period: 3.5,
};
/// A part so small still shows.
const LEAST_PART: Pixels = px(2.);

/// What a bar shows, in percent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shares {
    pub used: Option<f64>,
    /// What even use would have used.
    pub guide: Option<f64>,
    /// Of what was used, the open chat's part.
    pub chat: f64,
}

impl Shares {
    pub fn is_over(&self) -> bool {
        self.used
            .zip(self.guide)
            .is_some_and(|(used, guide)| used > guide)
    }
}

#[derive(IntoElement)]
pub struct MeterBar {
    shares: Shares,
    color: Hsla,
    /// Below the composer and in lists, where it is thinner and striped while it is not measured.
    compact: bool,
}

/// A bar of `shares`, whose fill is of `color` while no more was used than recommended.
pub fn meter_bar(shares: Shares, color: Hsla) -> MeterBar {
    MeterBar {
        shares,
        color,
        compact: false,
    }
}

impl MeterBar {
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
}

/// The key of the open chat's part, beside its value (`.chat-share-key`).
pub fn chat_key(cx: &App) -> impl IntoElement {
    let look = cx.look();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            round(bounds, look.pace_muted, window);
            stripes(&CHAT, bounds, true, look.quota_share_stripe, window);
        },
    )
    .flex_none()
    .w(px(14.))
    .h(px(7.))
}

fn round(bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let bounds = snapped(bounds, window);
    window.paint_quad(fill(bounds, color).corner_radii(bounds.size.height / 2.));
}

fn stripes(
    stripes: &Stripes,
    bounds: Bounds<Pixels>,
    from_start: bool,
    color: Hsla,
    window: &mut Window,
) {
    let high = f64::from(f32::from(snapped(bounds, window).size.height));
    let round = high * f64::from(window.scale_factor()) / 2.;
    let ends = Ends {
        start: if from_start { round } else { 0. },
        end: round,
    };
    stripes.paint(bounds, ends, color, window);
}

/// The part of a bar from `from` percent on, `wide` percent of it.
fn part(bar: Bounds<Pixels>, from: f64, wide: f64) -> Bounds<Pixels> {
    let share = |percent: f64| bar.size.width * (percent.clamp(0., 100.) / 100.) as f32;
    let mut part = bar;
    part.origin.x += share(from);
    part.size.width = share(wide);
    part
}

fn paint(
    bar: Bounds<Pixels>,
    shares: Shares,
    color: Hsla,
    compact: bool,
    look: &Tokens,
    window: &mut Window,
) {
    if shares.used.is_none() && compact {
        stripes(&UNMEASURED, bar, true, look.meter_unmeasured, window);
        return;
    }
    round(bar, look.meter_track, window);
    let over = shares.is_over();
    let guide = shares.guide.map(|guide| part(bar, 0., guide));
    if let Some(guide) = guide.filter(|_| !over) {
        round(guide, look.quota_guide, window);
    }
    let Some(used) = shares.used else {
        return;
    };
    let fill = if over { look.quota_excess } else { color };
    round(part(bar, 0., used), fill, window);
    if let Some(guide) = guide.filter(|_| over) {
        round(guide, look.quota_guide_over, window);
    }
    if shares.chat > 0. {
        let mut chat = part(bar, used - shares.chat, shares.chat);
        chat.size.width = chat.size.width.max(LEAST_PART);
        let from_start = chat.left() - bar.left() < bar.size.height / 2.;
        stripes(&CHAT, chat, from_start, look.quota_share_stripe, window);
    }
}

impl RenderOnce for MeterBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self {
            shares,
            color,
            compact,
        } = self;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| paint(bounds, shares, color, compact, &look, window),
        )
        .w(relative(1.))
        .h(px(if compact { 4. } else { 5. }))
    }
}
