//! The small controls: buttons with an icon, bars, tabs, switches and what stands beside them.
use super::{Child, El, Press, el, icon, minus, sideways_by};
use crate::ui;
use gpui_kit::{
    App, Bounds, Global, Hsla, Pixels, Point, Rgba, ScrollHandle, SharedString, Window, WindowId,
    px,
};
use std::{cell::Cell, collections::HashMap, rc::Rc};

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
    tabs_marked(
        label,
        value,
        list.into_iter().map(Tab::from).collect(),
        choose,
    )
}

/// One of the names of `tabs_marked`.
pub struct Tab<T> {
    pub of: T,
    pub name: SharedString,
    pub more: Option<SharedString>,
    /// A dot after it, by its color, and what that says.
    pub mark: Option<(&'static str, &'static str)>,
}

impl<T> From<(T, SharedString, Option<SharedString>)> for Tab<T> {
    fn from((of, name, more): (T, SharedString, Option<SharedString>)) -> Self {
        Self {
            of,
            name,
            more,
            mark: None,
        }
    }
}

/// A small dot of `color` that says something.
pub fn state_dot((color, says): (&'static str, &'static str)) -> El {
    el("i.state-dot")
        .style(format!("background:var({color})"))
        .title(says)
        .says(says)
}

/// As `tabs`, where something can be the matter with what one of them holds.
pub fn tabs_marked<T: Clone + PartialEq + 'static>(
    label: impl Into<SharedString>,
    value: &T,
    list: Vec<Tab<T>>,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
) -> El {
    row_of(label, value, list, choose, None)
}

/// A row that scrolls sideways: what it is called among the elements, and whose it is where one stands for several, as
/// that of the side panel does for each chat.
pub struct RowId {
    id: &'static str,
    of: SharedString,
}

impl From<&'static str> for RowId {
    fn from(id: &'static str) -> Self {
        Self {
            id,
            of: SharedString::default(),
        }
    }
}

/// The row `id` of what `of` names, which finds its own as it was left.
pub fn row(id: &'static str, of: impl Into<SharedString>) -> RowId {
    RowId { id, of: of.into() }
}

/// As `tabs_marked`, in a head that can have too little room for them: they scroll sideways then. The one
/// chosen comes into view as it is chosen, and as it lies elsewhere among them or the head leaves them more or
/// less room. Where its reader scrolls them otherwise they stay, also while they are elsewhere.
pub fn tabs_within<T: Clone + PartialEq + 'static>(
    row: impl Into<RowId>,
    label: &'static str,
    value: &T,
    list: Vec<Tab<T>>,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let at = list.iter().position(|own| own.of == *value);
    let row = row.into();
    let id = row.id;
    let (handle, shows) = in_sight(row, at, window, cx);
    let own = row_of(label, value, list, choose, Some(Box::new(shows))).key(id);
    sideways_by(id, &handle, own, window, cx)
}

/// What scrolls the row `row` sideways, and what the one of it at `at`, which is to be seen, tells of where it lies: it
/// comes into view as another is that one, and as it lies elsewhere in the row or that has more or less room. Where
/// its reader scrolls the row otherwise it stays.
pub fn in_sight(
    row: impl Into<RowId>,
    at: Option<usize>,
    window: &mut Window,
    cx: &mut App,
) -> (
    ScrollHandle,
    impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static,
) {
    let RowId { id, of } = row.into();
    let key = (window.window_handle().window_id(), id);
    let kept = cx.default_global::<Rows>().0.entry(key).or_default();
    let (row, last) = kept.shows(of);
    let handle = row.clone();
    let shows = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        // Where the row lies is known before what is in it, and how far that is scrolled, which is drawn by
        // whole pixels of the display, is no change.
        let within = row.bounds();
        let scrolled = window.pixel_snap_point(row.offset());
        let from = bounds.left() - within.left() - scrolled.x;
        let now = [from, bounds.size.width, within.size.width];
        let is_as_it_was = last.get().is_some_and(|before| {
            let near = |(was, is): (&Pixels, &Pixels)| (*was - *is).abs() < px(1.);
            before.at == at && before.lay.iter().zip(&now).all(near)
        });
        if !is_as_it_was {
            last.set(Some(Came { at, lay: now }));
            window.defer(cx, move |_, cx| ui::bring_into_view(bounds, within, cx));
        }
    };
    (handle, shows)
}

/// The rows of each window, whether they show or not.
#[derive(Default)]
struct Rows(HashMap<(WindowId, &'static str), Kept>);

impl Global for Rows {}

/// What a row of tabs is scrolled by, and the one that came into view last. One that stands for several has the same
/// for all of them: that it is longer than its room is known as another's shows for the first time, whose scrollbar is
/// there at once and not with a frame of its own.
#[derive(Default)]
struct Kept {
    row: ScrollHandle,
    last: Rc<Cell<Option<Came>>>,
    of: Option<SharedString>,
    /// How far those of the others were scrolled as they were left, and which of them came into view last.
    left: HashMap<SharedString, (Point<Pixels>, Option<Came>)>,
}

impl Kept {
    /// The row of what `of` names, as it was left.
    fn shows(&mut self, of: SharedString) -> (ScrollHandle, Rc<Cell<Option<Came>>>) {
        if self.of.as_ref() != Some(&of) {
            let (offset, last) = self.left.remove(&of).unwrap_or_default();
            if let Some(was) = self.of.replace(of) {
                self.left.insert(was, (self.row.offset(), self.last.get()));
            }
            self.row.set_offset(offset);
            self.last.set(last);
        }
        (self.row.clone(), self.last.clone())
    }
}

/// Which tab came into view, where it began in the row, how wide it was and how wide the row.
#[derive(Clone, Copy)]
struct Came {
    at: Option<usize>,
    lay: [Pixels; 3],
}

/// Told where something lies.
type Lies = Box<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// The names themselves, of which the one chosen tells `shows` where it lies.
fn row_of<T: Clone + PartialEq + 'static>(
    label: impl Into<SharedString>,
    value: &T,
    list: Vec<Tab<T>>,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
    mut shows: Option<Lies>,
) -> El {
    let choose = Rc::new(choose);
    let entries = list.into_iter().map(|own| {
        let (choose, to) = (choose.clone(), own.of.clone());
        let on = own.of == *value;
        let button = el("button")
            .key(SharedString::from(format!("tab/{}", own.name)))
            .role("tab")
            .selected(on);
        let button = match shows.take_if(|_| on) {
            Some(shows) => button.lies(shows),
            None => button,
        };
        let button = match own.mark {
            Some((_, says)) => button.says(format!("{}, {says}", own.name)),
            None => button,
        };
        button
            .child(own.name)
            .children(own.more.map(|more| el("small").child(more)))
            .children(own.mark.map(state_dot))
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
    whole.child(input).child(words).pointed(
        usable.then_some(move |_: &Press, window: &mut Window, cx: &mut App| set(!on, window, cx)),
    )
}

/// One of a few numbers, with a button to the next lower and one to the next higher, where there are any.
pub fn stepper(
    label: impl Into<SharedString>,
    now: impl Into<SharedString>,
    less: Option<impl Fn(&mut Window, &mut App) + 'static>,
    more: Option<impl Fn(&mut Window, &mut App) + 'static>,
) -> El {
    fn button(
        (glyph, says): (&str, &str),
        label: &str,
        act: Option<impl Fn(&mut Window, &mut App) + 'static>,
    ) -> El {
        el("button")
            .key(SharedString::from(format!("{label}/{says}")))
            .title(says.to_owned())
            .says(format!("{says}, {label}"))
            .child(icon(glyph, 13.))
            .disabled(act.is_none())
            .press(move |_, window, cx| {
                if let Some(act) = &act {
                    act(window, cx);
                }
            })
    }
    let (label, now) = (label.into(), now.into());
    let lower = button(("minus", "Less"), &label, less);
    let higher = button(("plus", "More"), &label, more);
    let says = format!("{label}, {now}");
    let now = el("b")
        .key(SharedString::from(format!("{label}/now")))
        .child(now);
    let whole = el("span.stepper").role("group").says(says);
    whole.child(lower).child(now).child(higher)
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
    el("div")
        .child(el("b").child(value))
        .child(el("small").child(of))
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
