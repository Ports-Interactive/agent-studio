//! A limit as every place that shows one draws it: how much of it was used and when it resets, its
//! pace as an arrow, and its bar, each saying more once the pointer rests on it.
use super::{
    estimate::share_label,
    limits::{Slot, is_stale, percentage, reset_label},
    pace::{Pace, Standing, State, pace, recommendation, recommendation_title},
};
use crate::{
    format::Millis,
    model::accounts::{LimitWindow, UsageSnapshot},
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
}
