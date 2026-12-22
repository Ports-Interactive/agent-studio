//! What Settings → Appearance keeps on this device beside Dark, Light or System, read and written
//! as 1.x does (`src/lib/appearance-settings.ts`, compared by `differential_tests.rs`), and what it
//! writes over the sheet. Only what differs from the app's own look is kept, so a later release's
//! look reaches whoever left it alone. See docs/DESIGN-SYSTEM.md.
use super::{
    colors::Rgb,
    fonts::Role,
    sheet::{Mode, Values},
    themes::{Theme, ThemeLook, default_theme, preset},
};
use serde_json::{Map, Value};

/// The name this device's settings keep Dark, Light or System under.
pub const PREFERENCE: &str = "agent-studio.theme";
/// The name they keep the rest under.
pub const SETTINGS: &str = "agent-studio.appearance";

/// Dark, Light, or whichever the system is.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Preference {
    #[default]
    Dark,
    Light,
    System,
}

impl Preference {
    pub fn read(text: Option<&str>) -> Self {
        match text {
            Some("light") => Self::Light,
            Some("system") => Self::System,
            _ => Self::Dark,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    pub fn mode(self, system: Mode) -> Mode {
        match self {
            Self::Dark => Mode::Dark,
            Self::Light => Mode::Light,
            Self::System => system,
        }
    }
}

/// A value for each kind of text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PerRole<T> {
    pub interface: T,
    pub chat: T,
    pub code: T,
}

impl<T> PerRole<T> {
    pub fn get(&self, role: Role) -> &T {
        match role {
            Role::Interface => &self.interface,
            Role::Chat => &self.chat,
            Role::Code => &self.code,
        }
    }

    fn of(value: impl Fn(Role) -> T) -> Self {
        Self {
            interface: value(Role::Interface),
            chat: value(Role::Chat),
            code: value(Role::Code),
        }
    }
}

/// How the sidebar shows this computer's CPU, memory and GPU.
pub const METER_STYLES: [&str; 4] = ["bars", "compact", "button", "off"];
/// What the sidebar lists under a row.
pub const SUBCHATS: [&str; 3] = ["all", "workflows", "off"];
/// The steps Ctrl and + or - take, as browsers step.
pub const ZOOM_STEPS: [f64; 13] = [
    0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];

#[derive(Clone, Debug, PartialEq)]
pub struct Appearance {
    /// The theme each appearance shows: a built-in one's id, or one of the user's own.
    pub dark: String,
    pub light: String,
    /// The user's own themes, the newest last.
    pub own: Vec<Theme>,
    /// The font of each kind of text, as `fonts.rs` names them; empty is the app's own.
    pub fonts: PerRole<String>,
    /// Text sizes in pixels.
    pub sizes: PerRole<f64>,
    /// The height of a line of chat text, in its own size.
    pub line_spacing: f64,
    /// Whether a code font joins characters such as => and != into one sign.
    pub ligatures: bool,
    /// How wide a chat's messages get in pixels, or 0 for the whole window.
    pub chat_width: f64,
    /// How round corners are, 1 as the sheet draws them.
    pub corners: f64,
    /// How large the window shows everything, 1 as the display does.
    pub zoom: f64,
    /// Whether the sidebar's marks of agents at work move and messages between them travel.
    pub sidebar_motion: bool,
    pub resource_meters: String,
    pub subchats: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            dark: default_theme(Mode::Dark).into(),
            light: default_theme(Mode::Light).into(),
            own: Vec::new(),
            fonts: PerRole::default(),
            sizes: PerRole::of(|role| role.size().usual),
            line_spacing: 1.7,
            ligatures: true,
            chat_width: 820.0,
            corners: 1.0,
            zoom: 1.0,
            sidebar_motion: true,
            resource_meters: "compact".into(),
            subchats: "all".into(),
        }
    }
}

fn number(value: Option<&Value>, least: f64, most: f64, usual: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .map_or(usual, |number| number.clamp(least, most))
}

fn boolean(value: Option<&Value>, usual: bool) -> bool {
    value.and_then(Value::as_bool).unwrap_or(usual)
}

fn text(value: Option<&Value>, usual: &str) -> String {
    value.and_then(Value::as_str).unwrap_or(usual).into()
}

fn choice(value: Option<&Value>, choices: &[&str], usual: &str) -> String {
    let chosen = value.and_then(Value::as_str);
    chosen
        .filter(|chosen| choices.contains(chosen))
        .unwrap_or(usual)
        .into()
}

impl Appearance {
    /// The settings a device saved, with the app's own look for whatever it did not or cannot say:
    /// each value stands on its own.
    pub fn read(saved: Option<&str>) -> Self {
        let usual = Self::default();
        let saved: Value = saved
            .and_then(|saved| serde_json::from_str(saved).ok())
            .unwrap_or_default();
        let at = |name: &str| saved.get(name);
        let within = |name: &str, key: &str| at(name).and_then(|value| value.get(key));
        let mut own: Vec<Theme> = Vec::new();
        for theme in at("own").and_then(Value::as_array).into_iter().flatten() {
            if let Some(theme) = Theme::read(theme)
                && preset(&theme.id).is_none()
                && !own.iter().any(|known| known.id == theme.id)
            {
                own.push(theme);
            }
        }
        let mut settings = Self {
            dark: text(within("themes", "dark"), &usual.dark),
            light: text(within("themes", "light"), &usual.light),
            own,
            fonts: PerRole::of(|role| text(within("fonts", role.name()), "")),
            sizes: PerRole::of(|role| {
                let size = role.size();
                number(
                    within("sizes", role.name()),
                    size.least,
                    size.most,
                    size.usual,
                )
            }),
            line_spacing: number(at("lineSpacing"), 1.2, 2.4, usual.line_spacing),
            ligatures: boolean(at("ligatures"), usual.ligatures),
            chat_width: number(at("chatWidth"), 0.0, 10_000.0, usual.chat_width),
            corners: number(at("corners"), 0.0, 2.0, usual.corners),
            zoom: number(at("zoom"), 0.5, 3.0, usual.zoom),
            sidebar_motion: boolean(at("sidebarMotion"), usual.sidebar_motion),
            resource_meters: choice(at("resourceMeters"), &METER_STYLES, &usual.resource_meters),
            subchats: choice(at("subchats"), &SUBCHATS, &usual.subchats),
        };
        // A theme that is gone gives its place back.
        for mode in Mode::BOTH {
            let shown = settings.theme(mode).id.clone();
            *settings.chosen(mode) = shown;
        }
        settings
    }

    /// The settings as text to save, or none when the look is the app's own.
    pub fn text(&self) -> Option<String> {
        let usual = Self::default();
        let mut changed = Map::new();
        let part = |entries: Vec<(&str, Option<Value>)>| {
            let entries: Map<String, Value> = entries
                .into_iter()
                .filter_map(|(name, value)| Some((name.to_string(), value?)))
                .collect();
            (!entries.is_empty()).then_some(Value::Object(entries))
        };
        let differs = |now: &str, usual: &str| (now != usual).then(|| Value::from(now));
        let number = |now: f64, usual: f64| (now != usual).then(|| written(now));
        let roles = [Role::Interface, Role::Chat, Role::Code];
        let mut keep = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                changed.insert(name.into(), value);
            }
        };
        keep(
            "themes",
            part(vec![
                ("dark", differs(&self.dark, &usual.dark)),
                ("light", differs(&self.light, &usual.light)),
            ]),
        );
        let own: Vec<_> = self.own.iter().map(Theme::write).collect();
        keep("own", (!own.is_empty()).then(|| own.into()));
        let fonts = roles.map(|role| (role.name(), differs(self.fonts.get(role), "")));
        keep("fonts", part(fonts.into()));
        let sizes = roles.map(|role| {
            (
                role.name(),
                number(*self.sizes.get(role), role.size().usual),
            )
        });
        keep("sizes", part(sizes.into()));
        keep("lineSpacing", number(self.line_spacing, usual.line_spacing));
        keep("ligatures", (!self.ligatures).then(|| false.into()));
        keep("chatWidth", number(self.chat_width, usual.chat_width));
        keep("corners", number(self.corners, usual.corners));
        keep("zoom", number(self.zoom, usual.zoom));
        keep(
            "sidebarMotion",
            (!self.sidebar_motion).then(|| false.into()),
        );
        keep(
            "resourceMeters",
            differs(&self.resource_meters, &usual.resource_meters),
        );
        keep("subchats", differs(&self.subchats, &usual.subchats));
        if changed.is_empty() {
            return None;
        }
        changed.insert("version".into(), 1.into());
        Some(Value::Object(changed).to_string())
    }

    fn chosen(&mut self, mode: Mode) -> &mut String {
        match mode {
            Mode::Dark => &mut self.dark,
            Mode::Light => &mut self.light,
        }
    }

    /// The theme an appearance shows.
    pub fn theme(&self, mode: Mode) -> &Theme {
        let id = match mode {
            Mode::Dark => &self.dark,
            Mode::Light => &self.light,
        };
        self.own
            .iter()
            .find(|theme| theme.id == *id)
            .or_else(|| preset(id))
            .filter(|theme| theme.mode == mode)
            .or_else(|| preset(default_theme(mode)))
            .expect("the built-in looks are among the presets")
    }

    pub fn is_own(&self, id: &str) -> bool {
        self.own.iter().any(|theme| theme.id == id)
    }

    fn free_name(&self, name: &str) -> String {
        let taken = |name: &str| {
            let own = self.own.iter().chain(super::themes::PRESETS.iter());
            own.into_iter().any(|theme| theme.name == name)
        };
        let mut free = name.to_string();
        let mut count = 2;
        while taken(&free) {
            free = format!("{name} {count}");
            count += 1;
        }
        free
    }

    /// Adds a theme of the user's own and shows it.
    pub fn add_theme(&mut self, mut theme: Theme) {
        theme.name = self.free_name(&theme.name);
        *self.chosen(theme.mode) = theme.id.clone();
        self.own.push(theme);
    }

    /// Adds a copy of the theme an appearance shows, under `id`, which takes its place.
    pub fn copy_theme(&mut self, mode: Mode, id: String) {
        let theme = self.theme(mode).clone();
        // A copy of a copy is numbered, never Nord copy copy; a year in a name stays.
        let name = if self.is_own(&theme.id) {
            let digits = theme.name.len()
                - theme
                    .name
                    .trim_end_matches(|c: char| c.is_ascii_digit())
                    .len();
            let (kept, _) = theme.name.split_at(theme.name.len() - digits);
            match kept.strip_suffix(' ') {
                Some(kept) if (1..=2).contains(&digits) => kept.to_string(),
                _ => theme.name.clone(),
            }
        } else {
            format!("{} copy", theme.name)
        };
        let from = preset(&theme.id)
            .map(|preset| preset.id.clone())
            .or(theme.from.clone());
        self.add_theme(Theme {
            id,
            name,
            from,
            ..theme
        });
    }

    /// Changes the theme an appearance shows: one of the user's own in place, a built-in one as a
    /// copy of the user's (`id`), so the built-in themes stay as they are.
    pub fn edit_theme(&mut self, mode: Mode, id: String, edit: impl FnOnce(&mut Theme)) {
        let shown = self.theme(mode).id.clone();
        if !self.is_own(&shown) {
            self.copy_theme(mode, id);
        }
        let shown = self.theme(mode).id.clone();
        if let Some(theme) = self.own.iter_mut().find(|theme| theme.id == shown) {
            edit(theme);
        }
    }

    /// Changes one color of the theme an appearance shows, or gives it back to the main ones.
    pub fn edit_color(&mut self, mode: Mode, id: String, name: &str, color: Option<Rgb>) {
        self.edit_theme(mode, id, |theme| {
            theme.colors = theme.with_color(name, color);
        });
    }

    /// Removes one of the user's own themes; what showed it shows the theme it began as again.
    pub fn remove_theme(&mut self, id: &str) {
        let Some(at) = self.own.iter().position(|theme| theme.id == id) else {
            return;
        };
        let theme = self.own.remove(at);
        let origin = theme.from.as_deref().and_then(preset);
        let next = origin
            .filter(|origin| origin.mode == theme.mode)
            .map_or(default_theme(theme.mode), |origin| &origin.id)
            .to_string();
        let chosen = self.chosen(theme.mode);
        if chosen == id {
            *chosen = next;
        }
    }

    /// The zoom a step up or down from the one now, or none past the last.
    pub fn zoom_step(&self, up: bool) -> Option<f64> {
        if up {
            ZOOM_STEPS
                .into_iter()
                .find(|step| *step > self.zoom + 0.001)
        } else {
            ZOOM_STEPS
                .into_iter()
                .rfind(|step| *step < self.zoom - 0.001)
        }
    }

    /// Everything an appearance writes over the sheet, and which of its looks it writes over.
    pub fn look(&self, mode: Mode) -> ThemeLook {
        let mut look = self.theme(mode).look();
        let usual = Self::default();
        let mut set = |name: &str, value: f64| {
            look.tokens.insert(name.into(), decimal(value));
        };
        let scales = [
            ("--text-scale", Role::Interface),
            ("--chat-scale", Role::Chat),
            ("--code-scale", Role::Code),
        ];
        for (name, role) in scales {
            let (size, usual) = (*self.sizes.get(role), role.size().usual);
            if size != usual {
                set(name, size / usual);
            }
        }
        if self.line_spacing != usual.line_spacing {
            set("--leading-prose", self.line_spacing);
        }
        if self.corners != usual.corners {
            set("--radius-scale", self.corners);
        }
        if self.chat_width != usual.chat_width {
            // The whole window is wider than any chat.
            let width = if self.chat_width == 0.0 {
                "100000px".into()
            } else {
                format!("{}px", decimal(self.chat_width))
            };
            look.tokens.insert("--chat-width".into(), width);
        }
        look
    }
}

/// Exact enough that a size times its scale is a whole pixel again, as 14px × 18/14.
fn decimal(value: f64) -> String {
    let rounded = (value * 1e8).round() / 1e8;
    rounded.to_string()
}

/// A number as JavaScript writes it: whole ones without a fraction.
pub fn written(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        (value as i64).into()
    } else {
        value.into()
    }
}

/// Every token of a look, those the settings write over the sheet among them.
pub fn tokens(look: &ThemeLook) -> Values {
    let mut values = super::sheet::sheet(look.base).clone();
    values.extend(look.tokens.clone());
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_value_stands_on_its_own() {
        assert_eq!(Appearance::read(None), Appearance::default());
        assert_eq!(Appearance::read(Some("not json")), Appearance::default());
        assert_eq!(Appearance::read(Some("[1]")), Appearance::default());
        let read = Appearance::read(Some(
            r#"{"version":1,"themes":{"dark":"nord","light":7},"sizes":{"chat":99,"code":"big"},
                "lineSpacing":0.2,"zoom":1.25,"subchats":"never","ligatures":false,"later":true}"#,
        ));
        assert_eq!(read.dark, "nord");
        assert_eq!(read.light, "paper");
        assert_eq!(read.sizes.chat, 28.0);
        assert_eq!(read.sizes.code, 12.5);
        assert_eq!(read.line_spacing, 1.2);
        assert_eq!(read.zoom, 1.25);
        assert_eq!(read.subchats, "all");
        assert!(!read.ligatures);
        // Only what differs is kept, and reads the same.
        let text = read.text().unwrap();
        assert!(
            !text.contains("light") && !text.contains("subchats"),
            "{text}"
        );
        assert_eq!(Appearance::read(Some(&text)), read);
        assert_eq!(Appearance::default().text(), None);
        // A light theme chosen for Dark, or one that is gone, gives its place back.
        for gone in ["paper", "gone"] {
            let text = format!(r#"{{"themes":{{"dark":"{gone}"}}}}"#);
            assert_eq!(Appearance::read(Some(&text)).dark, "graphite");
        }
    }

    #[test]
    fn editing_a_built_in_theme_makes_a_copy_of_the_users_own() {
        let mut settings = Appearance::read(Some(r#"{"themes":{"dark":"nord"}}"#));
        let red = Rgb::parse("#ff0000");
        settings.edit_color(Mode::Dark, "own-1".into(), "accent", red);
        assert_eq!(settings.dark, "own-1");
        assert_eq!(settings.own[0].name, "Nord copy");
        assert_eq!(settings.own[0].from.as_deref(), Some("nord"));
        assert_eq!(settings.theme(Mode::Dark).colors.accent, red.unwrap());
        // From then on it is edited in place.
        settings.edit_theme(Mode::Dark, "own-2".into(), |theme| theme.contrast = 0.5);
        assert_eq!(settings.own.len(), 1);
        settings.copy_theme(Mode::Dark, "own-3".into());
        assert_eq!(settings.own[1].name, "Nord copy 2");
        settings.copy_theme(Mode::Dark, "own-4".into());
        assert_eq!(settings.own[2].name, "Nord copy 3");
        assert_eq!(Appearance::read(settings.text().as_deref()), settings);
        settings.remove_theme("own-4");
        assert_eq!(settings.dark, "nord");
        assert_eq!(preset("nord").unwrap().colors.accent.hex(), "#88c0d0");
    }

    #[test]
    fn zoom_steps_as_a_browsers_does() {
        let mut settings = Appearance::default();
        assert_eq!(settings.zoom_step(true), Some(1.1));
        assert_eq!(settings.zoom_step(false), Some(0.9));
        settings.zoom = 3.0;
        assert_eq!(settings.zoom_step(true), None);
        settings.zoom = 1.3;
        assert_eq!(settings.zoom_step(false), Some(1.25));
    }
}
