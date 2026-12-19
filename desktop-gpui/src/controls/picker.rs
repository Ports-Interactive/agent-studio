//! A combobox with a GPUI text input and virtualized options. The application
//! receives the stable ID of the choice, independently of its current label.
use super::{
    model::{Options, Typed},
    *,
};
use std::{cell::Cell, ops::Range, rc::Rc};

pub struct Picked {
    pub id: SharedString,
}
pub struct Opened;
pub struct FooterPressed;
impl EventEmitter<Picked> for Picker {}
impl EventEmitter<Opened> for Picker {}
impl EventEmitter<FooterPressed> for Picker {}

type Trigger = Rc<dyn Fn(Option<&Choice>, bool, bool) -> AnyElement>;
type Inspect = Rc<dyn Fn(usize, &Choice) -> AnyElement>;
type Leading = Rc<dyn Fn(&Choice) -> AnyElement>;
type Aside = Rc<dyn Fn(&Choice, bool, bool, &App) -> (AnyElement, Option<SharedString>)>;

pub struct Picker {
    label: SharedString,
    placeholder: SharedString,
    heading: SharedString,
    caption: Option<SharedString>,
    empty: SharedString,
    options: Options,
    search: Entity<InputState>,
    query: SharedString,
    typeahead: String,
    searched_at: Option<Instant>,
    entrance: PickerFade,
    typed: Option<Typed>,
    leading: Option<Leading>,
    trigger: Option<Trigger>,
    aside: Option<(f32, Aside)>,
    aside_height: f32,
    field: bool,
    searchable: bool,
    icon_only: bool,
    compact_size: Option<Size<Pixels>>,
    inspect: Option<Inspect>,
    align_end: bool,
    fallback: bool,
    disabled: bool,
    accent: bool,
    wide: f32,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    footer: Option<SharedString>,
    footer_checked: Option<bool>,
    tooltip: Option<SharedString>,
    footer_focus: FocusHandle,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    keys: Option<Subscription>,
    completion: Option<WeakEntity<TextareaState>>,
    suggesting: bool,
}

impl Picker {
    pub fn new(label: impl Into<SharedString>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let label = label.into();
        let search = cx.new(|cx| InputState::new(w, cx));
        cx.subscribe_in(&search, w, |s, _, event: &InputEvent, w, cx| {
            if !s.is_open() {
                return;
            }
            match event {
                InputEvent::Change => {
                    let value = s.search.read(cx).value();
                    if value != s.query {
                        s.query = value;
                        s.refilter(None);
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } if !s.search.read(cx).is_composing() => {
                    w.prevent_default();
                    cx.stop_propagation();
                    s.confirm(w, cx);
                }
                _ => {}
            }
        })
        .detach();
        Self {
            placeholder: label.clone(),
            heading: "Search".into(),
            caption: None,
            label,
            empty: "No matches".into(),
            options: Default::default(),
            search,
            query: SharedString::default(),
            typeahead: String::new(),
            searched_at: None,
            entrance: PickerFade::default(),
            typed: None,
            leading: None,
            trigger: None,
            aside: None,
            aside_height: 21.,
            field: false,
            searchable: false,
            icon_only: false,
            compact_size: None,
            inspect: None,
            align_end: false,
            disabled: false,
            accent: false,
            fallback: true,
            wide: 240.,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            footer: None,
            footer_checked: None,
            tooltip: None,
            footer_focus: cx.focus_handle(),
            bounds: Default::default(),
            keys: None,
            completion: None,
            suggesting: false,
        }
    }
    pub fn field(mut self, value: bool) -> Self {
        self.field = value;
        self
    }
    /// Attach to the editor's box instead of rendering a trigger. The editor
    /// keeps focus and its IME. Forward its keys to `handle_key` before
    /// dispatching submit and editing shortcuts.
    pub fn completion(mut self, input: &Entity<TextareaState>) -> Self {
        self.completion = Some(input.downgrade());
        self.fallback = false;
        self
    }
    /// The editor has already filtered and ranked this list. Replace it in
    /// place so a late catalog can preserve the active item by identity.
    pub fn suggestions(
        &mut self,
        heading: impl Into<SharedString>,
        empty: impl Into<SharedString>,
        options: Vec<Choice>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.completion.as_ref().and_then(WeakEntity::upgrade) else {
            return;
        };
        if !editor.focus_handle(cx).is_focused(w) || editor.read(cx).is_composing() {
            self.dismiss(cx);
            return;
        }
        self.label = heading.into();
        self.empty = empty.into();
        self.set_options(options, "", cx);
        self.show(w, cx);
    }
    pub fn searchable(mut self, value: bool) -> Self {
        self.searchable = value;
        self
    }
    pub fn icon_only(mut self, value: bool) -> Self {
        self.icon_only = value;
        self
    }
    pub fn align_end(mut self, value: bool) -> Self {
        self.align_end = value;
        self
    }
    pub fn fallback_to_first(mut self, value: bool) -> Self {
        self.fallback = value;
        self
    }
    pub fn width(mut self, value: f32) -> Self {
        self.wide = value.max(1.);
        self
    }
    pub fn heading(mut self, value: impl Into<SharedString>) -> Self {
        self.heading = value.into();
        self
    }
    /// Optional heading above a non-searchable list, e.g. Choose model.
    pub fn caption(mut self, value: impl Into<SharedString>) -> Self {
        self.caption = Some(value.into());
        self
    }
    pub fn placeholder(mut self, value: impl Into<SharedString>) -> Self {
        self.placeholder = value.into();
        self
    }
    pub fn empty_message(mut self, value: impl Into<SharedString>) -> Self {
        self.empty = value.into();
        self
    }
    /// Allow the caller to validate a new value when no option exactly matches.
    pub fn typed(mut self, f: impl Fn(&str) -> Option<Choice> + 'static) -> Self {
        self.typed = Some(Rc::new(f));
        self
    }
    /// Supply custom contents, e.g. the selected model's print and version.
    pub fn render_trigger(
        mut self,
        f: impl Fn(Option<&Choice>, bool) -> AnyElement + 'static,
    ) -> Self {
        self.trigger = Some(Rc::new(move |choice, open, _| f(choice, open)));
        self
    }
    /// Adapt the face without losing focus, filtering or keyboard selection.
    /// The final argument tells the renderer when only an icon fits.
    pub fn render_adaptive_trigger(
        mut self,
        f: impl Fn(Option<&Choice>, bool, bool) -> AnyElement + 'static,
    ) -> Self {
        self.trigger = Some(Rc::new(f));
        self
    }
    /// Optional geometry-only child, for pointer tests of virtualized rows.
    pub fn inspect_options(mut self, f: impl Fn(usize, &Choice) -> AnyElement + 'static) -> Self {
        self.inspect = Some(Rc::new(f));
        self
    }
    pub fn render_leading(mut self, f: impl Fn(&Choice) -> AnyElement + 'static) -> Self {
        self.leading = Some(Rc::new(f));
        self
    }
    /// The second argument tells the renderer whether the aside sits below
    /// the name. Its row should fit in one text line.
    pub fn render_aside(
        self,
        width: f32,
        f: impl Fn(&Choice, bool) -> AnyElement + 'static,
    ) -> Self {
        self.render_described_aside(width, move |c, stacked, _, _| (f(c, stacked), None))
    }
    /// Compute both the visible aside and its accessible description once
    /// per rendered option. A reading can change while keyboard focus is on
    /// a different option without replacing the list or its active row.
    /// The flags report stacked layout and the current keyboard highlight.
    pub fn render_described_aside(
        mut self,
        width: f32,
        f: impl Fn(&Choice, bool, bool, &App) -> (AnyElement, Option<SharedString>) + 'static,
    ) -> Self {
        self.aside = Some((width.max(1.), Rc::new(f)));
        self
    }
    pub fn set_footer(&mut self, footer: Option<SharedString>, cx: &mut Context<Self>) {
        if self.footer != footer || self.footer_checked.is_some() {
            self.footer = footer;
            self.footer_checked = None;
            cx.notify();
        }
    }
    /// The caller owns the value and receives FooterPressed on activation.
    /// Keep the options open when this independent choice changes.
    pub fn set_footer_toggle(
        &mut self,
        name: impl Into<SharedString>,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        let name = Some(name.into());
        if self.footer != name || self.footer_checked != Some(checked) {
            self.footer = name;
            self.footer_checked = Some(checked);
            cx.notify();
        }
    }
    /// Pass the icon's hit-target size in compact layouts. None restores the
    /// normal label and natural width on a larger display.
    pub fn set_compact_size(&mut self, size: Option<Size<Pixels>>, cx: &mut Context<Self>) {
        if self.compact_size != size || self.icon_only != size.is_some() {
            self.compact_size = size;
            self.icon_only = size.is_some();
            cx.notify();
        }
    }
    pub fn set_tooltip(&mut self, tooltip: Option<SharedString>, cx: &mut Context<Self>) {
        if self.tooltip != tooltip {
            self.tooltip = tooltip;
            cx.notify();
        }
    }
    /// Preserve focus and keyboard selection as readings arrive. A zero-width
    /// aside hides it. The height also reserves its row below a narrow label.
    pub fn set_aside_size(&mut self, area: Size<f32>, menu_width: f32, cx: &mut Context<Self>) {
        let Some((width, _)) = self.aside.as_mut() else {
            return;
        };
        let width_new = area.width.max(0.);
        let height = area.height.max(1.);
        let wide = menu_width.max(1.);
        if (*width, self.aside_height, self.wide) != (width_new, height, wide) {
            *width = width_new;
            self.aside_height = height;
            self.wide = wide;
            cx.notify();
        }
    }
    pub fn set_placeholder(&mut self, value: impl Into<SharedString>, cx: &mut Context<Self>) {
        let value = value.into();
        if self.placeholder != value {
            self.placeholder = value;
            cx.notify();
        }
    }
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        if self.disabled != disabled {
            self.disabled = disabled;
            if disabled {
                self.dismiss(cx);
            }
            cx.notify();
        }
    }
    pub fn set_accent(&mut self, accent: bool, cx: &mut Context<Self>) {
        if self.accent != accent {
            self.accent = accent;
            cx.notify();
        }
    }
    pub fn set_options(&mut self, options: Vec<Choice>, selected: &str, cx: &mut Context<Self>) {
        let previous = self
            .is_open()
            .then(|| self.options.current().map(|c| c.id.clone()))
            .flatten();
        self.options.set(options, selected, self.fallback);
        if self.is_open() {
            self.refilter(previous.as_deref());
        }
        cx.notify();
    }
    pub fn set_selected(&mut self, id: &str, cx: &mut Context<Self>) {
        self.options.select(id, self.fallback);
        if self.is_open() {
            self.refilter(Some(id));
        }
        cx.notify();
    }
    pub fn selected(&self) -> Option<&Choice> {
        self.options.selected.as_ref()
    }
    pub(crate) fn open_opacity(&self) -> f32 {
        if self.is_open() {
            self.entrance.alpha()
        } else {
            1.
        }
    }
    pub fn is_open(&self) -> bool {
        self.keys.is_some() || self.suggesting
    }
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }
    fn refilter(&mut self, id: Option<&str>) {
        self.options.filter(&self.query, self.typed.as_ref(), id);
        self.reveal()
    }
    fn reveal(&self) {
        if let Some(index) = self.options.highlight {
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }
    pub fn show(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || self.is_open() {
            return;
        }
        self.entrance.begin(!cx.reduce_motion());
        self.query = SharedString::default();
        self.typeahead.clear();
        self.searched_at = None;
        self.scroll = UniformListScrollHandle::new();
        let id = self.selected().map(|c| c.id.clone());
        self.refilter(id.as_deref());
        if self.completion.is_some() {
            self.suggesting = true;
            cx.emit(Opened);
            cx.notify();
            return;
        }
        self.focus.focus(w, cx);
        if self.searchable {
            self.search.update(cx, |input, cx| {
                input.set_placeholder(self.heading.clone(), w, cx);
                input.set_value("", w, cx);
                // A tap opens the choices without summoning the touch keyboard.
                if !touch_controls() {
                    input.focus(w, cx);
                }
            });
        }
        let picker = cx.weak_entity();
        let id = w.window_handle().window_id();
        self.keys = Some(cx.intercept_keystrokes(move |event, w, cx| {
            if w.window_handle().window_id() == id && !w.default_prevented() {
                let _ = picker.update(cx, |s, cx| s.handle_key(&event.keystroke, w, cx));
            }
        }));
        cx.emit(Opened);
        cx.notify();
    }
    /// Close without restoring focus, e.g. on navigation or an outside click.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.keys.take().is_some() || std::mem::take(&mut self.suggesting) {
            cx.notify();
        }
    }
    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(cx);
        if self.completion.is_none() {
            self.focus.focus(w, cx);
        }
    }
    fn choose(&mut self, at: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() || self.disabled {
            return;
        }
        let Some(choice) = self.options.get(at).filter(|c| !c.disabled).cloned() else {
            return;
        };
        let id = choice.id.clone();
        self.options.selected = Some(choice);
        self.close(w, cx);
        cx.emit(Picked { id });
    }
    fn confirm(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.options.highlight {
            self.choose(index, w, cx);
        }
    }
    fn move_to_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.searchable {
            self.search.update(cx, |d, cx| d.focus(w, cx));
        } else {
            self.focus.focus(w, cx);
        }
    }
    /// Only needed by callers that intercept shortcuts before GPUI can
    /// deliver them. An ordinary picker handles its keys while open.
    pub fn handle_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) -> bool {
        // GPUI's keystroke heuristic reports Enter and Tab on the web as a
        // pending IME because neither has a key_char. The input itself knows
        // whether composition is active. Confirm before GPUI turns the same
        // Enter into a click on the newly focused trigger.
        if self.disabled
            || self.search.read(cx).is_composing()
            || k.modifiers.control
            || k.modifiers.platform
            || k.modifiers.alt
        {
            return false;
        }
        let key = k.key.as_str();
        let was_open = self.is_open();
        if let Some(input) = &self.completion {
            if !was_open || k.modifiers.shift {
                return false;
            }
            let Some(editor) = input.upgrade() else {
                self.dismiss(cx);
                return false;
            };
            if !editor.focus_handle(cx).is_focused(w) || editor.read(cx).is_composing() {
                self.dismiss(cx);
                return false;
            }
            match key {
                "escape" => self.dismiss(cx),
                "enter" | "tab" => self.confirm(w, cx),
                "up" | "down" | "pageup" | "pagedown" => {
                    self.options.step(key);
                    self.reveal();
                    cx.notify();
                }
                // Horizontal arrows, Home/End and ordinary typing belong
                // to the editor. Caret changes will supply a fresh query.
                _ => return false,
            }
            w.prevent_default();
            cx.stop_propagation();
            return true;
        }
        let in_search = self.searchable && self.search.read(cx).focus_handle(cx).is_focused(w);
        let in_footer = self.footer_focus.is_focused(w);
        if !was_open && !self.focus.is_focused(w) {
            return false;
        }
        match key {
            "escape" if was_open => self.close(w, cx),
            "tab" if was_open => {
                if self.footer.is_some() && !in_footer && !k.modifiers.shift {
                    self.footer_focus.focus(w, cx);
                } else if in_footer && k.modifiers.shift {
                    self.move_to_search(w, cx);
                } else {
                    self.close(w, cx);
                    if k.modifiers.shift {
                        w.focus_prev(cx);
                    } else {
                        w.focus_next(cx);
                    }
                }
            }
            "space" | "enter" if in_footer && self.footer_checked.is_some() => {
                cx.emit(FooterPressed);
            }
            _ if in_footer => return false,
            "enter" if was_open => self.confirm(w, cx),
            "space" if was_open && !in_search => self.confirm(w, cx),
            "up" | "down" | "home" | "end" | "pageup" | "pagedown" => {
                if in_search && matches!(key, "home" | "end") {
                    return false;
                }
                if !was_open {
                    self.show(w, cx);
                }
                if was_open || matches!(key, "home" | "end") {
                    self.options.step(key);
                    self.reveal();
                    cx.notify();
                }
            }
            _ if !in_search
                && k.key_char
                    .as_ref()
                    .is_some_and(|ch| ch.chars().count() == 1 && ch.trim() != "") =>
            {
                let value = k.key_char.as_deref().unwrap_or_default();
                if !was_open {
                    self.show(w, cx);
                }
                if self.searchable {
                    let text = format!("{}{value}", self.query);
                    self.search.update(cx, |d, cx| {
                        d.set_value(text, w, cx);
                        d.focus(w, cx);
                    });
                } else {
                    let now = Instant::now();
                    if self.searched_at.is_none_or(|old| {
                        now.saturating_duration_since(old) >= Duration::from_millis(700)
                    }) {
                        self.typeahead.clear();
                    }
                    self.searched_at = Some(now);
                    self.typeahead.push_str(&value.to_lowercase());
                    self.options.typeahead(&self.typeahead);
                    self.reveal();
                    cx.notify();
                }
            }
            _ => return false,
        }
        w.prevent_default();
        cx.stop_propagation();
        true
    }
    fn prefix(&self, c: &Choice) -> Option<AnyElement> {
        if let Some(renderer) = self.leading.as_ref() {
            return Some(renderer(c));
        }
        let p = palette();
        let tint = c.color.unwrap_or(p.muted);
        if let Some(glyph) = c.icon {
            return Some(icon(glyph, 15., tint).into_any_element());
        }
        if let Some(mark) = c.mark.as_ref() {
            return Some(
                center()
                    .size(control_px(21.))
                    .rounded(radius(6.))
                    .bg(rgba((tint << 8) | 36))
                    .flex_none()
                    .child(title(mark.clone(), 11., tint))
                    .into_any_element(),
            );
        }
        c.color.map(|rgb_value| {
            div()
                .size(control_px(9.))
                .rounded_full()
                .flex_none()
                .bg(rgb(rgb_value))
                .into_any_element()
        })
    }
    fn trigger(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let name = self
            .selected()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| self.placeholder.clone());
        let open = self.is_open();
        // A field keeps its input color on hover. Register only one hover
        // refinement, as GPUI rejects a second one on the same element.
        let base = if self.field {
            button_base("trigger", self.label.clone())
                .w_full()
                .justify_start()
                .border_1()
                .border_color(rgba(token_rgba(if open {
                    "accent-border"
                } else {
                    "border-strong"
                })))
                .bg(rgba(token_rgba("input-bg")))
                .when(!self.disabled && !open, |d| {
                    d.hover(|s| s.border_color(rgba(token_rgba("border-hover"))))
                })
                .when(open, |d| {
                    d.shadow(vec![BoxShadow {
                        color: rgba(token_rgba("focus-glow")).into(),
                        offset: Point::default(),
                        blur_radius: px(0.),
                        spread_radius: zoom_px(3.),
                        inset: false,
                    }])
                })
        } else {
            command("trigger", self.label.clone(), ButtonKind::Quiet)
                .when(open, |d| d.bg(rgb(p.fill)))
        };
        let mut trigger = base
            .role(Role::ComboBox)
            .track_focus(&self.focus)
            .aria_value(name.clone())
            .aria_expanded(open)
            .tab_stop(!self.disabled)
            .aria_disabled(self.disabled)
            .h(if self.field && !touch_controls() {
                control_px(36.)
            } else {
                button_height()
            })
            .gap(zoom_px(7.))
            .relative()
            .when(self.accent, |d| d.bg(rgba(token_rgba("accent-soft"))))
            .map(|d| {
                if self.icon_only {
                    d.w(button_height()).justify_center()
                } else if self.field {
                    d.pl(zoom_px(12.)).pr(zoom_px(10.))
                } else {
                    d.pl(zoom_px(9.)).pr(zoom_px(7.))
                }
            });
        if let Some(size) = self.compact_size {
            trigger = trigger.w(size.width).h(size.height);
        }
        if let Some(render) = self.trigger.as_ref() {
            trigger = trigger.child(render(self.selected(), open, self.icon_only));
        } else {
            let prefix = self.selected().and_then(|choice| self.prefix(choice));
            let show_text = !self.icon_only || prefix.is_none();
            trigger = trigger.children(prefix);
            if show_text {
                trigger = trigger.child(
                    label(
                        name.clone(),
                        if self.field { 13. } else { 12. },
                        if self.accent { p.accent_text } else { p.txt },
                    )
                    .min_w_0()
                    .truncate()
                    .when(self.field, |d| d.flex_1()),
                );
            }
            if !self.icon_only {
                trigger = trigger.child(icon(
                    if open { "chevron-up" } else { "chevron-down" },
                    15.,
                    p.dim,
                ));
            }
        }
        // A stationary pointer over the trigger must not cover the open menu.
        if !open && (self.icon_only || self.tooltip.is_some()) {
            let tip = if let Some(tooltip) = &self.tooltip {
                tooltip.clone()
            } else if self.label == name {
                self.label.clone()
            } else {
                format!("{} · {name}", self.label).into()
            };
            trigger = trigger.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx));
        }
        let b = self.bounds.clone();
        trigger = trigger.child(
            canvas(
                move |at, w, _| {
                    let previous = b.replace(at);
                    if open && previous != at {
                        w.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
        if self.disabled {
            return trigger
                .opacity(0.62)
                .cursor_default()
                .aria_description("Unavailable");
        }
        trigger
            .on_click(cx.listener(|s, _, w, cx| {
                if s.is_open() {
                    s.close(w, cx);
                } else {
                    s.show(w, cx);
                }
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if !s.is_open() {
                    s.handle_key(&e.keystroke, w, cx);
                }
            }))
    }
    fn option(
        &self,
        index: usize,
        height: Pixels,
        stacked: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let c = self.options.get(index).expect("visible option");
        let selected = self.selected().is_some_and(|choice| choice.id == c.id);
        let active = self.options.highlight == Some(index);
        let p = palette();
        let tint = if selected { p.accent_text } else { p.txt };
        let detail = if c.attention { p.orange } else { p.muted };
        let mut body = col().flex_1().min_w_0().child(
            label(c.name.clone(), 13., tint)
                .w_full()
                .truncate()
                .when_some(c.font.clone(), |d, font| d.font_family(font)),
        );
        if let Some(info) = &c.detail {
            body = body.child(label(info.clone(), 11.5, detail).w_full().truncate());
        }
        let mut line = row()
            .w_full()
            .gap(zoom_px(8.))
            .children(self.prefix(c))
            .child(body);
        let mut below = None;
        let mut description = c.detail.clone();
        if let Some((width, aside)) = &self.aside
            && *width > 0.
        {
            let (rendered, note) = aside(c, stacked, active, cx);
            if let Some(note) = note {
                description = Some(match description {
                    Some(detail) => format!("{detail} {note}").into(),
                    None => note,
                });
            }
            if stacked {
                below = Some(rendered);
            } else {
                line = line.child(div().w(ui_px(*width)).min_w_0().child(rendered));
            }
        }
        line = line.child(
            center()
                .size(control_px(16.))
                .flex_none()
                .when(selected, |d| d.child(icon("check", 15., p.accent_strong))),
        );
        let mut item = col()
            .id(("option", index))
            .role(Role::ListBoxOption)
            .aria_label(c.name.clone())
            .aria_position_in_set(index + 1)
            .aria_size_of_set(self.options.len())
            .aria_selected(selected)
            .when(active, |d| d.aria_active_descendant().bg(rgb(p.fill)))
            .when_some(description, |d, n| d.aria_description(n))
            .justify_center()
            .h(height)
            .w_full()
            .px(zoom_px(9.))
            .rounded(radius(6.))
            .when_some(self.inspect.as_ref(), |d, probe| {
                d.relative().child(probe(index, c))
            })
            .child(line)
            .children(below);
        if let Some(title) = c.title.as_ref().filter(|t| **t != c.name).cloned() {
            item = item.tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx));
        }
        if c.disabled {
            return item.aria_disabled(true).opacity(0.45);
        }
        let expected = c.id.clone();
        item.cursor_pointer()
            .when(self.completion.is_some(), |item| {
                item.on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            })
            .on_mouse_move(cx.listener(move |s, _, _, cx| {
                if s.options.highlight != Some(index) {
                    s.options.highlight = Some(index);
                    cx.notify();
                }
            }))
            .active(|d| d.bg(rgba(palette().active)))
            .on_click(cx.listener(move |s, _, w, cx| {
                if s.options.get(index).is_some_and(|item| item.id == expected) {
                    s.choose(index, w, cx);
                }
                cx.stop_propagation();
            }))
    }
    fn popover(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let p = palette();
        let bounds = self.bounds.get();
        let visible = w.fully_visible_bounds();
        let margin = zoom_px(8.)
            .min(visible.size.width * 0.1)
            .min(visible.size.height * 0.1);
        let start = visible.origin + point(margin, margin);
        let end = visible.bottom_right() - point(margin, margin);
        let width = ui_px(self.wide)
            .max(if self.suggesting {
                px(0.)
            } else {
                bounds.size.width
            })
            .min(end.x - start.x)
            .max(px(1.));
        let stacked = self
            .aside
            .as_ref()
            .is_some_and(|(need, _)| *need > 0. && width < ui_px(*need + 211.));
        let gap = zoom_px(5.);
        let pad = zoom_px(6.);
        let chrome = pad * 2.
            + px(2.)
            + if self.searchable {
                button_height() + gap
            } else if self.suggesting || self.caption.is_some() {
                ui_px(22.) + gap
            } else {
                px(0.)
            }
            + if self.footer.is_some() {
                button_height() + gap
            } else {
                px(0.)
            };
        let row_height = ui_px(if self.options.has_details() { 46. } else { 32. });
        let row_height = if stacked {
            row_height + ui_px(self.aside_height)
        } else if self.aside.as_ref().is_some_and(|(width, _)| *width > 0.) {
            row_height.max(ui_px(self.aside_height + 8.))
        } else {
            row_height
        }
        .max(button_height());
        let row_height = if self.caption.is_some() {
            row_height.max(control_px(if touch_controls() { 48. } else { 38. }))
        } else {
            row_height
        };
        let count = self.options.len();
        let desired = (row_height * count.max(1) as f32).min(ui_px(340.).max(row_height));
        let above = (bounds.top() - gap - start.y).max(px(0.));
        let below = (end.y - bounds.bottom() - gap).max(px(0.));
        let enough = above.max(below) >= chrome + row_height;
        let available = if enough {
            above.max(below)
        } else {
            end.y - start.y
        };
        let rows = (available - chrome).max(px(1.)).min(desired);
        let height = (chrome + rows).min(available).max(px(1.));
        let x = if self.align_end {
            bounds.right() - width
        } else {
            bounds.left()
        };
        let y = if !enough {
            start.y
        } else if (self.suggesting && above >= height) || (below < height && above > below) {
            bounds.top() - gap - height
        } else {
            bounds.bottom() + gap
        };
        let at = point(
            x.clamp(start.x, (end.x - width).max(start.x)),
            y.clamp(start.y, (end.y - height).max(start.y)),
        );
        let mut popup = col()
            .id("picker-menu")
            .w(width)
            .max_h(height)
            .bg(rgb(p.overlay))
            .rounded(radius(10.))
            .shadow_lg()
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .font_family(interface_font())
            .p(pad)
            .gap(gap)
            .occlude()
            .children(super::pan::popover())
            .overflow_y_scroll()
            .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, _, cx| {
                if !s.bounds.get().contains(&e.position) {
                    s.dismiss(cx);
                }
            }));
        if self.suggesting || !self.searchable && self.caption.is_some() {
            let caption = self.caption.as_ref().unwrap_or(&self.label);
            popup = popup.child(
                row()
                    .h(ui_px(22.))
                    .px(zoom_px(9.))
                    .w_full()
                    .flex_none()
                    .child(
                        label(
                            caption.clone(),
                            if self.suggesting { 12. } else { 11. },
                            p.muted,
                        )
                        .truncate(),
                    ),
            );
        } else if self.searchable {
            popup = popup.child(
                row().h(button_height()).flex_none().w_full().child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.search)
                            .aria_label(self.heading.clone())
                            .with_size(ControlSize::Size(ui_px(15.))),
                    ),
                ),
            );
        }
        let mut list = div()
            .id("picker-list")
            .role(Role::ListBox)
            .aria_label(self.label.clone())
            .relative()
            .w_full()
            .h(rows)
            .flex_none()
            .overflow_hidden();
        if count == 0 {
            list = list.child(
                center()
                    .size_full()
                    .child(label(self.empty.clone(), 12., p.muted)),
            );
        } else {
            let items = uniform_list(
                "picker-items",
                count,
                cx.processor(move |s, range: Range<usize>, _, cx| {
                    range
                        .map(|i| s.option(i, row_height, stacked, cx))
                        .collect()
                }),
            )
            .size_full()
            .track_scroll(&self.scroll);
            list = list
                .child(items)
                .child(base::Scrollbar::vertical(&self.scroll));
        }
        popup = popup.child(list);
        if let Some(name) = &self.footer {
            let control = if let Some(checked) = self.footer_checked {
                command("picker-footer", name.clone(), ButtonKind::Quiet)
                    .role(Role::CheckBox)
                    .aria_toggled(if checked {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .justify_start()
                    .min_h(button_height())
                    .px(zoom_px(8.))
                    .gap(zoom_px(9.))
                    .child(
                        center()
                            .size(control_px(16.))
                            .flex_none()
                            .rounded(radius(4.))
                            .border_1()
                            .border_color(rgb(if checked { p.accent_strong } else { p.dim }))
                            .when(checked, |d| {
                                d.bg(rgb(p.accent)).child(icon("check", 13., p.accent_fg))
                            }),
                    )
                    .child(label(name.clone(), 13., p.sub).flex_1().min_w_0())
            } else {
                text_button("picker-footer", name.clone(), ButtonKind::Quiet)
            };
            popup = popup.child(
                control
                    .w_full()
                    .track_focus(&self.footer_focus)
                    .flex_none()
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(FooterPressed);
                        cx.stop_propagation();
                    })),
            );
        }
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(margin)
                .child(self.entrance.paint(popup, cx)),
        )
        .with_priority(2)
    }
}
impl Render for Picker {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.completion.is_some() {
            let open = self.is_open();
            let bounds = self.bounds.clone();
            let measured = bounds.get().size.width > px(0.);
            return div()
                .absolute()
                .inset_0()
                .child(
                    canvas(
                        move |at, w, _| {
                            if bounds.replace(at) != at && open {
                                w.request_animation_frame();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .when(open && measured, |d| d.child(self.popover(w, cx)));
        }
        // The Device fonts footer disappears once its permission request
        // succeeds. Keep the open picker keyboard-operable without focusing
        // its search input and summoning the touch keyboard.
        if self.is_open() && self.footer.is_none() && self.footer_focus.is_focused(w) {
            self.focus.focus(w, cx);
        }
        div()
            .min_w_0()
            .relative()
            .when(self.field, |d| d.w_full())
            .child(self.trigger(cx))
            .when(self.is_open(), |d| d.child(self.popover(w, cx)))
    }
}
