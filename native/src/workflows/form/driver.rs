//! DriverPicker.svelte: the computer a workflow runs on, and those that may go on with it while that one
//! is offline (docs/WORKFLOWS.md).
use super::{named, pick};
use crate::{
    look::HasLook,
    motion::fading,
    ui::{
        Choice, Held, Hinted, TextStyles, Touchable, checkbox, icon, popover, ringed, spoken, touch,
    },
    workflows::pickers::{Driver, continuing, drivers},
};
use agent_studio_core::workflows::model::DriverChoice;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use std::rc::Rc;

type Chosen = Rc<dyn Fn(DriverChoice, &mut Window, &mut App)>;

/// Whether the fields a button opens show, and whether the list of computers in them does.
#[derive(Default)]
struct Opened {
    open: bool,
    picking: bool,
}

impl Opened {
    fn set(of: &Entity<Self>, open: bool, cx: &mut App) {
        of.update(cx, |opened, cx| {
            *opened = Self {
                open,
                picking: false,
            };
            cx.notify();
        });
    }
}

#[derive(IntoElement)]
pub struct DriverPicker {
    id: SharedString,
    value: DriverChoice,
    compact: bool,
    in_dialog: bool,
    chosen: Chosen,
}

/// The computer of `value` and those that go on with it, as fields.
pub fn driver_picker(
    id: impl Into<SharedString>,
    value: DriverChoice,
    chosen: impl Fn(DriverChoice, &mut Window, &mut App) + 'static,
) -> DriverPicker {
    DriverPicker {
        id: id.into(),
        value,
        compact: false,
        in_dialog: false,
        chosen: Rc::new(chosen),
    }
}

/// The name of a computer that runs workflows.
fn name_of(id: &str, drivers: &[Driver]) -> SharedString {
    let known = drivers.iter().find(|driver| driver.id == id);
    known.map_or_else(|| "Another computer".into(), |driver| driver.name.clone())
}

/// Where a workflow runs, in a few words.
fn summary(value: &DriverChoice, drivers: &[Driver]) -> String {
    let own = name_of(&value.preferred, drivers);
    let others = drivers
        .iter()
        .filter(|driver| driver.id != value.preferred)
        .count();
    let next = continuing(value, drivers);
    let then = match next.len() {
        _ if others == 0 => String::new(),
        0 => " only".into(),
        count if count == others => ", then any".into(),
        _ => {
            let names: Vec<SharedString> = next.iter().map(|id| name_of(id, drivers)).collect();
            format!(", then {}", names.join(", "))
        }
    };
    format!("{own}{then}")
}

/// `value` on the computer `preferred`, which no longer goes on with it by itself. The one it ran on
/// may, where every other did.
fn moved(value: &DriverChoice, preferred: &str, drivers: &[Driver]) -> DriverChoice {
    let next = continuing(value, drivers);
    let others = drivers
        .iter()
        .filter(|driver| driver.id != value.preferred)
        .count();
    let every = next.len() == others;
    let mut list: Vec<String> = next
        .iter()
        .filter(|id| *id != preferred)
        .map(ToString::to_string)
        .collect();
    if every && !value.preferred.is_empty() && value.preferred != preferred {
        list.push(value.preferred.clone());
    }
    DriverChoice {
        preferred: preferred.into(),
        elsewhere: true,
        continue_on: Some(list),
    }
}

/// `value` with the computer `id` among those that go on with it, or no more.
fn joined(value: &DriverChoice, id: &str, on: bool, drivers: &[Driver]) -> DriverChoice {
    let next = continuing(value, drivers).into_iter();
    let mut list: Vec<String> = next
        .filter(|known| *known != id)
        .map(|known| known.to_string())
        .collect();
    if on {
        list.push(id.into());
    }
    DriverChoice {
        preferred: value.preferred.clone(),
        elsewhere: true,
        continue_on: Some(list),
    }
}

impl DriverPicker {
    /// A button that says where it runs and opens the same fields.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// Among the fields of a dialog, whose words are the brighter ones.
    pub fn in_dialog(mut self) -> Self {
        self.in_dialog = true;
        self
    }

    /// `picking` hears whether its list is open.
    fn fields(
        &self,
        drivers: &Rc<Vec<Driver>>,
        picking: Option<Entity<Opened>>,
        cx: &App,
    ) -> AnyElement {
        let look = cx.look();
        let options = drivers.iter().map(|driver| {
            let choice = Choice::new(driver.id.clone(), driver.name.clone());
            match (driver.offline, driver.server) {
                (true, _) => choice.detail("Offline"),
                (false, true) => choice.detail("Server"),
                (false, false) => choice,
            }
        });
        let (value, chosen, known) = (self.value.clone(), self.chosen.clone(), drivers.clone());
        let runs_on = pick(
            SharedString::from(format!("{}/runs-on", self.id)),
            "Runs on",
            options.collect(),
            self.value.preferred.clone(),
            move |id, window, cx| chosen(moved(&value, id, &known), window, cx),
        )
        .on_toggle(move |open, _, cx| {
            if let Some(picking) = &picking {
                picking.update(cx, |opened, _| opened.picking = open);
            }
        });
        let others = drivers
            .iter()
            .filter(|driver| driver.id != self.value.preferred);
        let others: Vec<&Driver> = others.collect();
        let next = continuing(&self.value, drivers);
        let boxes = others.iter().map(|driver| {
            let (value, chosen, known) = (self.value.clone(), self.chosen.clone(), drivers.clone());
            let id = driver.id.clone();
            let set = move |on: bool, window: &mut Window, cx: &mut App| {
                chosen(joined(&value, &id, on, &known), window, cx);
            };
            let row = checkbox(
                SharedString::from(format!("{}/{}", self.id, driver.id)),
                driver.name.clone(),
                next.contains(&driver.id),
            )
            .text(look.text_sm)
            .apart(px(6.))
            .colored(match self.in_dialog {
                true => look.text,
                false => look.text_secondary,
            });
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .min_w(px(0.))
                .child(row.on_change(set))
                .when(driver.server, |row| {
                    row.child(icon("server", 13.).color(look.text_secondary))
                })
                .when(driver.offline, |row| {
                    let id = SharedString::from(format!("{}/{}/offline", self.id, driver.id));
                    row.child(
                        spoken(id, "Offline")
                            .sized(look.text_xs, &look)
                            .text_color(look.text_muted)
                            .child("Offline"),
                    )
                })
        });
        let boxes = (!others.is_empty()).then(|| {
            div()
                .id(SharedString::from(format!("{}/continue", self.id)))
                .role(Role::Group)
                .aria_label("Continue on while it is offline")
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(4.))
                .min_w(px(0.))
                .child(
                    div()
                        .sized(look.text_xs, &look)
                        .text_color(look.text_muted)
                        .child("Continue on while it is offline"),
                )
                .children(boxes)
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(10.))
            .min_w(px(0.))
            .child(named("Runs on", runs_on, cx))
            .children(boxes)
            .into_any_element()
    }

    /// The button, and what it opens over it.
    fn button(self, drivers: Rc<Vec<Driver>>, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let id = ElementId::from(self.id.clone());
        let open = window.use_keyed_state((id.clone(), "open"), cx, |_, _| Opened::default());
        let held = Held::new(id.clone(), None, true, window, cx);
        let is_open = open.read(cx).open;
        let (background, color) = match held.hovered() {
            true => (look.hover, look.text),
            false => (look.hover.opacity(0.), look.text_secondary),
        };
        let background = fading(&id, "background", background, window, cx);
        let color = fading(&id, "color", color, window, cx);
        let words = summary(&self.value, &drivers);
        let toggles = open.clone();
        let trigger = div()
            .id(id.clone())
            .touches(&held.touch)
            .track_focus(&held.focus)
            .role(Role::Button)
            .aria_label(format!("Runs on {words}"))
            .aria_expanded(is_open)
            .hint("Where it runs")
            .flex()
            .items_center()
            .gap(px(6.))
            .max_w(look.text_px(260.))
            .h(look.control_sm)
            .px(px(8.))
            .rounded(look.radius_md)
            .bg(background)
            .text_color(color)
            .sized(look.text_sm, &look)
            .cursor_pointer()
            .on_click(move |_, _, cx| Opened::set(&toggles, !is_open, cx))
            .child(icon("server", 15.).color(color))
            .child(div().one_line().child(words));
        let trigger = ringed(trigger, &held, look.radius_md);
        let (closes, away, holds) = (open.clone(), open.clone(), open);
        let focus = held.focus.clone();
        let panel = is_open.then(|| {
            let label = SharedString::from(format!("{}/panel", self.id));
            let wide = look.page_px(320.);
            popover((id.clone(), "popover"), wide, move |room, window, cx| {
                let look = cx.look();
                let touched = touch(&label.clone().into(), window, cx);
                let trigger = room.trigger;
                div()
                    .id(label)
                    .touches(&touched)
                    .occlude()
                    .role(Role::Group)
                    .aria_label("Where it runs")
                    .on_mouse_down_out(move |event, _, cx| {
                        // A press on the button closes it by itself, and one on the list it opened is
                        // in it.
                        if !trigger.contains(&event.position) && !away.read(cx).picking {
                            Opened::set(&away, false, cx);
                        }
                    })
                    .w(wide)
                    .p(px(12.))
                    .border_1()
                    .border_color(look.border)
                    .rounded(look.radius_lg)
                    .bg(look.surface_overlay)
                    .shadow(look.shadow_lg.clone())
                    .text_color(look.text)
                    .child(self.fields(&drivers, Some(holds), cx))
                    .into_any_element()
            })
            .prefers_above()
        });
        div()
            .relative()
            .min_w(px(0.))
            .on_key_down(move |event, window, cx| {
                if is_open && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    focus.focus(window, cx);
                    Opened::set(&closes, false, cx);
                }
            })
            .child(trigger)
            .children(panel)
            .into_any_element()
    }
}

impl RenderOnce for DriverPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let known = Rc::new(drivers(cx));
        match self.compact {
            true => self.button(known, window, cx),
            false => self.fields(&known, None, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn driver(id: &'static str) -> Driver {
        Driver {
            id: id.into(),
            name: id.to_uppercase().into(),
            server: false,
            offline: false,
        }
    }

    fn choice(preferred: &str, elsewhere: bool, named: Option<&[&str]>) -> DriverChoice {
        DriverChoice {
            preferred: preferred.into(),
            elsewhere,
            continue_on: named.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect()),
        }
    }

    #[test]
    fn where_a_workflow_runs_is_said_in_a_few_words() {
        let drivers = [driver("pc"), driver("laptop"), driver("vps")];
        assert_eq!(summary(&choice("pc", true, None), &drivers), "PC, then any");
        assert_eq!(summary(&choice("pc", false, None), &drivers), "PC only");
        assert_eq!(
            summary(&choice("pc", true, Some(&["vps"])), &drivers),
            "PC, then VPS"
        );
        assert_eq!(summary(&choice("pc", true, None), &drivers[..1]), "PC");
        assert_eq!(
            summary(&choice("gone", false, None), &drivers),
            "Another computer only"
        );
    }

    #[test]
    fn the_computer_it_ran_on_goes_on_with_it_where_every_other_did() {
        let drivers = [driver("pc"), driver("laptop"), driver("vps")];
        let next = moved(&choice("pc", true, None), "vps", &drivers);
        assert_eq!(next, choice("vps", true, Some(&["laptop", "pc"])));
        // Named computers stay the ones named.
        let next = moved(&choice("pc", true, Some(&["vps"])), "vps", &drivers);
        assert_eq!(next, choice("vps", true, Some(&[])));
        let next = joined(&choice("pc", false, None), "laptop", true, &drivers);
        assert_eq!(next, choice("pc", true, Some(&["laptop"])));
        let next = joined(&choice("pc", true, None), "laptop", false, &drivers);
        assert_eq!(next, choice("pc", true, Some(&["vps"])));
    }
}
