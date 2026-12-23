//! Colors of Settings → Appearance: every color of the theme that shows, how far its text and surfaces
//! stand apart, and what is done with the theme itself. A built-in theme never changes: a change to
//! one is made in a copy of the user's own.
use super::{Appearance, group, row_name};
use crate::{
    look::{
        self, HasLook, Mode,
        appearance::Appearance as Kept,
        colors::Rgb,
        themes::{OTHERS, Theme, ThemeLook, preset},
    },
    model::new_id,
    motion::{EASE, fading, moving},
    settings::parts::{heading, paragraph},
    ui::{
        Button, Kind, TextStyles, Touchable, color_picker, disclosure, editing_cut, glowing, icon,
        icon_baseline, touch, value_slider,
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Div, ElementId, Entity, FocusHandle,
    Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Task, Window,
    base::input::{InputAccessibility, InputEvent, InputState},
    div, px,
};
use std::time::Duration;

/// How long a button says what its press did.
const SAID: Duration = Duration::from_millis(1600);

/// A color's name in a theme, and what it is called.
type Color = (&'static str, &'static str);

const MAIN: [Color; 4] = [
    ("accent", "Accent"),
    ("background", "Background"),
    ("sidebar", "Sidebar"),
    ("text", "Text"),
];
const MORE: [(&str, &[Color]); 4] = [
    (
        "Surfaces",
        &[
            ("surface", "Cards"),
            ("border", "Lines"),
            ("bubble", "Your messages"),
            ("code", "Code"),
        ],
    ),
    ("Text", &[("secondary", "Secondary"), ("muted", "Muted")]),
    (
        "Status",
        &[
            ("success", "Success"),
            ("warning", "Warning"),
            ("danger", "Error"),
            ("info", "Info"),
        ],
    ),
    (
        "Code",
        &[
            ("keyword", "Keywords"),
            ("string", "Strings"),
            ("number", "Numbers"),
            ("title", "Functions"),
            ("type", "Types"),
            ("comment", "Comments"),
        ],
    ),
];

/// Accents to start from (`accents` in src/lib/themes.ts).
const DARK_ACCENTS: [(&str, &str); 10] = [
    ("Lime", "#c4e88c"),
    ("Green", "#7cdd93"),
    ("Teal", "#5fd3cf"),
    ("Blue", "#71b2fb"),
    ("Violet", "#aa94fd"),
    ("Pink", "#f79cd0"),
    ("Red", "#fb8276"),
    ("Orange", "#fca864"),
    ("Yellow", "#eed469"),
    ("Silver", "#ced2db"),
];
const LIGHT_ACCENTS: [(&str, &str); 10] = [
    ("Lime", "#bde37c"),
    ("Green", "#1b9247"),
    ("Teal", "#048c89"),
    ("Blue", "#0075d2"),
    ("Violet", "#7850da"),
    ("Pink", "#cd3f9b"),
    ("Red", "#d73431"),
    ("Orange", "#ce7005"),
    ("Yellow", "#f2c94c"),
    ("Ink", "#33363d"),
];

fn accents(base: Mode) -> Vec<(SharedString, Rgb)> {
    let accents = match base {
        Mode::Dark => DARK_ACCENTS,
        Mode::Light => LIGHT_ACCENTS,
    };
    let accents = accents.into_iter();
    accents
        .filter_map(|(name, color)| Some((name.into(), Rgb::parse(color)?)))
        .collect()
}

/// The color one of the user's own themes began with, where it was changed since: none within for one
/// that had followed the main colors.
fn changed_from(theme: &Theme, mine: bool, name: &str) -> Option<Option<Rgb>> {
    if !mine {
        return None;
    }
    let origin = theme.from.as_deref().and_then(preset);
    let first = origin.and_then(|origin| origin.colors.get(name));
    let changed = theme.colors.get(name) != first;
    (changed && (first.is_some() || OTHERS.contains(&name))).then_some(first)
}

/// Changes one color of the theme that shows, or gives it back to the main ones.
fn paint(name: &'static str, color: Option<Rgb>, cx: &mut App) {
    let mode = look::mode(cx);
    look::change(cx, false, |settings| {
        settings.edit_color(mode, new_id().to_string(), name, color);
    });
}

/// What the card does with the theme that shows.
pub(super) struct Name {
    field: Entity<InputState>,
    /// The theme whose name the field holds, and that name.
    of: (String, String),
    /// The name is chosen whole once the field shows it, for the user to type over.
    chooses: bool,
    copied: Option<Task<()>>,
    /// The theme the user is asked about.
    deleting: Option<String>,
    delete: FocusHandle,
}

impl Name {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Appearance>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(
            &field,
            window,
            |card: &mut Appearance, _, event, window, cx| {
                // A name is typed freely and applies once the field is left.
                if matches!(event, InputEvent::Blur) {
                    card.rename(window, cx);
                }
            },
        )
        .detach();
        Self {
            field,
            of: Default::default(),
            chooses: false,
            copied: None,
            deleting: None,
            delete: cx.focus_handle(),
        }
    }
}

impl Appearance {
    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (theme, _) = self.theme(cx);
        let typed = self.name.field.read(cx).value().trim().to_owned();
        if !typed.is_empty() && typed != theme.name {
            let mode = look::mode(cx);
            look::change(cx, false, |settings| {
                settings.edit_theme(mode, new_id().to_string(), |theme| theme.name = typed);
            });
        }
        let name = self.theme(cx).0.name;
        self.name.of.1.clone_from(&name);
        self.name
            .field
            .update(cx, |field, cx| field.set_value(name, window, cx));
    }

    /// Has the field hold the name of `theme`, once another shows or it was renamed.
    fn follow_name(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) {
        let of = (theme.id.clone(), theme.name.clone());
        if self.name.of == of {
            return;
        }
        self.name.of = of;
        let (name, chooses) = (theme.name.clone(), std::mem::take(&mut self.name.chooses));
        self.name.field.update(cx, |field, cx| {
            field.set_value(name, window, cx);
            if chooses {
                field.focus(window, cx);
                field.select_all(window, cx);
            }
        });
    }

    fn duplicate(&mut self, cx: &mut Context<Self>) {
        let mode = look::mode(cx);
        look::change(cx, false, |settings| {
            settings.copy_theme(mode, new_id().to_string());
        });
        self.name.chooses = true;
        cx.notify();
    }

    fn copy(&mut self, theme: &Theme, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(theme.text()));
        self.name.copied = Some(cx.spawn(async move |card, cx| {
            cx.background_executor().timer(SAID).await;
            let _ = card.update(cx, |card, cx| {
                card.name.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(theme) = self.name.deleting.take() else {
            return;
        };
        look::change(cx, true, |settings| settings.remove_theme(&theme));
        self.focus_theme(look::mode(cx), window, cx);
        cx.notify();
    }

    /// The theme's name: text until it is pointed at or edited, for one of the user's own.
    fn title(
        &self,
        theme: &Theme,
        mine: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let place = |this: Div| {
            this.flex_1()
                .min_w(px(0.))
                .ml(px(4.))
                .text_size(look.text_sm)
                .leading(1.4)
                .text_color(look.text_muted)
        };
        if !mine {
            return place(div())
                .px(px(9.))
                .py(px(5.))
                .one_line()
                .id("theme-title")
                .role(Role::Label)
                .aria_value(theme.name.clone())
                .child(theme.name.clone())
                .into_any_element();
        }
        let id = ElementId::from("theme-name");
        let field = &self.name.field;
        let focus = field.focus_handle(cx);
        let focused = focus.is_focused(window);
        let touched = touch(&id, window, cx);
        let background = if focused || touched.read(cx).hovered {
            look.input_bg
        } else {
            look.input_bg.opacity(0.)
        };
        let background = fading(&id, "background", background, window, cx);
        let share = if focused { 1. } else { 0. };
        let share = moving(&id, "glow", share, look.duration_fast, EASE, window, cx);
        let color = if focused { look.text } else { look.text_muted };
        field.update(cx, |field, _| {
            let named = InputAccessibility::new(Some(Role::TextInput));
            field.set_accessibility(named.with_label(Some("Theme name".into())));
        });
        // Which applies it.
        let leaves = cx.listener(|_, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "enter" {
                window.blur(cx);
                cx.stop_propagation();
            }
        });
        let whole = div()
            .id(id.clone())
            .touches(&touched)
            .relative()
            .px(px(8.))
            .py(px(4.))
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .rounded(look.radius_md)
            .bg(background)
            .cursor_text()
            .capture_key_down(leaves)
            .child(editing_cut(field, look.text_sm, color, window, cx));
        place(div())
            .child(glowing(&id, whole, share, look.radius_md))
            .into_any_element()
    }

    /// What is done with the theme, after its name.
    fn doing(&self, theme: &Theme, mine: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = cx.look();
        let small = |id: &'static str, glyph: &'static str, hover: &'static str, says| {
            Button::icon(id, icon(glyph, 15.), hover)
                .says(says)
                .side(look.control_sm)
        };
        let duplicate = small("duplicate", "copy-plus", "Duplicate", "Duplicate theme")
            .on_click(cx.listener(|card, _, _, cx| card.duplicate(cx)));
        let copied = self.name.copied.is_some();
        let copy = match copied {
            true => small("copy", "check", "Copied", "Copy theme as text").colored(look.success),
            false => small("copy", "copy", "Copy as text", "Copy theme as text"),
        };
        let whole = theme.clone();
        let copy = copy.on_click(cx.listener(move |card, _, _, cx| card.copy(&whole, cx)));
        let mut doing = vec![duplicate.into_any_element(), copy.into_any_element()];
        if copied {
            // Said aloud: the button's own name stays what it does.
            let said = div().id("copied").role(Role::Status).aria_label("Copied");
            doing.push(said.absolute().size_0().into_any_element());
        }
        if mine {
            let asked = theme.id.clone();
            let ask = cx.listener(move |card, _, _, cx| {
                card.name.deleting = Some(asked.clone());
                cx.notify();
            });
            let delete = small("delete", "trash", "Delete", "Delete theme")
                .track_focus(&self.name.delete)
                .on_click(ask);
            doing.push(delete.into_any_element());
        }
        doing
    }

    /// Asks before a theme is deleted.
    fn confirm(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let cancel = cx.listener(|card, _, window, cx| {
            card.name.deleting = None;
            card.name.delete.focus(window, cx);
            cx.notify();
        });
        let cancel = Button::new("keep-theme", "Cancel").on_click(cancel);
        let delete = Button::new("delete-theme", "Delete")
            .kind(Kind::Danger)
            .on_click(cx.listener(|card, _, window, cx| card.delete(window, cx)));
        let question = paragraph(format!("Delete “{}”?", theme.name), cx)
            .my(px(0.))
            .flex_grow(1.)
            .flex_shrink(1.)
            .flex_basis(look.text_px(120.))
            .min_w(px(0.))
            .text_size(look.text_sm)
            .text_color(look.text);
        div()
            .id("confirm")
            .role(Role::Group)
            .aria_label("Confirm theme deletion")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(10.))
            .border_1()
            .border_color(look.danger_border)
            .rounded(look.radius_md)
            .bg(look.danger_soft)
            .child(question)
            .child(cancel)
            .child(delete)
    }

    /// Colors two to a row, which line up with the text above and below them, their hover reaching
    /// past it.
    fn wells(
        colors: &[Color],
        (theme, worked_out): (&Theme, &ThemeLook),
        mine: bool,
        compact: bool,
    ) -> impl IntoElement + use<> {
        let wells = colors.iter().map(|(name, label)| {
            let name = *name;
            let own = theme.colors.get(name);
            let shown = worked_out.shown.get(name).copied().unwrap_or_default();
            let id = SharedString::from(format!("color-{name}"));
            let mut well = color_picker(id, *label, own.unwrap_or(shown))
                .shown(if own.is_some() {
                    shown
                } else {
                    own.unwrap_or(shown)
                })
                .on_change(move |color, _, cx| paint(name, Rgb::parse(color), cx));
            if compact {
                well = well.compact();
            }
            if name == "accent" {
                well = well.suggestions(accents(worked_out.base));
            }
            if let Some(first) = changed_from(theme, mine, name) {
                well = well.on_reset(move |_, cx| paint(name, first, cx));
            }
            well
        });
        div()
            .grid()
            .grid_cols(2)
            .gap_x(px(8.))
            .gap_y(px(2.))
            .mx(px(-8.))
            .children(wells.collect::<Vec<_>>())
    }

    fn contrast(&self, theme: &Theme, cx: &App) -> impl IntoElement + use<> {
        let contrast = theme.contrast;
        let says = match contrast {
            0. => "Default".into(),
            _ => {
                let sign = if contrast > 0. { '+' } else { '−' };
                format!("{sign}{}%", (contrast.abs() * 100.).round())
            }
        };
        let slider = value_slider("contrast", "Contrast", contrast, [-1., 1., 0.1], says)
            .on_change(|contrast, _, cx| {
                let contrast = (contrast * 10.).round() / 10.;
                let mode = look::mode(cx);
                look::change(cx, false, |settings: &mut Kept| {
                    let id = new_id().to_string();
                    settings.edit_theme(mode, id, |theme| theme.contrast = contrast);
                });
            });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(14.))
            .child(row_name("Contrast", cx))
            .child(slider)
    }

    fn more(
        &self,
        theme: Theme,
        worked_out: std::rc::Rc<ThemeLook>,
        mine: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let toggle = cx.processor(|card: &mut Self, open, _, cx| {
            card.more = open;
            cx.notify();
        });
        let look = cx.look();
        disclosure("more-colors", "More colors", self.more)
            .inline(icon_baseline(14., look.text_sm, &look))
            .heading(|heading, cx| {
                let look = cx.look();
                let color = if heading.hovered {
                    look.text
                } else {
                    look.text_muted
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .sized(look.text_sm, &look)
                    .weight(500.)
                    .text_color(color)
                    .child(heading.chevron(14., color))
                    .child("More colors")
            })
            .content(move |_, cx| {
                let look = cx.look();
                let groups = MORE.map(|(name, colors)| {
                    div()
                        .id(name)
                        .role(Role::Group)
                        .aria_label(name)
                        .child(heading(
                            4,
                            name,
                            div()
                                .mt(px(10.))
                                .mr(px(8.))
                                .mb(px(2.))
                                .sized(look.text_xs, &look)
                                .weight(500.)
                                .text_color(look.text_muted)
                                .child(name),
                        ))
                        .child(Self::wells(colors, (&theme, &worked_out), mine, true))
                });
                div().children(groups)
            })
            .on_change(toggle)
    }

    pub(super) fn colors(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (theme, worked_out) = self.theme(cx);
        let mine = look::settings(cx).is_own(&theme.id);
        self.follow_name(&theme, window, cx);
        // Another theme on screen ends the question, however it came to show.
        if self.name.deleting.as_ref() != Some(&theme.id) {
            self.name.deleting = None;
        }
        let asks = (mine && self.name.deleting.is_some()).then(|| self.confirm(&theme, cx));
        let mut heading = vec![self.title(&theme, mine, window, cx)];
        heading.extend(self.doing(&theme, mine, cx));
        group("appearance-colors", "Colors", heading, cx)
            .children(asks)
            .child(Self::wells(&MAIN, (&theme, &worked_out), mine, false))
            .child(self.contrast(&theme, cx))
            .child(self.more(theme, worked_out, mine, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_can_be_reset_once_it_is_another_than_the_theme_began_with() {
        let nord = preset("nord").unwrap();
        let mut theme = Theme {
            from: Some("nord".into()),
            ..nord.clone()
        };
        assert_eq!(changed_from(&theme, true, "accent"), None);
        let red = Rgb::parse("#ff0000").unwrap();
        theme.colors.accent = red;
        assert_eq!(
            changed_from(&theme, true, "accent"),
            Some(Some(nord.colors.accent))
        );
        assert_eq!(changed_from(&theme, false, "accent"), None);
        // One that followed the main colors follows them again.
        let quiet = OTHERS
            .into_iter()
            .find(|name| nord.colors.get(name).is_none());
        let quiet = quiet.expect("Nord leaves some to the main ones");
        theme.colors.others.insert(quiet, red);
        assert_eq!(changed_from(&theme, true, quiet), Some(None));
        // A theme that began as none has no main colors to go back to.
        theme.from = None;
        assert_eq!(changed_from(&theme, true, "accent"), None);
        assert_eq!(changed_from(&theme, true, quiet), Some(None));
    }
}
