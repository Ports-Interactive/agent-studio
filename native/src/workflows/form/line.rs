//! A line of text of a workflow's settings: a name, a number, a secret, or a folder that offers the
//! ones chosen lately, as a page's input does with its list.
use super::follows::{Hears, Takes, follows};
use crate::{
    look::HasLook,
    ui::{Hinted, TextStyles, Touchable, field, part, popover, popover_surface, scroll_box, touch},
};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, Focusable, FontWeight, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, RenderOnce, Role, SharedString, Styled, Window,
    base::input::{InputAccessibility, InputMode, InputState},
    div,
    prelude::*,
    px,
};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct Line {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    placeholder: SharedString,
    hears: Hears,
    code: bool,
    labelled: bool,
    secret: bool,
    wrong: SharedString,
    offers: Rc<Vec<SharedString>>,
    /// The least a number it holds can be.
    counts: Option<f64>,
}

/// A line of text named `label` for assistive technology, which shows `value`.
pub fn line(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
) -> Line {
    Line {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        placeholder: SharedString::default(),
        hears: Hears::default(),
        code: false,
        labelled: false,
        secret: false,
        wrong: SharedString::default(),
        offers: Rc::default(),
        counts: None,
    }
}

impl Line {
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Stands within its label, as a dialog's fields do, and takes the weight of its text.
    pub fn labelled(mut self) -> Self {
        self.labelled = true;
        self
    }

    /// In the font code is in.
    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }

    /// Shows dots for its letters.
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    /// What is wrong with it, or nothing.
    pub fn wrong(mut self, wrong: impl Into<SharedString>) -> Self {
        self.wrong = wrong.into();
        self
    }

    /// What it may hold, offered under it by what is typed.
    pub fn offers(mut self, offers: Vec<SharedString>) -> Self {
        self.offers = Rc::new(offers);
        self
    }

    /// Holds a number of at least `least`, which the arrow keys raise and lower by one.
    pub fn counts(mut self, least: f64) -> Self {
        self.counts = Some(least);
        self
    }

    /// Hears each change as it is typed.
    pub fn on_type(
        mut self,
        typed: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.hears.typed = Some(Rc::new(typed));
        self
    }

    /// Hears that Enter was pressed in it, as a form that is sent does.
    pub fn on_enter(mut self, sent: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.hears.sent = Some(Rc::new(sent));
        self
    }

    /// Hears what it holds once the user is done with it.
    pub fn on_leave(
        mut self,
        left: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.hears.left = Some(Rc::new(left));
        self
    }
}

/// The text of a line drawn by whoever asks for it, which shows `value` and tells what is typed.
pub fn follow_line(
    id: &ElementId,
    label: &'static str,
    value: &SharedString,
    typed: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let hears = Hears {
        typed: Some(Rc::new(typed)),
        ..Hears::default()
    };
    let none = SharedString::default();
    let text = follows::<InputMode>(id, value, &none, hears, InputState::new, window, cx);
    text.update(cx, |text, _| {
        let read = InputAccessibility::new(Some(Role::TextInput));
        text.set_accessibility(read.with_label(Some(label.into())));
    });
    text
}

/// A number as a field shows it.
pub fn number(value: f64) -> SharedString {
    agent_studio_core::workflows::js::number(value).into()
}

/// The number typed, or none.
pub fn typed_number(text: &str) -> Option<f64> {
    let number: f64 = text.trim().replace(',', ".").parse().ok()?;
    number.is_finite().then_some(number)
}

/// The number the arrow key `key` makes of `text`, no less than `least`.
fn stepped(key: &str, text: &str, least: f64) -> Option<f64> {
    let by = match key {
        "up" => 1.0,
        "down" => -1.0,
        _ => return None,
    };
    let next = typed_number(text).map_or(least, |now| now + by);
    Some(next.max(least))
}

/// What of `offers` a field that holds `text` offers: those it is part of, but itself.
fn offered(offers: &[SharedString], text: &str) -> Vec<SharedString> {
    let words = text.trim().to_lowercase();
    let fits = |offer: &&SharedString| {
        let offer = offer.to_lowercase();
        offer.contains(&words) && offer != words
    };
    offers.iter().filter(fits).cloned().collect()
}

/// What a field that offers something keeps: whether what it offers shows, and which of it the
/// keyboard is on.
#[derive(Default)]
struct Offering {
    open: bool,
    at: Option<usize>,
}

impl Offering {
    fn set(of: &Entity<Self>, to: Self, cx: &mut App) {
        of.update(cx, |offering, cx| {
            *offering = to;
            cx.notify();
        });
    }
}

impl RenderOnce for Line {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let secret = self.secret;
        let offering = (!self.offers.is_empty()).then(|| {
            window.use_keyed_state((self.id.clone(), "offers"), cx, |_, _| Offering::default())
        });
        let mut hears = self.hears.clone();
        if let Some(offering) = offering.clone() {
            // Typing opens what it offers again.
            let typed = hears.typed.take();
            hears.typed = Some(Rc::new(move |text, window, cx| {
                let opened = Offering {
                    open: true,
                    at: None,
                };
                Offering::set(&offering, opened, cx);
                if let Some(typed) = &typed {
                    typed(text, window, cx);
                }
            }));
        }
        let text = follows::<InputMode>(
            &self.id,
            &self.value,
            &self.placeholder,
            hears.clone(),
            move |window, cx| InputState::new(window, cx).masked(secret),
            window,
            cx,
        );
        let typed = self.hears.typed.clone();
        let counts = self.counts;
        let offers = offering.and_then(|offering| {
            Offers::of(
                &self.id,
                &offering,
                &self.offers,
                &text,
                typed.clone(),
                window,
                cx,
            )
        });
        let input = field(self.id.clone(), self.label, &text).invalid(!self.wrong.is_empty());
        let input = match self.labelled {
            true => input.labelled(),
            false => input,
        };
        let counted = text.clone();
        div()
            .id((self.id.clone(), "line"))
            .relative()
            .w_full()
            .min_w(px(0.))
            .when(self.code, |this| {
                this.font(look.code.font(FontWeight(400.)))
            })
            .when_some(counts, |this, least| {
                this.capture_key_down(move |event: &KeyDownEvent, window, cx| {
                    let now = counted.read(cx).value();
                    let Some(next) = stepped(&event.keystroke.key, &now, least) else {
                        return;
                    };
                    let next = number(next);
                    cx.stop_propagation();
                    if next != now {
                        counted.update(cx, |text, cx| text.set_value(next.clone(), window, cx));
                        if let Some(typed) = &typed {
                            typed(&next, window, cx);
                        }
                    }
                })
            })
            .when(!self.wrong.is_empty(), |this| this.hint(self.wrong))
            .child(input)
            .when_some(offers, |this, offers| {
                let Offers { list, keys, press } = offers;
                this.capture_key_down(move |event, window, cx| keys(event, window, cx))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| press(cx))
                    .children(list)
            })
    }
}

type Choose = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
type Keys = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

/// What a field offers for what is typed in it: a list under it while it is open, and what opens it,
/// goes through it and takes from it.
struct Offers {
    list: Option<AnyElement>,
    keys: Keys,
    press: Box<dyn Fn(&mut App)>,
}

impl Offers {
    /// None where there is nothing to offer.
    fn of(
        id: &ElementId,
        offering: &Entity<Offering>,
        all: &[SharedString],
        text: &Entity<InputState>,
        typed: Option<Takes>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        let focused = text.focus_handle(cx).is_focused(window);
        let (open, at) = {
            let offering = offering.read(cx);
            (offering.open && focused, offering.at)
        };
        if !focused {
            offering.update(cx, |offering, _| *offering = Offering::default());
        }
        let found = offered(all, &text.read(cx).value());
        if found.is_empty() {
            return None;
        }
        let choose: Choose = {
            let (text, offering) = (text.clone(), offering.clone());
            Rc::new(move |chosen, window, cx| {
                text.update(cx, |text, cx| text.set_value(chosen.clone(), window, cx));
                Offering::set(&offering, Offering::default(), cx);
                if let Some(typed) = &typed {
                    typed(&chosen, window, cx);
                }
            })
        };
        let (moves, offers, takes) = (offering.clone(), found.clone(), choose.clone());
        let count = found.len();
        let keys = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            let to = match (event.keystroke.key.as_str(), at) {
                ("down", at) => at.map_or(0, |at| (at + 1) % count),
                ("up", at) => at.map_or(count - 1, |at| (at + count - 1) % count),
                ("enter", Some(at)) if open && at < count => {
                    takes(offers[at].clone(), window, cx);
                    return cx.stop_propagation();
                }
                ("escape", _) if open => {
                    Offering::set(&moves, Offering::default(), cx);
                    return cx.stop_propagation();
                }
                _ => return,
            };
            let to = Offering {
                open: true,
                at: Some(to),
            };
            Offering::set(&moves, to, cx);
            cx.stop_propagation();
        };
        let pressed = offering.clone();
        let press = move |cx: &mut App| {
            let to = Offering {
                open: !open,
                at: None,
            };
            Offering::set(&pressed, to, cx);
        };
        Some(Self {
            list: open.then(|| Self::list(id, found, at, choose)),
            keys: Box::new(keys),
            press: Box::new(press),
        })
    }

    fn list(
        id: &ElementId,
        found: Vec<SharedString>,
        at: Option<usize>,
        choose: Choose,
    ) -> AnyElement {
        let id = part(id, "list");
        popover(part(&id, "popover"), px(0.), move |room, window, cx| {
            let rows = found.iter().enumerate();
            let rows = rows.map(|(index, offer)| {
                Self::row(&id, offer, at == Some(index), choose.clone(), window, cx)
            });
            let rows: Vec<AnyElement> = rows.collect();
            let list = scroll_box(part(&id, "rows")).max_h(px(280.)).children(rows);
            popover_surface(part(&id, "surface"), room, cx)
                .role(Role::ListBox)
                .aria_label("Suggestions")
                .child(list)
                .into_any_element()
        })
        .into_any_element()
    }

    fn row(
        id: &ElementId,
        offer: &SharedString,
        lit: bool,
        choose: Choose,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let row = part(id, offer.clone());
        let touched = touch(&row, window, cx);
        let lit = lit || touched.read(cx).hovered;
        let chosen = offer.clone();
        div()
            .id(row)
            .touches(&touched)
            .role(Role::ListBoxOption)
            .aria_label(offer.clone())
            .flex_none()
            .px(px(8.))
            .py(px(6.))
            .rounded(look.radius_sm)
            .when(lit, |this| this.bg(look.active))
            .sized(look.text_base, &look)
            .one_line()
            .cursor_pointer()
            // The field keeps the keyboard.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, window, cx| choose(chosen.clone(), window, cx))
            .child(offer.clone())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_keys_count_from_the_least() {
        assert_eq!(stepped("up", "4", 1.0), Some(5.0));
        assert_eq!(stepped("down", "1", 1.0), Some(1.0));
        assert_eq!(stepped("up", "", 1.0), Some(1.0));
        assert_eq!(stepped("up", "a", 0.0), Some(0.0));
        assert_eq!(stepped("left", "4", 1.0), None);
        assert_eq!(typed_number(" 2,5 "), Some(2.5));
        assert_eq!(typed_number("inf"), None);
    }

    #[test]
    fn a_folder_is_offered_by_any_part_of_it() {
        let folders: Vec<SharedString> = ["C:/work/app", "C:/work/site", "D:/games"]
            .map(SharedString::from)
            .to_vec();
        assert_eq!(offered(&folders, "").len(), 3);
        assert_eq!(offered(&folders, "WORK").len(), 2);
        assert_eq!(offered(&folders, "site"), [folders[1].clone()]);
        // The one it holds already is no suggestion.
        assert!(offered(&folders, "d:/games").is_empty());
    }
}
