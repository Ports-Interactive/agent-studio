//! The workbench of Customize, over the whole window: the parts at the left, the one that is customized in the middle,
//! drawn over chats nobody has, and at the right its templates and what one can choose of it.
use super::{
    bars::Chips,
    order::{Lies, Moving},
    parts::{NAMED, Named, part},
    samples::{Holds as Holding, Moment, Sample, Shows, Worn, world::World},
    stage::Scene,
    templates,
};
use crate::{
    frame::{
        self, Fit,
        keys::{self, Does},
    },
    kit::{self, El, el, go, ib, icon, scrolled_by, tabs},
    look::{self, arranged::Arranged, installed::Installed},
    model::HasModel,
    ui::Drags as _,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, Pixels, Point, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Task, Window, px,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
    time::{Duration, Instant},
};

/// Where the device keeps how the workbench was left.
const KEPT: &str = "agent-studio.customize";
/// How long nothing changes before what is drawn small follows a slider that is dragged.
const RESTS: Duration = Duration::from_millis(140);

/// How the workbench was left.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Left {
    /// The choices show rather than the templates.
    pub choices: bool,
    /// The part shows alone rather than in the window.
    pub alone: bool,
    /// Which tab shows of the choices of each part.
    pub tabs: BTreeMap<String, String>,
}

impl Left {
    fn read(cx: &App) -> Self {
        let kept = cx.model().device.read(cx).get(KEPT);
        let kept = kept.and_then(|text| serde_json::from_str::<Value>(text).ok());
        let kept = kept.unwrap_or_default();
        let tabs = kept["tabs"].as_object().into_iter().flatten();
        let tabs = tabs.filter_map(|(part, tab)| Some((part.clone(), tab.as_str()?.to_owned())));
        Self {
            choices: kept["choices"].as_bool().unwrap_or_default(),
            alone: kept["alone"].as_bool().unwrap_or_default(),
            tabs: tabs.collect(),
        }
    }
}

/// The part that was customized last on this device.
pub(super) fn last_part(cx: &App) -> &'static str {
    let kept = cx.model().device.read(cx).get(KEPT);
    let kept = kept.and_then(|text| serde_json::from_str::<Value>(text).ok());
    kept.and_then(|kept| Some(part(kept["part"].as_str()?).id))
        .unwrap_or("row")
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

/// Tells that the window of the sample is looked at from elsewhere, for the two parts that show that: nothing else of
/// the workbench is drawn again for it.
pub(super) struct Moves;

pub struct Bench {
    /// Counts what changed of it but for that, and but for the seconds of its samples (`ticked`).
    changes: u64,
    ticked: bool,
    /// Where its column stood a second before.
    stood: Point<Pixels>,
    pub(super) moves: Entity<Moves>,
    pub(super) left: Left,
    pub(super) play: Play,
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
    is_short: bool,
    /// What the column shows, and how far each it showed before was scrolled, where it is again as that comes back.
    shown: SharedString,
    offsets: HashMap<SharedString, Point<Pixels>>,
    focus: FocusHandle,
    /// The button that shows the original.
    eye: FocusHandle,
    /// What had the keyboard before.
    before: Option<FocusHandle>,
    /// The rest of a theme's colors show too.
    pub(super) more: bool,
    /// The next keys that are pressed are to do this.
    pub(super) keying: Option<Does>,
    /// An entry of a list that is dragged among the others.
    pub(super) moving: Option<Moving>,
    pub(super) lies: Lies,
    pub(super) chips: Chips,
    /// The letters this computer has, once they were asked for.
    pub(super) installed: Vec<Installed>,
    pub(super) reads_letters: bool,
}

impl Bench {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let frame = cx.model().frame.clone();
        let mut was = None;
        cx.observe_in(&frame, window, move |bench, frame, window, cx| {
            let edit = frame.read(cx).edit;
            if edit != was {
                bench.turned(was, edit, window, cx);
                was = edit;
            }
            cx.notify();
        })
        .detach();
        let own = cx.weak_entity();
        look::on_change(cx, move |cx| {
            _ = own.update(cx, |bench, cx| bench.look_changed(cx));
        });
        cx.observe_self(|bench, _| {
            if !std::mem::take(&mut bench.ticked) {
                bench.changes += 1;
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
        Self {
            changes: 0,
            ticked: false,
            stood: Point::default(),
            moves: cx.new(|_| Moves),
            left: Left::read(cx),
            play: Play::default(),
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
            focus: cx.focus_handle(),
            eye,
            before: None,
            more: false,
            keying: None,
            moving: None,
            lies: Lies::default(),
            chips: Chips::default(),
            installed: Vec::new(),
            reads_letters: false,
        }
    }

    /// It opened, closed or turned to another part.
    fn turned(
        &mut self,
        was: Option<&'static str>,
        now: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hovers = None;
        self.original = false;
        self.stop_keying(cx);
        self.lets_go_of_all();
        self.keeps_time(cx);
        match (was, now) {
            (None, Some(_)) => {
                self.before = window.focused(cx);
                self.focus.focus(window, cx);
                self.settled = look::chosen(cx);
                self.goes_on(cx);
            }
            (_, None) => {
                self.goes = None;
                self.world = World::default();
                self.scene = Rc::default();
                if let Some(before) = self.before.take() {
                    before.focus(window, cx);
                }
            }
            _ => {}
        }
        if now.is_some() {
            // The messages are most of all what a reply does.
            self.play = match now {
                Some("messages") => Play::Works,
                _ => Play::Rests,
            };
            self.keep(cx);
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
                    let part = cx.model().frame.read(cx).edit;
                    let sample = part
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

    pub(super) fn keep(&self, cx: &mut Context<Self>) {
        let Some(part) = cx.model().frame.read(cx).edit else {
            return;
        };
        let kept = json!({
            "part": part, "choices": self.left.choices, "alone": self.left.alone, "tabs": self.left.tabs,
        });
        let device = cx.model().device.clone();
        device.update(cx, |device, cx| {
            device.set(KEPT, Some(kept.to_string()), cx)
        });
    }

    /// Another look: what is drawn small follows at once, or as soon as it rests where one change follows another, as
    /// while a slider is dragged.
    fn look_changed(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let often = now.saturating_duration_since(self.changed) < RESTS;
        self.changed = now;
        if cx.model().frame.read(cx).edit.is_none() {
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

    fn head(&self, window: &Window, cx: &mut Context<Self>) -> El {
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
        let button = el("button.soft.small")
            .key("customize/original")
            .occlude()
            .focused_by(&self.eye)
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
            })
            .child(icon("eye", 14.))
            .child(el("span").child(ORIGINAL))
            .says(ORIGINAL);
        // Until something is chosen it is what shows.
        let own = look::chosen(cx);
        let is_shown = original(&own) == *own;
        let button = match is_shown {
            true => button.disabled(true).title("Nothing is changed yet"),
            false => button,
        };
        // Its words have no room in a window as small as a phone.
        let button = match Fit::of(window).phone() && !is_shown {
            true => button.title(ORIGINAL),
            false => button,
        };
        // Nor have its other words where the largest letters leave none for them, and its own in the smallest one at three
        // times its size.
        const DONE: &str = "Done";
        let wide = Fit::of(window).wide;
        let (is_tight, is_named) = (wide < 340., wide >= 300.);
        let done = match is_tight {
            true => el("button.go").child(icon("check", 14.)).title(DONE),
            false => go(DONE),
        };
        let own = el("header.desk-head")
            .class_if(is_tight, "tight")
            .key("customize/head")
            .drags_window();
        let own = match frame::mac_buttons::beside_customize(window) {
            Some(beside) => own.style(format!("padding-left:{beside}px")),
            None => own,
        };
        own.child(icon("paintbrush", 16.).key("customize/mark"))
            .children(is_named.then(|| el("b").child("Customize")))
            .child(el("span.gap"))
            .child(
                ib("undo-2", "Undo")
                    .key("customize/undo")
                    .occlude()
                    .class_if(!undoes, "dim")
                    .disabled(!undoes)
                    .press(|_, _, cx| look::undo(cx)),
            )
            .child(
                ib("redo-2", "Redo")
                    .key("customize/redo")
                    .occlude()
                    .class_if(!redoes, "dim")
                    .disabled(!redoes)
                    .press(|_, _, cx| look::redo(cx)),
            )
            .child(button)
            .child(
                done.says(DONE)
                    .class("small")
                    .key("customize/done")
                    .occlude()
                    .press(|_, _, cx| super::close(cx)),
            )
            .children(frame::window_keys(window))
    }

    /// The parts beside the sheet, or in a row above it that has less room than all of them take, where the one that
    /// shows is in sight.
    fn list(now: &'static str, window: &mut Window, cx: &mut App) -> El {
        const ROW: &str = "customize/parts/row";
        let own = look::chosen(cx);
        let at = NAMED.iter().position(|part| part.id == now);
        let row = Fit::of(window)
            .slim()
            .then(|| kit::in_sight(ROW, at, window, cx));
        let (handle, mut shows) = row.unzip();
        let parts = NAMED.iter().map(|part| {
            let (id, on) = (part.id, part.id == now);
            let changed = templates::is_changed(&own, id);
            let says = match changed {
                true => format!("{}, changed", part.name),
                false => part.name.to_owned(),
            };
            let own = el("button")
                .key(SharedString::from(format!("customize/part/{id}")))
                .says(says)
                .class_if(matches!(id, "do" | "sidebar"), "d-apart")
                .child(icon(part.icon, 15.))
                .child(el("span").child(part.name))
                .children(changed.then(|| el("i.d-touched").title("Changed")))
                .press(move |_, _, cx| super::open(id, cx));
            if !on {
                return own;
            }
            let own = own.attr("aria-current", "true");
            match shows.take() {
                Some(shows) => own.lies(shows),
                None => own,
            }
        });
        let own = el("nav.d-parts")
            .key("customize/parts")
            .role("navigation")
            .says("Parts")
            .children(parts);
        match handle {
            Some(handle) => kit::sideways_by(ROW, &handle, own, window, cx),
            None => own,
        }
    }

    /// A part of the workbench that stays as it was drawn while the window of the sample is moved, as large as what it
    /// stands in.
    fn stays(
        &self,
        name: &'static str,
        draw: impl Fn(&mut Self, &mut Window, &mut Context<Self>) -> El + 'static,
        cx: &mut Context<Self>,
    ) -> kit::Child {
        kit::keeps_in(name, self.changes, draw, cx)
    }

    /// The stage with the sample, and beside it what there is to choose.
    fn sheet(&mut self, named: &'static Named, window: &mut Window, cx: &mut Context<Self>) -> El {
        let part = named.id;
        if part == "do" {
            let choices = self.choices(part, window, cx);
            let title = el("header").child(self.title(named, cx));
            let own = el("div.d-choices").child(title).children(choices);
            return el("div.desk-in.no-column").child(el("div.d-only").child(own));
        }
        let worn = self.wears(part, window, cx);
        let moment = Moment {
            passed: self.passed,
        };
        let sample = self.sample(part);
        let title = self.stays(
            "customize/title",
            move |bench, _, cx| bench.title(named, cx),
            cx,
        );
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
            .child(el("header").child(title))
            .child(el("div.d-mid").child(floor));
        let column = self.stays(
            "customize/beside",
            move |bench, window, cx| bench.column(part, window, cx),
            cx,
        );
        let column = el("div.d-choices").key("customize/column").child(column);
        let both = el("div.desk-in").child(stage).child(column);
        self.is_short = Fit::of(window).short();
        match self.is_short {
            true => {
                let both = both.key("customize/both");
                scrolled_by("customize/down", &self.down, both, window, cx)
            }
            false => both,
        }
    }

    /// The templates of `part`, or all one can choose of it.
    fn column(&mut self, part: &'static str, window: &mut Window, cx: &mut Context<Self>) -> El {
        let halves = [(false, "Templates"), (true, "Choices")];
        let halves = halves.map(|(own, name)| (own, name.into(), None));
        let bench = cx.weak_entity();
        let halves = tabs(
            "Customize",
            &self.left.choices,
            halves.to_vec(),
            move |choices, _, cx| {
                let _ = bench.update(cx, |bench, cx| {
                    (bench.left.choices, bench.hovers) = (choices, None);
                    bench.keep(cx);
                    cx.notify();
                });
            },
        );
        let within = match self.left.choices {
            true => self.choices(part, window, cx),
            false => vec![self.templates(part, window, cx)],
        };
        el("div.d-in")
            .child(el("div.halves-of").child(halves.class("evenly")))
            .children(within)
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

impl Focusable for Bench {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Bench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("customize");
        let whole = el("div.desk")
            .key("customize")
            .role("region")
            .says("Customize")
            .track_focus(&self.focus);
        let Some(now) = cx.model().frame.read(cx).edit else {
            return whole;
        };
        let head = self.stays(
            "customize/head",
            |bench, window, cx| bench.head(window, cx),
            cx,
        );
        let list = self.stays(
            "customize/list",
            move |_, window, cx| Self::list(now, window, cx),
            cx,
        );
        let sheet = self.sheet(part(now), window, cx);
        whole
            .child(el("div.desk-top").child(head))
            .child(el("div.d-side").child(list))
            .child(sheet)
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                match key.key.as_str() {
                    "escape" => super::close(cx),
                    "z" if key.modifiers.secondary(cx) && !crate::ui::typing(window) => {
                        match key.modifiers.shift {
                            true => look::redo(cx),
                            false => look::undo(cx),
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            })
    }
}
