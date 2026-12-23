//! Layout of Settings → Appearance: how wide chats and how round corners are, how large the window
//! shows everything, and what the sidebar shows.
use super::{Appearance, group, reset, row};
use crate::{
    look::{
        self, HasLook,
        appearance::{Appearance as Kept, ZOOM_STEPS},
    },
    ui::{Segment, checkbox, segmented, stepper},
};
use gpui_kit::{App, Context, IntoElement, ParentElement, SharedString, Styled, Window, div};

const CHAT_WIDTHS: [(f64, &str); 4] = [
    (680., "Narrow"),
    (820., "Default"),
    (1080., "Wide"),
    (0., "Full"),
];
const CORNERS: [(f64, &str); 4] = [
    (0., "Square"),
    (0.5, "Subtle"),
    (1., "Default"),
    (1.5, "Round"),
];
const METERS: [(&str, &str); 4] = [
    ("bars", "Full"),
    ("compact", "Compact"),
    ("button", "Button"),
    ("off", "Off"),
];
const SUBCHATS: [(&str, &str); 3] = [("all", "All"), ("workflows", "Chats"), ("off", "Off")];

fn differs(now: &Kept, usual: &Kept) -> bool {
    now.chat_width != usual.chat_width
        || now.corners != usual.corners
        || now.zoom != usual.zoom
        || now.sidebar_motion != usual.sidebar_motion
        || now.resource_meters != usual.resource_meters
        || now.subchats != usual.subchats
}

fn give_back(now: &mut Kept, usual: Kept) {
    now.chat_width = usual.chat_width;
    now.corners = usual.corners;
    now.zoom = usual.zoom;
    now.sidebar_motion = usual.sidebar_motion;
    now.resource_meters = usual.resource_meters;
    now.subchats = usual.subchats;
}

/// The step up or down from `from` percent, as a browser zooms.
fn zoomed(from: f64, up: bool) -> f64 {
    let mut steps = ZOOM_STEPS.into_iter().map(|step| step * 100.);
    let next = if up {
        steps.find(|step| *step > from + 0.5)
    } else {
        steps.rfind(|step| *step < from - 0.5)
    };
    next.unwrap_or(from)
}

/// Choices side by side, each a value and its name.
fn choices(
    id: &'static str,
    label: &'static str,
    options: impl IntoIterator<Item = (String, &'static str)>,
    value: String,
    change: impl Fn(&mut Kept, &str) + 'static,
) -> impl IntoElement {
    let options = options.into_iter();
    let options = options.map(|(id, name)| Segment::new(id, name)).collect();
    segmented(id, label, options, value).on_change(
        move |id: &SharedString, _: &mut Window, cx: &mut App| {
            look::change(cx, false, |settings| change(settings, id));
        },
    )
}

/// As `choices`, of numbers.
fn numbers(
    id: &'static str,
    label: &'static str,
    options: [(f64, &'static str); 4],
    value: f64,
    change: impl Fn(&mut Kept, f64) + 'static,
) -> impl IntoElement {
    let options = options.map(|(value, name)| (value.to_string(), name));
    choices(
        id,
        label,
        options,
        value.to_string(),
        move |settings, id| {
            if let Ok(value) = id.parse() {
                change(settings, value);
            }
        },
    )
}

impl Appearance {
    pub(super) fn layout(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let settings = look::settings(cx).clone();
        let changed = differs(&settings, &Kept::default());
        let width = numbers(
            "chat-width",
            "Chat width",
            CHAT_WIDTHS,
            settings.chat_width,
            |settings, width| settings.chat_width = width,
        );
        let corners = numbers(
            "corners",
            "Corners",
            CORNERS,
            settings.corners,
            |settings, corners| settings.corners = corners,
        );
        let ends = [ZOOM_STEPS[0], ZOOM_STEPS[ZOOM_STEPS.len() - 1]].map(|step| step * 100.);
        let zoom = stepper("zoom", "Zoom", (settings.zoom * 100.).round(), ends)
            .unit("%")
            .step(zoomed)
            .on_change(|zoom, _, cx| {
                look::change(cx, false, |settings| settings.zoom = zoom / 100.);
            });
        let named = |(id, name): (&str, &'static str)| (id.to_owned(), name);
        let meters = choices(
            "resources",
            "Resources",
            METERS.map(named),
            settings.resource_meters.clone(),
            |settings, style| settings.resource_meters = style.to_owned(),
        );
        let subchats = choices(
            "subchats",
            "Sub-chats",
            SUBCHATS.map(named),
            settings.subchats.clone(),
            |settings, shown| settings.subchats = shown.to_owned(),
        );
        let motion = checkbox(
            "sidebar-motion",
            "Sidebar animations",
            settings.sidebar_motion,
        )
        .text(look.text_sm)
        .on_change(|moves, _, cx| {
            look::change(cx, false, |settings| settings.sidebar_motion = moves);
        });
        let reset = reset("reset-layout", "Reset layout", changed, give_back);
        group("appearance-layout", "Layout", reset, cx)
            .child(row("Chat width", width, cx))
            .child(row("Corners", corners, cx))
            .child(row("Zoom", zoom, cx))
            .child(row("Resources", meters, cx))
            .child(row("Sub-chats", subchats, cx))
            .child(div().flex().child(motion))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_through_a_browsers_steps_from_anywhere() {
        assert_eq!(zoomed(100., true).round(), 110.);
        assert_eq!(zoomed(95., true).round(), 100.);
        assert_eq!(zoomed(95., false).round(), 90.);
        assert_eq!(zoomed(300., true), 300.);
        assert_eq!(zoomed(50., false), 50.);
    }

    #[test]
    fn what_differs_is_what_reset_gives_back() {
        let usual = Kept::default();
        let mut now = Kept {
            chat_width: 0.,
            subchats: "off".into(),
            line_spacing: 2.,
            ..Kept::default()
        };
        assert!(differs(&now, &usual));
        give_back(&mut now, usual.clone());
        assert!(!differs(&now, &usual));
        assert_eq!(now.line_spacing, 2., "that is Text's");
    }
}
