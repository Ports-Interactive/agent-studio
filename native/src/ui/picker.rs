//! ChoicePicker.svelte: a choice from a list that opens at it, in a toolbar, a form or alone as an
//! icon, with the keyboard of a native one.
use super::{
    Held, Hinted, Icon, MarkShape, ModelMark, Room, TextStyles, Touchable, account_mark,
    choice_slider::choice_slider,
    faded,
    field::{editing, glowing},
    icon, model_mark, part, popover, popover_surface, ringed, scroll_box, slider_width,
};
use crate::{
    look::{HasLook, fonts, mix},
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, FocusHandle, Focusable, Hsla, InteractiveElement,
    IntoElement, KeyBinding, KeyDownEvent, MouseButton, ParentElement, Pixels, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, actions,
    base::input::{InputEvent, InputState},
    div,
    prelude::*,
    px,
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

actions!(picker, [Onward, Back]);

/// Where the keys of an open list are heard before the window's own.
const OPEN: &str = "OpenPicker";

/// Tab goes through an open list and what stands below it before it leaves its trigger.
pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", Onward, Some(OPEN)),
        KeyBinding::new("shift-tab", Back, Some(OPEN)),
    ]);
}

/// How much of a long list is drawn at first, and at a time as it is scrolled.
const PART: usize = 200;
/// The room an option's mark, its check and the gaps between them take with a name of some length:
/// what stands beside the names goes below them in a list with less.
const NAMED: f32 = 211.;
/// How long letters typed one after another belong to one word.
const TYPING: Duration = Duration::from_millis(700);

type Sign = Rc<dyn Fn(&App) -> AnyElement>;

/// Something to choose.
#[derive(Clone, Default)]
pub struct Choice {
    pub id: SharedString,
    pub name: SharedString,
    pub detail: Option<SharedString>,
    /// It needs the user's attention, as its detail says.
    pub attention: bool,
    /// A quiet icon before its name.
    pub icon: Option<Icon>,
    /// A letter or sign in a tinted square before its name.
    pub mark: Option<(SharedString, Hsla)>,
    /// Drawn before its name, such as how a run stands.
    pub sign: Option<Sign>,
    /// The mark is an account's, on its own color.
    pub filled: bool,
    /// A model's mark before its name.
    pub model: Option<ModelMark>,
    /// What it says once the pointer rests on it.
    pub hint: Option<SharedString>,
    /// The font its name is drawn in.
    pub font: Option<SharedString>,
    /// In a slider, it lies past the scale's end.
    pub apart: bool,
    /// The heading it stands under in the list, with those of its group before and after it.
    pub group: Option<SharedString>,
}

impl Choice {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn attention(mut self) -> Self {
        self.attention = true;
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn mark(mut self, mark: impl Into<SharedString>, color: Hsla) -> Self {
        self.mark = Some((mark.into(), color));
        self
    }

    /// As `mark`, on a color of its own, an account's.
    pub fn account(self, mark: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            filled: true,
            ..self.mark(mark, color)
        }
    }

    pub fn sign(mut self, sign: impl Fn(&App) -> AnyElement + 'static) -> Self {
        self.sign = Some(Rc::new(sign));
        self
    }

    pub fn model(mut self, mark: ModelMark) -> Self {
        self.model = Some(mark);
        self
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn font(mut self, font: impl Into<SharedString>) -> Self {
        self.font = Some(font.into());
        self
    }

    pub fn apart(mut self) -> Self {
        self.apart = true;
        self
    }

    pub fn group(mut self, group: impl Into<SharedString>) -> Self {
        self.group = Some(group.into());
        self
    }
}

pub(super) type OnChange = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Typed = Rc<dyn Fn(&str) -> Option<Choice>>;
type OnOpen = Rc<dyn Fn(&mut Window, &mut App)>;
type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;
pub(super) type Aside =
    Rc<dyn Fn(&SharedString, &mut Window, &mut App) -> Option<(AnyElement, Pixels)>>;
type Wide = Rc<dyn Fn(&mut App) -> Option<Pixels>>;

#[derive(IntoElement)]
pub struct Picker {
    id: ElementId,
    label: SharedString,
    options: Rc<Vec<Choice>>,
    value: SharedString,
    icon: Option<Icon>,
    mark: Option<AnyElement>,
    hint: Option<SharedString>,
    placeholder: Option<SharedString>,
    heading: Option<SharedString>,
    empty: SharedString,
    widest: Option<Pixels>,
    width: Option<Pixels>,
    opened_width: Option<Wide>,
    from_end: bool,
    disabled: bool,
    field: bool,
    slider: bool,
    searchable: bool,
    typed: Option<Typed>,
    icon_only: bool,
    small: bool,
    accent: bool,
    footer: Option<AnyElement>,
    aside: Option<Aside>,
    asked: Option<Rc<Cell<bool>>>,
    on_open: Option<OnOpen>,
    on_toggle: Option<OnToggle>,
    on_change: Option<OnChange>,
}

pub fn picker(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    options: Rc<Vec<Choice>>,
    value: impl Into<SharedString>,
) -> Picker {
    Picker {
        id: id.into(),
        label: label.into(),
        options,
        value: value.into(),
        icon: None,
        mark: None,
        hint: None,
        placeholder: None,
        heading: None,
        empty: "No matches".into(),
        widest: None,
        width: None,
        opened_width: None,
        from_end: false,
        disabled: false,
        field: false,
        slider: false,
        searchable: false,
        typed: None,
        icon_only: false,
        small: false,
        accent: false,
        footer: None,
        aside: None,
        asked: None,
        on_open: None,
        on_toggle: None,
        on_change: None,
    }
}

impl Picker {
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Stands on the trigger in an icon's place, such as the mark of the account chosen.
    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.mark = Some(mark.into_any_element());
        self
    }

    /// What the trigger says once the pointer rests on it: its label unless told.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// How wide the trigger gets at most, for one whose names are longer than most.
    pub fn at_most(mut self, width: Pixels) -> Self {
        self.widest = Some(width);
        self
    }

    /// Shown while nothing is chosen; without it the first option stands in.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    pub fn heading(mut self, heading: impl Into<SharedString>) -> Self {
        self.heading = Some(heading.into());
        self
    }

    pub fn empty(mut self, message: impl Into<SharedString>) -> Self {
        self.empty = message.into();
        self
    }

    /// The list's width when that is wider than the trigger, within the window.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// As `width`, worked out only while the list is open.
    pub fn width_as_opened(mut self, width: impl Fn(&mut App) -> Option<Pixels> + 'static) -> Self {
        self.opened_width = Some(Rc::new(width));
        self
    }

    /// The list ends where the trigger ends, for one at the end of its row.
    pub fn from_end(mut self, from_end: bool) -> Self {
        self.from_end = from_end;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// As wide as its form, with a field's box.
    pub fn field(mut self) -> Self {
        self.field = true;
        self
    }

    /// Opens a slider over the options, in their order, instead of a list. Each step is a choice,
    /// and it stays open until it is closed.
    pub fn slider(mut self) -> Self {
        self.slider = true;
        self
    }

    /// Puts a field over the list that filters it by name.
    pub fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }

    /// The choice that what the field holds stands for, when no option has that name.
    pub fn typed(mut self, typed: impl Fn(&str) -> Option<Choice> + 'static) -> Self {
        self.typed = Some(Rc::new(typed));
        self
    }

    /// The trigger shows its icon alone, in a square.
    pub fn icon_only(mut self) -> Self {
        self.icon_only = true;
        self
    }

    /// The trigger is as small and as quiet as the buttons of a card's bar it stands among.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// The trigger wears the accent, as a toggle that is on does.
    pub fn accent(mut self, accent: bool) -> Self {
        self.accent = accent;
        self
    }

    /// Controls below the list, such as a checkbox that goes with the choice.
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }

    /// More about each option at its side, by its id, and how wide that is: below its name where the
    /// list has no room for both.
    pub fn aside(
        mut self,
        aside: impl Fn(&SharedString, &mut Window, &mut App) -> Option<(AnyElement, Pixels)> + 'static,
    ) -> Self {
        self.aside = Some(Rc::new(aside));
        self
    }

    /// Opens once `asked` holds true, which it then no longer does: how another control opens it.
    pub fn opens_as_asked(mut self, asked: &Rc<Cell<bool>>) -> Self {
        self.asked = Some(asked.clone());
        self
    }

    pub fn on_open(mut self, on_open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(on_open));
        self
    }

    /// Hears whether it is open each time that changes, however it came to.
    pub fn on_toggle(mut self, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(on_toggle));
        self
    }

    pub fn on_change(
        mut self,
        on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

/// What a picker keeps while its list is open.
pub(super) struct Opened {
    open: bool,
    /// Whether it was open as it was last told.
    told: bool,
    pub(super) highlighted: usize,
    word: String,
    typed_at: Option<Instant>,
    filter: Option<Entity<InputState>>,
    scroll: ScrollHandle,
    drawn: usize,
    /// Takes focus in an open slider.
    slider: FocusHandle,
    /// Holds the focus of what stands below the list.
    footer: FocusHandle,
}

impl Opened {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            open: false,
            told: false,
            highlighted: 0,
            word: String::new(),
            typed_at: None,
            filter: None,
            scroll: ScrollHandle::new(),
            drawn: PART,
            slider: cx.focus_handle(),
            footer: cx.focus_handle(),
        }
    }

    /// Highlights the option `at`, which comes into view.
    pub(super) fn go(&mut self, at: usize, cx: &mut Context<Self>) {
        self.highlighted = at;
        self.drawn = self.drawn.max(at / PART * PART + PART);
        self.scroll.scroll_to_item(at);
        cx.notify();
    }
}

/// The options a filter leaves: those named by it, the names that start with it first unless they
/// stand in groups, and what it may stand for by itself.
fn listed(options: &[Choice], filter: &str, typed: Option<&Typed>) -> Vec<Choice> {
    let text = filter.trim();
    if text.is_empty() {
        return options.to_vec();
    }
    let words = text.to_lowercase();
    let named = |option: &&Choice| option.name.to_lowercase().contains(&words);
    let starts = |option: &&Choice| option.name.to_lowercase().starts_with(&words);
    let named: Vec<&Choice> = options.iter().filter(named).collect();
    if options.iter().any(|option| option.group.is_some()) {
        return named.into_iter().cloned().collect();
    }
    let first = named.iter().copied().filter(|option| starts(option));
    let rest = named.iter().copied().filter(|option| !starts(option));
    let mut found: Vec<Choice> = first.chain(rest).cloned().collect();
    if !found
        .iter()
        .any(|option| option.name.to_lowercase() == words)
        && let Some(own) = typed.and_then(|typed| typed(text))
        && !options.iter().any(|option| option.id == own.id)
    {
        found.push(own);
    }
    found
}

/// The option a key moves to from `at` among `count`.
fn stepped(key: &str, at: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match key {
        "home" => 0,
        "end" => last,
        "down" => (at + 1).min(last),
        "up" => at.saturating_sub(1),
        "pagedown" => (at + 8).min(last),
        "pageup" => at.saturating_sub(8),
        _ => return None,
    })
}

impl RenderOnce for Picker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id.clone(), None, !self.disabled, window, cx);
        let searchable = self.searchable;
        let opened = window.use_keyed_state((held.id.clone(), "list"), cx, |window, cx| {
            let filter = searchable.then(|| cx.new(|cx| InputState::new(window, cx)));
            if let Some(filter) = &filter {
                // What it finds is listed anew, with the first of it highlighted.
                cx.subscribe(filter, |opened: &mut Opened, _, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        opened.highlighted = 0;
                        opened.scroll.scroll_to_item(0);
                        cx.notify();
                    }
                })
                .detach();
            }
            Opened {
                filter,
                ..Opened::new(cx)
            }
        });
        let filter = opened.read(cx).filter.clone();
        let slider_focus = opened.read(cx).slider.clone();
        let footer_focus = opened.read(cx).footer.clone();
        let panel_focus = match &filter {
            Some(filter) => filter.focus_handle(cx),
            None => slider_focus.clone(),
        };
        // It closes once focus goes elsewhere, or it cannot be used any more.
        let within = held.focus.is_focused(window)
            || panel_focus.contains_focused(window, cx)
            || panel_focus.is_focused(window)
            || footer_focus.contains_focused(window, cx);
        if opened.read(cx).open && (self.disabled || !within) {
            opened.update(cx, |opened, _| opened.open = false);
        }
        let open = opened.read(cx).open;
        if let Some(on_toggle) = self.on_toggle.filter(|_| opened.read(cx).told != open) {
            opened.update(cx, |opened, _| opened.told = open);
            window.defer(cx, move |window, cx| on_toggle(open, window, cx));
        }
        let hovered = held.hovered();

        let chosen = self.options.iter().find(|option| option.id == self.value);
        let chosen = chosen.or_else(|| match self.placeholder {
            Some(_) => None,
            None => self.options.first(),
        });
        let is_placeholder = chosen.is_none();
        let shown = match chosen {
            Some(option) => option.name.clone(),
            None => self.placeholder.clone().unwrap_or(self.value.clone()),
        };

        let clear = look.hover.opacity(0.);
        let (background, border, color) = match () {
            () if self.field && open => (look.input_bg, look.accent_border, look.text),
            () if self.field && hovered => (look.input_bg, look.border_hover, look.text),
            () if self.field => (look.input_bg, look.border_strong, look.text),
            () if self.accent && (hovered || open) => {
                (look.accent_soft_hover, clear, look.accent_hover)
            }
            () if self.accent => (look.accent_soft, clear, look.accent_text),
            () if open => (look.active, clear, look.text),
            () if hovered => (look.hover, clear, look.text),
            () if self.icon_only || self.small => (clear, clear, look.text_muted),
            () => (clear, clear, look.text_secondary),
        };
        let background = fading(&held.id, "background", background, window, cx);
        let border = fading(&held.id, "border", border, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let glows = if self.field && open { 1. } else { 0. };
        let glows = moving(
            &held.id,
            "glow",
            glows,
            look.duration_fast,
            EASE,
            window,
            cx,
        );
        let turned = if open { 0.5 } else { 0. };
        let turned = moving(
            &held.id,
            "chevron",
            turned,
            look.duration,
            look.ease_out,
            window,
            cx,
        );
        let icon_color = match () {
            () if self.icon_only || self.accent => color,
            () if hovered || open => look.text_secondary,
            () => look.text_muted,
        };

        let options = self.options.clone();
        let show = {
            let (opened, options, value) = (opened.clone(), options.clone(), self.value.clone());
            let (focus, panel_focus) = (held.focus.clone(), panel_focus.clone());
            let (slider, filter) = (self.slider, filter.clone());
            let on_open = self.on_open.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                if let Some(on_open) = &on_open {
                    on_open(window, cx);
                }
                let at = options.iter().position(|option| option.id == value);
                opened.update(cx, |opened, cx| {
                    opened.open = true;
                    opened.word.clear();
                    opened.drawn = PART;
                    opened.highlighted = at.unwrap_or(0);
                    opened.scroll.scroll_to_item(opened.highlighted);
                    cx.notify();
                });
                if let Some(filter) = &filter {
                    filter.update(cx, |filter, cx| filter.set_value("", window, cx));
                }
                if slider || filter.is_some() {
                    panel_focus.focus(window, cx);
                } else {
                    focus.focus(window, cx);
                }
            })
        };
        if let Some(asked) = &self.asked
            && asked.replace(false)
            && !open
            && !self.disabled
        {
            let show = show.clone();
            window.defer(cx, move |window, cx| show(window, cx));
        }
        let close = {
            let (opened, focus) = (opened.clone(), held.focus.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                focus.focus(window, cx);
                opened.update(cx, |opened, cx| {
                    opened.open = false;
                    cx.notify();
                });
            })
        };
        let choose = {
            let (on_change, close) = (self.on_change.clone(), close.clone());
            Rc::new(move |option: &Choice, window: &mut Window, cx: &mut App| {
                if let Some(on_change) = &on_change {
                    on_change(&option.id, window, cx);
                }
                close(window, cx);
            })
        };
        let highlight = {
            let opened = opened.clone();
            Rc::new(move |at: usize, cx: &mut App| {
                opened.update(cx, |opened, cx| opened.go(at, cx));
            })
        };
        let filtered = match &filter {
            Some(filter) if open => {
                let text = filter.read(cx).value();
                Rc::new(listed(&options, &text, self.typed.as_ref()))
            }
            _ => options.clone(),
        };

        let keys = {
            let (opened, listed, slider) = (opened.clone(), filtered.clone(), self.slider);
            let (show, close) = (show.clone(), close.clone());
            let (choose, highlight) = (choose.clone(), highlight.clone());
            let (filter, trigger) = (filter.clone(), held.focus.clone());
            let footer = footer_focus.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let stroke = &event.keystroke;
                let key = stroke.key.as_str();
                // What stands below the list has keys of its own, but for the one that closes it.
                if key != "escape" && footer.contains_focused(window, cx) {
                    return;
                }
                let (open, at) = {
                    let opened = opened.read(cx);
                    (opened.open, opened.highlighted)
                };
                let at_trigger = trigger.is_focused(window);
                let plain = !stroke.modifiers.modified() || stroke.modifiers.shift;
                match key {
                    "escape" if open => close(window, cx),
                    "enter" | "space" if at_trigger && !open => show(window, cx),
                    "enter" if open && !slider => {
                        if let Some(option) = listed.get(at) {
                            choose(option, window, cx);
                        }
                    }
                    "space" if open && at_trigger => {
                        if let Some(option) = listed.get(at) {
                            choose(option, window, cx);
                        }
                    }
                    "down" | "up" | "home" | "end" if at_trigger && !open => {
                        show(window, cx);
                        match key {
                            "home" => highlight(0, cx),
                            "end" => highlight(listed.len().saturating_sub(1), cx),
                            _ => {}
                        }
                    }
                    "down" | "up" | "pagedown" | "pageup" if open && !slider => {
                        if let Some(to) = stepped(key, at, listed.len()) {
                            highlight(to, cx);
                        }
                    }
                    "home" | "end" if open && !slider && at_trigger => {
                        if let Some(to) = stepped(key, at, listed.len()) {
                            highlight(to, cx);
                        }
                    }
                    _ if at_trigger && plain && !slider => {
                        let Some(letter) = stroke.key_char.clone().filter(|it| !it.is_empty())
                        else {
                            return;
                        };
                        if !open {
                            show(window, cx);
                        }
                        if let Some(filter) = &filter {
                            filter.update(cx, |filter, cx| filter.set_value(letter, window, cx));
                            highlight(0, cx);
                        } else {
                            let now = cx.background_executor().now();
                            let word = opened.update(cx, |opened, _| {
                                let on = opened.typed_at.is_some_and(|at| now - at < TYPING);
                                if !on {
                                    opened.word.clear();
                                }
                                opened.word.push_str(&letter.to_lowercase());
                                opened.typed_at = Some(now);
                                opened.word.clone()
                            });
                            let named = listed
                                .iter()
                                .position(|option| option.name.to_lowercase().starts_with(&word));
                            if let Some(named) = named {
                                highlight(named, cx);
                            }
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }
        };

        // Tab goes on from the list into what stands below it, and past the last of that from the
        // trigger, the list closed.
        let onward = {
            let (footer, close) = (footer_focus.clone(), close.clone());
            move |_: &Onward, window: &mut Window, cx: &mut App| {
                if !footer.contains_focused(window, cx) && footer.is_rendered(window) {
                    footer.focus(window, cx);
                }
                if footer.contains_focused(window, cx) {
                    window.focus_next(cx);
                }
                if !footer.contains_focused(window, cx) {
                    close(window, cx);
                    cx.propagate();
                }
            }
        };
        // Shift+Tab goes back up to the list from the first of it.
        let back = {
            let (footer, close) = (footer_focus.clone(), close.clone());
            let list = filter.as_ref().map(|_| panel_focus.clone());
            let list = list.unwrap_or_else(|| held.focus.clone());
            move |_: &Back, window: &mut Window, cx: &mut App| {
                if !footer.contains_focused(window, cx) {
                    close(window, cx);
                    return cx.propagate();
                }
                window.focus_prev(cx);
                if !footer.contains_focused(window, cx) {
                    list.focus(window, cx);
                }
            }
        };

        let marked = self.icon.is_some() || self.mark.is_some();
        let (radius, size, gap) = match self.small {
            true => (look.radius_sm, look.text_xs, 4.),
            false => (look.radius_md, look.text_base, 7.),
        };
        let trigger = div()
            .id(held.id.clone())
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(!self.disabled))
            .role(Role::ComboBox)
            .aria_label(self.label.clone())
            .aria_value(shown.clone())
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(gap))
            .border_1()
            .border_color(border)
            .rounded(radius)
            .bg(background)
            .text_color(color)
            .sized(size, &look)
            .whitespace_nowrap()
            .map(|this| match () {
                () if self.field => this
                    .w_full()
                    .min_h(look.control_lg)
                    .justify_between()
                    .pl(px(12.))
                    .pr(px(10.))
                    .weight(400.),
                () if self.icon_only => this
                    .justify_center()
                    .min_h(look.control_md)
                    .w(look.control_md)
                    .weight(500.),
                () if self.small => this
                    .justify_center()
                    .min_h(px(22.))
                    .max_w(look.text_px(220.))
                    .pl(px(6.))
                    .pr(px(4.))
                    .weight(500.),
                () => this
                    .justify_center()
                    .min_h(look.control_md)
                    .max_w(self.widest.unwrap_or(look.text_px(220.)))
                    .pl(px(9.))
                    .pr(px(7.))
                    .weight(500.),
            })
            .when(!self.disabled, |this| {
                let (show, close) = (show.clone(), close.clone());
                this.cursor_pointer().on_click(move |_, window, cx| {
                    if open {
                        close(window, cx)
                    } else {
                        show(window, cx)
                    }
                })
            })
            .when(self.disabled, |this| this.cursor_not_allowed())
            .when_some(self.hint.filter(|_| !open), |this, hint| this.hint(hint))
            .children(self.icon.clone().map(|icon| icon.color(icon_color)))
            .children(self.mark)
            .when(!self.icon_only, |this| {
                let name = div().one_line().child(shown);
                let name = match marked {
                    true => name.flex_1(),
                    false => name,
                };
                let name = match is_placeholder {
                    true => name.text_color(look.text_muted),
                    false => name,
                };
                let chevron = icon("chevron-down", 15.)
                    .color(look.text_faint)
                    .turned(turned);
                this.child(name).child(chevron)
            });
        let opacity = if self.disabled { 0.62 } else { 1. };
        let trigger = ringed(trigger, &held, radius);
        let trigger = glowing(&held.id, trigger, glows, radius);
        let trigger = faded(trigger, opacity);

        let panel = open.then(|| {
            let wide = self.opened_width.as_ref().and_then(|width| width(cx));
            let least = match (self.slider, wide.or(self.width)) {
                (true, _) => slider_width(options.len(), cx),
                (_, Some(width)) => width,
                _ => look.text_px(288.),
            };
            let heading = self
                .heading
                .unwrap_or_else(|| format!("Choose {}", self.label.to_lowercase()).into());
            let list = List {
                id: part(&held.id, "options"),
                label: self.label,
                heading,
                options: filtered,
                value: self.value,
                empty: self.empty,
                opened: opened.clone(),
                filter,
                slider: self.slider.then(|| (slider_focus, self.on_change.clone())),
                footer: self.footer.map(|footer| (footer, footer_focus)),
                aside: self.aside,
                choose,
                highlight,
                close: close.clone(),
            };
            popover(part(&held.id, "popover"), least, move |room, window, cx| {
                list.draw(room, window, cx)
            })
            .from_end(self.from_end)
        });
        div()
            .relative()
            .min_w(px(0.))
            .when(self.field, |this| this.w_full())
            .capture_key_down(keys)
            .when(open, |this| {
                this.key_context(OPEN).on_action(onward).on_action(back)
            })
            .child(trigger)
            .children(panel)
    }
}

type Choose = Rc<dyn Fn(&Choice, &mut Window, &mut App)>;
type Highlight = Rc<dyn Fn(usize, &mut App)>;
type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a picker opens, and a field as its user types (suggestions.rs).
pub(super) struct List {
    pub(super) id: ElementId,
    pub(super) label: SharedString,
    pub(super) heading: SharedString,
    pub(super) options: Rc<Vec<Choice>>,
    pub(super) value: SharedString,
    pub(super) empty: SharedString,
    pub(super) opened: Entity<Opened>,
    pub(super) filter: Option<Entity<InputState>>,
    pub(super) slider: Option<(FocusHandle, Option<OnChange>)>,
    pub(super) footer: Option<(AnyElement, FocusHandle)>,
    pub(super) aside: Option<Aside>,
    pub(super) choose: Choose,
    pub(super) highlight: Highlight,
    pub(super) close: Close,
}

impl List {
    pub(super) fn draw(self, room: Room, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let head = match &self.filter {
            Some(filter) => {
                let heading = self.heading.clone();
                filter.update(cx, |filter, cx| {
                    if *filter.presentation().placeholder() != *heading {
                        filter.set_placeholder(heading, window, cx);
                    }
                });
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .mx(px(-6.))
                    .mt(px(-6.))
                    .px(px(14.))
                    .mb(px(6.))
                    .border_b_1()
                    .border_color(look.border)
                    .leading(1.45)
                    .child(icon("search", 14.).color(look.text_faint))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .min_w(px(0.))
                            .min_h(look.control_px(38.))
                            // As high as its line whether or not something is typed in it.
                            .child(editing(filter, look.text_base, cx).h(look.text_base * 1.45)),
                    )
            }
            None => div()
                .flex_none()
                .pt(px(6.))
                .px(px(8.))
                .pb(px(7.))
                .text_color(look.text_muted)
                .sized(look.text_xs, &look)
                .weight(500.)
                .child(self.heading.clone()),
        };
        let body = match self.slider.clone() {
            Some((focus, on_change)) => {
                let close = self.close.clone();
                choice_slider(
                    part(&self.id, "slider"),
                    self.label.clone(),
                    self.options.clone(),
                    self.value.clone(),
                    focus,
                )
                .on_change(move |id, window, cx| {
                    if let Some(on_change) = &on_change {
                        on_change(id, window, cx);
                    }
                })
                .on_close(move |window, cx| close(window, cx))
                .into_any_element()
            }
            // Within the popover's border and padding, and its scrollbar's room if it has one.
            None => self.rows(room.width - px(14.), window, cx),
        };
        let (close, trigger) = (self.close.clone(), room.trigger);
        popover_surface(part(&self.id, "surface"), room, cx)
            // A press on the trigger closes it by itself.
            .on_mouse_down_out(move |event, window, cx| {
                if !trigger.contains(&event.position) {
                    close(window, cx);
                }
            })
            .child(head)
            .child(body)
            .children(self.footer.map(|(footer, focus)| {
                div()
                    .track_focus(&focus)
                    // A press here leaves the keyboard where it is, as one on the list does.
                    .capture_any_mouse_down(|_, window, _| window.prevent_default())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .min_h(look.control_px(40.))
                    .mt(px(6.))
                    .mx(px(-6.))
                    .mb(px(-6.))
                    .px(px(14.))
                    .border_t_1()
                    .border_color(look.border)
                    .child(footer)
            }))
            .into_any_element()
    }

    fn rows(&self, width: Pixels, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let (highlighted, drawn, scroll) = {
            let opened = self.opened.read(cx);
            (opened.highlighted, opened.drawn, opened.scroll.clone())
        };
        let count = self.options.len();
        let highlighted = highlighted.min(count.saturating_sub(1));
        let rows: Vec<_> = self
            .options
            .iter()
            .take(drawn)
            .enumerate()
            .map(|(at, option)| {
                let row = self.row(at, count, option, at == highlighted, width, window, cx);
                let before = at.checked_sub(1).map(|at| &self.options[at].group);
                match &option.group {
                    Some(group) if before != Some(&option.group) => {
                        // One child of the list, as any row, so that each is found by its place.
                        let heading = div()
                            .pt(px(if at == 0 { 2. } else { 8. }))
                            .px(px(8.))
                            .pb(px(4.))
                            .text_color(look.text_muted)
                            .sized(look.text_xs, &look)
                            .weight(500.)
                            .child(group.clone());
                        let heading = super::measured(format!("group:{group}"), heading);
                        let grouped = div().flex().flex_none().flex_col().w_full();
                        grouped.child(heading).child(row).into_any_element()
                    }
                    _ => row,
                }
            })
            .collect();
        // Scrolling draws the list again, and more of it as its end nears.
        let left = scroll.max_offset().y + scroll.offset().y;
        if drawn < count && left < scroll.bounds().size.height {
            let opened = self.opened.clone();
            window.defer(cx, move |_, cx| {
                opened.update(cx, |opened, cx| {
                    opened.drawn = drawn + PART;
                    cx.notify();
                });
            });
        }
        let list = scroll_box((self.id.clone(), "rows"))
            .track(&scroll)
            .max_h(px(360.))
            .when(count == 0, |this| {
                this.child(
                    div()
                        .p(px(8.))
                        .text_color(look.text_muted)
                        .text_size(look.text_sm)
                        .leading(look.leading_normal)
                        .child(self.empty.clone()),
                )
            })
            .children(rows);
        div()
            .id(self.id.clone())
            .role(Role::ListBox)
            .aria_label(self.label.clone())
            .flex()
            .flex_col()
            .min_h(px(0.))
            .child(list)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments, reason = "each says one thing of the row")]
    fn row(
        &self,
        at: usize,
        count: usize,
        option: &Choice,
        highlighted: bool,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let id = part(&self.id, option.id.clone());
        let chosen = option.id == self.value;
        let color = if highlighted || chosen {
            look.text
        } else {
            look.text_secondary
        };
        let background = if highlighted {
            look.active
        } else {
            look.active.opacity(0.)
        };
        let color = fading(&id, "color", color, window, cx);
        let background = fading(&id, "background", background, window, cx);
        let icon_color = if highlighted || chosen {
            look.text_secondary
        } else {
            look.text_muted
        };
        let mark = option.mark.clone().map(|(glyph, color)| {
            if option.filled {
                return account_mark(glyph, color, cx).into_any_element();
            }
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(look.radius_md)
                .border_1()
                .border_color(color.opacity(0.2))
                .bg(color.opacity(0.11))
                .text_color(mix(look.text, color, look.provider_ink_mix / 100.))
                .font(look.brand.font(gpui_kit::FontWeight(500.)))
                .text_size(px(16.))
                .leading(1.)
                .child(glyph)
                .into_any_element()
        });
        let model = option.model.clone();
        let model = model.map(|mark| model_mark(mark, MarkShape::Pill));
        let aside = self.aside.as_ref();
        let aside = aside.and_then(|aside| aside(&option.id, window, cx));
        let stacks = |room: Pixels| width < room + look.text_px(NAMED);
        let (beside, below) = match aside {
            Some((aside, room)) if stacks(room) => (None, Some(aside)),
            aside => (aside.map(|(aside, _)| aside), None),
        };
        let name = div()
            .sized(look.text_base, &look)
            .weight(500.)
            .whitespace_normal()
            .when_some(option.font.clone(), |this, font| {
                fonts::ready(&font, cx.text_system());
                let features = fonts::drawn_for_text(&font, &look.interface.features);
                this.font_family(font).font_features(features).leading(1.3)
            })
            .child(option.name.clone());
        let detail = option.detail.clone().map(|detail| {
            let color = if option.attention {
                look.warning
            } else {
                look.text_muted
            };
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .sized(look.text_xs, &look)
                .text_color(color)
                .when(option.attention, |this| {
                    this.child(icon("circle-alert", 12.).color(color))
                })
                .child(div().one_line().child(detail))
        });
        let (choose, highlight) = (self.choose.clone(), self.highlight.clone());
        let (opened, picked) = (self.opened.clone(), option.clone());
        let row = div()
            .id(id.clone())
            .role(Role::ListBoxOption)
            .aria_label(
                match (&option.detail, option.attention || option.group.is_some()) {
                    (Some(detail), true) => format!("{}, {detail}", option.name).into(),
                    _ => option.name.clone(),
                },
            )
            .aria_selected(chosen)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(count)
            .when(highlighted, |this| this.aria_active_descendant())
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .min_h(px(34.))
            .px(px(8.))
            .py(px(6.))
            .gap(px(10.))
            .rounded(look.radius_md)
            .bg(background)
            .text_color(color)
            .cursor_pointer()
            .on_mouse_move(move |_, _, cx| {
                if opened.read(cx).highlighted != at {
                    opened.update(cx, |opened, cx| {
                        opened.highlighted = at;
                        cx.notify();
                    });
                }
            })
            // Focus stays where the keys are.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, window, cx| choose(&picked, window, cx))
            .children(option.icon.clone().map(|icon| icon.color(icon_color)))
            .children(option.sign.as_ref().map(|sign| sign(cx)))
            .when_some(option.hint.clone(), |this, hint| this.hint(hint))
            .children(mark)
            .children(model)
            // With something at the options' sides, their marks have a column of their own.
            .when(
                self.aside.is_some()
                    && option.icon.is_none()
                    && option.mark.is_none()
                    && option.sign.is_none()
                    && option.model.is_none(),
                |this| this.child(div()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(2.))
                    .child(name)
                    .children(detail)
                    .children(below.map(|below| div().mt(px(4.)).child(below))),
            )
            .children(beside.map(|beside| div().flex_none().child(beside)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .w(look.control_px(15.))
                    .when(chosen, |this| {
                        this.child(icon("check", 15.).color(look.accent_strong))
                    }),
            );
        let _ = highlight;
        let row = super::measured(super::name_of(&id), row);
        // Among names in their fonts 1.x has each option laid out by itself.
        match self.options.iter().any(|option| option.font.is_some()) {
            true => super::isolated(row).into_any_element(),
            false => row.into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices(names: &[&str]) -> Vec<Choice> {
        let choice = |name: &&str| Choice::new(name.to_lowercase(), name.to_string());
        names.iter().map(choice).collect()
    }

    fn names(options: &[Choice]) -> Vec<String> {
        options
            .iter()
            .map(|option| option.name.to_string())
            .collect()
    }

    #[test]
    fn a_filter_puts_names_that_start_with_it_first() {
        let options = choices(&["Fira Code", "Cascadia Code", "Geist Mono", "Code New Roman"]);
        assert_eq!(
            names(&listed(&options, " code ", None)),
            ["Code New Roman", "Fira Code", "Cascadia Code"]
        );
        assert_eq!(listed(&options, "", None).len(), 4);
        assert!(listed(&options, "serif", None).is_empty());
        let typed: Typed = Rc::new(|text| Some(Choice::new(text.to_string(), text.to_string())));
        assert_eq!(names(&listed(&options, "Serif", Some(&typed))), ["Serif"]);
        // A name an option has stands for that option alone.
        assert_eq!(
            names(&listed(&options, "geist mono", Some(&typed))),
            ["Geist Mono"]
        );
        // Those in groups stay in them.
        let group = |(at, choice): (usize, Choice)| choice.group(if at < 2 { "A" } else { "B" });
        let grouped: Vec<Choice> = options.into_iter().enumerate().map(group).collect();
        assert_eq!(
            names(&listed(&grouped, "code", None)),
            ["Fira Code", "Cascadia Code", "Code New Roman"]
        );
    }

    #[test]
    fn keys_step_through_a_list_and_stop_at_its_ends() {
        assert_eq!(stepped("down", 0, 3), Some(1));
        assert_eq!(stepped("down", 2, 3), Some(2));
        assert_eq!(stepped("up", 0, 3), Some(0));
        assert_eq!(stepped("end", 0, 3), Some(2));
        assert_eq!(stepped("pagedown", 1, 30), Some(9));
        assert_eq!(stepped("down", 0, 0), None);
        assert_eq!(stepped("x", 0, 3), None);
    }
}
