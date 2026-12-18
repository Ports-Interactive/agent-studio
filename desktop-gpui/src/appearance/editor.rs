//! Interaction and focus for the Appearance section, independent of whether
//! settings is the active page or the standalone desktop dialog.
use super::{
    colors::{Color, Hsv},
    settings::{Number, Preference, Role as TextRole, Settings},
    themes::{Look, Mode, Theme},
    *,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) enum Editor {
    Name,
    Import,
    ConfirmDelete,
    Number(Number),
    Color(&'static str, Hsv),
    Font(TextRole),
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Track {
    Pad,
    Hue,
    Contrast,
}
#[derive(Clone)]
pub(super) enum Change {
    Preference(Preference),
    Theme(Mode, String),
    Copy,
    Duplicate,
    Delete,
    Edit(Editor),
    Save,
    Close,
    More,
    Reset(&'static str),
    Color(Color),
    #[cfg(target_family = "wasm")]
    Dropper,
    Font(TextRole, String),
    #[cfg(target_family = "wasm")]
    List,
    Step(Number, i8),
    Ligatures,
    Sidebar,
    Motion,
    ResetText,
    ResetLayout,
    Width(f64),
    Corners(f64),
    Meters(MeterStyle),
}

pub(crate) struct Appearance {
    #[cfg(windows)]
    chrome: device::Chrome,
    pub(super) settings: Settings,
    pub(super) mode: Preference,
    pub(super) os: (bool, bool),
    pub(super) fonts: fonts::Book,
    pub(super) input: Entity<InputState>,
    pub(super) paste: Entity<TextareaState>,
    pub(super) editor: Option<Editor>,
    pub(super) error: Option<&'static str>,
    pub(super) more: bool,
    pub(super) shown: BTreeMap<&'static str, u32>,
    pub(super) anchor: Point<Pixels>,
    pub(super) drag: Option<(Track, Bounds<Pixels>)>,
    pub(super) scroll: ScrollHandle,
    pub(super) sample_top: std::rc::Rc<std::cell::Cell<Pixels>>,
    pub(super) popup_scroll: ScrollHandle,
    pub(super) font_index: usize,
    pub(super) focus: FocusHandle,
    pub(super) popup_focus: FocusHandle,
    pub(super) pad_focus: FocusHandle,
    pub(super) previous: Option<FocusHandle>,
}
impl Appearance {
    pub(crate) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let saved = device::load();
        let input = cx.new(|cx| InputState::new(w, cx));
        let paste = cx.new(|cx| {
            TextareaState::new(w, cx)
                .auto_grow(4, 9)
                .placeholder("Paste a copied theme")
                .submit_on_enter(false)
        });
        cx.subscribe_in(&input, w, |s, _, event: &InputEvent, w, cx| match event {
            InputEvent::PressEnter { .. } => s.change_appearance(Change::Save, w, cx),
            InputEvent::Change => {
                s.look.error = None;
                let text = s.look.input.read(cx).value();
                match s.look.editor {
                    Some(Editor::Font(_)) => {
                        s.look.font_index = 0;
                        s.look.popup_scroll.scroll_to_item(0);
                    }
                    Some(Editor::Color(key, hsv)) => {
                        if text.trim().trim_start_matches('#').len() == 6
                            && let Some(color) = Color::parse(&text)
                            && color.rgb() != hsv.color().rgb()
                        {
                            s.set_swatch(key, hsv, color);
                            s.commit_appearance(cx);
                        }
                    }
                    _ => {}
                }
                cx.notify();
            }
            InputEvent::Blur => {
                if let Some(Editor::Color(key, hsv)) = s.look.editor
                    && let Some(color) = Color::parse(&s.look.input.read(cx).value())
                    && color.rgb() != hsv.color().rgb()
                {
                    s.set_swatch(key, hsv, color);
                    s.commit_appearance(cx);
                }
            }
            _ => {}
        })
        .detach();
        cx.subscribe(&paste, |s, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                s.look.error = None;
                cx.notify();
            }
        })
        .detach();
        device::watch(w, cx);
        Self {
            #[cfg(windows)]
            chrome: device::Chrome::new(w),
            settings: saved.settings,
            mode: saved.mode,
            os: device::os(cx),
            fonts: Default::default(),
            input,
            paste,
            editor: None,
            error: None,
            more: false,
            shown: BTreeMap::new(),
            anchor: Point::default(),
            drag: None,
            scroll: ScrollHandle::new(),
            sample_top: Default::default(),
            popup_scroll: ScrollHandle::new(),
            font_index: 0,
            focus: cx.focus_handle(),
            popup_focus: cx.focus_handle(),
            pad_focus: cx.focus_handle(),
            previous: None,
        }
    }
    pub(super) fn current(&self) -> Mode {
        self.mode.resolve(self.os.0)
    }
    pub(super) fn theme(&self) -> &Theme {
        self.settings.theme(self.current())
    }
    pub(super) fn specified(&self, key: &str) -> Color {
        self.theme()
            .colors
            .get(key)
            .copied()
            .unwrap_or_else(|| Color::from_rgb(self.shown[key]))
    }
    pub(super) fn reset(&self, key: &str) -> Option<Option<Color>> {
        let selected = self.theme();
        let original = selected.origin().and_then(|t| t.colors.get(key)).copied();
        let now = selected.colors.get(key).copied();
        (now != original && (original.is_some() || themes::KEYS[3..].contains(&key)))
            .then_some(original)
    }
    pub(super) fn matches<'a>(&'a self, role: TextRole, cx: &App) -> Vec<(&'a str, &'a str)> {
        let search = self.input.read(cx).value().trim().to_lowercase();
        self.fonts
            .choices(role)
            .into_iter()
            .filter(|(family, name)| {
                search.is_empty()
                    || name.to_lowercase().contains(&search)
                    || family.to_lowercase().contains(&search)
            })
            .collect()
    }
    pub(crate) fn sidebar_motion(&self) -> bool {
        self.settings.animations && self.settings.sidebar_motion && !self.os.1
    }
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn meters(&self) -> MeterStyle {
        self.settings.meters
    }
}

impl Studio {
    pub(crate) fn zoom_step(&mut self, delta: i8, cx: &mut Context<Self>) {
        if cfg!(target_family = "wasm") {
            Number::Size(TextRole::Chat).step(&mut self.look.settings, delta);
        } else if delta == 0 {
            self.look.settings.zoom = 1.;
        } else {
            Number::Zoom.step(&mut self.look.settings, delta);
        }
        self.commit_appearance(cx);
    }
    pub(crate) fn refresh_appearance(&mut self, cx: &mut Context<Self>) {
        let previous = (
            chat_font(),
            code_font(),
            chat_px(14.),
            code_px(12.5),
            ui_px(13.),
            line_spacing(),
            chat_width(f32::MAX),
            code_features(),
        );
        let view = &mut self.look;
        if view.mode == Preference::System {
            cx.set_window_appearance(None);
        }
        let mode = view.current();
        view.os = device::os(cx);
        if mode != view.current() {
            view.editor = None;
            view.drag = None;
        }
        view.fonts.ensure(&view.settings, cx);
        let fonts = view.fonts.resolve_all(&view.settings);
        let look = Look::new(view.theme());
        view.shown = look.shown.clone();
        self.motion = view.settings.animations && !view.os.1;
        tokens::apply(look, &view.settings, fonts, self.motion, cx);
        device::apply_window(view.mode, cx);
        #[cfg(windows)]
        view.chrome.apply(cx);
        self.accent = palette().accent;
        self.chat_size = f32::from(chat_px(14.));
        let current = (
            chat_font(),
            code_font(),
            chat_px(14.),
            code_px(12.5),
            ui_px(13.),
            line_spacing(),
            chat_width(f32::MAX),
            code_features(),
        );
        if previous != current {
            for chat in &self.chats {
                chat.scroll.remeasure();
            }
        }
        cx.notify();
    }
    pub(super) fn commit_appearance(&mut self, cx: &mut Context<Self>) {
        self.refresh_appearance(cx);
        self.persist_appearance(cx);
    }
    pub(super) fn persist_appearance(&mut self, cx: &mut Context<Self>) {
        if !device::store(self.look.mode, &self.look.settings) {
            self.flash("Could not save appearance", cx);
        }
    }
    pub(crate) fn enter_appearance(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.look.editor = None;
        self.look.error = None;
        self.look.scroll.set_offset(point(px(0.), px(0.)));
        self.look.sample_top.set(px(0.));
        self.look.focus.focus(w, cx);
        cx.notify();
    }
    pub(crate) fn leave_appearance(&mut self, cx: &mut Context<Self>) {
        if self.look.drag.take().is_some() {
            self.persist_appearance(cx);
        }
        self.look.editor = None;
        self.look.previous = None;
        self.look.error = None;
    }
    fn open_editor(&mut self, editor: Editor, w: &mut Window, cx: &mut Context<Self>) {
        let view = &mut self.look;
        view.editor = Some(editor);
        view.previous = w.focused(cx);
        view.error = None;
        view.popup_scroll = ScrollHandle::new();
        let (hint, text) = match editor {
            Editor::Import => {
                view.paste.update(cx, |d, cx| {
                    d.set_value("", w, cx);
                    d.focus(w, cx);
                });
                return;
            }
            Editor::ConfirmDelete => {
                view.popup_focus.focus(w, cx);
                return;
            }
            Editor::Name => ("Theme name", view.theme().name.clone()),
            Editor::Color(key, _) => ("Color", view.specified(key).hex()),
            Editor::Font(role) => {
                #[cfg(not(target_family = "wasm"))]
                view.fonts.list(cx);
                view.font_index = view
                    .fonts
                    .choices(role)
                    .iter()
                    .position(|(key, _)| *key == view.settings.fonts[role as usize])
                    .unwrap_or(0);
                view.popup_scroll.scroll_to_item(view.font_index);
                ("Find a font", String::new())
            }
            Editor::Number(number) => ("Value", number.value(&view.settings).to_string()),
        };
        view.input.update(cx, |d, cx| {
            d.set_placeholder(hint, w, cx);
            d.set_value(text, w, cx);
            if !matches!(editor, Editor::Color(..)) {
                d.focus(w, cx);
                d.select_all(w, cx);
            }
        });
        if matches!(editor, Editor::Color(..)) {
            view.pad_focus.focus(w, cx);
        }
    }
    pub(super) fn close_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.look.drag.take().is_some() {
            self.persist_appearance(cx);
        }
        let view = &mut self.look;
        view.editor = None;
        view.error = None;
        view.previous
            .take()
            .unwrap_or_else(|| view.focus.clone())
            .focus(w, cx);
        cx.notify();
    }
    fn save_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let view = &mut self.look;
        let mode = view.current();
        let text = view.input.read(cx).value();
        match view.editor {
            None => return,
            Some(Editor::Name) => view.settings.rename(mode, &text),
            Some(Editor::Number(number)) => number.typed(&mut view.settings, &text),
            Some(Editor::Import) => {
                let Some(theme) = Theme::import(&view.paste.read(cx).value()) else {
                    view.error = Some("This is not a theme.");
                    cx.notify();
                    return;
                };
                if view.mode != Preference::System {
                    view.mode = Preference::read(theme.mode.name());
                }
                view.settings.add(theme);
            }
            Some(Editor::Font(role)) => {
                let Some(key) = view
                    .matches(role, cx)
                    .get(view.font_index)
                    .map(|row| row.0.to_owned())
                else {
                    return;
                };
                view.fonts.retry(&key, role);
                view.settings.fonts[role as usize] = key;
            }
            Some(Editor::Color(key, hsv)) => {
                let Some(value) = Color::parse(&text) else {
                    view.error = Some("Invalid color");
                    cx.notify();
                    return;
                };
                self.set_swatch(key, hsv, value);
            }
            Some(Editor::ConfirmDelete) => {
                let id = view.theme().id.clone();
                view.settings.remove(&id);
            }
        }
        self.close_editor(w, cx);
        self.commit_appearance(cx);
    }
    fn set_swatch(&mut self, key: &'static str, prior: Hsv, color: Color) {
        let mode = self.look.current();
        let mut hsv = color.hsv();
        if hsv.s == 0. {
            hsv.h = prior.h;
        }
        self.look.editor = Some(Editor::Color(key, hsv));
        if self.look.specified(key).rgb() != color.rgb() {
            self.look
                .settings
                .edit(mode)
                .set_color(key, Some(Color::from_rgb(color.rgb())));
        }
    }
    pub(super) fn change_appearance(
        &mut self,
        change: Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = self.look.current();
        match change {
            Change::Close => {
                self.close_editor(w, cx);
                return;
            }
            Change::Edit(editor) => {
                self.open_editor(editor, w, cx);
                cx.notify();
                return;
            }
            Change::Save => {
                self.save_editor(w, cx);
                return;
            }
            Change::More => {
                self.look.more = !self.look.more;
                cx.notify();
                return;
            }
            Change::Copy => {
                let text = self.look.theme().export();
                #[cfg(not(target_family = "wasm"))]
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.flash("Copied", cx);
                }
                #[cfg(target_family = "wasm")]
                cx.spawn(async move |weak, cx| {
                    let note = if device::copy_theme(&text).await.is_ok() {
                        "Copied"
                    } else {
                        "Could not copy"
                    };
                    let _ = weak.update(cx, |s, cx| s.flash(note, cx));
                })
                .detach();
                return;
            }
            Change::Duplicate => {
                self.look.settings.duplicate(mode);
                self.open_editor(Editor::Name, w, cx);
            }
            Change::Preference(next) => self.look.mode = next,
            Change::Theme(which, id) => self.look.settings.choose(which, &id),
            Change::Delete => {
                self.open_editor(Editor::ConfirmDelete, w, cx);
                cx.notify();
                return;
            }
            Change::Color(value) => {
                if let Some(Editor::Color(key, prior)) = self.look.editor {
                    self.set_swatch(key, prior, value);
                    self.look
                        .input
                        .update(cx, |d, cx| d.set_value(value.hex(), w, cx));
                }
            }
            #[cfg(target_family = "wasm")]
            Change::Dropper => {
                self.pick_from_screen(w, cx);
                return;
            }
            Change::Reset(key) => {
                if let Some(original) = self.look.reset(key) {
                    self.look.settings.edit(mode).set_color(key, original);
                }
                if self.look.editor.is_some() {
                    self.close_editor(w, cx);
                }
            }
            Change::Font(role, key) => {
                self.look.fonts.retry(&key, role);
                self.look.settings.fonts[role as usize] = key;
                self.close_editor(w, cx);
            }
            #[cfg(target_family = "wasm")]
            Change::List => {
                self.look.fonts.list(cx);
                return;
            }
            Change::Step(number, direction) => number.step(&mut self.look.settings, direction),
            Change::Ligatures => self.look.settings.ligatures = !self.look.settings.ligatures,
            Change::Motion => self.look.settings.animations = !self.look.settings.animations,
            Change::Sidebar => {
                self.look.settings.sidebar_motion = !self.look.settings.sidebar_motion
            }
            Change::Width(width) => self.look.settings.chat_width = width,
            Change::Corners(size) => self.look.settings.corners = size,
            Change::Meters(style) => self.look.settings.meters = style,
            Change::ResetText => self.look.settings.reset_text(),
            Change::ResetLayout => self.look.settings.reset_layout(),
        }
        self.commit_appearance(cx);
    }
    /// Return true for any keystroke owned by settings, including typed input
    /// which still needs to reach its GPUI text field.
    pub(crate) fn appearance_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = k.key.as_str();
        if k.modifiers.control && matches!(key, "0" | "=" | "+" | "-") {
            if cfg!(target_family = "wasm") {
                return true;
            }
            self.zoom_step(
                match key {
                    "0" => 0,
                    "-" => -1,
                    _ => 1,
                },
                cx,
            );
        } else if !self
            .menu
            .as_ref()
            .is_some_and(|m| m.which == Popup::Settings)
        {
            return false;
        } else if key == "escape" {
            if self.look.editor.is_none() {
                return false;
            }
            self.close_editor(w, cx);
        } else if k.modifiers.control {
            if key == "," {
                return false;
            }
            if key == "enter" && matches!(self.look.editor, Some(Editor::Import)) {
                self.save_editor(w, cx);
            } else {
                return true;
            }
        } else if key == "tab" {
            let root = if self.look.editor.is_some() {
                &self.look.popup_focus
            } else {
                &self.look.focus
            };
            if k.modifiers.shift {
                w.focus_prev(cx);
            } else {
                w.focus_next(cx);
            }
            if !root.contains_focused(w, cx) {
                root.focus(w, cx);
                w.focus_next(cx);
            }
        } else if let Some(Editor::Font(role)) = self.look.editor
            && matches!(key, "up" | "down" | "home" | "end")
        {
            let n = self.look.matches(role, cx).len();
            if n > 0 {
                let current = self.look.font_index.min(n - 1);
                self.look.font_index = match key {
                    "home" => 0,
                    "end" => n - 1,
                    "up" => (current + n - 1) % n,
                    _ => (current + 1) % n,
                };
                self.look.popup_scroll.scroll_to_item(self.look.font_index);
                cx.notify();
            }
        } else if let Some(Editor::Number(number)) = self.look.editor
            && matches!(key, "up" | "down")
        {
            let mut draft = self.look.settings.clone();
            number.typed(&mut draft, &self.look.input.read(cx).value());
            number.step(&mut draft, if key == "up" { 1 } else { -1 });
            self.look.input.update(cx, |d, cx| {
                d.set_value(number.value(&draft).to_string(), w, cx)
            });
        } else if self.look.editor.is_none() && matches!(key, "pageup" | "pagedown") {
            let scroll = &self.look.scroll;
            let dy = scroll.bounds().size.height * if key == "pageup" { 0.9 } else { -0.9 };
            scroll.set_offset(point(
                px(0.),
                (scroll.offset().y + dy).clamp(-scroll.max_offset().y, px(0.)),
            ));
            cx.notify();
        } else {
            return true;
        }
        cx.stop_propagation();
        w.prevent_default();
        true
    }
}
