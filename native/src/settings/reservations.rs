//! How long a measurement waits for a moment when no other chat runs heavy work before it holds their
//! new work (the core's reservations.rs, `Settings`).
use super::parts::{alert, first, section, then};
use crate::{
    kit::{Choice, opt, pick},
    model::HasModel,
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Window};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The minutes offered.
const MINUTES: [f64; 8] = [0., 1., 2., 3., 5., 10., 15., 30.];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    lull_minutes: f64,
}

pub(super) struct Reservations {
    settings: Option<Settings>,
    busy: bool,
    error: Option<SharedString>,
}

fn name(minutes: f64) -> String {
    match minutes {
        0. => "At once".into(),
        1. => "1 minute".into(),
        _ => format!("{minutes} minutes"),
    }
}

/// The choices, with `now` among them where it was set some other way.
fn choices(now: f64) -> Vec<Choice<f64>> {
    let mut minutes = MINUTES.to_vec();
    if !minutes.contains(&now) {
        minutes.push(now);
        minutes.sort_by(f64::total_cmp);
    }
    let choice = |minutes: f64| Choice::new(minutes, name(minutes));
    minutes.into_iter().map(choice).collect()
}

impl Reservations {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = &cx.model().client;
            let read = client.call::<Settings>("pc_settings", json!({}));
            first(cx, read, Self::take);
            Self {
                settings: None,
                busy: false,
                error: None,
            }
        })
    }

    fn take(&mut self, came: Result<Settings, String>, _: &mut Context<Self>) {
        self.busy = false;
        match came {
            Ok(settings) => self.settings = Some(settings),
            Err(error) => self.error = Some(error.into()),
        }
    }

    fn choose(&mut self, lull_minutes: f64, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        let settings = json!({ "settings": Settings { lull_minutes } });
        let client = &cx.model().client;
        let changed = client.call::<Settings>("set_pc_settings", settings);
        then(cx, changed, Self::take);
        cx.notify();
    }
}

impl Render for Reservations {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const LABEL: &str = "Hold other chats for a measurement after";
        let minutes = self.settings.map(|settings| {
            let choose = cx.processor(|card: &mut Self, minutes, _, cx| card.choose(minutes, cx));
            let now = settings.lull_minutes;
            let picks = pick(LABEL, now, choices(now), choose).off(self.busy);
            opt(LABEL, None, vec![picks.draw().key("lull").into()])
        });
        section("reservations")
            .children(minutes)
            .children(self.error.clone().map(alert))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_set_some_other_way_stays_a_choice() {
        let names = |now| {
            let choices = choices(now).into_iter();
            choices
                .map(|choice| choice.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(3.).len(), MINUTES.len());
        assert_eq!(names(3.)[..3], ["At once", "1 minute", "2 minutes"]);
        assert_eq!(names(7.5)[5], "7.5 minutes");
    }
}
