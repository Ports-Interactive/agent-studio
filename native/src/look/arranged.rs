//! A look and a behavior: everything about the window that can be arranged
//! (docs/standards/native-window.md), as one value. The first is the design's own
//! (`Arranged::default`); every other look and every change of the reader's is only what differs
//! from it, which is what the device keeps. Choosing a look leaves what the window does (`acts`)
//! and its keys alone.
use super::{
    appearance::{Appearance, PerRole, Preference},
    colors::Rgb,
    sheet::Mode,
    themes::{Theme, default_theme, preset, sheet_theme},
    ways::{self, Way},
};
use crate::identity;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// The name the device keeps it under.
pub const KEPT: &str = "agent-studio.look";
/// And what releases before 2.0.5 know nothing of, and would leave out of that as they write it: the templates of its
/// parts and how the rows of chats look.
pub const BESIDE: &str = "agent-studio.look-beside";
/// And what releases before 2.0.6 leave out of both (`newer`).
pub const NEWER: &str = "agent-studio.look-newer";

/// Choices written as words, as the design writes them.
macro_rules! choices {
    ($($(#[$doc:meta])* $name:ident { $($choice:ident = $word:literal $(| $before:literal)?),+ $(,)? })+) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
            pub enum $name { $(#[serde(rename = $word $(, alias = $before)?)] $choice),+ }

            impl $name {
                pub const ALL: &[Self] = &[$(Self::$choice),+];

                pub fn word(self) -> &'static str {
                    match self { $(Self::$choice => $word),+ }
                }
            }
        )+
    };
}
pub(super) use choices;

choices! {
    /// Dark, light, or as the system is.
    Shade { Dark = "dark", Light = "light", System = "system" }
    Corners { Square = "square", Subtle = "subtle", Round = "round", Soft = "soft" }
    Lines { None = "none", Soft = "soft", Strong = "strong" }
    Density { Compact = "compact", Normal = "normal", Roomy = "roomy" }
    /// Whether the page stands on a sheet of its own or fills the window.
    Frame { Inset = "inset", Full = "full" }
    Motion { Calm = "calm", Off = "off" }
    Edge { Left = "left", Right = "right" }
    SideKind { List = "list", Rail = "rail", Hidden = "hidden" }
    Group { Project = "project", State = "state", None = "none" }
    Past { Both = "both", Sessions = "session", Folders = "folder" }
    Find { Field = "field", Icon = "icon" }
    List { Chats = "chats", History = "history", Screens = "screens", Flows = "flows" }
    Subs { All = "all", Chats = "chats", Off = "off" }
    Width { Narrow = "narrow", Normal = "normal", Wide = "wide", Full = "full" }
    Mine { Bubble = "bubble", Plain = "plain" }
    Marks { Print = "print", Tile = "tile", Name = "name", None = "none" }
    Work { Read = "read", Steps = "steps", All = "all", Line = "line" }
    Live { Card = "card", Line = "line" }
    Thoughts { Plain = "plain", Grouped = "grouped", Hidden = "hidden" }
    Folds { Steps = "steps", End = "end", Never = "never" }
    Composer { Card = "card", Line = "line", Tall = "tall" }
    Engine { One = "one", Two = "two" }
    Limits { Line = "line", Bars = "bars", Ring = "ring", Off = "off" }
    Fable { Always = "always", Own = "own" }
    PanelAt { Right = "right", Bottom = "bottom" }
    /// The tab for the context was one for memories alone until 2026-12-28, by whose word looks still have it.
    Tab { Work = "work", Changes = "changes", Context = "context" | "memory", Results = "results", Details = "details" }
    Tile { Context = "context", Limits = "limits", Time = "time", Changes = "changes" }
    NowKind { Columns = "columns", List = "list" }
    /// The computer's meters at the foot of the sidebar: small among its buttons, or in full, among them or above.
    /// Those that 1.x has go by the words of its settings.
    Meters { Compact = "compact", Row = "row", Full = "bars" }
    Enter { Send = "send", Line = "line" }
    Working { After = "after", Steer = "steer" }
    Start { Last = "last", Now = "now", New = "new" }
    Away { Next = "next", New = "new", Now = "now" }
    /// Where a press in a list opens what it is of: in the tab that shows, in one that passes until
    /// something is done in it, or in one for each.
    Row { Same = "same", Passing = "passing", Own = "own" }
    Follow { End = "end", Page = "page", Off = "off" }
    Pace { Calm = "calm", Live = "live" }
    Answers { Send = "send", Once = "once" }
    PanelOf { Each = "each", All = "all" }
}

/// A theme with what the reader changed of it, for the dark or for the light.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Paint {
    pub theme: String,
    pub contrast: f64,
    pub colors: BTreeMap<String, String>,
}

impl Paint {
    /// The theme `id` as it is.
    pub fn of(id: impl Into<String>) -> Self {
        Self {
            theme: id.into(),
            ..Self::default()
        }
    }

    pub fn is_changed(&self) -> bool {
        self.contrast != 0. || !self.colors.is_empty()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Side {
    pub at: Edge,
    pub kind: SideKind,
    pub width: f32,
    pub group: Group,
    pub past: Past,
    pub find: Find,
    pub lights: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Rows {
    pub lines: u8,
    pub print: bool,
    pub account: bool,
    pub plan: bool,
    pub time: bool,
    pub subs: Subs,
    pub wire: bool,
    /// How they look as they work, wait, ended, were read, ask or failed.
    pub way: Way,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Top {
    pub tabs: bool,
}

#[derive(Clone, Debug, Deserialize, Hash, PartialEq, Serialize)]
pub struct Chat {
    pub width: Width,
    pub mine: Mine,
    pub marks: Marks,
    pub work: Work,
    pub live: Live,
    pub thoughts: Thoughts,
    pub folds: Folds,
    pub strip: bool,
}

/// How wide the side panel is at the right, and how high below the page.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Size {
    pub width: f32,
    pub high: f32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Panel {
    pub open: bool,
    pub at: PanelAt,
    pub width: f32,
    pub high: f32,
    /// Its size while it shows something a reply made, as an artifact.
    pub made: Size,
}

impl Panel {
    /// How large it is with something a reply `made` in it, or with its tabs and what they tell.
    pub fn size(&self, made: bool) -> Size {
        match made {
            true => self.made,
            false => Size {
                width: self.width,
                high: self.high,
            },
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Now {
    pub kind: NowKind,
    pub computer: bool,
    pub accounts: bool,
    pub feed: bool,
}

/// What the window does, whatever it looks like.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Acts {
    /// Writing begins in the message box once a search opened a chat, with + and with any other.
    pub found: bool,
    pub plus: bool,
    pub opened: bool,
    pub anywhere: bool,
    pub enter: Enter,
    pub working: Working,
    pub digits: bool,
    pub start: Start,
    pub away: Away,
    pub row: Row,
    pub pages: bool,
    pub follow: Follow,
    pub pace: Pace,
    pub answers: Answers,
    pub panel: PanelOf,
    pub ask: bool,
    pub alerts: bool,
    pub chime: bool,
    pub peek: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Arranged {
    pub mode: Shade,
    pub dark: Paint,
    pub light: Paint,
    /// An empty name follows: the letters of the drawing, the chat those of the window.
    pub font: String,
    pub chat_font: String,
    pub code_font: String,
    pub text: f32,
    pub chat_text: f32,
    pub code_text: f32,
    pub leading: f32,
    pub ligatures: bool,
    pub zoom: f64,
    pub corners: Corners,
    pub lines: Lines,
    pub density: Density,
    pub frame: Frame,
    pub motion: Motion,
    pub side: Side,
    pub lists: Vec<List>,
    pub row: Rows,
    pub top: Top,
    /// The pieces of the bars, by their names (`pieces.rs`).
    pub head: Vec<String>,
    pub head_project: bool,
    pub chat: Chat,
    pub composer: Composer,
    pub tools: Vec<String>,
    pub engine: Engine,
    pub limits: Limits,
    pub fable: Fable,
    pub panel: Panel,
    pub tabs: Vec<Tab>,
    pub tiles: Vec<Tile>,
    pub now: Now,
    pub foot: Vec<String>,
    pub meters: Meters,
    /// Drawn in pixels from 1 on.
    pub game: u8,
    #[serde(rename = "do")]
    pub acts: Acts,
    /// Keys of the reader's own, by what they do.
    pub keys: BTreeMap<String, String>,
}

fn named(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

impl Default for Arranged {
    fn default() -> Self {
        let paint = |theme: &str| Paint {
            theme: theme.into(),
            ..Paint::default()
        };
        Self {
            mode: Shade::Dark,
            dark: paint(default_theme(Mode::Dark)),
            light: paint(default_theme(Mode::Light)),
            font: String::new(),
            chat_font: String::new(),
            code_font: String::new(),
            text: 13.,
            chat_text: 14.,
            code_text: 11.,
            leading: 1.65,
            ligatures: false,
            zoom: 1.,
            corners: Corners::Round,
            lines: Lines::Soft,
            density: Density::Normal,
            frame: Frame::Inset,
            motion: Motion::Calm,
            side: Side {
                at: Edge::Left,
                kind: SideKind::List,
                width: 284.,
                group: Group::Project,
                past: Past::Both,
                find: Find::Field,
                lights: true,
            },
            lists: vec![List::Chats, List::History, List::Screens, List::Flows],
            row: Rows {
                lines: 1,
                print: true,
                account: true,
                plan: true,
                time: true,
                subs: Subs::All,
                wire: true,
                way: Way::first(),
            },
            top: Top { tabs: true },
            head: named(&["pr", "archive", "more", "panel"]),
            head_project: true,
            chat: Chat {
                width: Width::Normal,
                mine: Mine::Bubble,
                marks: Marks::Print,
                work: Work::Read,
                live: Live::Card,
                thoughts: Thoughts::Plain,
                folds: Folds::Steps,
                strip: true,
            },
            composer: Composer::Tall,
            tools: named(&["plus", "templates"]),
            engine: Engine::One,
            limits: Limits::Line,
            fable: Fable::Always,
            panel: Panel {
                open: true,
                at: PanelAt::Right,
                width: 400.,
                high: 320.,
                made: Size {
                    width: 400.,
                    high: 320.,
                },
            },
            tabs: vec![
                Tab::Work,
                Tab::Changes,
                Tab::Context,
                Tab::Results,
                Tab::Details,
            ],
            tiles: vec![Tile::Context, Tile::Limits, Tile::Time, Tile::Changes],
            now: Now {
                kind: NowKind::Columns,
                computer: true,
                accounts: true,
                feed: true,
            },
            foot: named(&["meters", "usage", "gap", "settings"]),
            meters: Meters::Compact,
            game: 0,
            acts: Acts {
                found: true,
                plus: true,
                opened: true,
                anywhere: true,
                enter: Enter::Send,
                working: Working::After,
                digits: true,
                start: Start::Last,
                away: Away::Next,
                row: Row::Same,
                pages: true,
                follow: Follow::End,
                pace: Pace::Calm,
                answers: Answers::Send,
                panel: PanelOf::Each,
                ask: true,
                // One that is tried out tells nobody unasked (notifications.rs), nor as this is reset.
                alerts: identity::config().is_released(),
                chime: false,
                peek: true,
            },
            keys: BTreeMap::new(),
        }
    }
}

/// `over` written over `base`, as deep as both are objects.
pub fn merged(base: &Value, over: &Value) -> Value {
    match (base, over) {
        (Value::Object(base), Value::Object(over)) => {
            let mut all = base.clone();
            for (name, value) in over {
                let under = base.get(name).unwrap_or(&Value::Null);
                all.insert(name.clone(), merged(under, value));
            }
            Value::Object(all)
        }
        (_, over) => over.clone(),
    }
}

/// What of `now` differs from `base`.
pub fn differs(now: &Value, base: &Value) -> Value {
    let (Value::Object(own), Value::Object(base)) = (now, base) else {
        return now.clone();
    };
    let mut all = Map::new();
    for (name, value) in own {
        match base.get(name) {
            Some(under) if under == value => {}
            Some(under @ Value::Object(_)) if value.is_object() => {
                all.insert(name.clone(), differs(value, under));
            }
            _ => {
                all.insert(name.clone(), value.clone());
            }
        }
    }
    Value::Object(all)
}

/// What stands at `path`, as `chat.width` names it.
pub fn at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(value, |value, name| value.get(name))
}

/// Puts `to` where `path` names a choice (`chat.width`).
pub fn put(value: &mut Value, path: &str, to: Value) {
    let (name, rest) = match path.split_once('.') {
        Some((name, rest)) => (name, Some(rest)),
        None => (path, None),
    };
    if !value.is_object() {
        *value = Value::Object(Map::new());
    }
    let Some(all) = value.as_object_mut() else {
        return;
    };
    match rest {
        Some(rest) => put(all.entry(name).or_insert(Value::Null), rest, to),
        None => {
            all.insert(name.to_owned(), to);
        }
    }
}

/// Every single value of `value` with its path.
fn leaves(value: &Value, path: &str, each: &mut impl FnMut(String, &Value)) {
    match value {
        Value::Object(all) if !all.is_empty() => {
            for (name, value) in all {
                let own = match path.is_empty() {
                    true => name.clone(),
                    false => format!("{path}.{name}"),
                };
                leaves(value, &own, each);
            }
        }
        value => each(path.to_owned(), value),
    }
}

impl Arranged {
    pub fn value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// `over` on the design's own, each value by itself: one this release cannot read is left out,
    /// and the rest stays.
    pub fn of(over: &Value) -> Self {
        let first = Self::default().value();
        if let Ok(all) = serde_json::from_value(merged(&first, over)) {
            return Self::within_bounds(all);
        }
        let mut good = first;
        leaves(over, "", &mut |path, value| {
            let mut tried = good.clone();
            put(&mut tried, &path, value.clone());
            if serde_json::from_value::<Self>(tried.clone()).is_ok() {
                good = tried;
            }
        });
        let all = serde_json::from_value(good).unwrap_or_default();
        Self::within_bounds(all)
    }

    /// Sizes someone wrote by hand stay such that the window can be used to change them.
    fn within_bounds(mut self) -> Self {
        self.text = self.text.clamp(9., 24.);
        self.chat_text = self.chat_text.clamp(9., 32.);
        self.code_text = self.code_text.clamp(7., 28.);
        self.leading = self.leading.clamp(1.1, 2.6);
        self.zoom = self.zoom.clamp(0.5, 3.);
        self.side.width = self.side.width.clamp(196., 640.);
        let panel = &mut self.panel;
        for width in [&mut panel.width, &mut panel.made.width] {
            *width = width.clamp(260., 4000.);
        }
        for high in [&mut panel.high, &mut panel.made.high] {
            *high = high.clamp(160., 2400.);
        }
        self.row.lines = self.row.lines.clamp(1, 2);
        self.row.way = self.row.way.settled();
        self
    }

    /// What of it the device keeps, nothing where it is the design's own.
    pub fn kept(&self) -> Option<Value> {
        let own = differs(&self.value(), &Self::default().value());
        own.as_object()
            .is_some_and(|own| !own.is_empty())
            .then_some(own)
    }

    /// The same with `to` at `path`.
    pub fn with(&self, path: &str, to: Value) -> Self {
        self.with_all([(path, to)])
    }

    /// The same with each of `all` at its path.
    pub fn with_all<'a>(&self, all: impl IntoIterator<Item = (&'a str, Value)>) -> Self {
        let mut value = self.value();
        for (path, to) in all {
            put(&mut value, path, to);
        }
        serde_json::from_value(value)
            .map(Self::within_bounds)
            .unwrap_or_else(|_| self.clone())
    }

    pub fn preference(&self) -> Preference {
        match self.mode {
            Shade::Dark => Preference::Dark,
            Shade::Light => Preference::Light,
            Shade::System => Preference::System,
        }
    }

    pub fn paint(&self, mode: Mode) -> &Paint {
        match mode {
            Mode::Dark => &self.dark,
            Mode::Light => &self.light,
        }
    }

    pub fn paint_mut(&mut self, mode: Mode) -> &mut Paint {
        match mode {
            Mode::Dark => &mut self.dark,
            Mode::Light => &mut self.light,
        }
    }

    pub fn is_pixels(&self) -> bool {
        self.game >= 1
    }

    /// The letters of the window: those chosen, or the ones that go with how it is drawn.
    pub fn letters(&self) -> &str {
        match (self.font.as_str(), self.is_pixels()) {
            ("", true) => "Saira",
            ("", false) => "Geist",
            (own, _) => own,
        }
    }

    pub fn chat_letters(&self) -> &str {
        match self.chat_font.as_str() {
            "" => self.letters(),
            own => own,
        }
    }

    pub fn code_letters(&self) -> &str {
        match (self.code_font.as_str(), self.is_pixels()) {
            ("", true) => "JetBrains Mono",
            ("", false) => "Geist Mono",
            (own, _) => own,
        }
    }

    /// The theme it shows in the dark or in the light, with the reader's own colors and contrast.
    pub fn theme(&self, mode: Mode, own: &[Theme]) -> Theme {
        let paint = self.paint(mode);
        let first = own.iter().find(|theme| theme.id == paint.theme);
        let first = first.or_else(|| preset(&paint.theme));
        let first = first.filter(|theme| theme.mode == mode);
        let first = first.or_else(|| preset(default_theme(mode)));
        let mut theme = first.cloned().expect("the built-in themes are there");
        if paint.contrast == 0. && paint.colors.is_empty() {
            return theme;
        }
        for (name, color) in &paint.colors {
            if let Some(color) = Rgb::parse(color) {
                theme.colors = theme.with_color(name, Some(color));
            }
        }
        theme.contrast = (theme.contrast + paint.contrast).clamp(-1., 1.);
        theme.from = Some(theme.id.clone());
        theme.id = "changed".into();
        theme
    }

    /// The same as 1.x's settings say it, for the parts that draw with the tokens alone.
    pub fn appearance(&self, own: &[Theme]) -> Appearance {
        let usual = Appearance::default();
        let mut themes = own.to_vec();
        let mut chosen = |mode: Mode| {
            let theme = self.theme(mode, own);
            if preset(&theme.id).is_some() || own.iter().any(|known| known.id == theme.id) {
                return theme.id;
            }
            let id = format!("changed-{}", mode.name());
            themes.push(Theme {
                id: id.clone(),
                ..theme
            });
            id
        };
        let (dark, light) = (chosen(Mode::Dark), chosen(Mode::Light));
        Appearance {
            dark,
            light,
            own: themes,
            fonts: PerRole {
                interface: family_kept(self.letters()),
                chat: family_kept(self.chat_letters()),
                code: family_kept(self.code_letters()),
            },
            // By how much larger or smaller than the design's own it is.
            sizes: PerRole {
                interface: usual.sizes.interface + f64::from(self.text - 13.),
                chat: usual.sizes.chat + f64::from(self.chat_text - 14.),
                code: usual.sizes.code + f64::from(self.code_text - 11.),
            },
            line_spacing: (f64::from(self.leading) * 100.).round() / 100.,
            ligatures: self.ligatures,
            chat_width: match self.chat.width {
                Width::Normal => usual.chat_width,
                Width::Full => 0.,
                _ => f64::from(self.chat_width()),
            },
            corners: match self.corners {
                Corners::Square => 0.,
                Corners::Subtle => 0.5,
                Corners::Round => 1.,
                Corners::Soft => 1.7,
            },
            zoom: self.zoom,
            sidebar_motion: self.row.wire && self.motion != Motion::Off,
            subchats: self.row.subs.word().into(),
            resource_meters: match self.meters {
                _ if !self.has_meters() => "off".into(),
                Meters::Compact => "compact".into(),
                Meters::Row | Meters::Full => "bars".into(),
            },
        }
    }

    /// Whether the foot of the sidebar has the computer's meters.
    pub fn has_meters(&self) -> bool {
        self.foot.iter().any(|piece| piece == "meters")
    }

    pub fn chat_width(&self) -> f32 {
        match self.chat.width {
            Width::Narrow => 560.,
            Width::Normal => 700.,
            Width::Wide => 860.,
            Width::Full => 4000.,
        }
    }

    /// How high a row of the sidebar is.
    pub fn row_height(&self) -> f32 {
        match self.density {
            Density::Compact => 26.,
            Density::Normal => 31.,
            Density::Roomy => 37.,
        }
    }
}

/// How 1.x's settings name a family: the app's own by nothing.
fn family_kept(family: &str) -> String {
    match family {
        "Geist" | "Geist Mono" => String::new(),
        own => super::fonts::BUNDLED
            .iter()
            .find(|font| font.family == own)
            .map_or(own, |font| font.kept)
            .into(),
    }
}

/// What 1.x's settings on this device come to: its theme and the rest of Settings → Appearance.
pub fn taken_over(preference: Option<&str>, settings: Option<&str>) -> Value {
    let kept = Appearance::read(settings);
    let usual = Appearance::default();
    let mut own = json!({});
    let mut say = |path: &str, value: Value| put(&mut own, path, value);
    match Preference::read(preference) {
        Preference::Dark => {}
        Preference::Light => say("mode", "light".into()),
        Preference::System => say("mode", "system".into()),
    }
    for (mode, theme, usual) in [
        ("dark", &kept.dark, &usual.dark),
        ("light", &kept.light, &usual.light),
    ] {
        if theme != usual {
            say(&format!("{mode}.theme"), theme.clone().into());
        }
    }
    let family = |kept: &str| {
        let bundled = super::fonts::BUNDLED.iter().find(|font| font.kept == kept);
        bundled.map_or(kept, |font| font.family).to_owned()
    };
    for (path, font) in [
        ("font", &kept.fonts.interface),
        ("chatFont", &kept.fonts.chat),
        ("codeFont", &kept.fonts.code),
    ] {
        if !font.is_empty() {
            say(path, family(font).into());
        }
    }
    // By how much larger or smaller the reader had them: the design's own sizes are others.
    for (path, size, before, now) in [
        ("text", kept.sizes.interface, usual.sizes.interface, 13.),
        ("chatText", kept.sizes.chat, usual.sizes.chat, 14.),
        ("codeText", kept.sizes.code, usual.sizes.code, 11.),
    ] {
        if size != before {
            say(path, json!(((now + size - before) * 2.).round() / 2.));
        }
    }
    if kept.line_spacing != usual.line_spacing {
        say("leading", json!(kept.line_spacing));
    }
    if kept.chat_width != usual.chat_width {
        let width = match kept.chat_width {
            0. => "full",
            ..=640. => "narrow",
            ..=820. => "normal",
            ..=1400. => "wide",
            _ => "full",
        };
        say("chat.width", width.into());
    }
    if kept.corners != usual.corners {
        let corners = match kept.corners {
            ..=0.2 => "square",
            ..=0.75 => "subtle",
            ..=1.3 => "round",
            _ => "soft",
        };
        say("corners", corners.into());
    }
    if kept.zoom != usual.zoom {
        say("zoom", json!(kept.zoom));
    }
    if !kept.sidebar_motion {
        say("row.wire", false.into());
    }
    match kept.subchats.as_str() {
        "off" => say("row.subs", "off".into()),
        // Those of workflows' runs alone, without the agents a reply started.
        "workflows" => say("row.subs", "chats".into()),
        _ => {}
    }
    match kept.resource_meters.as_str() {
        "off" => say("foot", json!(["usage", "gap", "settings"])),
        "bars" => say("meters", "bars".into()),
        _ => {}
    }
    own
}

/// `look` as a release kept it that had the small meters alone, with those 1.x's settings on this device name.
pub fn with_meters(mut look: Value, settings: Option<&str>) -> Value {
    if Appearance::read(settings).resource_meters == "bars" {
        put(&mut look, "meters", "bars".into());
    }
    look
}

/// `look` as a release kept it whose side panel had one size, which what a reply made keeps.
pub fn with_made(mut look: Value) -> Value {
    for side in ["width", "high"] {
        if let Some(own) = at(&look, &format!("panel.{side}")).cloned() {
            put(&mut look, &format!("panel.made.{side}"), own);
        }
    }
    look
}

/// `look` as a release kept it whose rows had three choices for how chats at work and those that ended look, or
/// as one copied from there: the ways they stand for.
pub fn with_ways(look: Value) -> Value {
    ways::taken_over(look)
}

/// `look` with the `way` of its rows that was kept beside it, where it says nothing of them itself: a release that knew
/// none wrote it since.
pub fn with_way(mut look: Value, way: &Value) -> Value {
    if way.is_object() && at(&look, "row.way").is_none() {
        put(&mut look, "row.way", way.clone());
    }
    look
}

/// What a release before 2.0.6 would leave out of `look` and of the reader's own `themes` as it keeps them: the way of the
/// rows, whole, the themes that were chosen, since it leaves out those it begins with itself, and the colors of a reply's
/// time by the id of their theme. None where nothing would be lost.
pub fn newer(look: &Value, themes: &[Value]) -> Option<Value> {
    let mut own = json!({});
    if let Some(way) = at(look, "row.way").filter(|way| ways::left_of(way) != **way) {
        own = json!({ "way": way });
    }
    for mode in Mode::BOTH {
        if let Some(chosen) = at(look, &format!("{}.theme", mode.name())) {
            own[mode.name()] = chosen.clone();
        }
    }
    for theme in themes {
        let Some(id) = theme["id"].as_str() else {
            continue;
        };
        for name in ["model", "commands"] {
            if let Some(color) = at(theme, "colors").and_then(|all| all.get(name)) {
                own["themes"][id][name] = color.clone();
            }
        }
    }
    own.as_object()
        .is_some_and(|own| !own.is_empty())
        .then_some(own)
}

/// `look` with what an older release left out of the way of its rows and of its themes, as `newer` has that.
pub fn with_newer(mut look: Value, newer: &Value) -> Value {
    if newer["way"].is_object() {
        let now = at(&look, "row.way").cloned().unwrap_or_else(|| json!({}));
        put(&mut look, "row.way", ways::brought_back(&newer["way"], now));
    }
    for mode in Mode::BOTH {
        // It says nothing of the theme it begins with itself, also where its user went back to that from the one chosen
        // here.
        let path = format!("{}.theme", mode.name());
        if newer[mode.name()].is_string() && at(&look, &path).is_none() {
            put(&mut look, &path, sheet_theme(mode).into());
        }
    }
    look
}

/// `theme` of the reader's own with the colors `newer` has of it, which an older release left out of it.
pub fn theme_with_newer(theme: &Value, newer: &Value) -> Value {
    let colors = &newer["themes"][theme["id"].as_str().unwrap_or_default()];
    merged(&json!({ "colors": colors }), theme)
}

/// `look` as a release kept it that had no tab for memories, which the one for the context has been since:
/// beside that of the changes, where its reader put the tabs in an order of their own.
pub fn with_context(mut look: Value) -> Value {
    let Some(tabs) = look.get_mut("tabs").and_then(Value::as_array_mut) else {
        return look;
    };
    let own = Value::from(Tab::Context.word());
    if !tabs.is_empty() && !tabs.contains(&own) {
        let beside = tabs.iter().position(|tab| tab == Tab::Changes.word());
        tabs.insert(beside.map_or(tabs.len(), |at| at + 1), own);
    }
    look
}

/// A look one can choose, by what differs in it from the design's own.
pub struct Look {
    pub id: &'static str,
    pub name: &'static str,
    pub own: fn() -> Value,
}

pub const LOOKS: [Look; 10] = [
    Look {
        id: "studio",
        name: "Studio",
        own: || json!({}),
    },
    Look {
        id: "light",
        name: "Light",
        own: || json!({"mode": "light"}),
    },
    // What releases before 2.0.6 began with.
    Look {
        id: "lime",
        name: "Lime",
        own: || json!({"dark": {"theme": "graphite"}, "light": {"theme": "paper"}}),
    },
    Look {
        id: "mint",
        name: "Mint",
        own: || {
            json!({
                "dark": {"colors": {"model": "#7cdd93", "commands": "#5296ee"}},
                "light": {"colors": {"model": "#1d8749", "commands": "#2a75d8"}},
                "row": {"way": {
                    "work": ["full", "sweep"],
                    "colors": {"work": "green", "name": "mint", "sweep": "aqua", "done": "blue"},
                }},
            })
        },
    },
    Look {
        id: "focus",
        name: "Focus",
        own: || {
            json!({
                "side": {"kind": "rail"}, "top": {"tabs": false}, "panel": {"open": false}, "limits": "ring",
                "chat": {"width": "narrow", "work": "line", "live": "line", "thoughts": "hidden", "strip": false},
                "chatText": 15, "chatFont": "Source Serif 4", "lines": "none",
            })
        },
    },
    Look {
        id: "control",
        name: "Control room",
        own: || {
            json!({
                "dark": {"theme": "midnight"}, "density": "compact", "row": {"lines": 2},
                "side": {"width": 310, "group": "state"}, "limits": "bars", "frame": "full",
                "corners": "subtle", "lines": "strong", "chat": {"work": "all"},
            })
        },
    },
    Look {
        id: "pixels",
        name: "Pixels",
        own: || json!({"game": 1}),
    },
    Look {
        id: "terminal",
        name: "Terminal",
        own: || {
            json!({
                "game": 1, "dark": {"theme": "black", "colors": {"accent": "#7cdd93"}},
                "font": "JetBrains Mono", "text": 12, "chatText": 13, "lines": "strong", "frame": "full",
                "density": "compact", "composer": "line", "chat": {"mine": "plain", "marks": "name"},
            })
        },
    },
    Look {
        id: "reading",
        name: "Reading",
        own: || {
            json!({
                "mode": "light", "light": {"theme": "sepia"}, "chatFont": "Source Serif 4", "chatText": 16,
                "density": "roomy",
                "chat": {"width": "narrow", "work": "line", "live": "line", "thoughts": "hidden", "strip": false},
                "panel": {"open": false}, "lines": "none",
            })
        },
    },
    Look {
        id: "before",
        name: "As in 2.0",
        own: || {
            json!({
                "side": {"width": 236, "find": "field", "lights": false},
                "lists": ["chats", "flows", "history", "screens"], "top": {"tabs": false},
                "head": ["archive", "snooze", "pin", "flow", "fork", "time", "context", "instructions"],
                "tools": ["mode", "fast", "attach", "templates"], "engine": "two", "limits": "bars",
                "foot": ["meters", "gauge", "usage", "accounts", "settings", "power"],
                "chat": {"marks": "tile", "work": "steps", "thoughts": "grouped", "strip": false},
                "panel": {"open": false}, "composer": "tall",
            })
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_differs_is_kept_and_each_value_stands_by_itself() {
        assert_eq!(Arranged::default().kept(), None);
        for look in &LOOKS {
            let own = Arranged::of(&(look.own)());
            assert_eq!(
                Arranged::of(&own.kept().unwrap_or(json!({}))),
                own,
                "{}",
                look.id
            );
        }
        // A word of another release, or a number where a word stands, leaves the rest as it is.
        let own = Arranged::of(&json!({
            "corners": "wavy", "text": 15, "chat": {"width": "wide", "work": 3}, "later": true,
        }));
        assert_eq!(own.corners, Corners::Round);
        assert_eq!(own.text, 15.);
        assert_eq!(own.chat.width, Width::Wide);
        assert_eq!(own.chat.work, Work::Read);
        // A list is one value.
        let own = Arranged::default().with("foot", json!(["settings"]));
        assert_eq!(own.kept(), Some(json!({"foot": ["settings"]})));
    }

    #[test]
    fn the_first_start_takes_over_what_settings_kept() {
        let own = taken_over(
            Some("system"),
            Some(
                r#"{"themes":{"dark":"nord"},"fonts":{"chat":"Source Serif 4 Variable"},"sizes":{"interface":15},
                    "chatWidth":0,"corners":0,"zoom":1.25,"subchats":"off","resourceMeters":"off"}"#,
            ),
        );
        let own = Arranged::of(&own);
        assert_eq!(own.mode, Shade::System);
        assert_eq!(own.dark.theme, "nord");
        assert_eq!(own.chat_letters(), "Source Serif 4");
        assert_eq!((own.text, own.zoom), (15., 1.25));
        assert_eq!(own.chat.width, Width::Full);
        assert_eq!((own.corners, own.row.subs), (Corners::Square, Subs::Off));
        assert!(!own.has_meters());
        assert_eq!(own.appearance(&[]).resource_meters, "off");
        assert_eq!(taken_over(None, None), json!({}));
        let own = taken_over(None, Some(r#"{"resourceMeters":"bars"}"#));
        assert_eq!(own, json!({"meters": "bars"}));
        let own = Arranged::of(&own);
        for (how, as_1x_has_it) in [("bars", "bars"), ("row", "bars"), ("compact", "compact")] {
            let own = own.with("meters", how.into());
            assert_eq!(own.appearance(&[]).resource_meters, as_1x_has_it);
        }
    }

    #[test]
    fn lines_stand_as_far_apart_as_chosen() {
        let own = Arranged::default();
        assert_eq!(own.appearance(&[]).line_spacing, 1.65);
        for chosen in [1.6, 1.7] {
            let own = own.with("leading", chosen.into());
            assert_eq!(own.appearance(&[]).line_spacing, chosen);
        }
    }

    #[test]
    fn a_changed_color_is_a_theme_of_its_own() {
        let own = Arranged::default().with("dark.colors.accent", "#ff0000".into());
        let theme = own.theme(Mode::Dark, &[]);
        assert_eq!(theme.colors.accent.hex(), "#ff0000");
        assert_eq!(theme.from.as_deref(), Some("leaf-dark"));
        let appearance = own.appearance(&[]);
        assert_eq!(appearance.theme(Mode::Dark).colors.accent.hex(), "#ff0000");
        assert_eq!(appearance.theme(Mode::Light).id, "leaf-light");
    }
}
