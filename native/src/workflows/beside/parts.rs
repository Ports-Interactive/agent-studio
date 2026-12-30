//! The few parts the panel beside a graph is made of (steps.js of the design's page): a section, a choice
//! of a few, rows one can add to and take away, a number, a time, the days of a week and a script.
use crate::{
    kit::{Child, El, area, el, field, ib_of, icon, tabs, typed_area},
    look::HasLook,
    text::highlight,
    ui::syntax_color,
    workflows::{
        form::follows::{Hears, follows},
        words::{WEEK, WEEKDAYS},
    },
};
use gpui_kit::{
    App, ElementId, Entity, FocusHandle, Focusable as _, HighlightStyle, InteractiveElement as _,
    KeyDownEvent, MouseButton, SharedString, Window,
    base::input::{InputMode, InputState, TextDecoration, TextareaMode, TextareaState},
};
use std::{cell::RefCell, rc::Rc};

thread_local! {
    /// The first text that was drawn since this was asked for, for a step that begins where one writes.
    static FIRST: RefCell<Option<FocusHandle>> = const { RefCell::new(None) };
}

/// The first text `draw` draws, beside what it answers.
pub fn first_of<R>(draw: impl FnOnce() -> R) -> (R, Option<FocusHandle>) {
    FIRST.take();
    let drawn = draw();
    (drawn, FIRST.take())
}

/// A text is drawn that one writes a step in.
pub fn writes_in(focus: FocusHandle) {
    FIRST.with_borrow_mut(|first| _ = first.get_or_insert(focus));
}

/// A part of the panel under its name.
pub fn sect(name: impl Into<SharedString>) -> El {
    let name = name.into();
    el("section.w-sect")
        .key(name.clone())
        .child(el("h4").role("heading").child(name))
}

/// The same with something at the end of its name's line.
pub fn sect_with(name: &'static str, end: Option<Child>) -> El {
    let heading = el("h4").role("heading").child(name);
    let heading = match end {
        Some(end) => heading.child(el("span.gap")).child(end),
        None => heading,
    };
    el("section.w-sect").key(name).child(heading)
}

/// A part without a name, known by `key`.
pub fn plain(key: impl Into<SharedString>) -> El {
    el("section.w-sect").key(key.into())
}

/// One of a few, side by side.
pub fn seg<T: Clone + PartialEq + 'static>(
    label: &'static str,
    value: &T,
    list: impl IntoIterator<Item = (T, &'static str)>,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
) -> El {
    let list = list.into_iter().map(|(own, name)| (own, name.into(), None));
    tabs(label, value, list.collect(), choose)
        .class("w-seg")
        .key(label)
}

/// A name over what it is of.
pub fn named(name: impl Into<SharedString>, own: impl Into<Child>) -> El {
    el("label.f")
        .child(el("span").child(name.into()))
        .child(own)
}

/// Takes a line of several away.
pub type Drops = Rc<dyn Fn(&mut App)>;

/// What one can add to and take away, a line each. `add` stands below them under `more`.
pub fn rows(
    key: &'static str,
    rows: Vec<(El, Drops)>,
    more: &'static str,
    add: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    let drawn = rows.into_iter().enumerate().map(|(at, (row, drop))| {
        let away = ib_of("x", 13., "Take away").press(move |_, _, cx| drop(cx));
        row.class("w-row").key(("row", at)).child(away)
    });
    let drawn: Vec<El> = drawn.collect();
    el("div.w-rows")
        .key(key)
        .children(drawn)
        .child(adds(more, add))
}

/// What adds one more.
pub fn adds(more: &'static str, add: impl Fn(&mut Window, &mut App) + 'static) -> El {
    el("button.quiet.w-more")
        .key(more)
        .child(icon("plus", 13.))
        .child(more)
        .press(move |_, window, cx| add(window, cx))
}

type Typed = dyn Fn(&SharedString, &mut Window, &mut App);

/// The text of a line called `id`, which hears what is typed in it.
pub fn text_of(
    id: impl Into<ElementId>,
    value: &str,
    place: &'static str,
    hears: Hears,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let make =
        |window: &mut Window, cx: &mut gpui_kit::Context<InputState>| InputState::new(window, cx);
    let (value, place) = (SharedString::from(value.to_owned()), place.into());
    follows::<InputMode>(&id.into(), &value, &place, hears, make, window, cx)
}

/// One line to write in, called `label`.
pub fn line(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: &str,
    place: &'static str,
    typed: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let id = id.into();
    let hears = Hears {
        typed: Some(Rc::new(typed) as Rc<Typed>),
        ..Hears::default()
    };
    field(&text_of(id.clone(), value, place, hears, window, cx), label).key(id)
}

/// The same, heard once one is done with it.
pub fn line_left(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: &str,
    place: &'static str,
    left: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let id = id.into();
    let hears = Hears {
        left: Some(Rc::new(left) as Rc<Typed>),
        ..Hears::default()
    };
    field(&text_of(id.clone(), value, place, hears, window, cx), label).key(id)
}

/// Several lines to write in, `rows` at rest and as many as are written.
#[allow(clippy::too_many_arguments)]
pub fn lines(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: &str,
    place: &'static str,
    rows: usize,
    typed: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let hears = Hears {
        typed: Some(Rc::new(typed) as Rc<Typed>),
        ..Hears::default()
    };
    let id = id.into();
    let state = writes(id.clone(), value, place, hears, window, cx);
    area(&state, label, rows).key(id)
}

fn writes(
    id: impl Into<ElementId>,
    value: &str,
    place: &'static str,
    hears: Hears,
    window: &mut Window,
    cx: &mut App,
) -> Entity<TextareaState> {
    let make = |window: &mut Window, cx: &mut gpui_kit::Context<TextareaState>| {
        TextareaState::new(window, cx)
    };
    let (value, place) = (SharedString::from(value.to_owned()), place.into());
    follows::<TextareaMode>(&id.into(), &value, &place, hears, make, window, cx)
}

/// A number as a field shows it, without a fraction it has not.
pub fn number(value: f64) -> String {
    match value.fract() == 0. && value.abs() < 9e15 {
        true => (value as i64).to_string(),
        false => value.to_string(),
    }
}

/// The number that was typed, or none while it is none yet.
fn typed_number(text: &str) -> Option<f64> {
    let number: f64 = text.trim().replace(',', ".").parse().ok()?;
    number.is_finite().then_some(number)
}

/// A number of at least `low`, stepped by one or typed.
pub fn num(
    id: impl Into<SharedString>,
    label: &'static str,
    value: f64,
    low: f64,
    put: impl Fn(f64, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (id, put) = (id.into(), Rc::new(put));
    let step = |glyph: &str, says: &'static str, to: f64| {
        let put = put.clone();
        let button = el("button").key(says).title(says).disabled(to == value);
        button
            .child(icon(glyph, 12.))
            .press(move |_, _, cx| put(to, cx))
    };
    let (typed, keys) = (put.clone(), put.clone());
    let hears = Hears {
        typed: Some(
            Rc::new(move |text: &SharedString, _: &mut Window, cx: &mut App| {
                if let Some(to) = typed_number(text).filter(|to| *to >= low) {
                    typed(to, cx);
                }
            }) as Rc<Typed>,
        ),
        ..Hears::default()
    };
    let state = text_of(id.clone(), &number(value), "", hears, window, cx);
    let focuses = state.clone();
    let input = el("input")
        .key("number")
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            focuses.focus_handle(cx).focus(window, cx);
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let to = match event.keystroke.key.as_str() {
                "up" => value + 1.,
                "down" => (value - 1.).max(low),
                _ => return,
            };
            cx.stop_propagation();
            keys(to, cx);
        })
        // It is as wide as what is written in it.
        .style(format!("width:{}px", 18 + 8 * number(value).len().max(2)))
        .child(crate::kit::typed(&state, label));
    el("span.w-num")
        .key(id)
        .child(step("minus", "Less", (value - 1.).max(low)))
        .child(input)
        .child(step("plus", "More", value + 1.))
}

/// The time of a day that was typed, as `HH:MM`: also `7`, `730` or `7.30`.
pub fn time_typed(text: &str) -> Option<String> {
    let text = text.trim();
    let (hour, minute) = match text.split_once([':', '.', 'h', ' ']) {
        Some((hour, minute)) => (hour, if minute.is_empty() { "0" } else { minute }),
        None if !text.is_ascii() => return None,
        None if text.len() <= 2 => (text, "0"),
        None if text.len() <= 4 => text.split_at(text.len() - 2),
        None => return None,
    };
    let digits = |part: &str| part.chars().all(|letter| letter.is_ascii_digit());
    if hour.is_empty() || !digits(hour) || !digits(minute) {
        return None;
    }
    let (hour, minute): (u8, u8) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then(|| format!("{hour:02}:{minute:02}"))
}

/// A time of the day, taken once it is written, and stepped with the arrows: by a quarter of an hour,
/// or a minute with Shift.
pub fn clock(
    id: impl Into<SharedString>,
    label: &'static str,
    value: &str,
    put: impl Fn(String, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (put, now) = (Rc::new(put), value.to_owned());
    let (written, shown) = (put.clone(), now.clone());
    let id = id.into();
    let kept: Rc<RefCell<Option<Entity<InputState>>>> = Rc::default();
    let own = kept.clone();
    let left = move |text: &SharedString, window: &mut Window, cx: &mut App| {
        match time_typed(text) {
            Some(time) if time != shown => written(time, cx),
            // What is no time gives way to the one it was.
            _ => {
                if let Some(state) = own.borrow().clone() {
                    let shown = SharedString::from(shown.clone());
                    state.update(cx, |state, cx| state.set_value(shown, window, cx));
                }
            }
        }
    };
    let hears = Hears {
        left: Some(Rc::new(left) as Rc<Typed>),
        ..Hears::default()
    };
    let state = text_of(id, value, "00:00", hears, window, cx);
    *kept.borrow_mut() = Some(state.clone());
    field(&state, label)
        .class("w-time")
        .style("width:74px")
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let by = match event.keystroke.modifiers.shift {
                true => 1,
                false => 15,
            };
            let by = match event.keystroke.key.as_str() {
                "up" => by,
                "down" => -by,
                _ => return,
            };
            cx.stop_propagation();
            put(stepped(&now, by), cx);
        })
}

/// `time` some minutes later, or earlier.
fn stepped(time: &str, by: i32) -> String {
    let own = time.split_once(':').and_then(|(hour, minute)| {
        Some(hour.parse::<i32>().ok()? * 60 + minute.parse::<i32>().ok()?)
    });
    let to = (own.unwrap_or_default() + by).rem_euclid(24 * 60);
    format!("{:02}:{:02}", to / 60, to % 60)
}

/// The days of a week, those of `on` chosen. `put` hears them all as they change, in their order.
pub fn days(label: &'static str, on: &[u8], put: impl Fn(Vec<u8>, &mut App) + 'static) -> El {
    let (own, put) = (Rc::new(on.to_vec()), Rc::new(put));
    let drawn = WEEK.into_iter().map(|day| {
        let name = WEEKDAYS[usize::from(day)];
        let is_on = own.contains(&day);
        let (own, put) = (own.clone(), put.clone());
        el("button")
            .key(name)
            .title(name)
            .says(name)
            .pressed(is_on)
            .child(name[..1].to_owned())
            .press(move |_, _, cx| {
                let mut days: Vec<u8> = own.iter().copied().filter(|own| *own != day).collect();
                if !is_on {
                    days.push(day);
                }
                days.sort_unstable();
                put(days, cx);
            })
    });
    let drawn: Vec<El> = drawn.collect();
    el("div.days")
        .key(label)
        .role("group")
        .says(label)
        .children(drawn)
}

/// Commands with their numbers and colors, as the history shows code.
#[allow(clippy::too_many_arguments)]
pub fn script(
    id: impl Into<ElementId>,
    label: &'static str,
    value: &str,
    place: &'static str,
    shell: &str,
    rows: usize,
    typed: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let hears = Hears {
        typed: Some(Rc::new(typed) as Rc<Typed>),
        ..Hears::default()
    };
    let state = writes(id, value, place, hears, window, cx);
    let look = cx.look();
    let (text, language) = (state.read(cx).value(), highlight::language(shell));
    let mut from = 0;
    let mut colors = Vec::new();
    for run in language
        .map(|own| highlight::runs(own, &text))
        .unwrap_or_default()
    {
        if let Some(color) = syntax_color(run.paint.color, &look) {
            let style = HighlightStyle {
                color: Some(color),
                ..HighlightStyle::default()
            };
            colors.push(TextDecoration::new(from..run.end, style));
        }
        from = run.end;
    }
    state.update(cx, |state, cx| state.set_decorations(colors, cx));
    let own = state.read(cx);
    let highs = (0..text.split('\n').count()).map(|line| {
        own.display_map()
            .visible_wrap_row_count_for_buffer_line(line)
            .max(1)
    });
    let numbers = highs.enumerate().map(|(line, high)| {
        let number = el("i").child((line + 1).to_string());
        el("div").own("--rows", high).child(number)
    });
    let numbers: Vec<El> = numbers.collect();
    writes_in(state.focus_handle(cx));
    let focuses = state.clone();
    el("div.w-script")
        .key(("script", state.entity_id()))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            focuses.focus_handle(cx).focus(window, cx);
        })
        .child(el("div.w-numbers").children(numbers))
        .child(
            el("div.w-lines").child(
                typed_area(&state, label)
                    .rows(rows)
                    .grows(gpui_kit::Pixels::MAX)
                    .tabs(),
            ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_taken_as_one_writes_it() {
        for (typed, time) in [
            ("7", "07:00"),
            ("07:30", "07:30"),
            ("730", "07:30"),
            ("1845", "18:45"),
            ("7.05", "07:05"),
            ("23:", "23:00"),
        ] {
            assert_eq!(time_typed(typed).as_deref(), Some(time), "{typed}");
        }
        for none in ["", "24:00", "7:60", "noon", "12345", "７"] {
            assert_eq!(time_typed(none), None, "{none}");
        }
    }

    #[test]
    fn a_time_steps_over_midnight() {
        assert_eq!(stepped("23:50", 15), "00:05");
        assert_eq!(stepped("00:00", -1), "23:59");
    }

    #[test]
    fn a_number_is_shown_as_short_as_it_is() {
        assert_eq!((number(5.), number(2.5)), ("5".into(), "2.5".into()));
        assert_eq!(typed_number(" 1,5 "), Some(1.5));
        assert_eq!(typed_number("one"), None);
    }
}
