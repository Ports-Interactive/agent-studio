//! ReservationSettings.svelte: how long a measurement waits for a moment when no other chat runs heavy
//! work before it holds their new work (the core's reservations.rs, `Settings`).
use super::parts::{alert, field, first, then};
use crate::{
    look::HasLook,
    model::HasModel,
    ui::{Choice, card, picker},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, px,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::rc::Rc;

/// The minutes offered.
const MINUTES: [f64; 8] = [0., 1., 2., 3., 5., 10., 15., 30.];
const LABEL: &str = "Hold other chats after";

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
fn choices(now: f64) -> Vec<Choice> {
    let mut minutes = MINUTES.to_vec();
    if !minutes.contains(&now) {
        minutes.push(now);
        minutes.sort_by(f64::total_cmp);
    }
    let choice = |minutes: f64| Choice::new(minutes.to_string(), name(minutes));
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

    fn choose(&mut self, minutes: &str, cx: &mut Context<Self>) {
        let Ok(lull_minutes) = minutes.parse() else {
            return;
        };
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
        let wide = cx.look().text_px(320.);
        let minutes = self.settings.map(|settings| {
            let now = settings.lull_minutes;
            let choose = cx.processor(|card: &mut Self, id: SharedString, _, cx| {
                card.choose(&id, cx);
            });
            let minutes = picker("lull", LABEL, Rc::new(choices(now)), now.to_string())
                .field()
                .disabled(self.busy)
                .on_change(move |id, window, cx| choose(id.clone(), window, cx));
            field(LABEL, Some(wide), minutes, cx).mt(px(14.))
        });
        card("gauge", "Reservations")
            .children(minutes)
            .children(self.error.clone().map(|error| alert(error, cx)))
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
