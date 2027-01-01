//! The page on which a part of the window is customized, drawn over chats nobody has, and what stands beside it: the
//! templates of the part and what one can choose of it.
use super::{
    alerting,
    bars::Chips,
    order::{Lies, Moving},
    parts::{Named, part},
    room::Room,
    samples::{Holds as Holding, Moment, Sample, Shows, Worn, world::World},
    stage::Scene,
    templates,
};
use crate::{
    frame::{
        self,
        keys::{self, Does},
    },
    kit::{self, El, el, grip, ib, scrolled_by, sideways, standing, tabs, tabs_within},
    look::{self, arranged::Arranged, installed::Installed},
    model::{Device, HasModel, Place},
    ui::{self, Drags as _},
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Global,
    InteractiveElement as _, IntoElement, MouseButton, Pixels, Point, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled as _, Task, Window,
    point, px,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    hash::Hash,
    rc::Rc,
    time::{Duration, Instant},
};

/// Where the device keeps how it was left.
const KEPT: &str = "agent-studio.customize";
/// How long nothing changes before what is drawn small follows a slider that is dragged.
const RESTS: Duration = Duration::from_millis(140);

/// How it was left.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Left {
    /// The choices show rather than the templates.
    pub choices: bool,
    /// The part shows alone rather than in the window.
    pub alone: bool,
    /// Which tab shows of the choices of each part.
    pub tabs: BTreeMap<String, String>,
}

/// What the device keeps of it.
fn kept(device: &Device) -> Value {
    device.read(KEPT).unwrap_or_default()
}

/// The part that was customized last on this device, all of the window at first, and how wide its choices were made.
pub fn left_on(device: &Device) -> (&'static str, Option<f32>) {
    let kept = kept(device);
    let wide = kept["wide"].as_f64().map(|wide| wide as f32);
    (part(kept["part"].as_str().unwrap_or("window")).id, wide)
}

impl Left {
    fn read(cx: &App) -> Self {
        let kept = kept(cx.model().device.read(cx));
        let tabs = kept["tabs"].as_object().into_iter().flatten();
        let tabs = tabs.filter_map(|(part, tab)| Some((part.clone(), tab.as_str()?.to_owned())));
        Self {
            choices: kept["choices"].as_bool().unwrap_or_default(),
            alone: kept["alone"].as_bool().unwrap_or_default(),
            tabs: tabs.collect(),
        }
    }

    /// Keeps it on the device, with the part it is on and how wide the choices were made.
    pub(super) fn keep(&self, cx: &mut App) {
        let (part, wide) = {
            let frame = cx.model().frame.read(cx);
            (frame.part, frame.choices)
        };
        let kept = json!({
            "part": part, "choices": self.choices, "alone": self.alone, "tabs": self.tabs,
            "wide": wide,
        });
        let device = cx.model().device.clone();
        device.update(cx, |device, cx| device.write(KEPT, &kept, cx));
    }
}

/// The look the app came with, by one who does what they do in the window as `own` has it.
fn original(own: &Arranged) -> Arranged {
    Arranged {
        acts: own.acts.clone(),
        keys: own.keys.clone(),
        ..Arranged::default()
    }
}

/// How high the sample stands above its choices in a window too low for both (desk.css).
pub(super) const SAMPLE: f32 = 196.;

/// What the sample of a part shows, where there is something to choose of that.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Play {
    #[default]
    Rests,
    Written,
    Works,
}

/// Tells that the window of the sample is looked at from elsewhere, for the two parts that show that: nothing else is
/// drawn again for it.
pub(super) struct Moves;

/// Counts what changed of the page but for that, and but for the seconds of its samples. What stands beside the page hears
/// of it here.
struct Changes(u64);

pub struct Bench {
    changes: Entity<Changes>,
    /// Only the seconds of its samples went on.
    ticked: bool,
    /// The part it is on while it shows.
    part: Option<&'static str>,
    /// Where its column stood a second before.
    stood: Point<Pixels>,
    pub(super) moves: Entity<Moves>,
    pub(super) left: Left,
    pub(super) play: Play,
    /// The same of each part that was left.
    plays: HashMap<&'static str, Play>,
    /// The template the pointer rests on, and the places of the keyboard on them.
    pub(super) hovers: Option<SharedString>,
    pub(super) places: HashMap<SharedString, FocusHandle>,
    /// The original shows, for as long as its button is held.
    original: bool,
    pub(super) world: World,
    /// Since when its samples go on, for how many seconds they have, and what has them do so.
    began: Instant,
    passed: i64,
    goes: Option<Task<()>>,
    /// The look what is drawn small wears: the window's own, once a slider that is dragged rests.
    settled: Rc<Arranged>,
    changed: Instant,
    settles: Option<Task<()>>,
    pub(super) scene: Rc<RefCell<Scene>>,
    scroll: ScrollHandle,
    /// How far down one went in a window too low for the sample and its choices, as this one is.
    down: ScrollHandle,
    pub(super) is_short: bool,
    /// What the column shows, and how far each it showed before was scrolled, where it is again as that comes back.
    shown: SharedString,
    offsets: HashMap<SharedString, Point<Pixels>>,
    /// The button that shows the original.
    eye: FocusHandle,
    /// The rest of a theme's colors show too.
    pub(super) more: bool,
    /// The next keys that are pressed are to do this.
    pub(super) keying: Option<Does>,
    /// The keys are to come into sight, which stand below all else the window does.
    pub(super) seeks_keys: bool,
    /// An entry of a list that is dragged among the others.
    pub(super) moving: Option<Moving>,
    pub(super) lies: Lies,
    pub(super) chips: Chips,
    /// The letters this computer has, once they were asked for.
    pub(super) installed: Vec<Installed>,
    pub(super) reads_letters: bool,
}

/// The one of a window, which is as it was left once something else has shown.
struct Shared(AnyWindowHandle, Entity<Bench>);

impl Global for Shared {}

fn bench(window: &mut Window, cx: &mut App) -> Entity<Bench> {
    let of = window.window_handle();
    let known = cx.try_global::<Shared>().filter(|own| own.0 == of);
    if let Some(known) = known {
        return known.1.clone();
    }
    let own = cx.new(|cx| Bench::new(window, cx));
    cx.set_global(Shared(of, own.clone()));
    own
}

/// The part whose page can be seen: what stands beside that goes with it.
fn on_screen(cx: &App) -> Option<&'static str> {
    let (model, nav) = (cx.model(), cx.model().nav.read(cx));
    let shows = *nav.on_screen() == Place::Settings && nav.page(&Place::Settings) == "look";
    shows.then(|| model.frame.read(cx).part)
}

/// The page, as large as what it stands in.
pub fn page(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let fills = StyleRefinement::default().w_full().flex_1().min_h(px(0.));
    bench(window, cx).cached_while(fills, standing(cx))
}

/// What stands beside the page, if there is room for it there: the templates of the part and what one can choose of it, as
/// wide as their reader made that, with the edge that does.
pub fn beside(window: &mut Window, cx: &mut App) -> Option<El> {
    let part = on_screen(cx)?;
    let room = Room::of(part, window, cx);
    let (wide, page) = (room.beside?, room.page);
    let first = Room::first(page).clamp(Room::bounds(page)[0], Room::bounds(page)[1]);
    let first = first.round();
    let edge = grip("choices", wide, Room::bounds(page), first, move |to, cx| {
        let frame = cx.model().frame.clone();
        frame.update(cx, |frame, cx| {
            // Where it is as wide as at first it goes on going by the page.
            frame.choices = (to != first).then_some(to);
            cx.notify();
        });
        Left::read(cx).keep(cx);
    });
    let edge = edge.flip(true).draw(window, cx);
    let bench = bench(window, cx);
    let choices = bench.update(cx, |bench, cx| {
        let changes = bench.changes.clone();
        kit::keeps_in(
            "customize/beside",
            (part, wide.to_bits()),
            move |bench: &mut Bench, window, cx| {
                changes.read(cx);
                bench.column(part, Some(wide), window, cx)
            },
            cx,
        )
    });
    let own = el("div.desk-box").key("customize/column");
    let own = own.adjust(move |style| style.size.width = Some(px(wide).into()));
    Some(own.child(edge).child(choices))
}

/// Goes to the part `id` and to the tab `tab` of what one can choose of that. What the window does has no tabs, and its
/// keys are in sight then for `keys`.
pub fn opens_at(id: &str, tab: &str, window: &mut Window, cx: &mut App) {
    let id = part(id).id;
    let mut left = Left::read(cx);
    left.choices = true;
    left.tabs.insert(id.into(), tab.into());
    let frame = cx.model().frame.clone();
    frame.update(cx, |frame, cx| {
        frame.part = id;
        cx.notify();
    });
    left.keep(cx);
    bench(window, cx).update(cx, |bench, cx| {
        (bench.left, bench.hovers) = (left, None);
        bench.seeks_keys = tab == "keys";
        cx.notify();
    });
    frame::go_setting("look", cx);
}

impl Bench {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Another part, another page of Settings or another place.
        let model = cx.model().clone();
        cx.observe(&model.frame, |bench, _, cx| bench.follow(cx))
            .detach();
        cx.observe(&model.nav, |bench, _, cx| bench.follow(cx))
            .detach();
        let own = cx.weak_entity();
        look::on_change(cx, move |cx| {
            _ = own.update(cx, |bench, cx| bench.look_changed(cx));
        });
        cx.observe_self(|bench, cx| {
            if !std::mem::take(&mut bench.ticked) {
                bench.changes.update(cx, |changes, cx| {
                    changes.0 += 1;
                    cx.notify();
                });
            }
        })
        .detach();
        let eye = cx.focus_handle().tab_stop(true);
        cx.on_blur(&eye, window, |bench, _, cx| {
            if std::mem::take(&mut bench.original) {
                cx.notify();
            }
        })
        .detach();
        // A window that is built again takes along what waits for a key.
        cx.on_release(|bench, _| {
            if bench.keying.is_some() {
                keys::stop_listening();
            }
        })
        .detach();
        let now = cx.background_executor().now();
        let mut bench = Self {
            changes: cx.new(|_| Changes(0)),
            part: None,
            ticked: false,
            stood: Point::default(),
            moves: cx.new(|_| Moves),
            left: Left::read(cx),
            play: Play::default(),
            plays: HashMap::new(),
            hovers: None,
            places: HashMap::new(),
            original: false,
            world: World::default(),
            began: now,
            passed: 0,
            goes: None,
            settled: look::chosen(cx),
            changed: now,
            settles: None,
            scene: Rc::default(),
            scroll: ScrollHandle::new(),
            down: ScrollHandle::new(),
            is_short: false,
            shown: SharedString::default(),
            offsets: HashMap::new(),
            eye,
            more: false,
            keying: None,
            seeks_keys: false,
            moving: None,
            lies: Lies::default(),
            chips: Chips::default(),
            installed: Vec::new(),
            reads_letters: false,
        };
        bench.follow(cx);
        bench
    }

    /// Goes by what Settings shows now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let now = frame::customized(cx);
        let was = std::mem::replace(&mut self.part, now);
        if was != now {
            self.turned(was, now, cx);
            cx.notify();
        }
    }

    /// It came, went or turned to another part.
    fn turned(
        &mut self,
        was: Option<&'static str>,
        now: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        self.hovers = None;
        self.original = false;
        self.stop_keying(cx);
        self.lets_go_of_all();
        self.keeps_time(cx);
        match (was, now) {
            (None, Some(_)) => {
                // Another window of the app may have changed it meanwhile.
                alerting::read(cx);
                self.settled = look::chosen(cx);
                self.goes_on(cx);
            }
            (_, None) => {
                self.goes = None;
                self.world = World::default();
                self.scene = Rc::default();
            }
            // Nobody saw where the window was looked at from last: what comes stands where it is to be seen.
            (Some("do"), _) => self.scene = Rc::default(),
            _ => {}
        }
        if let Some(was) = was {
            self.plays.insert(was, self.play);
        }
        if let Some(now) = now {
            // The messages are most of all what a reply does.
            let first = match now {
                "messages" => Play::Works,
                _ => Play::Rests,
            };
            self.play = self.plays.get(now).copied().unwrap_or(first);
            self.left.keep(cx);
        }
    }

    /// For how many seconds its samples have gone on by now.
    fn so_far(&self, cx: &App) -> i64 {
        let now = cx.background_executor().now();
        now.saturating_duration_since(self.began).as_secs() as i64
    }

    /// Its samples are as far as the time is, which goes on where none is drawn that tells it.
    pub(super) fn keeps_time(&mut self, cx: &App) {
        self.passed = self.so_far(cx);
    }

    /// Its samples go on with every second while it is open.
    fn goes_on(&mut self, cx: &mut Context<Self>) {
        (self.began, self.passed) = (cx.background_executor().now(), 0);
        self.goes = Some(cx.spawn(async move |bench, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let goes = bench.update(cx, |bench, cx| {
                    let stood = std::mem::replace(&mut bench.stood, bench.scroll.offset());
                    // What the window does shows no sample.
                    let sample = bench
                        .part
                        .filter(|part| *part != "do")
                        .map(|part| bench.sample(part));
                    // What is moved is not drawn anew under the hand of who moves it, nor beside a column that scrolls.
                    // A part by itself is not moved, though the window it was in was on its way as it gave way to that.
                    let is_moved = matches!(sample, Some(Sample::Window(_)))
                        && bench.scene.borrow().is_moved();
                    let is_past = bench.world.is_past(bench.so_far(cx));
                    let shows = sample.is_some() && !bench.is_below();
                    if shows && is_past && stood == bench.stood && !is_moved {
                        bench.keeps_time(cx);
                        bench.ticked = true;
                        cx.notify();
                    }
                });
                if goes.is_err() {
                    return;
                }
            }
        }));
    }

    /// Whether one went down to the choices as far as the sample is out of sight.
    fn is_below(&self) -> bool {
        self.is_short && -self.down.offset().y >= px(SAMPLE)
    }

    /// What is dragged in the column is let go of where it is: what it is of goes.
    fn lets_go_of_all(&mut self) {
        self.moving = None;
        self.chips.let_go();
    }

    /// Another look: what is drawn small follows at once, or as soon as it rests where one change follows another, as
    /// while a slider is dragged.
    fn look_changed(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let often = now.saturating_duration_since(self.changed) < RESTS;
        self.changed = now;
        if self.part.is_none() {
            return;
        }
        cx.notify();
        if !often {
            self.settled = look::chosen(cx);
        }
        self.settles = Some(cx.spawn(async move |bench, cx| {
            cx.background_executor().timer(RESTS).await;
            let _ = bench.update(cx, |bench, cx| {
                let now = look::chosen(cx);
                if bench.settled != now {
                    bench.settled = now;
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn settled(&self) -> Rc<Arranged> {
        self.settled.clone()
    }

    /// The look the sample wears: the original's, that of the template one looks at, or the window's own.
    fn wears(&self, part: &'static str, window: &Window, cx: &App) -> Worn {
        let own = look::chosen(cx);
        if self.original {
            return Worn::of(&original(&own), cx);
        }
        let tried = self.hovers.clone().or_else(|| {
            let by_keys = window.last_input_was_keyboard();
            let mut places = self.places.iter().filter(|_| by_keys);
            places
                .find(|(_, place)| place.is_focused(window))
                .map(|own| own.0.clone())
        });
        let shown = tried.and_then(|id| {
            let mut all = templates::of(part, cx).into_iter();
            all.find(|template| template.id == id)
        });
        match shown.filter(|_| !self.left.choices) {
            Some(template) => Worn::of(&templates::worn(&own, part, &template.set), cx),
            None => Worn::of_own(&own, cx),
        }
    }

    /// What the sample of `part` is drawn as: by itself, or the page the window shows around it.
    fn sample(&self, part: &'static str) -> Sample {
        let holds = match self.play {
            Play::Rests => Holding::Nothing,
            Play::Written => Holding::Text,
            Play::Works => Holding::Running,
        };
        if !self.left.alone || part == "window" {
            return Sample::Window(match (part, self.play) {
                ("now", _) => Shows::Now,
                ("messages", Play::Rests) => Shows::Ended(Holding::Nothing),
                ("composer", Play::Rests | Play::Written) => Shows::Ended(holds),
                _ => Shows::Working,
            });
        }
        match part {
            "sidebar" => Sample::Sidebar,
            "row" => Sample::List,
            "footer" => Sample::Foot,
            "tabs" | "header" => Sample::Top,
            "messages" if self.play == Play::Works => Sample::Goes,
            "messages" => Sample::Ended,
            "composer" => Sample::Box(holds),
            "panel" => Sample::Panel,
            _ => Sample::Now,
        }
    }

    /// The head of the page: the part, what takes back what was changed, and what shows the original. Where there is room
    /// it has what is about the part as well.
    fn head(
        &self,
        named: &'static Named,
        room: Room,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> El {
        const ORIGINAL: &str = "Hold for the original";
        let (undoes, redoes) = look::steps(cx);
        let holds = |on: bool| {
            let bench = cx.weak_entity();
            move |cx: &mut App| {
                _ = bench.update(cx, |bench, cx| {
                    if std::mem::replace(&mut bench.original, on) != on {
                        cx.notify();
                    }
                });
            }
        };
        let (down, up, left) = (holds(true), holds(false), holds(false));
        // A key or assistive technology holds nothing down: for them it shows until the next press, or until they go
        // elsewhere.
        let turns = holds(!self.original);
        // Until something is chosen it is what shows.
        let own = look::chosen(cx);
        let is_shown = original(&own) == *own;
        let eye = ib("eye", ORIGINAL)
            .key("customize/original")
            .class_if(is_shown, "dim")
            .disabled(is_shown)
            .focused_by(&self.eye)
            .class_if(self.original, "is-on")
            .pressed(self.original)
            .press(move |press, _, cx| {
                if press.by_keys() {
                    turns(cx);
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down(cx))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_hover(move |on, _, cx| {
                if !on {
                    left(cx);
                }
            });
        let eye = match is_shown {
            true => eye.title("Nothing is changed yet").says(ORIGINAL),
            false => eye,
        };
        let undo = ib("undo-2", "Undo")
            .key("customize/undo")
            .class_if(!undoes, "dim")
            .disabled(!undoes)
            .press(|_, _, cx| look::undo(cx));
        let redo = ib("redo-2", "Redo")
            .key("customize/redo")
            .class_if(!redoes, "dim")
            .disabled(!redoes)
            .press(|_, _, cx| look::redo(cx));
        let mut title = vec![frame::titled(named.name.into(), Some(named.icon))];
        let mut acts = Vec::new();
        if !room.is_narrow {
            // What stands in the head does not move the window by it.
            let about = self.of_part(named.id, cx).into_iter();
            title.extend(about.map(|own| own.occlude()));
            acts.extend(self.views_of(named.id, cx));
        }
        title.push(el("span.gap"));
        acts.extend([undo, redo]);
        // What the window does shows nothing that could look as it did at first.
        acts.extend((named.id != "do").then_some(eye));
        let own = frame::head_of(title, acts, room.beside.is_none(), window, cx);
        own.class("desk-head")
    }

    /// The part in its window or alone, where it is a part of one.
    fn views_of(&self, id: &str, cx: &mut Context<Self>) -> Option<El> {
        (!matches!(id, "window" | "do")).then(|| self.views(cx))
    }

    /// What is about the part, where the head has no room for it. In large letters it can be wider than the page.
    fn bar(&self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) -> El {
        let own = el("div.d-bar")
            .children(self.of_part(id, cx))
            .child(el("span.gap"))
            .children(self.views_of(id, cx));
        sideways("customize/bar/row", own, window, cx)
    }

    /// A part of the page that stays as it was drawn while the window of the sample is moved, as large as what it stands
    /// in.
    fn stays(
        &self,
        name: &'static str,
        of: impl Hash,
        draw: impl Fn(&mut Self, &mut Window, &mut Context<Self>) -> El + 'static,
        cx: &mut Context<Self>,
    ) -> kit::Child {
        let changes = self.changes.read(cx).0;
        kit::keeps_in(name, (ui::made_of(of), changes), draw, cx)
    }

    /// The stage with the sample, and below it what there is to choose where that has no room beside it.
    fn sheet(
        &mut self,
        named: &'static Named,
        room: Room,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> El {
        let part = named.id;
        self.is_short = room.is_short;
        if part == "do" {
            let own = el("div.d-choices").children(self.choices(part, window, cx));
            return el("div.desk").child(el("div.d-only").child(own));
        }
        let worn = self.wears(part, window, cx);
        let moment = Moment {
            passed: self.passed,
        };
        let sample = self.sample(part);
        let floor = match sample {
            Sample::Window(_) => self.scene(part, sample, &worn, moment, window, cx),
            sample => self.alone(part, sample, &worn, moment, window, cx),
        };
        let tools = matches!(sample, Sample::Window(_)).then(|| self.tools(window, cx));
        let below = el("div.d-below")
            .children(tools)
            .children(self.plays(part, cx));
        let floor = el("div.d-floor").children(floor).child(below);
        let stage = el("section.d-stage")
            .key("customize/stage")
            .role("region")
            .says("Sample")
            .child(floor);
        let own = el("div.desk").child(stage);
        if room.beside.is_some() {
            return own;
        }
        let column = self.stays(
            "customize/beside",
            part,
            move |bench, window, cx| bench.column(part, None, window, cx),
            cx,
        );
        let column = el("div.d-choices").key("customize/column").child(column);
        let own = own.class("low").child(column);
        match room.is_short {
            true => {
                let own = own.class("short").key("customize/both");
                scrolled_by("customize/down", &self.down, own, window, cx)
            }
            false => own,
        }
    }

    /// The templates of `part`, or all one can choose of it, which of the two in tabs: in a head of their own where they
    /// stand `beside` the page, so wide.
    fn column(
        &mut self,
        part: &'static str,
        beside: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> El {
        let halves = [(false, "Templates"), (true, "Choices")];
        let halves = halves.map(|(own, name)| (own, SharedString::from(name), None));
        let bench = cx.weak_entity();
        let turns = move |choices: bool, _: &mut Window, cx: &mut App| {
            let _ = bench.update(cx, |bench, cx| {
                (bench.left.choices, bench.hovers) = (choices, None);
                bench.left.keep(cx);
                cx.notify();
            });
        };
        let now = self.left.choices;
        let head = match beside {
            Some(wide) => {
                let halves = halves.into_iter().map(kit::Tab::from).collect();
                let own = el("header.head").key("customize/beside/head");
                let own = frame::clear_over(own, wide, window, cx);
                let id = "customize/halves";
                let halves = tabs_within(id, "Customize", &now, halves, turns, window, cx);
                // Atop the window it moves that, and ends with its buttons.
                let atop = !frame::tabbed(window, cx);
                let own = if atop { own.drags_window() } else { own };
                let keys = atop.then(|| frame::window_keys(window)).flatten();
                own.child(halves.occlude())
                    .child(el("span.gap"))
                    .children(keys)
            }
            None => {
                let halves = tabs("Customize", &now, halves.to_vec(), turns);
                el("div.halves-of").child(halves.class("evenly"))
            }
        };
        let within = match now {
            true => self.choices(part, window, cx),
            false => vec![self.templates(part, window, cx)],
        };
        let own = el("div.d-in").child(head).children(within);
        match beside {
            Some(_) => own.role("complementary").says("Templates and choices"),
            None => own,
        }
    }

    /// What `own` holds in the column, scrolled by its own bar. Something else that shows in it begins at its top, or
    /// where it was left.
    pub(super) fn scrolled(
        &mut self,
        shown: String,
        own: El,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> El {
        let shown = SharedString::from(shown);
        if shown != self.shown {
            let left = std::mem::replace(&mut self.shown, shown);
            self.offsets.insert(left, self.scroll.offset());
            let offset = self.offsets.get(&self.shown).copied();
            self.scroll.set_offset(offset.unwrap_or_default());
            self.lets_go_of_all();
            self.stop_keying(cx);
        }
        let own = own.key("customize/body");
        scrolled_by("customize/scroll", &self.scroll, own, window, cx)
    }

    /// Has the keys, which lie `at` in the column, begin where that does, as far as there is enough below them.
    pub(super) fn shows_keys(&mut self, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.seeks_keys) {
            let (now, most) = (self.scroll.offset(), self.scroll.max_offset());
            let to = now.y - (at.top() - self.scroll.bounds().top());
            self.scroll.set_offset(point(now.x, to.max(-most.y)));
            cx.notify();
        }
    }

    /// The next chat of the samples finishes, or asks.
    pub(super) fn has_one(&mut self, asks: bool, cx: &mut Context<Self>) {
        self.keeps_time(cx);
        let now = (self.passed, cx.background_executor().now());
        match asks {
            true => self.world.one_asks(now),
            false => self.world.one_ends(now),
        }
        cx.notify();
    }
}

impl Render for Bench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui::draws("customize");
        let whole = el("div.view.is-kept")
            .key("customize")
            .role("region")
            .says("Customize");
        let Some(now) = on_screen(cx) else {
            return whole;
        };
        let (named, room) = (part(now), Room::of(now, window, cx));
        let of = (now, room.beside.map(f32::to_bits), room.is_narrow);
        let head = self.stays(
            "customize/head",
            of,
            move |bench, window, cx| bench.head(named, room, window, cx),
            cx,
        );
        let bar = room.is_narrow.then(|| {
            let own = self.stays(
                "customize/bar",
                of,
                move |bench, window, cx| bench.bar(named.id, window, cx),
                cx,
            );
            el("div.desk-bar").key("customize/bar").child(own)
        });
        let sheet = self.sheet(named, room, window, cx);
        whole
            .child(el("div.desk-top").key("customize/head").child(head))
            .children(bar)
            .child(sheet)
    }
}
