//! How much of this computer chats may take: how many builds and tests run at once and how much memory stays
//! free for its user, and how long a measurement waits for a moment when no other chat runs heavy work before
//! it holds their new work (the core's reservations.rs, `Settings`).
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
/// How many builds and tests at once, 0 for any number.
const AT_ONCE: [u32; 13] = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 16, 24, 0];
/// The gigabytes offered to keep free.
const GIGABYTES: [f64; 10] = [0., 1., 2., 3., 4., 6., 8., 12., 16., 24.];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    lull_minutes: f64,
    /// None for what suits this computer.
    #[serde(default)]
    heavy: Option<u32>,
    #[serde(default)]
    free_gb: Option<f64>,
    #[serde(default, skip_serializing)]
    suits: Suits,
}
/// What suits this computer, where nothing was chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Suits {
    #[serde(default)]
    heavy: Option<u32>,
    /// None where this computer does not tell its memory.
    #[serde(default)]
    free_gb: Option<f64>,
}

const HEAVY: &str = "Builds and tests at once";
const FREE: &str = "Memory kept free for you";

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

fn at_once(count: u32) -> String {
    match count {
        0 => "Any number".into(),
        count => count.to_string(),
    }
}

fn gigabytes(size: f64) -> String {
    match size {
        0. => "Nothing".into(),
        size => format!("{size} GB"),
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

/// What suits this computer first, by its value, then `offered` with `now` among them.
fn or_what_suits<T: Copy + PartialEq>(
    suits: T,
    now: Option<T>,
    offered: &[T],
    name: fn(T) -> String,
) -> Vec<Choice<Option<T>>> {
    let own = now.filter(|now| !offered.contains(now));
    let offered = own.iter().chain(offered);
    let offered = offered.map(|one| Choice::new(Some(*one), name(*one)));
    let first = Choice::new(None, format!("Automatic: {}", name(suits)));
    std::iter::once(first).chain(offered).collect()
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

    fn choose(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let Some(mut settings) = self.settings else {
            return;
        };
        change(&mut settings);
        self.busy = true;
        self.error = None;
        let settings = json!({ "settings": settings });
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
            let choose = cx.processor(|card: &mut Self, minutes, _, cx| {
                card.choose(|settings| settings.lull_minutes = minutes, cx);
            });
            let now = settings.lull_minutes;
            let picks = pick(LABEL, now, choices(now), choose).off(self.busy);
            opt(LABEL, None, vec![picks.draw().key("lull").into()])
        });
        let heavy = self.settings.and_then(|settings| {
            let choices = or_what_suits(settings.suits.heavy?, settings.heavy, &AT_ONCE, at_once);
            let choose = cx.processor(|card: &mut Self, heavy, _, cx| {
                card.choose(|settings| settings.heavy = heavy, cx);
            });
            let picks = pick(HEAVY, settings.heavy, choices, choose).off(self.busy);
            let note = "All chats together. The rest waits in line";
            Some(opt(
                HEAVY,
                Some(note.into()),
                vec![picks.draw().key("heavy").into()],
            ))
        });
        let free = self.settings.and_then(|settings| {
            let choices = or_what_suits(
                settings.suits.free_gb?,
                settings.free_gb,
                &GIGABYTES,
                gigabytes,
            );
            let choose = cx.processor(|card: &mut Self, free_gb, _, cx| {
                card.choose(|settings| settings.free_gb = free_gb, cx);
            });
            let picks = pick(FREE, settings.free_gb, choices, choose).off(self.busy);
            let note = "While less is free, new builds and tests wait";
            Some(opt(
                FREE,
                Some(note.into()),
                vec![picks.draw().key("free").into()],
            ))
        });
        section("reservations")
            .children(heavy)
            .children(free)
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

    #[test]
    fn what_suits_the_computer_stands_first_with_its_value() {
        let names = |now| {
            let choices = or_what_suits(8, now, &AT_ONCE, at_once).into_iter();
            choices
                .map(|choice| choice.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(None)[..2], ["Automatic: 8", "1"]);
        assert_eq!(names(Some(0)).last().unwrap(), "Any number");
        // One set some other way.
        assert_eq!(names(Some(9))[1], "9");
        assert_eq!(gigabytes(7.5), "7.5 GB");
    }
}
