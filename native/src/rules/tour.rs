//! Goes through the window as somebody who presses everything once, and holds what they see to the rules. Every place is
//! gone to first; then each control found there is pressed, once for all that are alike, and what that opens is a place
//! too.
use super::{
    Breaks, Tally, clear, films, lined,
    named::{self, is_control},
    reached, readable,
    seen::{Drawn, Look},
    stand::{Kept, LARGEST, SMALLEST, Stand, USUAL},
    worlds::{self, Place, World},
};
use crate::look::themes::PRESETS;
use agent_studio_markup::rules::{Part, Rule};
use gpui_kit::{Bounds, MouseButton, Pixels, Point, accesskit::Role, point, px};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::{
        Condvar, LazyLock, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

/// An element's tag and classes, without what of it changes.
fn bare(part: &Part) -> &str {
    part.sign.split('[').next().unwrap_or_default()
}

/// What kind of thing it is: its tag and first class.
pub fn kind(part: &Part) -> String {
    bare(part).split('.').take(2).collect::<Vec<_>>().join(".")
}

/// Whether `word` is an id the app made, as that of a step is.
fn is_made_up(word: &str) -> bool {
    let word = word.trim_end_matches(['/', ' ', ':', ',']);
    let is_hex = word.bytes().skip(1).all(|own| own.is_ascii_hexdigit());
    word.len() >= 8 && is_hex && word.bytes().any(|own| own.is_ascii_digit())
}

/// `text` without what is a name, a number or an id in it, by which the same thing is known at every place.
pub fn plain(text: &str) -> String {
    let mut own = String::with_capacity(text.len());
    let words = text.split_inclusive([' ', '/', ':', ',', '\n']);
    for word in words.take(12) {
        let is_id = word.len() > 24 && word.contains('-') || is_made_up(word);
        match is_id {
            true => own.push('#'),
            false => {
                for letter in word.chars() {
                    match letter.is_ascii_digit() {
                        true if own.ends_with('#') => {}
                        true => own.push('#'),
                        false => own.push(letter),
                    }
                }
            }
        }
    }
    own
}

/// How a part is told of: itself and where it stands, by the classes the sheets know them by.
pub fn sign(look: &Look, part: &Part) -> String {
    let mut own: Vec<&str> = Vec::new();
    for part in look.stands(part) {
        let bare = bare(part);
        // What has neither a class nor a word of its own says nothing here.
        if own.is_empty() || bare.contains('.') {
            own.push(bare);
        }
        if own.len() == 4 {
            break;
        }
    }
    own.reverse();
    own.join(" > ")
}

/// What presses it.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
enum By {
    Pointer,
    /// The other button, for one thing of each kind.
    Other,
    /// The wheel, in each box that scrolls.
    Wheel,
    /// A key of the window's, by its name.
    Key,
}

/// What a control is by all that tells it from others, so that each is pressed once.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Control {
    by: By,
    /// Where it stands, by the classes of all it is in.
    stands: String,
    name: String,
    /// The how manieth it is of those that are alike to the letter.
    nth: usize,
}

impl Control {
    /// Every key of the window's at a place of this `kind`.
    fn keys(kind: &str) -> Vec<Self> {
        let own = crate::frame::keys::Does::ALL
            .into_iter()
            .map(|does| does.first());
        let own = own.chain(["F2"]).map(|key| {
            let parts = key.split(' ').map(|part| match part {
                "\u{2191}" => "up".to_owned(),
                "\u{2193}" => "down".to_owned(),
                part => part.to_lowercase(),
            });
            let name = parts.collect::<Vec<_>>().join("-");
            Self {
                by: By::Key,
                stands: kind.to_owned(),
                name,
                nth: 0,
            }
        });
        own.collect()
    }

    fn acts(&self, at: Point<Pixels>, stand: &mut Stand) {
        match self.by {
            By::Pointer => stand.presses(at, MouseButton::Left),
            By::Other => stand.presses(at, MouseButton::Right),
            By::Wheel => stand.wheel(at, 5.),
            By::Key => stand.key(&self.name),
        }
    }
}

/// A way through the window from a place on.
type Route = Vec<Control>;

/// A state of the window: a place and what was pressed there.
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub struct State {
    place: usize,
    route: Route,
}

/// How a state is told of: its place, and what was pressed there.
fn called(places: &[Place], state: &State) -> String {
    let mut own = places[state.place].name.clone();
    for control in &state.route {
        let kind = control.stands.split('<').next().unwrap_or_default();
        let name = if control.name.is_empty() {
            kind
        } else {
            &control.name
        };
        own += &format!(" > {name}");
    }
    own
}

/// What the whole tour came to.
#[derive(Default)]
pub struct Tour {
    pub tally: Tally,
    /// Every state in which something shows that shows nowhere before it.
    pub states: Vec<State>,
    /// Every kind of thing there is, by where it stands, each with the first state that shows it.
    kinds: BTreeMap<String, State>,
    /// What was opened over the window and in its side panel.
    pub opened: BTreeSet<String>,
    /// Where the exceptions are written that something on the way has.
    pub excepted: BTreeSet<String>,
    pub presses: usize,
    /// What could not be gone to or pressed.
    pub lost: BTreeMap<String, String>,
}

/// What the data of a world calls things: such a name tells nothing of the control it is on.
#[derive(Clone)]
struct Names(std::sync::Arc<Vec<String>>);

impl Names {
    fn of(world: &World) -> Self {
        static KNOWN: Mutex<BTreeMap<usize, Names>> = Mutex::new(BTreeMap::new());
        let of = std::ptr::from_ref(world.held()) as usize;
        if let Some(known) = KNOWN.lock().unwrap().get(&of) {
            return known.clone();
        }
        let names = clocked("names", || Self::gathered(world));
        KNOWN.lock().unwrap().insert(of, names.clone());
        names
    }

    fn gathered(world: &World) -> Self {
        fn gathers(value: &serde_json::Value, at: &str, names: &mut HashSet<String>) {
            const OWN: [&str; 5] = ["title", "name", "path", "branch", "caption"];
            match value {
                serde_json::Value::Object(fields) => {
                    fields
                        .iter()
                        .for_each(|(name, own)| gathers(own, name, names));
                }
                serde_json::Value::Array(all) => all.iter().for_each(|own| gathers(own, at, names)),
                serde_json::Value::String(text) if OWN.contains(&at) && text.len() > 3 => {
                    names.insert(text.clone());
                    // A folder goes by its last part.
                    if let Some(last) = text
                        .rsplit(['/', '\\'])
                        .next()
                        .filter(|last| last.len() > 3)
                    {
                        names.insert(last.to_owned());
                    }
                }
                _ => {}
            }
        }
        let mut names = HashSet::new();
        gathers(world.held(), "", &mut names);
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort_by(|one, other| other.len().cmp(&one.len()).then(one.cmp(other)));
        Self(names.into())
    }

    /// `text` with those taken out.
    fn out_of(&self, text: &str) -> String {
        let mut own = text.to_owned();
        for name in self.0.iter() {
            if own.len() >= name.len() && own.contains(name.as_str()) {
                own = own.replace(name.as_str(), "·");
            }
        }
        plain(&own)
    }
}

/// The controls of `look` one can press now, with where, and which part each is.
fn controls(look: &Look, names: &Names) -> Vec<(Control, (Point<Pixels>, u64))> {
    let mut found: Vec<(Control, (Point<Pixels>, u64))> = Vec::new();
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut others: BTreeMap<String, (Point<Pixels>, u64)> = BTreeMap::new();
    let mut wheels: BTreeMap<String, (Point<Pixels>, u64)> = BTreeMap::new();
    let is_one =
        |part: &&Part| is_control(part) || part.points || part.scrolls || part.key.is_some();
    for part in look.parts.iter().filter(is_one) {
        // One that is not to be used now shows that.
        if part.disabled
            || part
                .looks
                .as_ref()
                .is_some_and(|looks| !looks.letters.touchable)
        {
            continue;
        }
        let Some(bounds) = part.bounds else { continue };
        let seen = bounds.intersect(&part.shows);
        if seen.size.width < px(2.) || seen.size.height < px(2.) {
            continue;
        }
        // By the first class of each, which says what it is: the others say how it stands now, or which look it has.
        // A menu and a dialog are of a kind of their own, and what is in one is nothing of another. The same menu does
        // other things elsewhere, as that of a new chat does.
        let over = look.over.iter().rfind(|own| *own != "menu");
        let named = |own: &Part| match kind(own) {
            menu if menu == "div.menu" => {
                let menu = bare(own).split('.').take(3).collect::<Vec<_>>().join(".");
                format!("{menu} of a {}", look.at_a)
            }
            dialog if dialog == "section.dialog" => {
                format!("{dialog} {}", over.map_or("", String::as_str))
            }
            kind => kind,
        };
        let stands: Vec<String> = look
            .stands(part)
            .map(named)
            .filter(|own| own.contains('.'))
            .collect();
        let stands = stands.join("<");
        if part.scrolls {
            wheels
                .entry(stands.clone())
                .or_insert((seen.center(), part.path));
        }
        // What the other button opens is that of the box around, so one thing in each kind of box is enough.
        let near = stands.split('<').take(2).collect::<Vec<_>>().join("<");
        if !is_control(part) && !part.points {
            others.entry(near).or_insert((seen.center(), part.path));
            continue;
        }
        let name = part
            .name
            .as_deref()
            .or(part.key.as_ref().map(|_| ""))
            .unwrap_or_default();
        let name = match name.is_empty() {
            true => part
                .key
                .as_ref()
                .map(|key| plain(&key.to_string()))
                .unwrap_or_default(),
            false => names.out_of(name),
        };
        // An entry that is on already does something else than the others.
        let is_on = part.chosen && matches!(part.role, Some(Role::MenuItemRadio));
        let name = if is_on { name + " (on)" } else { name };
        let nth = counts.entry((stands.clone(), name.clone())).or_default();
        let control = Control {
            by: By::Pointer,
            stands: stands.clone(),
            name,
            nth: *nth,
        };
        *nth += 1;
        if is_elsewhere(&control) {
            continue;
        }
        // The middle of a slider may be where it stands.
        let at = match part.role {
            Some(Role::Slider) => point(seen.left() + seen.size.width * 0.3, seen.center().y),
            _ => seen.center(),
        };
        found.push((control, (at, part.path)));
        others.entry(near).or_insert((seen.center(), part.path));
    }
    for (by, name, all) in [
        (By::Other, "the other button", others),
        (By::Wheel, "the wheel", wheels),
    ] {
        let all = all.into_iter();
        found.extend(all.map(|(stands, at)| {
            (
                Control {
                    by,
                    stands,
                    name: name.to_owned(),
                    nth: 0,
                },
                at,
            )
        }));
    }
    found
}

/// Those of them nothing lies over.
fn reached(look: &Look, names: &Names) -> Vec<Control> {
    let own = controls(look, names).into_iter();
    let own = own.filter(|(_, (at, path))| look.is_reached(*at, *path));
    own.map(|(own, _)| own).collect()
}

const FRAMES: usize = 8;

/// Somebody at a window, who goes back to where they were before each press.
struct Walker<'a> {
    places: &'a [Place],
    state: State,
    stand: Stand,
    of: Kind,
    first: Rc<Drawn>,
    kept: Kept,
    names: Names,
    /// How the window stood before the first press, where, and with what open over it.
    rest: Rc<Drawn>,
    at: Option<Kept>,
    tabs: usize,
    open: Vec<String>,
    came: Came,
    /// Its window was at no other place before.
    is_first: bool,
}

/// What makes windows different: the world they are over, their look, and whether they are narrow.
type Kind = (usize, Option<String>, bool);

/// A window that is taken from one place to the next, for as long as it stands as it did.
struct Window {
    stand: Stand,
    of: Kind,
    /// How the page Now stood at first, and all that is no part of it.
    first: Rc<Drawn>,
    kept: Kept,
}

impl Window {
    fn of(place: &Place) -> Kind {
        let world = std::ptr::from_ref(place.world.held()) as usize;
        (
            world,
            place.look.as_ref().map(ToString::to_string),
            place.slim,
        )
    }

    fn new(place: &Place, room: [f32; 2]) -> Self {
        let room = if place.slim && room == USUAL {
            SMALLEST
        } else {
            room
        };
        let mut stand = Stand::new(&place.world, Some("now"), place.look.as_ref(), room);
        let first = stand.shows();
        let kept = stand.keeps();
        Self {
            stand,
            of: Self::of(place),
            first,
            kept,
        }
    }

    /// The same window for the next place, or none where something in it is not as it was.
    fn again(mut self) -> Option<Self> {
        let is_again = catch_unwind(AssertUnwindSafe(|| {
            self.stand.points(point(px(0.), px(0.)));
            let is_put_away = self.stand.puts_away(&self.kept);
            let now = self.stand.shows();
            is_put_away && is_as(&self.first, &now, Some("the window for the next place"))
        }));
        is_again.unwrap_or(false).then_some(self)
    }
}

/// A walker at `state`, in the window `before` had if that is one for it.
fn walks<'a>(
    places: &'a [Place],
    state: &State,
    room: [f32; 2],
    before: Option<Window>,
) -> Result<Walker<'a>, String> {
    let place = &places[state.place];
    let before = before
        .filter(|before| before.of == Window::of(place))
        .and_then(Window::again);
    if let Some(window) = before
        && let Ok(walker) = Walker::new(places, state.clone(), window)
    {
        return Ok(walker);
    }
    let mut walker = Walker::new(places, state.clone(), Window::new(place, room))?;
    walker.is_first = true;
    Ok(walker)
}

impl<'a> Walker<'a> {
    fn new(places: &'a [Place], state: State, window: Window) -> Result<Self, String> {
        let place = &places[state.place];
        is_at(&place.name);
        let Window {
            mut stand,
            of,
            first,
            kept,
        } = window;
        stand.goes(place.at.as_deref());
        stand.rests();
        for step in &place.steps {
            stand
                .steps(step)
                .map_err(|why| format!("{step:?}: {why}"))?;
        }
        let mut walker = Self {
            places,
            state: State {
                place: state.place,
                route: Vec::new(),
            },
            stand,
            of,
            first,
            kept,
            names: Names::of(&place.world),
            rest: Rc::default(),
            at: None,
            tabs: 1,
            open: Vec::new(),
            came: Came::default(),
            is_first: false,
        };
        for control in state.route {
            let look = walker.stand.look();
            let (at, _) = walker
                .finds(&look, &control)
                .ok_or("it is not there any more")?;
            walker.stand.points(at);
            walker.stand.rests();
            control.acts(at, &mut walker.stand);
            walker.stand.rests();
            walker.state.route.push(control);
        }
        // What comes by itself soon after has come.
        walker.stand.pauses(3000);
        walker.rest = walker.now();
        walker.at = Some(walker.stand.keeps());
        walker.tabs = walker.stand.tabs();
        walker.open = walker.stand.open();
        Ok(walker)
    }

    /// What the walk came to, and the window it was in.
    fn ends(self) -> (Came, Window) {
        let window = Window {
            stand: self.stand,
            of: self.of,
            first: self.first,
            kept: self.kept,
        };
        (self.came, window)
    }

    fn called(&self) -> String {
        called(self.places, &self.state)
    }

    fn finds(&self, look: &Look, control: &Control) -> Option<(Point<Pixels>, u64)> {
        if control.by == By::Key {
            // The pointer is where nothing answers it.
            return Some((
                point(look.room.width - px(1.), look.room.height - px(1.)),
                0,
            ));
        }
        let mut all = controls(look, &self.names).into_iter();
        all.find(|(own, _)| own == control).map(|(_, at)| at)
    }

    /// The last frame, drawn anew.
    fn now(&mut self) -> Rc<Drawn> {
        let away = self.stand.cx.update(|window, _| window.viewport_size());
        self.stand
            .points(point(away.width - px(1.), away.height - px(1.)));
        self.stand.rests();
        self.stand.shows()
    }

    /// Holds how the window stands to what can be told of it as it is.
    /// `by` is what was pressed last, where the walk goes no further with that.
    fn judges(&mut self, look: &Look, called: &str, by: Option<&Control>) {
        clocked("judge", || self.judges_now(look, called, by));
    }

    fn judges_now(&mut self, look: &Look, called: &str, by: Option<&Control>) {
        let mut state = self.state.clone();
        state.route.extend(by.cloned());
        for kind in readable::kinds(look) {
            self.came.kinds.entry(kind).or_insert_with(|| state.clone());
        }
        self.came.excepted.extend(
            look.parts
                .iter()
                .flat_map(|part| &part.may)
                .map(super::written),
        );
        let tally = &mut self.came.tally;
        tally.holds(Rule::Clear, called, look, clear::breaks(look));
        tally.holds(Rule::Named, called, look, named::breaks(look));
        tally.holds(Rule::Lined, called, look, lined::breaks(look));
        for (text, _) in look
            .texts
            .iter()
            .filter(|(text, _)| text.contains("The stage has no answer"))
        {
            self.came.lost.insert(
                text.clone(),
                "the app of these tests has to answer that (stand.rs)".into(),
            );
        }
        let at = self.stand.in_panel();
        self.came.opened.extend(reached::shown(look, at));
    }

    /// Presses `control`, and holds what comes of it to the rules. Answers what is new in the state it leads to, if it
    /// leads to one.
    fn presses(&mut self, control: &Control) -> Result<Vec<Control>, String> {
        let look = self.stand.look();
        let (at, path) = self.finds(&look, control).ok_or("it is not there")?;
        let called = {
            let name = if control.name.is_empty() {
                &control.stands
            } else {
                &control.name
            };
            format!("{} > {name}", self.called())
        };
        is_at(&called);
        if control.by != By::Key && !look.is_reached(at, path) {
            return Err("something lies over it".into());
        }
        let open = self.stand.open();
        let part = look.at.get(&path).map(|at| look.parts[*at].clone());
        let by_pointer = control.by == By::Pointer;
        let asks = part
            .as_ref()
            .filter(|part| by_pointer && named::asks_to_be_pointed_at(&look, part));
        let still = self.stand.shows();
        let told = self.stand.toast();
        self.stand.points(at);
        self.stand.rests();
        if asks.is_some() {
            // As long as a name takes to show.
            self.stand.pauses(600);
        }
        let before = self.stand.shows();
        if let Some(part) = asks
            && !films::says_more(&still, &before)
        {
            let own = sign(&look, part);
            let name = part.name.as_deref().unwrap_or_default();
            let what = format!(
                "{own}, \"{name}\" to who does not see it, shows no word and none on pointing"
            );
            self.came.tally.holds(
                Rule::Named,
                &called,
                &look,
                [(part, Breaks { alike: own, what })],
            );
        }
        // The app answers nothing yet: what shows now is the window's own answer.
        self.stand.staged.is_silent();
        control.acts(at, &mut self.stand);
        self.stand.frame();
        let first = self.stand.shows();
        let mut late = 0;
        let mut answered = before.is_unlike(&first);
        while !answered && late < FRAMES {
            late += 1;
            self.stand.frame();
            answered = self
                .stand
                .film()
                .iter()
                .any(|frame| before.is_unlike(frame));
        }
        self.stand.staged.speaks();
        self.stand.rests();
        let after = self.stand.shows();
        let now_open = self.stand.open();
        let look = self.stand.look();
        let bounds = Bounds::centered_at(at, gpui_kit::size(px(1.), px(1.)));
        let shows = before.is_unlike(&after);
        // What was told for a moment goes meanwhile.
        if told.is_some() {
            (answered, late) = (true, 0);
        }
        if shows
            && (!answered || late > 0)
            && std::env::var_os("RULES_TOLD").is_some_and(|told| told == "again")
        {
            eprintln!("late, {called}: {:?}", before.differs(&after));
        }
        let may = !by_pointer
            || part
                .as_ref()
                .is_some_and(|part| may_show_nothing(&look, part, control));
        let answer = match (answered, late, shows) {
            (true, 0, _) => None,
            _ if may && by_pointer => None,
            (true, late, _) => Some(format!("it shows only {late} frames after the press")),
            (false, _, true) => {
                Some("nothing shows of the press until the app answered it".to_owned())
            }
            // Most things have nothing for the other button, and most places nothing for a key. Some show it in a picture.
            (false, _, false) => {
                let is_pictured = before.pictured != after.pictured;
                (!may && !is_pictured && !is_chosen(&look, at))
                    .then(|| "nothing shows of the press at all".to_owned())
            }
        };
        let kind = control
            .stands
            .split('<')
            .take(3)
            .collect::<Vec<_>>()
            .join("<");
        // What the system does with the window itself shows in no window of a test.
        let answer = answer.filter(|_| !control.stands.contains(".winkeys"));
        let answer = answer.map(|what| {
            let alike = format!("{kind} {}", control.name);
            let (x, y) = (at.x.as_f32(), at.y.as_f32());
            (
                bounds,
                Breaks {
                    alike,
                    what: format!("{}, pressed at {x:.0}, {y:.0}: {what}", control.name),
                },
            )
        });
        self.came.tally.holds_frames(
            Rule::Answers,
            &called,
            [&before, &first],
            answer.into_iter().collect(),
        );
        let is_new = shows || now_open != open;
        let news: Vec<Control> = match is_new {
            true => reached(&look, &self.names),
            false => Vec::new(),
        };
        if is_new {
            self.judges(&look, &called, Some(control));
        }
        // What was told for a moment goes with its own button.
        let is_told = control.stands.contains(".toast");
        if now_open.last().is_some_and(|top| !open.contains(top)) && !is_told {
            self.closes(&called, control, &open, &now_open, at, &before);
        } else if is_new && now_open.is_empty() {
            self.comes_back(&called);
        }
        Ok(news)
    }

    /// Something opened over the window: Escape closes it, and that alone, and it opens again as it comes to be.
    fn closes(
        &mut self,
        called: &str,
        control: &Control,
        open: &[String],
        now_open: &[String],
        at: Point<Pixels>,
        before: &Drawn,
    ) {
        let shown = self.stand.shows();
        self.stand.key("escape");
        self.stand.rests();
        // What the pointer is on shows that again once it moves.
        self.stand.points(at + point(px(1.), px(0.)));
        self.stand.points(at);
        self.stand.rests();
        let after = self.stand.shows();
        let left = self.stand.open();
        let top = now_open.last().map_or("it", String::as_str).to_owned();
        // A menu whose entry opened it is gone.
        let beneath = &now_open[..now_open.len() - 1];
        let fault = (left != beneath).then(|| {
            let what =
                format!("{now_open:?} is open, and after Escape {left:?} is, for {beneath:?}");
            (
                Bounds::default(),
                Breaks {
                    alike: plain(&top),
                    what,
                },
            )
        });
        let closed = fault.is_none();
        self.came.tally.holds_frames(
            Rule::Closes,
            called,
            [&shown, &after],
            fault.into_iter().collect(),
        );
        if !closed || left != open {
            return;
        }
        // The pointer is where it was, so what shows under it does as well.
        let changed = beside_the_list(before, &after);
        self.came
            .tally
            .holds_frames(Rule::Found, called, [before, &after], changed);
        // What it holds was read once, and is known.
        self.stand.staged.is_silent();
        control.acts(at, &mut self.stand);
        self.stand.frame();
        let first = self.stand.shows();
        let opened = self.stand.open();
        self.stand.staged.speaks();
        self.stand.rests();
        let last = self.stand.shows();
        if opened == now_open {
            let changed = films::changes(&first, &last);
            self.came
                .tally
                .holds_frames(Rule::Whole, called, [&first, &last], changed);
        }
        self.stand.key("escape");
        self.stand.rests();
    }

    /// The window changed by the press: whoever leaves and comes back finds it so.
    fn comes_back(&mut self, called: &str) {
        let before = self.now();
        let place = self.stand.shown();
        let away = match self.stand.is_at("now") {
            true => "settings",
            false => "now",
        };
        let tabs = self.stand.tabs();
        self.stand.goes(Some(away));
        self.stand.rests();
        self.stand.goes_to(place.clone());
        // From a tab that is kept open one goes elsewhere in another.
        if self.stand.tabs() > tabs {
            self.stand.closes_others();
        }
        let after = self.now();
        let changed = beside_the_list(&before, &after);
        self.came
            .tally
            .holds_frames(Rule::Found, called, [&before, &after], changed);
    }

    /// Goes back to how the window stood before anything was pressed, and answers whether it does.
    fn goes_back(&mut self, control: &Control) -> bool {
        if self.is_back(None) {
            return true;
        }
        if self.stand.toast().is_some() {
            self.stand.waits();
        }
        // What folds and what is switched does so again.
        let look = self.stand.look();
        if control.by == By::Pointer
            && self.stand.tabs() == self.tabs
            && let Some((at, path)) = self.finds(&look, control)
            && look.is_reached(at, path)
            && self.stand.open() == self.open
        {
            control.acts(at, &mut self.stand);
            self.stand.rests();
        }
        self.is_back(Some(control))
    }

    fn is_back(&mut self, control: Option<&Control>) -> bool {
        for _ in 0..3 {
            if self.stand.open() == self.open {
                break;
            }
            self.stand.key("escape");
            self.stand.rests();
        }
        if let Some(kept) = &self.at {
            self.stand.takes_back(kept);
        }
        let now = self.now();
        let called =
            control.map(|own| format!("{} > {} ({})", self.called(), own.name, own.stands));
        self.stand.tabs() == self.tabs && is_as(&self.rest, &now, called.as_deref())
    }
}

/// What is another, but for the sidebar: nobody leaves that, and its list goes with what the window shows.
fn beside_the_list(before: &Drawn, after: &Drawn) -> Vec<(Bounds<Pixels>, Breaks)> {
    let mut changed = films::changes(before, after);
    let side = before
        .named
        .iter()
        .find(|(name, _)| name.starts_with("side-box "))
        .map(|(_, at)| *at);
    changed.retain(|(at, _)| !side.is_some_and(|side| side.contains(&at.center())));
    changed
}

/// Whether `now` shows what `before` did. Where not, `RULES_TOLD` says what of `called` another window has to be
/// opened for.
fn is_as(before: &Drawn, now: &Drawn, called: Option<&str>) -> bool {
    if before.alike == now.alike {
        return true;
    }
    let changed = films::changes(before, now);
    if let (Some((_, first)), Some(called)) = (changed.first(), called)
        && std::env::var_os("RULES_TOLD").is_some_and(|told| told == "again")
    {
        let comes = changed
            .iter()
            .filter(|(_, own)| own.what.contains(" comes, "));
        let more: Vec<&str> = comes.take(2).map(|(_, own)| &*own.what).collect();
        eprintln!(
            "again, {called}: {} of {}: {more:?}",
            first.what,
            changed.len()
        );
    }
    changed.is_empty()
}

/// What a panic said.
fn said(panic: &(dyn std::any::Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().cloned();
    let text = text.or_else(|| panic.downcast_ref::<&str>().map(|own| (*own).to_owned()));
    text.unwrap_or_else(|| "it panicked".into())
}

/// Whether the control at `at` is on already, so that a press of it changes nothing.
fn is_chosen(look: &Look, at: Point<Pixels>) -> bool {
    let Some(part) = look.holds(at) else {
        return false;
    };
    look.stands(part).any(|own| {
        let is_current = own.sign.contains("[aria-current=");
        own.chosen || is_current || bare(own).split('.').any(|class| class == "on")
    })
}

/// What these do shows in no window of a test: a page of the web, a file in the browser or the system's own windows, and
/// the end of the app. Known by its box and its name, and not pressed.
const ELSEWHERE: [(&str, &str); 12] = [
    (".pv-bar", "Load again"),
    (".head", "Load again"),
    (".m3-bar", ""),
    (".sound", ""),
    (".film-start", ""),
    (".waits", "Retry"),
    ("", "GitHub"),
    ("", "Open the page again"),
    ("", "Open the sign-in page"),
    ("", "Restart to update"),
    ("", "Restart"),
    ("", "Show in its folder"),
];

/// These go to a place or a page, and there is nothing to show of that where it stands already.
const LEADS: [&str; 14] = [
    // These show all of something, which it may do already.
    "button.w-zoom",
    "button.v-zoom",
    // These are dragged, and the dots of one are pressed.
    "div.cx-web",
    "div.scene",
    "button.plan",
    "button.ct-ask",
    "button.ct-page",
    "button.ct-part",
    "button.ct-track",
    "div.tb",
    "button.st-total",
    "button.limits",
    "div.after",
    "ul.found-pages",
];

fn is_elsewhere(control: &Control) -> bool {
    ELSEWHERE.iter().any(|(around, name)| {
        let is_named = name.is_empty() || control.name == *name;
        is_named
            && control
                .stands
                .split('<')
                .take(2)
                .any(|own| own.contains(around))
    })
}

/// Whether nothing has to show of a press of `part`, as nothing may have been there to do.
fn may_show_nothing(look: &Look, part: &Part, control: &Control) -> bool {
    // So does what the foot of the sidebar leads to.
    if control.stands.contains("<footer.foot") {
        return true;
    }
    // These are dragged, or have the keys go along them.
    let is_dragged = matches!(
        part.role,
        Some(Role::Slider | Role::Splitter | Role::Grid | Role::Link)
    );
    let kind = control.stands.split('<').next().unwrap_or_default();
    is_dragged || LEADS.contains(&kind) || is_chosen(look, part.bounds.unwrap_or_default().center())
}

static CLOCK: Mutex<BTreeMap<&'static str, (f64, usize)>> = Mutex::new(BTreeMap::new());

/// Does `work`, whose time counts as that of `what` for `RULES_TOLD`.
pub fn clocked<T>(what: &'static str, work: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let done = work();
    let mut clock = CLOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let own = clock.entry(what).or_default();
    own.0 += began.elapsed().as_secs_f64();
    own.1 += 1;
    done
}

/// Tells where the time went and what was done, to who asks for it by `RULES_TOLD`.
pub fn tells(told: impl FnOnce() -> String) {
    if std::env::var_os("RULES_TOLD").is_none() {
        return;
    }
    let clock = std::mem::take(&mut *CLOCK.lock().unwrap());
    let parts = clock
        .iter()
        .map(|(what, (took, times))| format!("{what} {took:.1} s in {times}"));
    eprintln!("{} [{}]", told(), parts.collect::<Vec<_>>().join(", "));
}

/// What each thread is at, and since when.
static AT: Mutex<BTreeMap<String, (Instant, String)>> = Mutex::new(BTreeMap::new());

/// Notes what this thread is at now.
pub fn is_at(what: &str) {
    let own = format!("{:?}", std::thread::current().id());
    AT.lock()
        .unwrap()
        .insert(own, (Instant::now(), what.to_owned()));
}

/// How much memory this program has taken for itself, in gigabytes.
fn holds() -> f64 {
    #[cfg(windows)]
    // SAFETY: a plain structure of the size it says, which the call fills.
    unsafe {
        use windows_sys::Win32::System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
            Threading::GetCurrentProcess,
        };
        let mut held: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        held.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut held).cast(), held.cb);
        held.PrivateUsage as f64 / f64::from(1 << 30)
    }
    #[cfg(not(windows))]
    0.
}

/// Ends the tests with the name of what has been drawn again and again for this long, which nothing else would end, or
/// before they take the memory everything else on the computer needs.
fn watches(is_done: &std::sync::atomic::AtomicBool) {
    const ENOUGH: u64 = 300;
    const MOST: f64 = 12.;
    while !is_done.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if holds() > MOST {
            eprintln!(
                "These tests hold more than {MOST} GB: a window of theirs is kept that should be gone."
            );
            std::process::exit(101);
        }
        let at = AT.lock().unwrap();
        if let Some((_, what)) = at
            .values()
            .find(|(since, _)| since.elapsed().as_secs() > ENOUGH)
        {
            eprintln!("This never comes to rest: {what}");
            std::process::exit(101);
        }
    }
}

/// How many windows work at once, for all the tests together: half of what the computer has cores for, or `RULES_THREADS`.
static AT_WORK: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

fn threads() -> usize {
    let own = std::env::var("RULES_THREADS")
        .ok()
        .and_then(|own| own.parse().ok());
    own.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, usize::from) / 2)
        .max(1)
}

/// Does `work` once there is room for it.
fn in_turn<R>(work: impl FnOnce() -> R) -> R {
    let (count, room) = &AT_WORK;
    let mut now = room
        .wait_while(count.lock().unwrap(), |now| *now >= threads())
        .unwrap();
    *now += 1;
    drop(now);
    let done = work();
    *count.lock().unwrap() -= 1;
    room.notify_one();
    done
}

/// Does `work` for each of `all` on as many threads as help, and answers in their order. One that panics answers with
/// what it said.
pub fn each<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<Result<R, String>> {
    let whole = |own: &T| {
        let whole = || catch_unwind(AssertUnwindSafe(|| work(own))).map_err(|panic| said(&*panic));
        in_turn(|| {
            is_at("a window");
            whole()
        })
    };
    let next = AtomicUsize::new(0);
    let done: Vec<Mutex<Option<Result<R, String>>>> =
        all.iter().map(|_| Mutex::new(None)).collect();
    let is_done = std::sync::atomic::AtomicBool::new(false);
    let left = AtomicUsize::new(all.len());
    std::thread::scope(|scope| {
        scope.spawn(|| watches(&is_done));
        if all.is_empty() {
            is_done.store(true, Ordering::Relaxed);
        }
        for _ in 0..threads().min(all.len()) {
            let worker = std::thread::Builder::new().stack_size(16 << 20);
            let run = || {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(own) = all.get(at) else { return };
                    *done[at].lock().unwrap() = Some(whole(own));
                    let own = format!("{:?}", std::thread::current().id());
                    AT.lock().unwrap().remove(&own);
                    if left.fetch_sub(1, Ordering::Relaxed) == 1 {
                        is_done.store(true, Ordering::Relaxed);
                    }
                }
            };
            worker.spawn_scoped(scope, run).expect("a thread");
        }
    });
    done.into_iter()
        .map(|own| own.into_inner().unwrap().expect("it was done"))
        .collect()
}

/// The places a tour begins at.
fn beginnings() -> Vec<Place> {
    beginnings_of(worlds::places())
}

/// Those of `places` that `RULES_AT` asks for, if it does.
pub fn beginnings_of(mut places: Vec<Place>) -> Vec<Place> {
    if let Ok(asked) = std::env::var("RULES_AT") {
        let asked: Vec<&str> = asked.split(',').map(str::trim).collect();
        places.retain(|place| asked.iter().any(|own| place.name.starts_with(own)));
    }
    places
}

/// What kind of place the pictures name so.
fn kind_of(at: Option<&str>) -> &str {
    match at {
        None => "new chat",
        Some("now") => "now",
        Some(at) => match at.split_once(['/', ':']) {
            Some((kind, _)) => kind,
            None => "chat",
        },
    }
}

/// The states somebody goes to one after another in one window, as long as that stands as it did, with what they press
/// at each. Which go together is the same each time, so that what comes of it is.
type Job = Vec<(State, Vec<Control>)>;

/// How much is done in one window.
const PRESSES: usize = 24;

/// `states` as jobs, those over one world together.
fn jobs(places: &[Place], states: Vec<(State, Vec<Control>)>) -> Vec<Job> {
    let mut worlds: BTreeMap<Kind, Vec<(State, Vec<Control>)>> = BTreeMap::new();
    let mut order: Vec<Kind> = Vec::new();
    for (state, controls) in states {
        let of = Window::of(&places[state.place]);
        if !order.contains(&of) {
            order.push(of.clone());
        }
        let own = worlds.entry(of).or_default();
        match controls.is_empty() {
            true => own.push((state, controls)),
            // A long list of controls is shared.
            false => own.extend(
                controls
                    .chunks(PRESSES)
                    .map(|part| (state.clone(), part.to_vec())),
            ),
        }
    }
    let mut jobs: Vec<Job> = Vec::new();
    for of in order {
        let mut room = 0;
        for (state, controls) in worlds.remove(&of).unwrap_or_default() {
            let takes = controls.len() + 2;
            if room < takes || jobs.is_empty() {
                jobs.push(Vec::new());
                room = PRESSES + 2;
            }
            room = room.saturating_sub(takes);
            jobs.last_mut()
                .expect("there is one")
                .push((state, controls));
        }
    }
    jobs
}

/// What came of a job.
#[derive(Default)]
struct Came {
    tally: Tally,
    kinds: BTreeMap<String, State>,
    opened: BTreeSet<String>,
    excepted: BTreeSet<String>,
    lost: BTreeMap<String, String>,
    /// The states it led to, with what can be pressed there.
    led: Vec<(State, Vec<Control>)>,
}

impl Came {
    fn takes(&mut self, walker: Walker) -> Window {
        let (came, window) = walker.ends();
        self.tally.joins(came.tally);
        for (kind, state) in came.kinds {
            self.kinds.entry(kind).or_insert(state);
        }
        self.opened.extend(came.opened);
        self.excepted.extend(came.excepted);
        self.lost.extend(came.lost);
        window
    }
}

fn work(places: &[Place], job: &Job) -> Came {
    let mut came = Came::default();
    let mut window = None;
    for (state, controls) in job {
        window = at_state(places, state, controls, window, &mut came);
    }
    came
}

/// Presses `controls` at `state`, in the window of the state before if that will do, and answers the window it was in.
fn at_state(
    places: &[Place],
    state: &State,
    controls: &[Control],
    window: Option<Window>,
    came: &mut Came,
) -> Option<Window> {
    let began = Instant::now();
    let mut walker = match walks(places, state, USUAL, window) {
        Ok(walker) => walker,
        Err(why) => {
            came.lost.insert(called(places, state), why);
            return None;
        }
    };
    let stays = std::env::var_os("RULES_AT").is_some();
    for (at, control) in controls.iter().enumerate() {
        let since = Instant::now();
        let mut news = catch_unwind(AssertUnwindSafe(|| walker.presses(control)));
        // What was done in the window before may have left something that has another in its place.
        if matches!(news, Ok(Err(_))) && !walker.is_first {
            came.takes(walker);
            walker = match walks(places, state, USUAL, None) {
                Ok(next) => next,
                Err(why) => {
                    came.lost.insert(called(places, state), why);
                    return None;
                }
            };
            news = catch_unwind(AssertUnwindSafe(|| walker.presses(control)));
        }
        let is_whole = news.is_ok();
        if since.elapsed().as_secs() > 5 && std::env::var_os("RULES_TOLD").is_some() {
            let (at, took) = (walker.called(), since.elapsed().as_secs_f64());
            eprintln!(
                "slow: {at} > {} ({}) took {took:.0} s",
                control.name, control.stands
            );
        }
        let news = news.unwrap_or_else(|panic| {
            let why = said(&*panic);
            let what = format!("a press of it ends the window: {why}");
            let own = Breaks {
                alike: format!(
                    "panic {} {}",
                    control.stands.split('<').next().unwrap_or_default(),
                    control.name
                ),
                what,
            };
            let called = format!("{} > {}", walker.called(), control.name);
            walker.came.tally.add(Rule::Answers, &called, own);
            Err(format!("panicked: {why}"))
        });
        match news {
            Ok(news) if news.is_empty() => {}
            // Whoever asked for some places alone is not led to the others.
            Ok(_)
                if stays
                    && walker
                        .at
                        .as_ref()
                        .is_some_and(|kept| !walker.stand.is_still(kept)) => {}
            Ok(news) => {
                let mut next = state.clone();
                next.route.push(control.clone());
                came.led.push((next, news));
            }
            Err(why) => {
                let called = format!(
                    "{} > {} ({})",
                    walker.called(),
                    control.name,
                    control.stands
                );
                walker.came.lost.insert(called, why);
            }
        }
        if !is_whole || !walker.goes_back(control) {
            if at + 1 == controls.len() {
                came.takes(walker);
                return None;
            }
            // From the page Now on, in the same window where nothing of it is another.
            let window = came.takes(walker);
            match walks(places, state, USUAL, is_whole.then_some(window)) {
                Ok(next) => walker = next,
                Err(why) => {
                    came.lost.insert(called(places, state), why);
                    return None;
                }
            }
        }
    }
    if began.elapsed().as_secs() > 10 && std::env::var_os("RULES_TOLD").is_some() {
        eprintln!(
            "slow: {} presses at {} took {:.0} s",
            controls.len(),
            walker.called(),
            began.elapsed().as_secs_f64()
        );
    }
    Some(came.takes(walker))
}

/// The tour through all of the window, taken once for all the tests that ask for what it came to.
pub fn whole() -> &'static Tour {
    static WHOLE: LazyLock<Tour> = LazyLock::new(|| {
        let began = Instant::now();
        let mut tour = goes(&beginnings());
        let opened = opens();
        tour.excepted
            .extend(opened.drawn.iter().map(|(_, at)| at.clone()));
        tour.tally.joins(opened);
        eprintln!(
            "The tour of {} states and {} presses took {:.1} s; {} could not be gone to or pressed.",
            tour.states.len(),
            tour.presses,
            began.elapsed().as_secs_f64(),
            tour.lost.len()
        );
        if std::env::var_os("RULES_TOLD").is_some() {
            for (place, why) in &tour.lost {
                eprintln!("  lost: {place}: {why}");
            }
            eprintln!("  opened: {:?}", tour.opened);
        }
        tells(|| "The tour".into());
        tour
    });
    &WHOLE
}

fn goes(places: &[Place]) -> Tour {
    let began = Instant::now();
    let mut tour = Tour::default();
    let mut known: HashSet<Control> = HashSet::new();
    let all = (0..places.len()).map(|place| {
        (
            State {
                place,
                route: Vec::new(),
            },
            Vec::new(),
        )
    });
    let all = jobs(places, all.collect());
    let mut led: Vec<(State, Vec<Control>)> = Vec::new();
    let first = each(&all, |job| {
        looks_at(
            places,
            job.iter().map(|(state, _)| state),
            USUAL,
            |walker, look, found| {
                let called = walker.called();
                walker.judges(look, &called, None);
                let mut controls = reached(look, &walker.names);
                controls.extend(Control::keys(kind_of(
                    places[walker.state.place].at.as_deref(),
                )));
                found.led.push((walker.state.clone(), controls));
            },
        )
    });
    for came in first {
        led.extend(tour.takes(came, "a place"));
    }
    led.sort_by_key(|(state, _)| state.place);
    while !led.is_empty() {
        // In their order, so that a control is pressed at the same place each time.
        let mut next: Vec<(State, Vec<Control>)> = Vec::new();
        for (state, controls) in std::mem::take(&mut led) {
            let new: Vec<Control> = controls
                .into_iter()
                .filter(|own| {
                    known.insert(Control {
                        nth: 0,
                        ..own.clone()
                    })
                })
                .collect();
            if !new.is_empty() || state.route.is_empty() {
                tour.states.push(state.clone());
            }
            if !new.is_empty() {
                next.push((state, new));
            }
        }
        let count: usize = next.iter().map(|(_, controls)| controls.len()).sum();
        let jobs = jobs(places, next);
        tells(|| {
            format!(
                "Next {} jobs of {count} presses after {:.1} s",
                jobs.len(),
                began.elapsed().as_secs_f64()
            )
        });
        tour.presses += count;
        for (job, came) in jobs.iter().zip(each(&jobs, |job| work(places, job))) {
            led.extend(tour.takes(came, &places[job[0].0.place].name));
        }
    }
    tour
}

impl Tour {
    /// The places it could not go to at all.
    pub fn unreached(&self) -> impl Iterator<Item = (&String, &String)> {
        self.lost.iter().filter(|(place, _)| !place.contains(" > "))
    }

    /// Adds what a job came to, and answers where that led.
    fn takes(&mut self, came: Result<Came, String>, place: &str) -> Vec<(State, Vec<Control>)> {
        match came {
            Ok(came) => {
                self.tally.joins(came.tally);
                for (kind, state) in came.kinds {
                    self.kinds.entry(kind).or_insert(state);
                }
                self.opened.extend(came.opened);
                self.excepted.extend(came.excepted);
                self.lost.extend(came.lost);
                came.led
            }
            Err(why) => {
                self.lost.insert(place.to_owned(), why);
                Vec::new()
            }
        }
    }
}

/// Goes to one state after another, and has `judge` look at each.
fn looks_at<'a>(
    places: &[Place],
    states: impl Iterator<Item = &'a State>,
    room: [f32; 2],
    judge: impl Fn(&mut Walker, &Look, &mut Came),
) -> Came {
    let mut came = Came::default();
    let mut window = None;
    for state in states {
        match walks(places, state, room, window.take()) {
            Ok(mut walker) => {
                let look = walker.stand.look();
                judge(&mut walker, &look, &mut came);
                window = Some(came.takes(walker));
            }
            Err(why) => {
                came.lost.insert(called(places, state), why);
            }
        }
    }
    came
}

/// Every place the app names, gone to from the page Now while the app answers what it is asked: what shows of it first is
/// what it comes to.
fn opens() -> Tally {
    let mut places = beginnings_of(worlds::named(&World::sample()));
    // The pictures go there by way of a new chat.
    places.retain(|place| place.name != "workflow:new");
    let came = each(&places, |place| {
        let mut stand = Stand::new(&place.world, Some("now"), None, USUAL);
        stand.answers_all();
        if place.at.as_deref() == Some("now") {
            stand.goes(Some("settings"));
            stand.rests();
        }
        stand.film();
        stand.goes(place.at.as_deref());
        // A quarter of a second it may stand at the place before, and as long again for what was read.
        (0..130).for_each(|_| stand.frame());
        let film = stand.film();
        let mut tally = Tally::default();
        let shown = |frame: &Drawn| {
            frame
                .named
                .keys()
                .find(|name| name.starts_with("shown "))
                .cloned()
        };
        let Some(last) = film.last() else {
            return tally;
        };
        let first = film
            .iter()
            .find(|frame| shown(frame) == shown(last))
            .expect("the last does");
        let called = format!("{} as it is gone to", place.name);
        tally.holds_frames(
            Rule::Whole,
            &called,
            [first, last],
            films::changes(first, last),
        );
        tally
    });
    let mut tally = Tally::default();
    for (place, own) in places.iter().zip(came) {
        match own {
            Ok(own) => tally.joins(own),
            Err(why) => tally.add(
                Rule::Whole,
                &place.name,
                Breaks {
                    alike: why.clone(),
                    what: format!("it cannot be shown: {why}"),
                },
            ),
        }
    }
    tally
}

/// The states of the tour that have every kind of thing in the smallest window and in the largest, and the app's own places
/// with nothing in the app and with hundreds of all, and with names of one letter and of many words.
pub fn sizes() -> &'static Tally {
    static SIZES: LazyLock<Tally> = LazyLock::new(|| {
        let began = Instant::now();
        let places = beginnings();
        let states: BTreeSet<State> = whole().kinds.values().cloned().collect();
        let rooms = [
            ("in the smallest window", SMALLEST),
            ("in the largest window", LARGEST),
        ];
        let states = jobs(
            &places,
            states
                .iter()
                .map(|state| (state.clone(), Vec::new()))
                .collect(),
        );
        let mut ways: Vec<(&str, [f32; 2], &Job)> = Vec::new();
        for (called, room) in rooms {
            ways.extend(states.iter().map(|job| (called, room, job)));
        }
        let mut tally = Tally::default();
        let came = each(&ways, |(called, room, job)| {
            looks_at(
                &places,
                job.iter().map(|(state, _)| state),
                *room,
                |walker, look, _| {
                    let place = format!("{} {called}", walker.called());
                    walker
                        .came
                        .tally
                        .holds(Rule::Fits, &place, look, clear::breaks(look));
                },
            )
        });
        came.into_iter()
            .filter_map(Result::ok)
            .for_each(|own| tally.joins(own.tally));
        tells(|| {
            format!(
                "The states in two sizes, after {:.1} s",
                began.elapsed().as_secs_f64()
            )
        });
        // The app's own places, over other worlds.
        let sample = World::sample();
        let worlds = [
            ("with nothing in it", World::empty()),
            ("with hundreds of all", World::many()),
            ("with names of a letter", sample.named(false)),
            ("with long names", sample.named(true)),
        ];
        let mut others: Vec<Place> = Vec::new();
        for (called, world) in worlds {
            others.extend(worlds::named(&world).into_iter().map(|mut place| {
                place.name = format!("{} {called}", place.name);
                place
            }));
        }
        let others = beginnings_of(others);
        let states = (0..others.len()).map(|place| {
            (
                State {
                    place,
                    route: Vec::new(),
                },
                Vec::new(),
            )
        });
        let states = jobs(&others, states.collect());
        let mut ways: Vec<(&str, [f32; 2], &Job)> = Vec::new();
        for (called, room) in rooms {
            ways.extend(states.iter().map(|job| (called, room, job)));
        }
        let came = each(&ways, |(called, room, job)| {
            looks_at(
                &others,
                job.iter().map(|(state, _)| state),
                *room,
                |walker, look, _| {
                    let place = format!("{}, {called}", walker.called());
                    walker
                        .came
                        .tally
                        .holds(Rule::Fits, &place, look, clear::breaks(look));
                },
            )
        });
        for ((called, _, job), came) in ways.iter().zip(came) {
            let place = &others[job[0].0.place].name;
            let lost = match came {
                Ok(came) => {
                    tally.joins(came.tally);
                    came.lost
                }
                Err(why) => BTreeMap::from([(place.clone(), why)]),
            };
            for (place, why) in lost {
                let own = Breaks {
                    alike: why.clone(),
                    what: format!("it cannot be shown: {why}"),
                };
                tally.add(Rule::Fits, &format!("{place}, {called}"), own);
            }
        }
        eprintln!("The sizes took {:.1} s.", began.elapsed().as_secs_f64());
        tally
    });
    &SIZES
}

/// The states of the tour that have every kind of thing, in each theme.
pub fn themes() -> &'static Tally {
    static THEMES: LazyLock<Tally> = LazyLock::new(|| {
        let began = Instant::now();
        let places = beginnings();
        let states: BTreeSet<State> = whole().kinds.values().cloned().collect();
        tells(|| format!("{} states have every kind of thing", states.len()));
        let states = jobs(
            &places,
            states
                .into_iter()
                .map(|state| (state, Vec::new()))
                .collect(),
        );
        let came = each(&states, |job| {
            looks_at(
                &places,
                job.iter().map(|(state, _)| state),
                USUAL,
                |walker, _, _| {
                    let kept = walker.stand.keeps();
                    let called = walker.called();
                    for theme in PRESETS.iter() {
                        walker.stand.wears(theme);
                        let look = walker.stand.look();
                        let colors = walker
                            .stand
                            .app(|cx| crate::look::HasLook::look(cx).colors());
                        walker.came.tally.holds(Rule::Reads, &called, &look, []);
                        for (ratio, part, own) in readable::breaks(&look, &theme.name, &colors) {
                            // The faintest is told of.
                            let place = format!("{ratio:05.2} to 1, {called}");
                            walker
                                .came
                                .tally
                                .holds(Rule::Reads, &place, &look, [(part, own)]);
                        }
                    }
                    walker.stand.takes_back(&kept);
                },
            )
        });
        let mut tally = Tally::default();
        came.into_iter()
            .filter_map(Result::ok)
            .for_each(|own| tally.joins(own.tally));
        tells(|| "The themes".into());
        eprintln!("The themes took {:.1} s.", began.elapsed().as_secs_f64());
        tally
    });
    &THEMES
}
