//! The fields of a workflow's settings, laid out as WorkflowInspector.svelte, WorkflowStart.svelte and
//! DriverPicker.svelte lay theirs. What a field shows is what the workflow holds, and what is typed or
//! chosen in it is the workflow's at once, so each is given its value with every frame, as a page
//! gives its own.
mod area;
mod driver;
mod follows;
mod grounds;
mod line;
mod template;
mod time;

pub use area::area;
pub use driver::driver_picker;
pub use line::{Line, follow_line, line, number, typed_number};
pub use template::{Kind, Last, Template, template};
pub use time::clock;

use crate::{
    look::{
        HasLook, Tokens,
        colors::{Rgb, contrast},
    },
    ui::{
        BrowserBox, Choice, Held, Picker, TextStyles, Touchable, browser_gray, checkbox, icon,
        picker, ringed, spoken,
    },
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, Role, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, base,
    canvas, div, px,
};
use smallvec::SmallVec;
use std::rc::Rc;

/// A control under its name (`.field`).
pub fn named(name: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> Div {
    let look = cx.look();
    div()
        .flex()
        .flex_col()
        .flex_none()
        .min_w(px(0.))
        .gap(px(5.))
        .sized(look.text_sm, &look)
        .text_color(look.text_secondary)
        .child(
            div()
                .flex_none()
                .sized(look.text_xs, &look)
                .text_color(look.text_muted)
                .child(name.into()),
        )
        .child(control)
}

/// Controls that share a line (`.field-row`), each as wide as the others.
pub fn row(controls: impl IntoIterator<Item = AnyElement>) -> Div {
    let controls = controls.into_iter();
    div()
        .flex()
        .flex_none()
        .items_end()
        .gap(px(8.))
        .min_w(px(0.))
        .children(controls.map(|control| div().flex_1().min_w(px(0.)).child(control)))
}

/// A few quiet words about what is above (`.inspector-note`).
pub fn note(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    look: &Tokens,
) -> Stateful<Div> {
    let text = text.into();
    spoken(id, text.clone())
        .flex_none()
        .lined(look.text_xs, look.leading_normal, look)
        .text_color(look.text_muted)
        .child(text)
}

/// A choice from a list, as a field.
pub fn pick(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    options: Vec<Choice>,
    value: impl Into<SharedString>,
    chosen: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> Picker {
    picker(id, label, Rc::new(options), value)
        .field()
        .on_change(chosen)
}

/// The options `(id, name)` of a picker.
pub fn choices<'a>(options: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<Choice> {
    let options = options.into_iter();
    options
        .map(|(id, name)| Choice::new(id.to_owned(), name.to_owned()))
        .collect()
}

/// A setting that is on or off.
pub fn toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
    look: &Tokens,
) -> Div {
    let setting = checkbox(id, label, on)
        .text(look.text_sm)
        .apart(px(6.))
        .colored(look.text_secondary);
    div().flex().flex_none().child(setting.on_change(change))
}

/// Settings that belong together, in a frame their name interrupts (`fieldset.list`).
#[derive(IntoElement)]
pub struct Group {
    name: SharedString,
    /// What lies behind it, which shows where the name interrupts the frame.
    behind: Option<Hsla>,
    children: SmallVec<[AnyElement; 4]>,
}

pub fn group(name: impl Into<SharedString>) -> Group {
    Group {
        name: name.into(),
        behind: None,
        children: SmallVec::new(),
    }
}

impl ParentElement for Group {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Group {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let behind = self.behind.unwrap_or(look.surface_1);
        let line = look.line(look.text_xs);
        let scale = window.scale_factor();
        let edge = px(scale.floor().max(1.) / scale);
        let id = SharedString::from(format!("group/{}", self.name));
        div()
            .id(id)
            .role(Role::Group)
            .aria_label(self.name.clone())
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .min_w(px(0.))
            .child(
                // Its frame runs through the middle of the name.
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .top((line - edge) / 2.)
                    .border_1()
                    .border_color(look.border)
                    .rounded(look.radius_lg),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .relative()
                    .pl(edge + px(12.))
                    .child(
                        div()
                            .px(px(4.))
                            .bg(behind)
                            .sized(look.text_xs, &look)
                            .text_color(look.text_muted)
                            .child(self.name),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .min_w(px(0.))
                    .px(edge + px(12.))
                    .pt(px(10.))
                    .pb(edge + px(12.))
                    .children(self.children),
            )
    }
}

/// The days of a week to choose from, 0 for Sunday (`.days`), as small boxes each with its name: the
/// browser's own, which 1.x keeps here.
pub fn days(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    chosen: &[u8],
    change: impl Fn(u8, bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (id, change) = (id.into(), Rc::new(change));
    let days = super::words::WEEKDAYS.iter().enumerate().map(|(at, name)| {
        let (day, change) = (at as u8, change.clone());
        Day {
            id: SharedString::from(format!("{id}/{name}")).into(),
            name,
            on: chosen.contains(&day),
            change: Rc::new(move |on, window, cx| change(day, on, window, cx)),
        }
    });
    div()
        .id(id.clone())
        .role(Role::Group)
        .aria_label(label.into())
        .flex()
        .flex_none()
        .flex_wrap()
        .gap(px(4.))
        .children(days)
}

type Set = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
struct Day {
    id: ElementId,
    name: &'static str,
    on: bool,
    change: Set,
}

impl RenderOnce for Day {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, true, window, cx);
        let (on, hovered) = (self.on, held.hovered());
        let (fill, edge) = match (look.is_dark(), hovered) {
            (true, false) => (0x3b, 0x85),
            (true, true) => (0x3b, 0xab),
            (false, false) => (0xff, 0x76),
            (false, true) => (0xff, 0x4f),
        };
        let accent = if hovered {
            look.accent_hover
        } else {
            look.accent
        };
        // A mark in white, unless it would hardly show on the accent.
        let white = browser_gray(0xff);
        let shows = contrast(Rgb::from(accent), Rgb::from(white)) >= 3.;
        let drawn = match on {
            true => BrowserBox {
                fill: accent,
                edge: None,
                mark: Some(if shows { white } else { browser_gray(0x3b) }),
            },
            false => BrowserBox {
                fill: browser_gray(fill),
                edge: Some(browser_gray(edge)),
                mark: None,
            },
        };
        let drawn = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                drawn.paint(bounds.origin, bounds.size.width, window);
            },
        );
        let change = self.change.clone();
        let square = base::Checkbox::new(held.id.clone())
            .checked(on)
            .track_focus(&held.focus)
            .accessibility_label(self.name)
            .on_change(move |state, _, window, cx| {
                change(state == base::CheckboxState::Checked, window, cx);
            })
            .flex_none()
            .size(px(13.))
            .child(drawn.size_full());
        let change = self.change;
        div()
            .id((held.id.clone(), "day"))
            .touches(&held.touch)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .py(px(2.))
            .border_1()
            .border_color(look.border)
            .rounded_full()
            .sized(look.text_xs, &look)
            .text_color(look.text)
            .cursor_pointer()
            .on_click(move |_, window, cx| change(!on, window, cx))
            .child(ringed(square, &held, px(2.5)))
            .child(self.name)
    }
}

/// A small action below what it adds to (`.text-button`).
pub fn add(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let button = crate::ui::Button::new(id, name)
        .kind(crate::ui::Kind::Text)
        .leading(icon("plus", 14.))
        .on_click(move |_, window, cx| act(window, cx));
    div().flex().flex_none().child(button)
}
