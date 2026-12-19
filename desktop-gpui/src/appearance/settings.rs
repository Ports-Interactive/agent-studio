//! Device preferences. The sparse JSON is compatible with
//! agent-studio.appearance. The mode lives separately in agent-studio.theme.
use super::themes::{DESIGN, Mode, Theme, clean_name, preset};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Preference {
    #[default]
    Dark,
    Light,
    System,
}
impl Preference {
    pub fn read(s: &str) -> Self {
        match s {
            "light" => Self::Light,
            "system" => Self::System,
            _ => Self::Dark,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }
    pub fn resolve(self, system_light: bool) -> Mode {
        match self {
            Self::System if system_light => Mode::Light,
            Self::Light => Mode::Light,
            _ => Mode::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum MeterStyle {
    Bars,
    #[default]
    Compact,
    Button,
    Off,
}
impl MeterStyle {
    fn read(value: &Value) -> Self {
        match value.as_str() {
            Some("bars") => Self::Bars,
            Some("button") => Self::Button,
            Some("off") => Self::Off,
            _ => Self::Compact,
        }
    }
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Bars => "bars",
            Self::Compact => "compact",
            Self::Button => "button",
            Self::Off => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Role {
    Interface,
    Chat,
    Code,
}
impl Role {
    pub const ALL: [Self; 3] = [Self::Interface, Self::Chat, Self::Code];
    pub fn label(self) -> &'static str {
        match self {
            Self::Interface => "Interface",
            Self::Chat => "Chat",
            Self::Code => "Code",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Interface => "interface",
            Self::Chat => "chat",
            Self::Code => "code",
        }
    }
}

const ZOOM_STEPS: [f64; 13] = [
    50., 67., 75., 80., 90., 100., 110., 125., 150., 175., 200., 250., 300.,
];
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Number {
    Size(Role),
    Leading,
    Zoom,
}
impl Number {
    pub fn bounds(self) -> (f64, f64) {
        match self {
            Self::Size(Role::Interface) => (11., 20.),
            Self::Size(Role::Chat) => (11., 28.),
            Self::Size(Role::Code) => (9., 24.),
            Self::Leading => (1.2, 2.4),
            Self::Zoom => (50., 300.),
        }
    }
    pub fn value(self, settings: &Settings) -> f64 {
        match self {
            Self::Size(role) => settings.sizes[role as usize],
            Self::Leading => settings.leading,
            Self::Zoom => (100. * settings.zoom).round(),
        }
    }
    fn set(self, settings: &mut Settings, next: f64) {
        if !next.is_finite() {
            return;
        }
        let (min, max) = self.bounds();
        let value = (next.clamp(min, max) * 10_000.).round() / 10_000.;
        match self {
            Self::Size(role) => settings.sizes[role as usize] = value,
            Self::Leading => settings.leading = value,
            Self::Zoom => settings.zoom = value / 100.,
        }
    }
    pub fn step(self, settings: &mut Settings, direction: i8) {
        let from = self.value(settings);
        let up = direction > 0;
        let value = match self {
            Self::Size(_) if up => (from + 1e-6).floor() + 1.,
            Self::Size(_) => (from - 1e-6).ceil() - 1.,
            Self::Leading => from + f64::from(direction) * 0.1,
            Self::Zoom if up => ZOOM_STEPS
                .into_iter()
                .find(|&z| z > from + 0.5)
                .unwrap_or(from),
            Self::Zoom => ZOOM_STEPS
                .into_iter()
                .rfind(|&z| z < from - 0.5)
                .unwrap_or(from),
        };
        self.set(settings, value);
    }
    pub fn typed(self, settings: &mut Settings, text: &str) {
        let text = text.trim();
        let text = if self == Self::Zoom {
            text.trim_end_matches('%').trim()
        } else {
            text
        };
        if let Ok(n) = text.replace(',', ".").parse::<f64>() {
            let precision = match self {
                Self::Size(_) => 0.5,
                Self::Leading => 0.05,
                Self::Zoom => 1.,
            };
            self.set(settings, (n / precision).round() * precision);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Settings {
    pub themes: [String; 2],
    pub own: Vec<Theme>,
    pub fonts: [String; 3],
    pub sizes: [f64; 3],
    pub leading: f64,
    pub ligatures: bool,
    pub chat_width: f64,
    pub corners: f64,
    pub zoom: f64,
    pub sidebar_motion: bool,
    pub meters: MeterStyle,
    /// The GPUI preview's explicit motion control is retained. An operating
    /// system reduction always takes precedence over the preference.
    pub animations: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            themes: ["graphite".into(), "paper".into()],
            own: Vec::new(),
            fonts: Default::default(),
            sizes: [13., 14., 12.5],
            leading: 1.7,
            ligatures: true,
            chat_width: 820.,
            corners: 1.,
            zoom: 1.,
            sidebar_motion: true,
            meters: MeterStyle::Compact,
            animations: true,
        }
    }
}
impl Settings {
    pub fn read(value: &Value) -> Self {
        let mut v = Self::default();
        let mut ids = BTreeSet::new();
        if let Some(own) = value["own"].as_array() {
            v.own = own
                .iter()
                .filter_map(Theme::saved)
                .filter(|t| preset(&t.id).is_none() && ids.insert(t.id.clone()))
                .collect();
        }
        for mode in [Mode::Dark, Mode::Light] {
            if let Some(id) = value["themes"][mode.name()].as_str() {
                v.choose(mode, id);
            }
        }
        for role in Role::ALL {
            let key = role.key();
            if let Some(font) = value["fonts"][key].as_str() {
                v.fonts[role as usize] = font.to_owned();
            }
            if let Some(size) = value["sizes"][key].as_f64() {
                Number::Size(role).set(&mut v, size);
            }
        }
        let number = |key: &str, usual: f64, min: f64, max: f64| {
            value[key].as_f64().unwrap_or(usual).clamp(min, max)
        };
        let flag = |key: &str| value[key].as_bool().unwrap_or(true);
        v.leading = number("lineSpacing", 1.7, 1.2, 2.4);
        v.ligatures = flag("ligatures");
        v.chat_width = number("chatWidth", 820., 0., 10000.);
        v.corners = number("corners", 1., 0., 2.);
        v.zoom = number("zoom", 1., 0.5, 3.);
        v.sidebar_motion = flag("sidebarMotion");
        v.animations = flag("animations");
        v.meters = MeterStyle::read(&value["resourceMeters"]);
        v
    }
    pub fn value(&self) -> Option<Value> {
        let mut result = json!({});
        let d = Self::default();
        for mode in [Mode::Dark, Mode::Light] {
            let id = &self.themes[mode as usize];
            if id != mode.default_id() {
                result["themes"][mode.name()] = json!(id);
            }
        }
        if !self.own.is_empty() {
            result["own"] = Value::Array(self.own.iter().map(|t| t.value(true)).collect());
        }
        for role in Role::ALL {
            let i = role as usize;
            if !self.fonts[i].is_empty() {
                result["fonts"][role.key()] = json!(self.fonts[i]);
            }
            if self.sizes[i] != d.sizes[i] {
                result["sizes"][role.key()] = json!(self.sizes[i]);
            }
        }
        if self.leading != d.leading {
            result["lineSpacing"] = json!(self.leading);
        }
        if self.chat_width != d.chat_width {
            result["chatWidth"] = json!(self.chat_width);
        }
        if self.corners != d.corners {
            result["corners"] = json!(self.corners);
        }
        if self.zoom != d.zoom {
            result["zoom"] = json!(self.zoom);
        }
        if !self.ligatures {
            result["ligatures"] = false.into();
        }
        if !self.sidebar_motion {
            result["sidebarMotion"] = false.into();
        }
        if !self.animations {
            result["animations"] = false.into();
        }
        if self.meters != d.meters {
            result["resourceMeters"] = self.meters.name().into();
        }
        if result.as_object()?.is_empty() {
            return None;
        }
        result["version"] = 1.into();
        Some(result)
    }
    fn by_id(&self, id: &str) -> Option<&Theme> {
        self.own.iter().find(|t| t.id == id).or_else(|| preset(id))
    }
    pub fn theme(&self, mode: Mode) -> &Theme {
        self.by_id(&self.themes[mode as usize])
            .filter(|t| t.mode == mode)
            .unwrap_or_else(|| preset(mode.default_id()).unwrap())
    }
    pub fn choose(&mut self, mode: Mode, id: &str) {
        if self.by_id(id).is_some_and(|t| t.mode == mode) {
            self.themes[mode as usize] = id.to_owned();
        }
    }
    pub fn options(&self, mode: Mode) -> impl Iterator<Item = &Theme> {
        DESIGN
            .presets
            .iter()
            .chain(&self.own)
            .filter(move |t| t.mode == mode)
    }
    pub fn add(&mut self, mut t: Theme) {
        // Theme identifiers are local. Generate a free one even after imports,
        // deletions and a restore from an older application.
        let mut i = self.own.len() + 1;
        t.id = loop {
            let id = format!("user-{i}");
            if self.by_id(&id).is_none() {
                break id;
            }
            i += 1;
        };
        let names = DESIGN
            .presets
            .iter()
            .chain(&self.own)
            .map(|each| each.name.as_str())
            .collect::<BTreeSet<_>>();
        let mut n = 2;
        let original = t.name.clone();
        while names.contains(t.name.as_str()) {
            t.name = format!("{original} {n}");
            n += 1;
        }
        self.themes[t.mode as usize] = t.id.clone();
        self.own.push(t);
    }
    pub fn duplicate(&mut self, mode: Mode) {
        let mut t = self.theme(mode).clone();
        if preset(&t.id).is_some() {
            t.from = Some(t.id.clone());
            t.name.push_str(" copy");
        } else if let Some((name, last)) = t.name.rsplit_once(' ')
            && (1..=2).contains(&last.len())
            && last.bytes().all(|n| n.is_ascii_digit())
        {
            t.name = name.to_owned();
        }
        self.add(t);
    }
    pub fn edit(&mut self, mode: Mode) -> &mut Theme {
        if preset(&self.theme(mode).id).is_some() {
            self.duplicate(mode);
        }
        let id = &self.themes[mode as usize];
        self.own
            .iter_mut()
            .find(|t| &t.id == id)
            .expect("A built-in was copied before editing")
    }
    pub fn rename(&mut self, mode: Mode, name: &str) {
        let name = clean_name(name);
        if !name.is_empty() && name != self.theme(mode).name {
            self.edit(mode).name = name;
        }
    }
    pub fn remove(&mut self, id: &str) {
        let Some(index) = self.own.iter().position(|t| t.id == id) else {
            return;
        };
        let removed = self.own.remove(index);
        if self.themes[removed.mode as usize] == id {
            let first = removed
                .origin()
                .filter(|origin| origin.mode == removed.mode);
            self.themes[removed.mode as usize] = first
                .map(|t| t.id.as_str())
                .unwrap_or(removed.mode.default_id())
                .into();
        }
    }
    pub fn reset_text(&mut self) {
        let d = Self::default();
        self.fonts = d.fonts;
        self.sizes = d.sizes;
        self.leading = d.leading;
        self.ligatures = d.ligatures;
    }
    pub fn reset_layout(&mut self) {
        let d = Self::default();
        self.chat_width = d.chat_width;
        self.corners = d.corners;
        self.zoom = d.zoom;
        self.sidebar_motion = d.sidebar_motion;
        self.animations = d.animations;
        self.meters = d.meters;
    }
    pub fn openings(&self) -> Value {
        let opening = |mode| {
            let background = self.theme(mode).colors["background"];
            json!([Mode::of(background).name(), background.hex()])
        };
        json!({"dark":opening(Mode::Dark),"light":opening(Mode::Light)})
    }
}

#[cfg(test)]
mod tests {
    use super::super::colors::{BLACK, WHITE};
    use super::*;
    use Mode::{Dark, Light};
    #[test]
    fn only_changed_values_survive() {
        assert_eq!(Settings::default().value(), None);
        let mut s = Settings::read(
            &json!({"themes":{"dark":"nord","light":"bad"},"sizes":{"interface":18,"chat":"huge","code":-1},"fonts":{"code":"JetBrains Mono Variable"},"ligatures":false,"corners":9,"zoom":0.1,"lineSpacing":0,"sidebarMotion":false,"resourceMeters":"off"}),
        );
        assert_eq!(s.theme(Dark).id, "nord");
        assert_eq!(s.theme(Light).id, "paper");
        assert_eq!(s.sizes, [18., 14., 9.]);
        assert_eq!(s.leading, 1.2);
        assert_eq!(s.zoom, 0.5);
        assert_eq!(s.corners, 2.);
        assert_eq!(s.meters, MeterStyle::Off);
        assert_eq!(s, Settings::read(&s.value().unwrap()));
        s.reset_layout();
        s.reset_text();
        assert_eq!(
            s.value(),
            Some(json!({"version":1,"themes":{"dark":"nord"}}))
        );
        s.choose(Dark, "graphite");
        assert_eq!(s.value(), None);
    }
    #[test]
    fn themes_are_local_editable_copies() {
        let mut s = Settings::default();
        s.choose(Dark, "nord");
        s.edit(Dark).set_color("accent", Some(BLACK));
        assert_eq!(s.theme(Dark).name, "Nord copy");
        assert_ne!(preset("nord").unwrap().colors["accent"], BLACK);
        s.duplicate(Dark);
        assert_eq!(s.theme(Dark).name, "Nord copy 2");
        s.rename(Dark, "Winter 2026");
        s.duplicate(Dark);
        assert_eq!(s.theme(Dark).name, "Winter 2026 2");
        s.edit(Dark).contrast = 1.;
        assert_eq!(s, Settings::read(&s.value().unwrap()));
        s.edit(Dark).contrast = 0.;
        assert!(s.theme(Dark).value(true).get("contrast").is_none());
        let id = s.theme(Dark).id.clone();
        s.remove(&id);
        assert_eq!(s.theme(Dark).id, "nord");
        s.add(Theme::import(&preset("nord").unwrap().export()).unwrap());
        assert_eq!(s.theme(Dark).name, "Nord 2");
        let id = s.theme(Dark).id.clone();
        s.remove(&id);
        assert_eq!(s.theme(Dark).id, "graphite");
    }
    #[test]
    fn corrupted_themes_and_collisions_do_not_replace_builtins() {
        let mut t = preset("nord").unwrap().value(true);
        let bad = t.clone();
        t["id"] = "user-2".into();
        let mut s = Settings::read(
            &json!({"own":[42,bad,{},t,t],"themes":{"dark":"paper","light":"user-2"}}),
        );
        assert_eq!(s.own.len(), 1);
        assert_eq!(s.theme(Dark).id, "graphite");
        assert_eq!(s.theme(Light).id, "paper");
        s.duplicate(Dark);
        assert_eq!(s.theme(Dark).id, "user-3");
        assert_eq!(s, Settings::read(&s.value().unwrap()));
        assert_eq!(Settings::read(&json!("invalid")), Settings::default());
    }
    #[test]
    fn system_mode_and_chrome_follow_actual_background() {
        let mut s = Settings::default();
        assert_eq!(Preference::default().resolve(true), Dark);
        assert_eq!(Preference::read("system").resolve(true), Light);
        assert_eq!(Preference::read("system").resolve(false), Dark);
        s.edit(Dark).set_color("background", Some(WHITE));
        s.edit(Light).set_color("background", Some(BLACK));
        assert_eq!(
            s.openings(),
            json!({"dark":["light","#ffffff"],"light":["dark","#000000"]})
        );
        assert_eq!(Preference::read("light").name(), "light");
    }
    #[test]
    fn steppers_apply_numbers_commas_units_and_zoom_steps() {
        let mut s = Settings::default();
        let n = Number::Size(Role::Code);
        n.typed(&mut s, "300");
        assert_eq!(n.value(&s), 24.);
        n.typed(&mut s, "15,5");
        n.typed(&mut s, "large");
        assert_eq!(n.value(&s), 15.5);
        n.step(&mut s, -1);
        assert_eq!(n.value(&s), 15.);
        Number::Leading.typed(&mut s, "1.61");
        assert_eq!(s.leading, 1.6);
        Number::Leading.step(&mut s, 1);
        assert_eq!(s.leading, 1.7);
        Number::Zoom.typed(&mut s, "117%");
        Number::Zoom.step(&mut s, 1);
        assert_eq!(s.zoom, 1.25);
        Number::Zoom.step(&mut s, -1);
        assert_eq!(s.zoom, 1.1);
    }
}
