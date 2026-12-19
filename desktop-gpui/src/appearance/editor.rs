//! Interaction and focus for the Appearance section, independent of whether
//! settings is the active page or the standalone desktop dialog.
use super::{
    colors::{Color, Hsv},
    settings::{Number, Preference, Role as TextRole, Settings},
    themes::{Look, Mode, Theme},
    *,
};
use crate::controls::{Choice, Picked, Picker};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) enum Editor {
    Name,
    Import,
    ConfirmDelete,
    Number(Number),
    Color(&'static str, Hsv),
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

impl Change {
    // Each radio group owns one durable keyboard stop. Move that stop with
    // its current option instead of leaving the previously selected item
    // focused when the user presses an arrow key.
    pub(super) fn radio_group(&self) -> Option<usize> {
        Some(match self {
            Self::Preference(_) => 0,
            Self::Theme(Mode::Dark, _) => 1,
            Self::Theme(Mode::Light, _) => 2,
            Self::Width(_) => 3,
            Self::Corners(_) => 4,
            Self::Meters(_) => 5,
            _ => return None,
        })
    }
}

pub(crate) struct Appearance {
    /// Parked transcripts compare their last layout on demand. Walking every
    /// open conversation at each typography step would pause the settings UI.
    pub(crate) layout_generation: u64,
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
    pub(super) popup_scroll: ScrollHandle,
    pub(super) editor_fade: crate::controls::PickerFade,
    pub(super) sample_top: std::rc::Rc<std::cell::Cell<Pixels>>,
    pub(super) font_pickers: [Entity<Picker>; 3],
    displayed_fonts: Option<[String; 3]>,
    pub(super) focus: FocusHandle,
    pub(super) popup_focus: FocusHandle,
    pub(super) radio_focus: [FocusHandle; 6],
    pub(super) reveal_radio: std::cell::Cell<Option<usize>>,
    pub(super) track_focus: [FocusHandle; 3],
    pub(super) previous: Option<FocusHandle>,
}
impl Appearance {
    pub(crate) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let saved = device::load();
        let font_pickers = TextRole::ALL.map(|role| {
            let picker = cx.new(|cx| {
                Picker::new(format!("{} font", role.label()), w, cx)
                    .field(true)
                    .searchable(true)
                    .heading("Find a font")
                    .width(280.)
                    .typed(|text| {
                        Some(Choice::new(text.to_owned(), text.to_owned()).detail("Not installed"))
                    })
            });
            cx.subscribe(&picker, move |s, _, event: &Picked, cx| {
                let key = event.id.to_string();
                s.look.fonts.retry(&key, role);
                s.look.settings.fonts[role as usize] = key;
                s.commit_appearance(cx);
            })
            .detach();
            cx.subscribe(&picker, |s, _, _: &crate::controls::Opened, cx| {
                #[cfg(not(target_family = "wasm"))]
                s.look.fonts.list(cx);
                #[cfg(target_family = "wasm")]
                s.look.fonts.request_measured(cx);
            })
            .detach();
            #[cfg(target_family = "wasm")]
            cx.subscribe(&picker, |s, _, _: &crate::controls::FooterPressed, cx| {
                s.look.fonts.list(cx);
                s.look.sync_font_pickers(cx);
            })
            .detach();
            picker
        });
        let input = cx.new(|cx| InputState::new(w, cx));
        let paste = cx.new(|cx| {
            TextareaState::new(w, cx)
                .auto_grow(4, 9)
                .placeholder("Paste a copied theme")
                .submit_on_enter(false)
        });
        cx.subscribe_in(&input, w, |s, _, event: &InputEvent, w, cx| match event {
            InputEvent::PressEnter { .. } => {
                w.prevent_default();
                cx.stop_propagation();
                s.change_appearance(Change::Save, w, cx);
            }
            InputEvent::Change => {
                s.look.error = None;
                let text = s.look.input.read(cx).value();
                if let Some(Editor::Color(key, hsv)) = s.look.editor
                    && text.trim().trim_start_matches('#').len() == 6
                    && let Some(color) = Color::parse(&text)
                    && color.rgb() != hsv.color().rgb()
                {
                    s.set_swatch(key, hsv, color);
                    s.commit_appearance(cx);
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
            layout_generation: 0,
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
            scroll: ScrollHandle::new().with_focus_reveal(zoom_px(5.)),
            popup_scroll: ScrollHandle::new().with_focus_reveal(zoom_px(5.)),
            editor_fade: Default::default(),
            sample_top: Default::default(),
            font_pickers,
            displayed_fonts: None,
            focus: cx.focus_handle(),
            popup_focus: cx.focus_handle(),
            radio_focus: std::array::from_fn(|_| cx.focus_handle().tab_index(0).tab_stop(true)),
            reveal_radio: Default::default(),
            track_focus: std::array::from_fn(|_| cx.focus_handle().tab_index(0).tab_stop(true)),
            previous: None,
        }
    }
    /// QA-only, status and geometry only. Custom names, the device font
    /// inventory and editor contents must never reach the probe.
    pub(crate) fn report(&self, cx: &App) -> serde_json::Value {
        let s = &self.settings;
        let fonts = TextRole::ALL.map(|role| {
            let i = role as usize;
            let key = &s.fonts[i];
            serde_json::json!({
                "changed":!key.is_empty(),
                "ready": self.fonts.status(key,role).is_none(),
                "resolved": self.fonts.resolves(key, role, cx),
                "open":self.font_pickers[i].read(cx).is_open(),
                "opacity":self.font_pickers[i].read(cx).open_opacity(),
            })
        });
        let editor = self.editor.map(|edit| match edit {
            Editor::Name => "name",
            Editor::Import => "import",
            Editor::ConfirmDelete => "confirm",
            Editor::Color(..) => "color",
            Editor::Number(_) => "number",
        });
        let preset = themes::preset(&self.theme().id).map(|theme| theme.id.as_str());
        serde_json::json!({
            "systemLight":self.os.0, "reduced":self.os.1,
            "mode":self.mode.name(), "display":self.current().name(),
            "transition":tokens::theme_progress(), "background":palette().bg,
            "preset":preset, "own":s.own.len(),
            "sizes":s.sizes, "leading":s.leading, "ligatures":s.ligatures,
            "chatWidth":s.chat_width, "corners":s.corners, "zoom":s.zoom,
            "animations":s.animations, "sidebar":s.sidebar_motion,
            "motion":self.sidebar_motion(), "meters":s.meters.name(),
            "fonts":fonts,"listed":self.fonts.listed,
            "installed":self.fonts.installed_count(),
            "more":self.more, "error":self.error.is_some(), "editor":editor,
            "editorOpacity":if editor.is_some() { self.editor_fade.alpha() } else { 1. },
            "scroll": -f32::from(self.scroll.offset().y),
            "maxScroll":f32::from(self.scroll.max_offset().y)
        })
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
    fn sync_font_pickers(&mut self, cx: &mut Context<Studio>) {
        if self.displayed_fonts.as_ref() == Some(&self.settings.fonts) && !self.fonts.dirty {
            return;
        }
        self.fonts.dirty = false;
        self.displayed_fonts = Some(self.settings.fonts.clone());
        for role in TextRole::ALL {
            let key = &self.settings.fonts[role as usize];
            let options = self.fonts.options(role, key);
            self.font_pickers[role as usize].update(cx, |picker, cx| {
                picker.set_options(options, key, cx);
                #[cfg(target_family = "wasm")]
                picker.set_footer(
                    (!self.fonts.listed && fonts::can_list_fonts()).then(|| {
                        if self.fonts.listing {
                            "Loading…".into()
                        } else {
                            "Device fonts".into()
                        }
                    }),
                    cx,
                );
            });
        }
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
            zoom(),
            interface_font(),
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
        view.sync_font_pickers(cx);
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
            zoom(),
            interface_font(),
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
            view.layout_generation = view.layout_generation.wrapping_add(1);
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
        for picker in &self.look.font_pickers {
            picker.update(cx, |p, cx| p.dismiss(cx));
        }
        self.look.previous = None;
        self.look.error = None;
    }
    fn open_editor(&mut self, editor: Editor, w: &mut Window, cx: &mut Context<Self>) {
        let view = &mut self.look;
        view.editor = Some(editor);
        view.popup_scroll.set_offset(Point::default());
        view.editor_fade
            .begin(matches!(editor, Editor::Color(..)) && !cx.reduce_motion());
        view.previous = w.focused(cx);
        view.error = None;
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
            view.track_focus[Track::Pad as usize].focus(w, cx);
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
        if let Some(index) = change.radio_group() {
            self.look.radio_focus[index].focus(w, cx);
            if w.last_input_was_keyboard() {
                self.look.reveal_radio.set(Some(index));
            }
        }
        let previous = (self.motion
            && matches!(&change, Change::Preference(_) | Change::Theme(..)))
        .then(tokens::current_theme);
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
                crate::clipboard::write(&text, cx, |s, copied, cx| {
                    s.flash(if copied { "Copied" } else { "Could not copy" }, cx);
                });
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
                // The Reset control disappears. Keep the picker open and
                // return focus to its color pad, as ColorPicker.svelte does.
                self.commit_appearance(cx);
                if matches!(self.look.editor, Some(Editor::Color(open, _)) if key == open) {
                    let restored = self.look.specified(key);
                    self.look.error = None;
                    self.look.editor = Some(Editor::Color(key, restored.hsv()));
                    self.look
                        .input
                        .update(cx, |input, cx| input.set_value(restored.hex(), w, cx));
                    self.look.track_focus[Track::Pad as usize].focus(w, cx);
                }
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
        if self.motion
            && let Some(theme) = previous
        {
            tokens::crossfade(theme);
        }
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
            && (!self.workspace_settings_open() || self.drawer)
        {
            return false;
        } else if self
            .look
            .font_pickers
            .iter()
            .any(|picker| picker.read(cx).is_open())
        {
            // An open picker owns navigation. Let its scoped interceptor
            // receive the key before application-wide menu shortcuts.
            return !(k.modifiers.control && key == ",");
        } else if self.workspace.is_some()
            && self.look.editor.is_none()
            && !self.look.focus.contains_focused(w, cx)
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
            // A page participates in the application's normal Tab order.
            // Contain focus only in the standalone modal or a nested editor.
            if self.workspace.is_some() && self.look.editor.is_none() {
                return false;
            }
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
                if k.modifiers.shift {
                    w.focus_prev(cx);
                } else {
                    w.focus_next(cx);
                }
            }
        } else if let Some(Editor::Number(number)) = self.look.editor
            && matches!(key, "up" | "down")
        {
            let mut draft = Settings {
                sizes: self.look.settings.sizes,
                leading: self.look.settings.leading,
                zoom: self.look.settings.zoom,
                ..Settings::default()
            };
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
