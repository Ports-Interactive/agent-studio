//! The small controls: buttons with an icon, bars, tabs, switches and what stands beside them.
use super::{Child, El, Press, el, icon, minus};
use gpui_kit::{App, Hsla, Rgba, SharedString, Window};
use std::rc::Rc;

/// A color as the sheets write one.
pub fn css(color: Hsla) -> String {
    let Rgba { r, g, b, a } = color.into();
    let [r, g, b] = [r, g, b].map(|value| (value * 255.).round());
    format!("rgb({r} {g} {b} / {a})")
}

/// A round mark in an account's color.
pub fn dot(color: Hsla, size: Option<f32>) -> El {
    let own = el("i.dot").style(format!("background:{}", css(color)));
    match size {
        Some(size) => own.style(format!("width:{size}px;height:{size}px")),
        None => own,
    }
}

/// A button that is an icon alone, whose name shows as the pointer rests on it.
pub fn ib(name: &str, title: impl Into<SharedString>) -> El {
    ib_of(name, 16., title)
}

/// The same with an icon of another size than the usual one.
pub fn ib_of(name: &str, size: f32, title: impl Into<SharedString>) -> El {
    let title = title.into();
    el("button.ib")
        .title(title.clone())
        .says(title)
        .child(icon(name, size))
}

/// A quiet button with words.
pub fn soft(name: impl Into<SharedString>) -> El {
    el("button.soft").child(name.into())
}

/// How far along something is against how far it should be by now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tone {
    Good,
    Even,
    Warn,
    Bad,
    Plain,
}

impl Tone {
    pub fn word(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Even => "even",
            Self::Warn => "warn",
            Self::Bad => "bad",
            Self::Plain => "plain",
        }
    }
}

/// How a limit stands of which `used` percent are used where `even` would be even.
pub fn tone(used: f64, even: Option<f64>) -> Tone {
    let even = even.unwrap_or(100.);
    match used {
        used if used >= 100. => Tone::Bad,
        used if used > even + 6. => Tone::Warn,
        used if used > even - 12. => Tone::Even,
        _ => Tone::Good,
    }
}

/// A bar `used` percent full, with a mark where `even` would be.
pub fn meter(used: f64, even: Option<f64>, tone: Tone) -> El {
    el("span.meter")
        .attr("data-tone", tone.word())
        .child(el("i").style(format!("width:{}%", used.clamp(0., 100.))))
        .children(even.map(|even| el("u").style(format!("left:{even}%"))))
}

/// How many lines were added and removed.
pub fn nums(added: usize, removed: usize) -> El {
    let nums = el("span.nums").child(el("b.add").child(format!("+{added}")));
    match removed {
        0 => nums,
        _ => nums.child(" ").child(el("b.del").child(minus(removed))),
    }
}

/// Several names of which one is chosen, each with a count or other small words after it.
pub fn tabs<T: Clone + PartialEq + 'static>(
    label: impl Into<SharedString>,
    value: &T,
    list: Vec<(T, SharedString, Option<SharedString>)>,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
) -> El {
    let choose = Rc::new(choose);
    let entries = list.into_iter().map(|(own, name, more)| {
        let (choose, to) = (choose.clone(), own.clone());
        el("button")
            .key(SharedString::from(format!("tab/{name}")))
            .role("tab")
            .selected(own == *value)
            .title(name.clone())
            .child(name)
            .children(more.map(|more| el("small").child(more)))
            .press(move |_, window, cx| choose(to.clone(), window, cx))
    });
    el("div.tabs").role("tablist").says(label).children(entries)
}

/// Something that is on or off, by its name with a few more words under it.
pub fn switch(
    name: impl Into<SharedString>,
    note: Option<SharedString>,
    on: bool,
    usable: bool,
    set: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> El {
    let (name, set) = (name.into(), Rc::new(set));
    let by_box = set.clone();
    let input = el("input")
        .attr("type", "checkbox")
        .role("checkbox")
        .checked(on)
        .disabled(!usable)
        .aria(on)
        .says(name.clone())
        .press(move |_, window, cx| {
            cx.stop_propagation();
            by_box(!on, window, cx);
        });
    let words = el("span")
        .child(name)
        .children(note.map(|note| el("small").child(note)));
    let whole = el("label.switch").class_if(!usable, "is-off");
    whole.child(input).child(words).pointed(usable.then(|| {
        move |_: &Press, window: &mut Window, cx: &mut App| set(!on, window, cx)
    }))
}

/// A choice of a page: its name with a few more words under it, and what chooses it beside that.
pub fn opt(name: impl Into<Child>, note: Option<SharedString>, chooses: Vec<Child>) -> El {
    let words = el("span").child(name);
    el("div.opt")
        .child(words.children(note.map(|note| el("small").child(note))))
        .children(chooses)
}

/// A figure with what it is of under it.
pub fn figure(value: impl Into<Child>, of: impl Into<Child>) -> El {
    el("div").child(el("b").child(value)).child(el("small").child(of))
}

/// What went wrong, in a line of its own.
pub fn danger(says: impl Into<SharedString>) -> El {
    el("p.bad").role("alert").child(says.into())
}

/// Why something could not be done, in a dialog or beside what it was asked with.
pub fn error(says: impl Into<SharedString>) -> El {
    let says = says.into();
    el("p.error").role("alert").says(says.clone()).child(says)
}

/// A row whose whole width does `press`.
pub fn press_row(row: El, press: impl Fn(&Press, &mut Window, &mut App) + 'static) -> El {
    row.press(press)
}
