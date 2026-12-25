//! A limit as every place that shows one draws it: how much of it was used and when it resets, its
//! pace as an arrow, and its bar, each saying more once the pointer rests on it.
use super::{
    estimate::share_label,
    limits::{Slot, is_stale, percentage, reset_label},
    meter_bar::{MeterBar, Shares, meter_bar},
    pace::{Pace, Standing, State, pace, recommendation, recommendation_title},
};
use crate::{
    format::Millis,
    look::HasLook,
    model::accounts::{LimitWindow, UsageSnapshot},
    ui::{Hinted, icon},
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, IntoElement, ParentElement, Role, SharedString, Stateful,
    Styled, div, prelude::*, px,
};

/// A limit of an account, worked out for its bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub window: LimitWindow,
    pub slot: Slot,
    pub pace: Pace,
    /// Its reading is only what it was.
    pub old: bool,
    /// The open chat's part of what was used, in points.
    pub share: f64,
}

impl Limit {
    pub fn new(
        window: LimitWindow,
        snapshot: Option<&UsageSnapshot>,
        now: Millis,
        standing: Standing,
    ) -> Self {
        let stale = is_stale(&window, snapshot, now, standing.renewing);
        Self {
            slot: Slot::of(&window),
            pace: pace(&window, snapshot, now, standing),
            old: snapshot.is_some() && (standing.failed || stale),
            share: 0.,
            window,
        }
    }

    pub fn used(&self) -> Option<f64> {
        self.window.used_percent
    }

    /// How far along it is, as the window's own bars are colored.
    pub fn tone(&self) -> crate::kit::Tone {
        use crate::kit::Tone;
        match self.pace.state {
            State::Below => Tone::Good,
            State::OnTrack => Tone::Even,
            State::Ahead => Tone::Warn,
            State::Exhausted => Tone::Bad,
            State::Unknown => Tone::Plain,
        }
    }

    /// `37.5% used`, or that its account is being checked.
    pub fn value(&self) -> SharedString {
        match self.used() {
            Some(used) => format!("{} used", percentage(used)).into(),
            None => "Checking…".into(),
        }
    }

    fn chat(&self) -> String {
        match self.share > 0. {
            true => format!(" This chat: {}.", share_label(self.share)),
            false => String::new(),
        }
    }

    /// What it says as a whole: when it resets, its pace and what to do about it.
    pub fn title(&self, now: Millis) -> Option<String> {
        self.used()?;
        let last = if self.old { "Last reported. " } else { "" };
        let reset = reset_label(&self.window.resets_at, now);
        let label = self.pace.state.label();
        let advice = match self.pace.advice {
            "" => String::new(),
            advice => format!(" {advice}"),
        };
        Some(format!("{last}{reset}. {label}.{advice}{}", self.chat()))
    }

    /// What its bar says: the share used beside the recommendation.
    pub fn bar_title(&self, now: Millis) -> Option<String> {
        let title = recommendation_title(self.used()?, &self.pace, now);
        Some(format!("{title}{}", self.chat()))
    }

    pub fn shares(&self) -> Shares {
        Shares {
            used: self.used(),
            guide: self.pace.recommended(),
            chat: self.share,
        }
    }

    /// Its bar's value for assistive technology.
    pub fn bar_value(&self, now: Millis) -> String {
        let Some(used) = self.used() else {
            return "Checking usage".into();
        };
        let mut value = format!("{} used", percentage(used));
        if self.pace.guide.is_some() {
            value += &format!(", {}", recommendation(&self.pace, now));
        }
        if self.share > 0. {
            value += &format!(", this chat {}", share_label(self.share));
        }
        if self.old {
            value += ", last reported";
        }
        value
    }

    pub fn bar(&self, cx: &App) -> MeterBar {
        meter_bar(self.shares(), self.pace.tone().color(&cx.look()))
    }

    /// Its pace as an arrow, where one can be told.
    pub fn mark(&self, id: impl Into<ElementId>, cx: &App) -> Option<AnyElement> {
        (self.pace.state != State::Unknown)
            .then(|| pace_mark(id, &self.pace, self.pace.describe(), cx).into_any_element())
    }
}

/// PaceIndicator.svelte: an arrow in the pace's color, which says what it means and why.
pub fn pace_mark(
    id: impl Into<ElementId>,
    pace: &Pace,
    description: String,
    cx: &App,
) -> Stateful<Div> {
    let look = cx.look();
    let label = pace.state.label();
    let title = match description.trim() {
        "" => label.to_owned(),
        description => format!("{label}. {description}"),
    };
    div()
        .id(id)
        .role(Role::Image)
        .aria_label(label)
        .hint(title)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(look.control_px(18.))
        .child(icon(pace.state.arrow(), 16.).color(pace.tone().color(&look)))
}

/// A bar's role, name and value for assistive technology, on the box it lies in.
pub fn as_meter(
    around: Div,
    id: impl Into<ElementId>,
    name: String,
    used: Option<f64>,
    value: String,
) -> Stateful<Div> {
    around
        .id(id)
        .role(Role::ProgressIndicator)
        .aria_label(name)
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .when_some(used, |this, used| {
            this.aria_numeric_value(used.clamp(0., 100.))
        })
        .aria_value(value)
}

/// `.usage-bar-heading`: a name before what was used of it and its arrow. In a list (`cut`) it
/// stays one line, whose name gives way first; under the composer it goes on into the next.
pub fn bar_heading(
    name: impl IntoElement,
    value: impl IntoElement,
    mark: Option<AnyElement>,
    cut: bool,
) -> Div {
    let value = div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(4.))
        .ml_auto()
        .map(|this| match cut {
            true => this.flex_none(),
            false => this.flex_wrap(),
        })
        .child(value)
        .children(mark);
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .min_h(px(16.))
        .map(|this| match cut {
            true => this.min_w(px(0.)).whitespace_nowrap(),
            false => this.flex_wrap(),
        })
        .child(name)
        .child(value)
}
