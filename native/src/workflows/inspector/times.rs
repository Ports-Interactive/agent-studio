//! When a trigger starts runs by itself (WorkflowInspector.svelte): the schedules of one that goes by
//! the clock, and the days and hours any but one by hand starts them in.
use super::{
    step::Step,
    trigger::{list, now},
};
use crate::{
    look::HasLook,
    ui::{Button, icon},
    workflows::{
        form::{self, clock, days, group, line, named, note, number, pick, row, typed_number},
        going::local_zone,
        words::{hours_label, schedule_label},
    },
};
use agent_studio_core::workflows::model::{Hours, Schedule};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, div, px};
use serde_json::{Map, Value, json};

fn short_id() -> String {
    crate::model::new_id()[..8].to_owned()
}

/// The hours a trigger starts runs in, as they are first chosen: Monday to Friday, 08:00 to 20:00 on
/// this device's clock.
fn first_hours() -> Value {
    json!({ "days": [1, 2, 3, 4, 5], "from": "08:00", "to": "20:00", "timezone": local_zone() })
}

/// Holds a trigger's settings to `patch` of days and hours, or lets it start runs at any time. Its
/// schedules go from `at`, so the slots it held back never start late.
fn hold(config: &mut Map<String, Value>, patch: Option<Value>, at: &str) {
    match patch {
        Some(patch) => {
            let known = config.remove("hours").filter(Value::is_object);
            let mut hours = known.unwrap_or_else(first_hours);
            for (name, value) in patch.as_object().into_iter().flatten() {
                hours[name] = value.clone();
            }
            config.insert("hours".into(), hours);
        }
        None => _ = config.remove("hours"),
    }
    if let Some(Value::Array(schedules)) = config.get_mut("schedules") {
        for schedule in schedules {
            schedule["since"] = at.into();
        }
    }
}

/// A schedule of its own, every day at nine, from `at` on.
pub(super) fn new_schedule(at: &str) -> Value {
    json!({ "id": short_id(), "timezone": local_zone(), "since": at })
}

impl Step {
    fn set_hours(&self, patch: Option<Value>, cx: &mut App) {
        let at = now(cx);
        self.change(|config| hold(config, patch, &at), cx);
    }

    fn change_schedule(&self, at: usize, field: &str, value: Value, cx: &mut App) {
        self.change(
            |config| {
                let schedules = config.get_mut("schedules").and_then(Value::as_array_mut);
                if let Some(schedule) = schedules.and_then(|all| all.get_mut(at)) {
                    schedule[field] = value;
                }
            },
            cx,
        );
    }
}

/// The days and hours it starts runs in, or that it does at any time.
pub(super) fn hours(step: &Step, cx: &App) -> Vec<AnyElement> {
    let look = cx.look();
    let hours = step.config.get("hours");
    let hours: Option<Hours> = hours.and_then(|hours| serde_json::from_value(hours.clone()).ok());
    let holds = step.clone();
    let active = pick(
        step.field_id("active"),
        "Active",
        form::choices([("always", "Always"), ("hours", "Days and hours")]),
        if hours.is_some() { "hours" } else { "always" },
        move |value, _, cx| holds.set_hours((value == "hours").then(|| json!({})), cx),
    );
    let mut fields = vec![named("Active", active, cx).into_any_element()];
    let Some(hours) = hours else {
        return fields;
    };
    let (chosen, holds) = (hours.days.clone(), step.clone());
    let on = days(
        step.field_id("hours/days"),
        "Active days",
        &hours.days,
        move |day, on, _, cx| {
            let mut days = chosen.clone();
            days.retain(|known| *known != day);
            if on {
                days.push(day);
                days.sort_unstable();
            }
            holds.set_hours(Some(json!({ "days": days })), cx);
        },
    );
    let time = |label: &'static str, field: &'static str, value: &str| {
        let holds = step.clone();
        let control = clock(
            step.field_id(&format!("hours/{field}")),
            label,
            value.to_owned(),
        )
        .on_change(move |time, _, cx| holds.set_hours(Some(json!({ field: time })), cx));
        named(label, control, cx).into_any_element()
    };
    fields.push(on.into_any_element());
    fields.push(
        row([
            time("From", "from", &hours.from),
            time("To", "to", &hours.to),
        ])
        .into_any_element(),
    );
    let words = format!("{} · {}", hours_label(&hours), hours.timezone);
    let words = note(step.field_id("hours/words"), words, &look);
    fields.push(words.into_any_element());
    fields
}

/// When it starts runs by itself.
pub(super) fn schedules(step: &Step, cx: &App) -> AnyElement {
    let all = list(step.value("schedules"));
    let rows = all.iter().enumerate().filter_map(|(at, value)| {
        let schedule: Schedule = serde_json::from_value(value.clone()).ok()?;
        Some(schedule_row(step, at, &schedule, cx))
    });
    let rows: Vec<AnyElement> = rows.collect();
    let adds = step.clone();
    let add = form::add(
        step.field_id("schedules/add"),
        "Add schedule",
        move |_, cx| {
            let schedule = new_schedule(&now(cx));
            adds.change_list("schedules", |all| all.push(schedule), cx);
        },
    );
    group("Schedules")
        .children(rows)
        .child(add)
        .into_any_element()
}

fn schedule_row(step: &Step, at: usize, schedule: &Schedule, cx: &App) -> AnyElement {
    let look = cx.look();
    let id = step.field_id(&format!("schedules/{}", schedule.id));
    let every = schedule.every.word();
    let (counts, units, times, removes) = (step.clone(), step.clone(), step.clone(), step.clone());
    let interval = line(
        format!("{id}/interval"),
        "Every",
        number(schedule.interval as f64),
    )
    .counts(1.)
    .on_type(move |typed, _, cx| {
        let interval = typed_number(typed).unwrap_or(1.).floor().max(1.) as u64;
        counts.change_schedule(at, "interval", interval.into(), cx);
    });
    let unit = pick(
        format!("{id}/every"),
        "Unit",
        form::choices([
            ("minutes", "Minutes"),
            ("hours", "Hours"),
            ("days", "Days"),
            ("weeks", "Weeks"),
        ]),
        every,
        move |unit, _, cx| units.change_schedule(at, "every", unit.to_string().into(), cx),
    );
    let time = matches!(every, "days" | "weeks").then(|| {
        clock(format!("{id}/at"), "At", schedule.at.clone()).on_change(move |time, _, cx| {
            times.change_schedule(at, "at", time.to_owned().into(), cx);
        })
    });
    let gone = Button::icon(format!("{id}/remove"), icon("x", 14.), "Remove schedule")
        .on_click(move |_, _, cx| removes.change_list("schedules", |all| _ = all.remove(at), cx));
    let share = |control: AnyElement| div().flex_1().min_w(px(0.)).child(control);
    let line = div()
        .flex()
        .items_end()
        .gap(px(8.))
        .min_w(px(0.))
        .child(share(interval.into_any_element()))
        .child(share(unit.into_any_element()))
        .children(time.map(|time| share(time.into_any_element())))
        .child(div().flex_none().child(gone));
    let (chosen, sets) = (schedule.days.clone(), step.clone());
    let on = (every == "weeks").then(|| {
        days(
            format!("{id}/days"),
            "Days",
            &schedule.days,
            move |day, on, _, cx| {
                let mut days = chosen.clone();
                days.retain(|known| *known != day);
                if on {
                    days.push(day);
                    days.sort_unstable();
                }
                sets.change_schedule(at, "days", json!(days), cx);
            },
        )
    });
    let words = format!("{} · {}", schedule_label(schedule), schedule.timezone);
    let words = note(SharedString::from(format!("{id}/words")), words, &look);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(6.))
        .pb(px(8.))
        .border_b_1()
        .border_color(look.border)
        .child(line)
        .children(on)
        .child(words)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn hours_chosen_first_are_the_working_week() {
        let mut held = config(json!({ "schedules": [{ "id": "a", "since": "before" }] }));
        hold(&mut held, Some(json!({})), "now");
        assert_eq!(held["hours"]["days"], json!([1, 2, 3, 4, 5]));
        assert_eq!(held["hours"]["from"], "08:00");
        // Its schedules go from now, so what it held back never starts late.
        assert_eq!(held["schedules"][0]["since"], "now");
        // Changed, they stay on the clock they were on.
        held["hours"]["timezone"] = "Europe/Lisbon".into();
        hold(&mut held, Some(json!({ "from": "10:30" })), "later");
        assert_eq!(held["hours"]["from"], "10:30");
        assert_eq!(held["hours"]["timezone"], "Europe/Lisbon");
        assert_eq!(held["hours"]["to"], "20:00");
        hold(&mut held, None, "last");
        assert!(!held.contains_key("hours"));
        assert_eq!(held["schedules"][0]["since"], "last");
    }
}
