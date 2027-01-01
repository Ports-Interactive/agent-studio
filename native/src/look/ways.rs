//! How the chats of the lists look while they work, wait, ended, were read, ask or failed (`row.way` of a
//! look): any number of ways at once, the color of each state, and the light beside what ended or asks. The
//! sheet draws them (native/look/ways.css) by the values and the attributes made here, as the design's page
//! has them (its ways.js). Picked by the user on 2026-12-28 after a day with grey names alone; every other
//! way is a choice of Customize.
use super::{
    arranged::{Edge, at, choices, put},
    colors::{BLACK, Rgb, WHITE, contrast, readable},
    sheet::Mode,
    themes::ThemeLook,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{cell::RefCell, rc::Rc};

choices! {
    /// How the name of a chat that works by itself looks, and what is beside it.
    AtWork {
        Grey = "grey", Soft = "soft", White = "white", Tint = "tint", Full = "full", Sweep = "sweep",
        Line = "line", Faded = "faded",
    }
    /// What marks a chat that ended, asks or failed until its reader saw it.
    Mark {
        Ground = "ground", Edge = "edge", Name = "name", Tag = "tag", Says = "says", Badge = "badge",
        Bold = "bold",
    }
    /// What is left of that once they did.
    Read { Same = "same", Check = "check", Time = "time", Name = "name", Edge = "edge", Ground = "ground" }
    /// The light beside it.
    Light {
        Wash = "wash", Strip = "strip", Halo = "halo", Rim = "rim", Line = "line", Letters = "letters",
        Breath = "breath",
    }
    /// The colors a state can have: each by its name in the dark and in the light, where it is darker so
    /// that it can be read.
    Hue {
        White = "white", Grey = "grey", Red = "red", Orange = "orange", Amber = "amber", Yellow = "yellow",
        Lime = "lime", Green = "green", Mint = "mint", Aqua = "aqua", Teal = "teal", Blue = "blue",
        Violet = "violet", Pink = "pink",
    }
}

impl AtWork {
    pub fn name(self) -> &'static str {
        match self {
            Self::Grey => "Grey",
            Self::Soft => "Soft white",
            Self::White => "White",
            Self::Tint => "In its color",
            Self::Full => "In full color",
            Self::Sweep => "Moving light",
            Self::Line => "Line of steps",
            Self::Faded => "Faded icons",
        }
    }
}

impl Mark {
    pub fn name(self) -> &'static str {
        match self {
            Self::Ground => "Colored row",
            Self::Edge => "Edge",
            Self::Name => "Colored name",
            Self::Tag => "Tag with its time",
            Self::Says => "What it says",
            Self::Badge => "On its icon",
            Self::Bold => "Bold",
        }
    }
}

impl Read {
    pub fn name(self) -> &'static str {
        match self {
            Self::Same => "The same, quieter",
            Self::Check => "Hollow check",
            Self::Time => "Since when",
            Self::Name => "Tinted name",
            Self::Edge => "Thin edge",
            Self::Ground => "Faint row",
        }
    }
}

impl Light {
    pub fn name(self) -> &'static str {
        match self {
            Self::Wash => "Soft row",
            Self::Strip => "Strip at the edge",
            Self::Halo => "Lamp",
            Self::Rim => "Lit outline",
            Self::Line => "Line below",
            Self::Letters => "On the letters",
            Self::Breath => "Fading in and out",
        }
    }
}

impl Hue {
    pub fn name(self) -> &'static str {
        match self {
            Self::White => "White",
            Self::Grey => "Grey",
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Amber => "Amber",
            Self::Yellow => "Yellow",
            Self::Lime => "Lime",
            Self::Green => "Green",
            Self::Mint => "Mint",
            Self::Aqua => "Aqua",
            Self::Teal => "Teal",
            Self::Blue => "Blue",
            Self::Violet => "Violet",
            Self::Pink => "Pink",
        }
    }

    pub fn css(self, mode: Mode) -> &'static str {
        match mode {
            Mode::Dark => match self {
                Self::White => "#ececee",
                Self::Grey => "#8b8b94",
                Self::Red => "#f4877d",
                Self::Orange => "#fca864",
                Self::Amber => "#f2bd6b",
                Self::Yellow => "#eed469",
                Self::Lime => "#c4e88c",
                Self::Green => "#7cdd93",
                Self::Mint => "#acfdd1",
                Self::Aqua => "#77e8dc",
                Self::Teal => "#5fd3cf",
                Self::Blue => "#8ebdf5",
                Self::Violet => "#aa94fd",
                Self::Pink => "#f79cd0",
            },
            Mode::Light => match self {
                Self::White => "#1d1d21",
                Self::Grey => "#76767f",
                Self::Red => "#cf3f34",
                Self::Orange => "#c4600a",
                Self::Amber => "#a86a00",
                Self::Yellow => "#8b7000",
                Self::Lime => "#578514",
                Self::Green => "#1f8a4b",
                Self::Mint => "#059864",
                Self::Aqua => "#009fac",
                Self::Teal => "#0b8782",
                Self::Blue => "#2b6fd2",
                Self::Violet => "#6b4fdc",
                Self::Pink => "#bb3a87",
            },
        }
    }
}

/// The color of each state. What was read has that of what is finished until it is given one of its own, and so have
/// the names at work, with the light that goes over them, that of what works.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Hues {
    pub work: Hue,
    pub name: Option<Hue>,
    pub sweep: Option<Hue>,
    pub wait: Hue,
    pub done: Hue,
    pub read: Option<Hue>,
    pub asks: Hue,
    pub bad: Hue,
}

impl Hues {
    pub fn read(&self) -> Hue {
        self.read.unwrap_or(self.done)
    }

    pub fn name(&self) -> Hue {
        self.name.unwrap_or(self.work)
    }

    pub fn sweep(&self) -> Hue {
        self.sweep.unwrap_or(self.work)
    }
}

/// Several colors at once, by a name: of what works, waits, is finished, asks and failed, and of names at work and the
/// light over them, where those have their own.
pub struct Set {
    pub name: &'static str,
    pub hues: [Hue; 5],
    pub names: Option<[Hue; 2]>,
}

impl Set {
    pub fn all(&self) -> Hues {
        let [work, wait, done, asks, bad] = self.hues;
        Hues {
            work,
            name: self.names.map(|[name, _]| name),
            sweep: self.names.map(|[_, sweep]| sweep),
            wait,
            done,
            read: None,
            asks,
            bad,
        }
    }
}

const fn set(name: &'static str, hues: [Hue; 5]) -> Set {
    Set {
        name,
        hues,
        names: None,
    }
}

const fn named(name: &'static str, hues: [Hue; 5], names: [Hue; 2]) -> Set {
    Set {
        names: Some(names),
        ..set(name, hues)
    }
}

pub const SETS: [Set; 9] = {
    use Hue::*;
    [
        set("Blue and green", [Blue, Grey, Green, Amber, Red]),
        named(
            "Green and blue",
            [Green, Grey, Blue, Amber, Red],
            [Mint, Aqua],
        ),
        set("Lime and blue", [Lime, Grey, Blue, Amber, Red]),
        set("White and lime", [White, Grey, Lime, Amber, Red]),
        set("Teal and violet", [Teal, Grey, Violet, Yellow, Red]),
        set("Yellow and green", [Yellow, Grey, Green, Violet, Red]),
        set("Grey and orange", [Grey, Grey, Orange, Pink, Red]),
        set("Blue and white", [Blue, Grey, White, Amber, Red]),
        set("Violet and pink", [Violet, Grey, Pink, Yellow, Red]),
    ]
};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Way {
    pub work: Vec<AtWork>,
    pub mark: Vec<Mark>,
    pub read: Vec<Read>,
    pub light: Vec<Light>,
    /// From where the light comes.
    pub sides: Vec<Edge>,
    /// How strong it is, and how far it goes.
    pub power: f32,
    pub reach: f32,
    pub colors: Hues,
}

/// The least and the most of a light's strength and of how far it goes.
pub const LIT: [f32; 2] = [10., 100.];

impl Way {
    /// The one the app begins with: the user's pick of 2026-12-28.
    pub fn first() -> Self {
        Self {
            work: vec![AtWork::Grey, AtWork::Tint, AtWork::Sweep],
            mark: vec![Mark::Tag, Mark::Badge],
            read: vec![Read::Same],
            light: vec![Light::Strip],
            sides: vec![Edge::Right],
            power: 60.,
            reach: 35.,
            colors: SETS[0].all(),
        }
    }

    /// Each way once, in the order they are listed, a side for the light to come from, and a light that shows.
    pub(super) fn settled(mut self) -> Self {
        fn each<T: Copy + PartialEq>(own: &mut Vec<T>, all: &[T]) {
            *own = all
                .iter()
                .copied()
                .filter(|one| own.contains(one))
                .collect();
        }
        each(&mut self.work, AtWork::ALL);
        each(&mut self.mark, Mark::ALL);
        each(&mut self.read, Read::ALL);
        each(&mut self.light, Light::ALL);
        each(&mut self.sides, Edge::ALL);
        if self.sides.is_empty() {
            self.sides = vec![Edge::Right];
        }
        let [least, most] = LIT;
        self.power = self.power.clamp(least, most);
        self.reach = self.reach.clamp(least, most);
        self
    }

    pub fn works(&self, way: AtWork) -> bool {
        self.work.contains(&way)
    }

    /// Whether the light over names at work comes to each by the place of its line in the list (`--place`): so it goes
    /// down that at a slant.
    pub fn slants(&self) -> bool {
        self.works(AtWork::Full) && self.works(AtWork::Sweep)
    }

    pub fn marks(&self, way: Mark) -> bool {
        self.mark.contains(&way)
    }

    pub fn reads(&self, way: Read) -> bool {
        self.read.contains(&way)
    }

    /// What the page says of them, by its attributes.
    pub fn attributes(&self) -> [(&'static str, String); 4] {
        fn words<T: Copy>(own: &[T], word: fn(T) -> &'static str) -> String {
            let words: Vec<&str> = own.iter().map(|one| word(*one)).collect();
            words.join(" ")
        }
        [
            ("data-work", words(&self.work, AtWork::word)),
            ("data-mark", words(&self.mark, Mark::word)),
            ("data-read", words(&self.read, Read::word)),
            ("data-light", words(&self.light, Light::word)),
        ]
    }

    /// The values the sheet goes by: the color of each state, and those of names at work, as they read in the list of a
    /// theme that `shows` these. What runs and what is over has its color on a page too, `--c-work` and `--c-done`: a
    /// theme can have a dark list beside a light page.
    pub fn values(&self, mode: Mode, shows: Shows) -> Vec<(&'static str, String)> {
        let ground = shows.sidebar;
        let reads = reads_on(ground, shows.text);
        let color = |own: Hue| reads(Rgb::parse(own.css(mode)).unwrap_or(ground));
        let hue = |own: Hue| color(own).hex();
        let on_page = reads_on(shows.page, shows.text);
        let on_page = |own: Hue| on_page(Rgb::parse(own.css(mode)).unwrap_or(shows.page)).hex();
        let works = hue(self.colors.work);
        let names = hue(self.colors.name());
        let read = color(self.colors.read());
        let (text, soft, muted, quiet) = (
            "var(--text)",
            "var(--text-secondary)",
            "var(--text-muted)",
            "var(--text-quiet)",
        );
        // For a name at work, one that waits, one under another chat, and the time.
        let inks = |way: AtWork| -> Option<[String; 4]> {
            let of = |inks: [&str; 4]| Some(inks.map(str::to_owned));
            match way {
                AtWork::Grey => of([quiet; 4]),
                AtWork::Soft => of([soft, soft, muted, muted]),
                AtWork::White => of([text, text, soft, muted]),
                AtWork::Tint => Some([
                    mix(&names, 55., soft),
                    soft.into(),
                    mix(&names, 40., muted),
                    mix(&names, 40., muted),
                ]),
                // One that waits, and the time, are quieter beside it.
                AtWork::Full => Some([
                    names.clone(),
                    mix(soft, 50., quiet),
                    names.clone(),
                    quiet.into(),
                ]),
                _ => None,
            }
        };
        let mut own: Vec<AtWork> = self.work.clone();
        own.retain(|way| inks(*way).is_some());
        if own.is_empty() {
            own.push(AtWork::Soft);
        }
        // Several inks are one, each by the same share.
        let blended = |at: usize| {
            let all = own.iter().filter_map(|way| inks(*way));
            let mut had = String::new();
            for (count, ink) in all.enumerate() {
                had = match count {
                    0 => ink[at].clone(),
                    count => mix(&ink[at], 100. / (count as f32 + 1.), &had),
                };
            }
            had
        };
        let waits = hue(self.colors.wait);
        // The name of the open chat is brighter, and white where those at work are not grey.
        let open = match own.iter().all(|way| *way == AtWork::Grey) {
            true => soft,
            false => text,
        };
        // Brighter is what stands out more from the list's ground.
        let (pale, bright) = match ground.is_dark() {
            true => ("#ececee", "#ffffff"),
            false => ("#101014", "#000000"),
        };
        // The light over names has its own color. Where they show that very one it is brighter, or nothing of it would be
        // seen, and so it is where it goes in the color of what works over names that show none.
        let light = hue(self.colors.sweep());
        let is_tinted = own.contains(&AtWork::Tint);
        let under = match is_tinted || own.contains(&AtWork::Full) {
            true => &names,
            false => &works,
        };
        let [band, core] = match light == *under {
            true if is_tinted => [mix(&light, 50., pale), mix(&light, 45., bright)],
            true => [light.clone(), mix(&light, 45., bright)],
            false => [light.clone(), light],
        };
        vec![
            ("--c-rest", mix(&waits, 70., "var(--bg-sidebar)")),
            ("--c-wait", waits),
            ("--row-done", hue(self.colors.done)),
            ("--c-done", on_page(self.colors.done)),
            ("--c-read", read.hex()),
            // What was read, in a quieter voice.
            ("--c-dim", reads(shows.muted.mix(read, 0.66)).hex()),
            ("--c-asks", hue(self.colors.asks)),
            ("--c-bad", hue(self.colors.bad)),
            ("--works", blended(0)),
            ("--waits", blended(1)),
            ("--below", blended(2)),
            ("--when", blended(3)),
            // And the time on the open chat's ground, where the quietest would not read.
            ("--when-on", reads(shows.muted).hex()),
            ("--open", open.into()),
            ("--band", band),
            ("--core", core),
            ("--row-work", works),
            ("--c-work", on_page(self.colors.work)),
        ]
    }

    /// The lights of a row, each as the sheet has it told: how strong they are and how far they go is its
    /// reader's.
    pub fn lit(&self) -> Rc<Lit> {
        thread_local!(static KNOWN: RefCell<Vec<(Shone, Rc<Lit>)>> = const { RefCell::new(Vec::new()) });
        /// As many as show side by side in Customize, and a slider that is dragged.
        const KEPT: usize = 64;
        let own = Shone {
            light: self.light.clone(),
            sides: self.sides.clone(),
            power: self.power,
            reach: self.reach,
            tag: self.marks(Mark::Tag),
        };
        KNOWN.with_borrow_mut(|known| {
            if let Some((_, lit)) = known.iter().find(|(of, _)| *of == own) {
                return lit.clone();
            }
            let lit = Rc::new(own.lit());
            if known.len() >= KEPT {
                known.remove(0);
            }
            known.push((own, lit.clone()));
            lit
        })
    }
}

/// What a color comes to on `ground`, where it would not read there, or no letter of the ground's on it: as it is, or
/// lighter or darker. What lies on that ground is a little nearer to its `ink`.
fn reads_on(ground: Rgb, ink: Rgb) -> impl Fn(Rgb) -> Rgb {
    /// As much as small text needs.
    const READS: f64 = 4.5;
    // In the list the open chat's, as the sheet has it, and on a page its cards. Where not even white or black would read
    // on both, the ground alone counts.
    let both = [ground, ground.mix(ink, 0.08)];
    let best = |on: &[Rgb]| {
        let least = |end: Rgb| {
            let each = on.iter().map(|own| contrast(end, *own));
            each.fold(f64::INFINITY, f64::min)
        };
        least(WHITE).max(least(BLACK))
    };
    let count = if best(&both) >= READS { 2 } else { 1 };
    // On a ground in the middle nothing but near white or near black reads so well, and all states would look the same:
    // there it is less, by which each keeps its hue.
    let ratio = READS.min(0.75 * best(&both[..count]));
    // Rounded first as it is written, so what is checked is what shows.
    move |own| {
        let own = Rgb::parse(&own.hex()).unwrap_or(own);
        readable(own, &both[..count], ratio)
    }
}

/// What the colors of the rows go by in a theme: the ground of the list, its text and its quiet text, and the ground of
/// a page.
#[derive(Clone, Copy)]
pub struct Shows {
    pub sidebar: Rgb,
    pub page: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
}

impl Shows {
    pub fn of(theme: &ThemeLook) -> Self {
        let names = ["sidebar", "background", "text", "muted"];
        let [sidebar, page, text, muted] = names.map(|name| theme.shown[name]);
        Self {
            sidebar,
            page,
            text,
            muted,
        }
    }
}

/// `color-mix()` of the two.
fn mix(one: &str, share: f32, other: &str) -> String {
    let share = (share * 100.).round() / 100.;
    format!("color-mix(in srgb, {one} {share}%, {other})")
}

/// What the lights of a row go by.
#[derive(Clone, PartialEq)]
struct Shone {
    light: Vec<Light>,
    sides: Vec<Edge>,
    power: f32,
    reach: f32,
    tag: bool,
}

/// The lights of a row.
#[derive(Debug, PartialEq)]
pub struct Lit {
    /// Each by its classes, with what it says of itself.
    pub each: Vec<(&'static str, String)>,
    /// What the letters of the name say of themselves, where they are lit.
    pub letters: Option<String>,
    /// From where they come as they do.
    pub from: &'static str,
}

/// How a light fades: fast at first, then slowly to nothing.
fn fades(share: f32, reach: f32, curve: f32) -> String {
    const STOPS: u8 = 12;
    let stop = |at: u8| {
        let along = f32::from(at) / f32::from(STOPS);
        let shows = share * (1. - along).powf(curve);
        let place = reach * along;
        format!("color-mix(in srgb, var(--is) {shows:.1}%, transparent) {place:.1}%")
    };
    (0..=STOPS).map(stop).collect::<Vec<_>>().join(", ")
}

impl Shone {
    fn lit(&self) -> Lit {
        let (p, r) = (self.power / 100., self.reach / 100.);
        let has = |way: Light| self.light.contains(&way);
        // What comes and goes is a light: the lamp where there is none beside it but the letters, which stay to be read.
        let none = |own: &Light| matches!(own, Light::Breath | Light::Letters);
        let lamp = has(Light::Halo) || has(Light::Breath) && self.light.iter().all(none);
        let on = |side: Edge| self.sides.contains(&side);
        let along = |share: f32, far: f32, curve: f32| {
            let sides = self.sides.iter().map(|side| {
                let turn = if *side == Edge::Left { 90 } else { 270 };
                let fades = fades(share.min(100.), far, curve);
                format!("linear-gradient({turn}deg, {fades})")
            });
            sides.collect::<Vec<_>>().join(", ")
        };
        let mut each = Vec::new();
        if has(Light::Rim) {
            let rim = along(130. * p, 25. + 110. * r, 1.6);
            each.push(("i.shine.l-rim", format!("background:{rim}")));
            let within = along(24. * p, 20. + 85. * r, 1.8);
            let within = format!("background:{within}, var(--under)");
            each.push(("i.shine.l-rim-in", within));
        }
        if has(Light::Wash) {
            let wash = along(52. * p, 25. + 100. * r, 2.1);
            each.push(("i.shine.l-wash", format!("background:{wash}")));
        }
        if has(Light::Line) {
            let up = self.sides.iter().map(|side| {
                let at = if *side == Edge::Left { "0" } else { "100%" };
                let fades = fades((55. * p).min(100.), 100., 2.);
                let wide = 20. + 75. * r;
                format!("radial-gradient({wide}% 100% at {at} 100%, {fades})")
            });
            let up = up.collect::<Vec<_>>().join(", ");
            each.push(("i.shine.l-line-up", format!("background:{up}")));
            let line = along(165. * p, 25. + 110. * r, 1.5);
            each.push(("i.shine.l-line", format!("background:{line}")));
        }
        for side in &self.sides {
            let left = *side == Edge::Left;
            let word = side.word();
            if has(Light::Strip) {
                let long = 50. + 380. * r;
                let at = if left { "0" } else { "100%" };
                let fades = fades((72. * p).min(100.), 100., 2.1);
                let class = match left {
                    true => "i.shine.l-strip.left",
                    false => "i.shine.l-strip.right",
                };
                let own = format!(
                    "width:{long}px;height:68px;background:radial-gradient({long}px 34px at {at} 50%, {fades})"
                );
                each.push((class, own));
            }
            if lamp {
                // It shines around the light at the row's end, or around the tag there, which is wider.
                let around = !left && self.tag;
                let (wide, high) = (60. + 150. * r, 50. + 70. * r);
                let wider = if around { wide + 50. } else { wide };
                let aside = match (around, left) {
                    (true, _) => 36. - wide / 2. - 25.,
                    (false, true) => 16.5 - wide / 2.,
                    (false, false) => 15. - wide / 2.,
                };
                let fades = fades((100. * p).min(100.), 100., 2.5);
                let class = match left {
                    true => "i.shine.l-halo.left",
                    false => "i.shine.l-halo.right",
                };
                let own = format!(
                    "width:{wider}px;height:{high}px;{word}:{aside}px;background:radial-gradient(closest-side, {fades})"
                );
                each.push((class, own));
            }
        }
        let both = on(Edge::Left) && on(Edge::Right);
        let letters = has(Light::Letters).then(|| {
            let turn = if on(Edge::Left) { 90 } else { 270 };
            let lit = mix("var(--is)", (40. + 100. * p).min(100.), "var(--text)");
            let half = mix("var(--is)", 20. + 65. * p, "var(--text)");
            let (halves, ends) = (6. + 42. * r, 20. + 95. * r);
            let stops = match both {
                // Each goes no further than the middle.
                true => {
                    let (halves, ends) = (halves / 2., (ends / 2.).min(50.));
                    let back = format!("{half} {}%, {lit}", 100. - halves);
                    format!(
                        "{lit}, {half} {halves}%, var(--text) {ends}%, var(--text) {}%, {back}",
                        100. - ends
                    )
                }
                false => format!("{lit}, {half} {halves}%, var(--text) {ends}%"),
            };
            format!("background-image:linear-gradient({turn}deg, {stops})")
        });
        Lit {
            each,
            letters,
            from: match (both, on(Edge::Left)) {
                (true, _) => "inset(0 50%)",
                (false, true) => "inset(0 100% 0 0)",
                (false, false) => "inset(0 0 0 100%)",
            },
        }
    }
}

/// `look` as a release kept it that had three choices in the place of all of these: how grey names at work were,
/// their faded icons and the colored rows of what ended or asked. Whoever changed one of them keeps their rows,
/// in the ways those stand for; whoever changed none has what the app begins with now.
pub(super) fn taken_over(mut look: Value) -> Value {
    let Some(row) = look.get_mut("row").and_then(Value::as_object_mut) else {
        return look;
    };
    let said = ["fade", "dim", "lit"].map(|name| row.remove(name));
    if said.iter().all(Option::is_none) || row.contains_key("way") {
        return look;
    }
    let [fade, dim, lit] = said;
    let is_on = |own: Option<Value>| own.and_then(|own| own.as_bool()).unwrap_or(true);
    let grey = match fade.as_ref().and_then(Value::as_str) {
        Some("off" | "little") => AtWork::Soft,
        _ => AtWork::Grey,
    };
    let faded = is_on(dim).then_some(AtWork::Faded);
    let way = Way {
        work: [grey].into_iter().chain(faded).collect(),
        mark: is_on(lit).then_some(Mark::Ground).into_iter().collect(),
        read: Vec::new(),
        light: Vec::new(),
        // The colors they had then, whichever are to be chosen now.
        colors: set(
            "Before",
            [Hue::Lime, Hue::Grey, Hue::Blue, Hue::Amber, Hue::Red],
        )
        .all(),
        ..Way::first()
    };
    let way = json!(way);
    row.insert("way".into(), way);
    look
}

/// `now`, the way of the rows as a release before 2.0.6 may have kept it last, with what that left out of `way`, which this
/// one had kept before. Whatever was changed there since stays: of how names at work look, which is one choice, and of each
/// other color.
pub(super) fn brought_back(way: &Value, mut now: Value) -> Value {
    const NAMES: [&str; 4] = ["work", "colors.work", "colors.name", "colors.sweep"];
    const OTHERS: [&str; 5] = [
        "colors.wait",
        "colors.done",
        "colors.read",
        "colors.asks",
        "colors.bad",
    ];
    let left = left_of(way);
    let stands = |path: &&str| at(&now, path) == at(&left, path);
    let mut back: Vec<&str> = OTHERS.into_iter().filter(stands).collect();
    if NAMES.iter().all(stands) {
        back.extend(NAMES);
    }
    for path in back {
        if let Some(own) = at(way, path) {
            put(&mut now, path, own.clone());
        }
    }
    now
}

/// What a release before 2.0.6 leaves of the `way` of the rows as it keeps that: it knows no names in full color, no color
/// of names or of the light over them, and neither Mint nor Aqua.
pub(super) fn left_of(way: &Value) -> Value {
    let is_new = |word: &Value| ["full", "mint", "aqua"].iter().any(|own| word == own);
    let mut left = Map::new();
    for (name, value) in way.as_object().into_iter().flatten() {
        let value = match value.is_object() {
            true => left_of(value),
            false => value.clone(),
        };
        let is_known = match &value {
            Value::Array(words) => !words.iter().any(is_new),
            Value::Object(all) => !all.is_empty(),
            word => !is_new(word) && !["name", "sweep"].contains(&name.as_str()),
        };
        if is_known {
            left.insert(name.clone(), value);
        }
    }
    Value::Object(left)
}

/// What a way differs in from the one the app begins with, for a look or a template that says no more.
pub fn way(own: Value) -> Value {
    let mut row = Map::new();
    row.insert("way".into(), own);
    json!({ "row": row })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{
        Arranged,
        themes::{self, Theme},
    };

    #[test]
    fn whoever_changed_the_rows_of_before_keeps_them() {
        let of = |row: Value| Arranged::of(&taken_over(json!({ "row": row }))).row.way;
        assert_eq!(of(json!({ "lines": 2 })), Way::first());
        let grey = of(json!({ "fade": "medium" }));
        assert_eq!(grey.work, [AtWork::Grey, AtWork::Faded]);
        assert_eq!(
            (grey.mark.as_slice(), grey.light.len()),
            (&[Mark::Ground][..], 0)
        );
        // In the colors those releases had, whichever sets there are now.
        let own = grey.colors;
        assert_eq!((own.work, own.done), (Hue::Lime, Hue::Blue));
        assert_eq!((own.name, own.sweep, own.read), (None, None, None));
        let was = SETS.iter().find(|set| set.name == "Lime and blue");
        assert_eq!(own, was.unwrap().all());
        let plain = of(json!({ "fade": "off", "dim": false, "lit": false }));
        assert_eq!((plain.work, plain.mark), (vec![AtWork::Soft], Vec::new()));
        // One that has ways of its own already has only what is left of before taken away.
        let own = json!({ "row": { "dim": false, "way": { "work": ["white"] } } });
        let own = taken_over(own);
        assert_eq!(own, json!({ "row": { "way": { "work": ["white"] } } }));
        assert_eq!(Arranged::of(&own).row.way.work, [AtWork::White]);
        assert_eq!(taken_over(json!({ "text": 15 })), json!({ "text": 15 }));
    }

    #[test]
    fn each_way_stands_once_in_its_place() {
        let own = json!({ "row": { "way": {
            "work": ["sweep", "grey", "sweep"], "sides": [], "power": 400, "reach": 2,
        } } });
        let way = Arranged::of(&own).row.way;
        assert_eq!(way.work, [AtWork::Grey, AtWork::Sweep]);
        assert_eq!(way.sides, [Edge::Right]);
        assert_eq!((way.power, way.reach), (100., 10.));
        let words = way.attributes();
        assert_eq!(words[0], ("data-work", "grey sweep".to_owned()));
        assert_eq!(words[1], ("data-mark", "tag badge".to_owned()));
    }

    #[test]
    fn names_at_work_are_all_of_their_inks_by_the_same_share() {
        let shows = Shows::of(&themes::preset("graphite").unwrap().look());
        let value = |way: &Way, name: &str| {
            let values = way.values(Mode::Dark, shows).into_iter();
            let own = values.into_iter().find(|(own, _)| *own == name);
            own.unwrap().1
        };
        let first = Way::first();
        assert_eq!(value(&first, "--c-work"), "#8ebdf5");
        assert_eq!(value(&first, "--c-read"), value(&first, "--c-done"));
        assert_eq!(
            value(&first, "--works"),
            "color-mix(in srgb, color-mix(in srgb, #8ebdf5 55%, var(--text-secondary)) 50%, var(--text-quiet))"
        );
        assert_eq!(value(&first, "--open"), "var(--text)");
        // The moving light alone goes over names in a soft white.
        let swept = Way {
            work: vec![AtWork::Sweep],
            ..Way::first()
        };
        assert_eq!(value(&swept, "--works"), "var(--text-secondary)");
        assert_eq!(value(&swept, "--band"), "#8ebdf5");
        let grey = Way {
            work: vec![AtWork::Grey],
            ..Way::first()
        };
        assert_eq!(value(&grey, "--open"), "var(--text-secondary)");
    }

    /// Names at work and the light over them have the color of what works, or each one of its own.
    #[test]
    fn names_at_work_can_have_a_color_of_their_own_and_their_light_another() {
        let shows = Shows::of(&themes::preset("leaf-dark").unwrap().look());
        let of = |work: &[AtWork], colors: Hues| {
            let way = Way {
                work: work.to_vec(),
                colors,
                ..Way::first()
            };
            let values = way.values(Mode::Dark, shows);
            ["--works", "--below", "--when", "--core", "--c-work"].map(|name| {
                let own = values.iter().find(|(own, _)| *own == name);
                own.unwrap().1.clone()
            })
        };
        let full = [AtWork::Full, AtWork::Sweep];
        let set = |name: &str| SETS.iter().find(|set| set.name == name).unwrap().all();
        let quiet = "var(--text-quiet)";
        // The owner's pick of 2026-12-31.
        let picked = of(&full, set("Green and blue"));
        assert_eq!(picked, ["#acfdd1", "#acfdd1", quiet, "#77e8dc", "#7cdd93"]);
        // Without colors of their own the light is a brighter one of the names'.
        let core = "color-mix(in srgb, #8ebdf5 45%, #ffffff)";
        let blue = of(&full, set("Blue and green"));
        assert_eq!(blue, ["#8ebdf5", "#8ebdf5", quiet, core, "#8ebdf5"]);
        // And the plain one of what works over names in another.
        let named = Hues {
            name: Some(Hue::Mint),
            ..set("Blue and green")
        };
        let named = of(&full, named);
        assert_eq!(named, ["#acfdd1", "#acfdd1", quiet, "#8ebdf5", "#8ebdf5"]);
        let tinted = of(&[AtWork::Tint, AtWork::Sweep], set("Green and blue"));
        assert_eq!(
            tinted[0],
            "color-mix(in srgb, #acfdd1 55%, var(--text-secondary))"
        );
        // What tells is the color that shows, not whether one was chosen: over names of the very same one the light is
        // brighter, or nothing of it would be seen.
        let chosen = |name: Hue, sweep: Option<Hue>| Hues {
            name: Some(name),
            sweep,
            ..set("Blue and green")
        };
        assert_eq!(of(&full, chosen(Hue::Blue, None)), blue);
        assert_eq!(of(&full, chosen(Hue::Blue, Some(Hue::Blue))), blue);
        let core = "color-mix(in srgb, #acfdd1 45%, #ffffff)";
        assert_eq!(of(&full, chosen(Hue::Mint, Some(Hue::Mint)))[3], core);
        // Over grey names no color of theirs shows, so theirs changes nothing of it.
        let grey = [AtWork::Grey, AtWork::Sweep];
        let plain = of(&grey, set("Blue and green"));
        assert_eq!(of(&grey, chosen(Hue::Mint, None)), plain);
        assert_eq!(of(&grey, chosen(Hue::Mint, Some(Hue::Aqua)))[3], "#77e8dc");
    }

    /// A theme of its reader can have a dark list in a light window, or a light one in a dark window: what goes over names
    /// stands out from the ground they are on.
    #[test]
    fn the_light_over_names_is_brighter_than_them_on_whatever_ground_the_list_has() {
        let way = Way {
            work: vec![AtWork::Full, AtWork::Sweep],
            ..Way::first()
        };
        for (sidebar, end) in [("#0c0c0e", "#ffffff"), ("#f6f6f7", "#000000")] {
            for mode in [Mode::Dark, Mode::Light] {
                let shows = Shows {
                    sidebar: Rgb::parse(sidebar).unwrap(),
                    page: Rgb::parse(sidebar).unwrap(),
                    text: Rgb::parse(end).unwrap(),
                    muted: Rgb::parse("#808080").unwrap(),
                };
                let values = way.values(mode, shows);
                let value = |own: &str| &values.iter().find(|(name, _)| *name == own).unwrap().1;
                let core = value("--core");
                let ends = core.ends_with(&format!(" 45%, {end})"));
                assert!(ends, "{core} on {sidebar} in {mode:?}");
                let open = shows.sidebar.mix(shows.text, 0.08);
                let time = Rgb::parse(value("--when-on")).unwrap();
                assert!(contrast(time, open) > 4.49, "{} on {sidebar}", time.hex());
            }
        }
    }

    /// A tag is a color with letters of the list's ground on it, and a mark one on that ground, which is another one where
    /// the chat is open. What was read has a quieter color of its own, that reads as well.
    #[test]
    fn the_colors_of_the_rows_read_on_every_ground() {
        /// The color, or that of a mix of two.
        fn shown(own: &str) -> Rgb {
            let mix = own.strip_prefix("color-mix(in srgb, ");
            let Some((one, other)) = mix.and_then(|own| own.split_once("%, ")) else {
                return Rgb::parse(own).unwrap();
            };
            let (one, share) = one.split_once(' ').unwrap();
            let [one, other] =
                [one, other.trim_end_matches(')')].map(|own| Rgb::parse(own).unwrap());
            other.mix(one, share.parse::<f64>().unwrap() / 100.)
        }
        for look in themes::PRESETS.iter().map(Theme::look) {
            let (mode, shows) = (look.base, Shows::of(&look));
            let open = shows.sidebar.mix(shows.text, 0.08);
            for hue in Hue::ALL {
                let way = Way {
                    work: vec![AtWork::Full, AtWork::Sweep],
                    colors: Hues {
                        name: Some(*hue),
                        sweep: Some(*hue),
                        done: *hue,
                        ..SETS[0].all()
                    },
                    ..Way::first()
                };
                let values = way.values(mode, shows);
                let holds = |name: &str, grounds: [Rgb; 2]| {
                    let own = values.iter().find(|(own, _)| *own == name);
                    let color = shown(&own.unwrap().1);
                    for ground in grounds {
                        let reads = contrast(color, ground);
                        let on = ground.hex();
                        assert!(reads >= 4.49, "{name} {hue:?} on {on}: {reads}");
                    }
                };
                for name in ["--row-done", "--c-dim", "--works", "--core", "--when-on"] {
                    holds(name, [shows.sidebar, open]);
                }
                holds("--c-done", [shows.page, shows.page.mix(shows.text, 0.08)]);
            }
        }
    }

    /// On a gray in the middle only near white or near black reads so well. There each state still has a color of its own.
    #[test]
    fn the_states_are_told_apart_on_every_ground() {
        let grays = ["#4a4a4a", "#6a6a6a", "#707070", "#757575", "#808080"];
        for sidebar in grays.into_iter().chain(["#5fd3cf", "#1f8a4b", "#c4600a"]) {
            for text in [WHITE, BLACK] {
                for mode in [Mode::Dark, Mode::Light] {
                    let ground = Rgb::parse(sidebar).unwrap();
                    let shows = Shows {
                        sidebar: ground,
                        page: ground,
                        text,
                        muted: text,
                    };
                    let values = Way::first().values(mode, shows).into_iter();
                    let states = ["--c-work", "--c-wait", "--c-done", "--c-asks", "--c-bad"];
                    let values = values.filter(|(name, _)| states.contains(name));
                    let colors: Vec<Rgb> =
                        values.map(|(_, own)| Rgb::parse(&own).unwrap()).collect();
                    assert_eq!(colors.len(), states.len());
                    for (at, one) in colors.iter().enumerate() {
                        assert!(contrast(*one, ground) > 3.3, "{} on {sidebar}", one.hex());
                        for other in &colors[at + 1..] {
                            let apart = [one.r - other.r, one.g - other.g, one.b - other.b];
                            let most = apart.map(f64::abs).into_iter().fold(0., f64::max);
                            let two = [one.hex(), other.hex()];
                            assert!(most > 12., "{two:?} on {sidebar} in {mode:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_light_is_as_strong_and_goes_as_far_as_chosen() {
        let lit = Way::first().lit();
        let [(class, style)] = lit.each.as_slice() else {
            panic!("one light");
        };
        assert_eq!(*class, "i.shine.l-strip.right");
        assert!(style.starts_with("width:183px;height:68px;"), "{style}");
        assert!(
            style.contains("at 100% 50%, color-mix(in srgb, var(--is) 43.2%, transparent) 0.0%")
        );
        assert!(style.ends_with("var(--is) 0.0%, transparent) 100.0%)"));
        assert_eq!(
            (lit.from, lit.letters.as_ref()),
            ("inset(0 0 0 100%)", None)
        );
        // It is worked out once.
        assert!(Rc::ptr_eq(&lit, &Way::first().lit()));
        let all = Way {
            light: Light::ALL.to_vec(),
            sides: Edge::ALL.to_vec(),
            ..Way::first()
        };
        let lit = all.lit();
        let classes: Vec<&str> = lit.each.iter().map(|(class, _)| *class).collect();
        assert_eq!(
            classes,
            [
                "i.shine.l-rim",
                "i.shine.l-rim-in",
                "i.shine.l-wash",
                "i.shine.l-line-up",
                "i.shine.l-line",
                "i.shine.l-strip.left",
                "i.shine.l-halo.left",
                "i.shine.l-strip.right",
                "i.shine.l-halo.right"
            ]
        );
        assert_eq!(lit.from, "inset(0 50%)");
        // On the letters it is as strong as chosen, over all of the slider's way, and goes no further than the
        // middle from both sides.
        for sides in [&Edge::ALL[..1], Edge::ALL] {
            let letters = |power: f32, reach: f32| {
                let own = Way {
                    power,
                    reach,
                    sides: sides.to_vec(),
                    ..all.clone()
                };
                own.lit().letters.clone().unwrap()
            };
            let each: Vec<String> = (10..=100).map(|power| letters(power as f32, 35.)).collect();
            assert!(each.windows(2).all(|two| two[0] != two[1]), "{each:?}");
            for reach in (10..=100).step_by(5) {
                let own = letters(60., reach as f32);
                // Without how much of the color each stop has.
                let parts: Vec<&str> = own.split(") ").collect();
                let stops = parts.windows(2).filter(|two| !two[0].ends_with("var(--is"));
                let stops = stops.filter_map(|two| two[1].split('%').next()?.parse().ok());
                let stops: Vec<f32> = stops.collect();
                assert_eq!(stops.len(), sides.len() * 2, "{own}");
                assert!(stops.windows(2).all(|two| two[0] <= two[1]), "{own}");
            }
        }
    }
}
