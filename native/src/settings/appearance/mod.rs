//! AppearanceSettings.svelte: Dark, Light or System, the theme of each with every color of the one
//! shown, the fonts, sizes and layout, beside a sample that shows the look as it changes. What it
//! changes is the look's (look/), which keeps it on this device.
mod colors;
mod fonts;
mod import;
mod installed;
mod layout;
mod sample;
mod sticky;
mod text;
mod themes;

pub use installed::{Installed, installed};
pub use sample::appearance_sample;

use super::{
    own::own,
    parts::{heading, then},
};
use crate::{
    look::{
        self, HasLook, Mode,
        appearance::{Appearance as Kept, Preference},
        themes::{PRESETS, Theme, ThemeLook},
    },
    model::HasModel,
    ui::{
        Button, Kind, Segment, TextStyles, card, container_width_of, measured, segmented,
        sliding_but_for,
    },
};
use colors::Name;
use fonts::Fonts;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Pixels, Render, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Task, Window, div, prelude::*, px,
};
use import::Import;
use std::{collections::HashMap, rc::Rc};
use sticky::sticky;
use themes::theme_picker;

pub(super) struct Appearance {
    fonts: Fonts,
    /// The fonts are read while the page is there.
    warms: Task<()>,
    /// Each theme's place for the keyboard, by its id.
    places: HashMap<String, FocusHandle>,
    /// The theme shown last with its colors worked out, which takes a moment.
    worked_out: Option<(Theme, Rc<ThemeLook>)>,
    name: Name,
    import: Import,
    /// More colors are shown.
    more: bool,
}

impl Appearance {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let fonts = own(cx).installed_fonts(cx);
            then(cx, fonts, |card: &mut Self, fonts, cx| {
                // The ones the app brings can be chosen all the same.
                card.fonts.set_installed(fonts.unwrap_or_default());
                card.warms = card.fonts.warm(cx);
            });
            Self {
                fonts: Fonts::default(),
                warms: Task::ready(()),
                places: HashMap::new(),
                worked_out: None,
                name: Name::new(window, cx),
                import: Import::new(window, cx),
                more: false,
            }
        })
    }

    /// The theme that shows, which Colors edits, with its colors.
    fn theme(&mut self, cx: &App) -> (Theme, Rc<ThemeLook>) {
        let theme = look::settings(cx).theme(look::mode(cx));
        if let Some((known, look)) = &self.worked_out
            && known == theme
        {
            return (known.clone(), look.clone());
        }
        let look = Rc::new(theme.look());
        self.worked_out = Some((theme.clone(), look.clone()));
        (theme.clone(), look)
    }

    fn place(&mut self, theme: &str, cx: &App) -> FocusHandle {
        let place = self.places.entry(theme.to_owned());
        place.or_insert_with(|| cx.focus_handle()).clone()
    }

    /// Sends the keyboard to the theme chosen for an appearance, once what held it is gone.
    fn focus_theme(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = look::settings(cx).theme(mode).id.clone();
        self.place(&chosen, cx).focus(window, cx);
    }

    fn preference(&self, cx: &App) -> impl IntoElement + use<> {
        let options = [Preference::Dark, Preference::Light, Preference::System];
        let segments = options.map(|option| {
            let (name, icon) = match option {
                Preference::Dark => ("Dark", "moon"),
                Preference::Light => ("Light", "sun"),
                Preference::System => ("System", "monitor"),
            };
            Segment::new(option.text(), name).icon(icon)
        });
        segmented(
            "theme",
            "Theme",
            segments.to_vec(),
            look::preference(cx).text(),
        )
        .on_change(|id, _, cx| look::prefer(Preference::read(Some(id.as_ref())), cx))
    }

    /// The themes of each appearance the choice may show.
    fn themes(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let modes = match look::preference(cx) {
            Preference::Dark => vec![Mode::Dark],
            Preference::Light => vec![Mode::Light],
            Preference::System => vec![Mode::Dark, Mode::Light],
        };
        let several = modes.len() > 1;
        let lists = modes.into_iter().map(|mode| {
            let settings = look::settings(cx);
            let of = PRESETS.iter().chain(&settings.own);
            let themes: Vec<Theme> = of.filter(|theme| theme.mode == mode).cloned().collect();
            let chosen = settings.theme(mode).id.clone();
            let themes = themes.into_iter().map(|theme| {
                let place = self.place(&theme.id, cx);
                (theme, place)
            });
            let themes: Vec<_> = themes.collect();
            let (name, label) = match mode {
                Mode::Dark => ("Dark", "Dark theme"),
                Mode::Light => ("Light", "Light theme"),
            };
            let id = SharedString::from(format!("{}-themes", mode.name()));
            let choose = move |id: &SharedString, _: &mut Window, cx: &mut App| {
                let fades = mode == look::mode(cx);
                look::change(cx, fades, |settings| match mode {
                    Mode::Dark => settings.dark = id.to_string(),
                    Mode::Light => settings.light = id.to_string(),
                });
            };
            div()
                .when(several, |this| {
                    this.child(heading(
                        3,
                        name,
                        div()
                            .mb(px(8.))
                            .sized(look.text_sm, &look)
                            .letter_spacing(look.tracking_tight, &look)
                            .weight(500.)
                            .text_color(look.text_secondary)
                            .child(name),
                    ))
                })
                .child(theme_picker(id, label, themes, chosen, choose))
        });
        let lists: Vec<_> = lists.collect();
        div().flex().flex_col().gap(px(18.)).children(lists)
    }
}

/// A part of the controls under its own heading, whose row `beside` goes on.
fn group(
    id: &'static str,
    title: &'static str,
    beside: Vec<gpui_kit::AnyElement>,
    cx: &App,
) -> Stateful<Div> {
    let look = cx.look();
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(title)
        .flex()
        .flex_col()
        .gap(px(10.))
        .min_w(px(0.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .min_h(look.control_md)
                .child(heading(
                    3,
                    title,
                    div()
                        .flex_none()
                        .sized(look.text_base, &look)
                        .letter_spacing(look.tracking_tight, &look)
                        .weight(600.)
                        .child(title),
                ))
                .children(beside),
        )
}

/// What a row sets, before its control.
fn row_name(name: &'static str, cx: &App) -> Div {
    let look = cx.look();
    div()
        .flex_none()
        .sized(look.text_sm, &look)
        .text_color(look.text_secondary)
        .child(name)
}

/// A row of a name and what sets it, apart from one another, one below the other where both do not
/// fit.
fn row(name: &'static str, control: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(px(14.))
        .gap_y(px(6.))
        .min_h(cx.look().control_lg)
        .child(row_name(name, cx))
        .child(control)
}

/// Gives back what a group's controls changed, once they changed anything.
fn reset(
    id: &'static str,
    label: &'static str,
    differs: bool,
    give_back: fn(&mut Kept, Kept),
) -> Vec<gpui_kit::AnyElement> {
    if !differs {
        return Vec::new();
    }
    let button = Button::new(id, "Reset")
        .kind(Kind::Text)
        .says(label)
        .on_click(move |_, _, cx| {
            look::change(cx, false, |settings| give_back(settings, Kept::default()));
        });
    vec![div().ml_auto().child(button).into_any_element()]
}

impl Appearance {
    /// A part of the card, `width` wide, which is moved as it was drawn while the page scrolls: all of
    /// it cannot be, since the sample stays in sight.
    fn part(
        name: &'static str,
        width: Pixels,
        draw: impl Fn(&mut Self, &mut Window, &mut Context<Self>) -> AnyElement + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (card, model) = (cx.entity(), cx.model());
        // The look is this device's, and nothing here a chat's or an account's.
        let but_for = [
            model.workspace.entity_id(),
            model.accounts.entity_id(),
            model.next.entity_id(),
        ];
        let draw = move |window: &mut Window, cx: &mut App| {
            card.update(cx, |card, cx| draw(card, window, cx))
        };
        sliding_but_for(name, name, width, (0, &but_for), draw, window, cx)
    }
}

impl Render for Appearance {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const APART: f32 = 24.;
        let look = cx.look();
        // The sample stands beside the controls while both have room, and above them otherwise.
        let expected = super::card_room(window, cx);
        let (wide, measures) =
            container_width_of(&"appearance-detail".into(), expected, window, cx);
        let beside = wide >= look.text_px(640.);
        let half = match beside {
            true => (wide - px(APART)) / 2.,
            false => wide,
        };
        let choices = |card: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            let preference = div().flex().mb(px(16.));
            div()
                .child(preference.child(card.preference(cx)))
                .child(card.themes(cx))
                .child(card.import(cx))
                .into_any_element()
        };
        let choices = Self::part("appearance/choices", wide, choices, window, cx);
        let controls = |card: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            div()
                .flex()
                .flex_col()
                .gap(px(26.))
                .min_w(px(0.))
                .child(measured("appearance-colors", card.colors(window, cx)))
                .child(measured("appearance-text", card.text(cx)))
                .child(measured("appearance-layout", card.layout(cx)))
                .into_any_element()
        };
        let controls = Self::part("appearance/controls", half, controls, window, cx);
        let sample = |_: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            appearance_sample(cx).into_any_element()
        };
        let sample = Self::part("appearance/sample", half, sample, window, cx);
        let detail = div().relative().flex().pt(px(20.)).child(measures);
        let detail = if beside {
            let sample = sticky(px(16.), sample);
            detail.gap(px(APART)).child(controls).child(sample)
        } else {
            let sample = measured("sample", sample);
            detail.flex_col().gap(px(20.)).child(sample).child(controls)
        };
        // The room above the choices is one with the title's.
        let choices = div().mt(px(14.)).child(choices);
        card("palette", "Appearance").child(choices).child(
            div()
                .mt(px(20.))
                .border_t_1()
                .border_color(look.border)
                .child(detail),
        )
    }
}
