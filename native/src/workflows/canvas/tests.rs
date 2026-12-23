//! What the canvas does with the pointer, the wheel and the keyboard, in a window that is never shown.
use super::*;
use crate::{
    testing::{keys, settle, stage},
    ui::pointed,
    workflows::{
        cards::{Card, Link, Port},
        pictured,
    },
};
use gpui_kit::{
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point,
};
use serde_json::Value;
use std::cell::RefCell;

const DOCS: &str = include_str!("../../../pictures/workspaces/workflows-graphs.json");

type Heard = Rc<RefCell<Vec<Told>>>;

/// A canvas in a window, what it tells, and what a test does to it.
struct Table<'a> {
    canvas: Entity<Canvas>,
    heard: Heard,
    cx: &'a mut VisualTestContext,
}

fn open<'a>(
    width: f32,
    height: f32,
    make: impl Fn(&mut Window, &mut App) -> Entity<Canvas> + 'static,
    cx: &'a mut TestAppContext,
) -> Table<'a> {
    let (made, heard) = (Rc::new(RefCell::new(None)), Heard::default());
    let (given, tells) = (made.clone(), heard.clone());
    let (_, cx) = stage(cx, move |window, cx| {
        let known = given.borrow().clone();
        let canvas = known.unwrap_or_else(|| {
            let canvas = make(window, cx);
            let tells = tells.clone();
            cx.subscribe(&canvas, move |_, _, told: &Told, _| {
                tells.borrow_mut().push(told.clone());
            })
            .detach();
            *given.borrow_mut() = Some(canvas.clone());
            canvas
        });
        div()
            .w(px(width))
            .h(px(height))
            .child(canvas)
            .into_any_element()
    });
    settle(cx);
    let canvas = made.borrow().clone().unwrap();
    Table { canvas, heard, cx }
}

/// A canvas of the graph `name` of the pictures' documents.
fn graph<'a>(name: &'static str, cx: &'a mut TestAppContext) -> Table<'a> {
    let docs: Value = serde_json::from_str(DOCS).unwrap();
    open(
        900.,
        700.,
        move |window, cx| pictured::entity(name, &docs, window, cx),
        cx,
    )
}

impl Table<'_> {
    fn read<T>(&mut self, read: impl FnOnce(&Canvas) -> T) -> T {
        let canvas = self.canvas.clone();
        self.cx.update(|_, cx| read(canvas.read(cx)))
    }

    fn view(&mut self) -> View {
        self.read(|canvas| canvas.view)
    }

    /// Where the point `at` of the graph is in the window.
    fn at(&mut self, at: Position) -> Point<Pixels> {
        self.read(|canvas| canvas.pen.unwrap().place(at))
    }

    /// The middle of the card `id` in the window.
    fn card(&mut self, id: &str) -> Point<Pixels> {
        let middle = self.read(|canvas| canvas.scene.card(id).unwrap().rect().center());
        self.at(middle)
    }

    /// The middle of the port `port` of the card `id`, or of its entrance.
    fn port(&mut self, id: &str, port: Option<&str>) -> Point<Pixels> {
        let middle = self.read(|canvas| {
            let placed = canvas.scene.card(id).unwrap();
            let Some(port) = port else {
                return placed.shape.entrance(placed.at);
            };
            let exit = placed.shape.exits.iter().find(|exit| exit.id == port);
            let exit = exit.unwrap().at;
            Position {
                x: placed.at.x + exit.x,
                y: placed.at.y + exit.y,
            }
        });
        self.at(middle)
    }

    fn press(&mut self, at: Point<Pixels>, button: MouseButton, modifiers: Modifiers) {
        self.cx.simulate_event(MouseMoveEvent {
            position: at,
            pressed_button: None,
            modifiers,
        });
        self.cx.simulate_event(MouseDownEvent {
            position: at,
            button,
            modifiers,
            click_count: 1,
            first_mouse: false,
        });
    }

    fn go(&mut self, at: Point<Pixels>, modifiers: Modifiers) {
        self.cx.simulate_event(MouseMoveEvent {
            position: at,
            pressed_button: Some(MouseButton::Left),
            modifiers,
        });
    }

    fn release(&mut self, at: Point<Pixels>, button: MouseButton, modifiers: Modifiers) {
        self.cx.simulate_event(MouseUpEvent {
            position: at,
            button,
            modifiers,
            click_count: 1,
        });
        self.cx.run_until_parked();
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>, modifiers: Modifiers) {
        self.press(from, MouseButton::Left, modifiers);
        self.go(from + (to - from) * 0.5, modifiers);
        self.go(to, modifiers);
        self.release(to, MouseButton::Left, modifiers);
    }

    fn click(&mut self, at: Point<Pixels>) {
        self.press(at, MouseButton::Left, Modifiers::default());
        self.release(at, MouseButton::Left, Modifiers::default());
    }

    fn told(&mut self) -> Vec<Told> {
        std::mem::take(&mut *self.heard.borrow_mut())
    }
}

/// A point of the ground, away from every card.
fn ground() -> Point<Pixels> {
    point(px(850.), px(60.))
}

#[gpui_kit::test]
fn a_graph_opens_whole_or_from_its_start(cx: &mut TestAppContext) {
    let docs: Value = serde_json::from_str(DOCS).unwrap();
    let mut table = open(
        460.,
        760.,
        move |window, cx| pictured::entity("mission", &docs, window, cx),
        cx,
    );
    // Too wide to read whole, it shows its orchestrator in the middle.
    let view = table.view();
    assert_eq!(view.zoom, 0.65);
    let middle = table.card("orchestrator");
    assert!((f32::from(middle.x) - 230.).abs() < 1., "{middle:?}");
}

#[gpui_kit::test]
fn the_ground_moves_the_view_and_a_press_on_it_lets_go(cx: &mut TestAppContext) {
    let mut table = graph("editor", cx);
    let before = table.view();
    table.drag(
        ground(),
        ground() + point(px(-40.), px(25.)),
        Modifiers::default(),
    );
    let after = table.view();
    assert_eq!((after.x - before.x, after.y - before.y), (-40., 25.));
    assert_eq!(after.zoom, before.zoom);
    assert!(table.told().is_empty(), "moving it chooses nothing");
    table.click(ground());
    assert_eq!(table.told(), [Told::Select(None)]);
}

#[gpui_kit::test]
fn the_wheel_zooms_where_it_points(cx: &mut TestAppContext) {
    let mut table = graph("editor", cx);
    let at = table.card("check");
    let before = table.view();
    let turn = |table: &mut Table, lines: f32| {
        table.cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(0., lines)),
            ..ScrollEvent::default()
        });
        table.cx.run_until_parked();
    };
    turn(&mut table, 3.);
    assert!(table.view().zoom > before.zoom);
    let now = table.card("check");
    assert!(
        (now.x - at.x).abs() < px(0.5) && (now.y - at.y).abs() < px(0.5),
        "what it points at stays there"
    );
    for _ in 0..80 {
        turn(&mut table, 3.);
    }
    assert_eq!(table.view().zoom, 1.75, "it goes no closer");
    for _ in 0..160 {
        turn(&mut table, -3.);
    }
    assert_eq!(table.view().zoom, view::MIN_ZOOM);
}

#[gpui_kit::test]
fn a_card_goes_where_it_is_dragged(cx: &mut TestAppContext) {
    let mut table = graph("editor", cx);
    let from = table.card("draft");
    let start = table.read(|canvas| canvas.scene.card("draft").unwrap().at);
    let zoom = table.view().zoom;
    table.drag(from, from + point(px(65.), px(-26.)), Modifiers::default());
    let told = table.told();
    let [Told::Moved(places)] = &told[..] else {
        panic!("{told:?}");
    };
    let [(id, at)] = &places[..] else {
        panic!("{places:?}");
    };
    assert_eq!(id, "draft");
    assert!((at.x - start.x - 65. / zoom).abs() < 0.01, "{at:?}");
    assert!((at.y - start.y + 26. / zoom).abs() < 0.01, "{at:?}");
    // A press without a move chooses it.
    let at = table.card("check");
    table.click(at);
    assert_eq!(table.told(), [Told::Select(Some("check".into()))]);
}

#[gpui_kit::test]
fn a_connection_is_dragged_from_a_port_to_a_card_or_the_ground(cx: &mut TestAppContext) {
    let mut table = graph("editor", cx);
    let none = Modifiers::default();
    let (from, to) = (table.port("fix", Some("out")), table.port("files", None));
    table.drag(from, to, none);
    let connects = Told::Connect {
        source: "fix".into(),
        port: "out".into(),
        target: "files".into(),
    };
    assert_eq!(table.told(), [connects]);
    // By the end it enters by, it comes from the exit it is dragged to.
    let (from, to) = (
        table.port("draft", None),
        table.port("check", Some("false")),
    );
    table.drag(from, to, none);
    let connects = Told::Connect {
        source: "check".into(),
        port: "false".into(),
        target: "draft".into(),
    };
    assert_eq!(table.told(), [connects]);
    // Let go over the ground, it says where.
    let from = table.port("check", Some("true"));
    table.drag(from, ground(), none);
    let told = table.told();
    let [
        Told::Dropped {
            source,
            port,
            at,
            screen,
        },
    ] = &told[..]
    else {
        panic!("{told:?}");
    };
    assert_eq!((source.as_ref(), port.as_ref()), ("check", "true"));
    assert_eq!(*screen, ground());
    let at = table.at(*at);
    assert!((at.x - ground().x).abs() < px(0.1));
}

#[gpui_kit::test]
fn cards_within_a_rectangle_are_chosen_and_deleted(cx: &mut TestAppContext) {
    let mut table = graph("editor", cx);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let corner = table.read(|canvas| canvas.scene.card("start").unwrap().rect());
    let below = table.read(|canvas| canvas.scene.card("draft").unwrap().rect());
    let from = Position {
        x: corner.x - 20.,
        y: corner.y - 20.,
    };
    let to = Position {
        x: below.right() + 20.,
        y: below.bottom() + 10.,
    };
    let (from, to) = (table.at(from), table.at(to));
    table.drag(from, to, shift);
    let chosen = table.read(|canvas| canvas.chosen.clone());
    assert_eq!(chosen, HashSet::from(["start".into(), "draft".into()]));
    table.told();
    keys("delete", table.cx);
    // The only trigger stays, and with the step go its connections.
    let told = table.told();
    let [Told::Remove { cards, links }] = &told[..] else {
        panic!("{told:?}");
    };
    assert_eq!(cards, &["draft"]);
    assert!(links.contains(&"draft-out-check".into()), "{links:?}");
}

#[gpui_kit::test]
fn a_menu_opens_on_what_was_pressed(cx: &mut TestAppContext) {
    let mut table = graph("editor", cx);
    let none = Modifiers::default();
    let on = |table: &mut Table, at: Point<Pixels>| {
        table.press(at, MouseButton::Right, none);
        table.release(at, MouseButton::Right, none);
        match table.told().pop() {
            Some(Told::Menu { on, screen, .. }) => {
                assert_eq!(screen, pointed(at));
                on
            }
            told => panic!("{told:?}"),
        }
    };
    let at = table.card("check");
    assert_eq!(on(&mut table, at), On::Card("check".into()));
    assert_eq!(on(&mut table, ground()), On::Ground);
    let (from, to) = (table.port("start", Some("out")), table.port("draft", None));
    let halfway = from + (to - from) * 0.5;
    assert_eq!(on(&mut table, halfway), On::Link("start-out-draft".into()));
}

#[gpui_kit::test]
fn the_keyboard_reaches_every_card_and_moves_them(cx: &mut TestAppContext) {
    let mut table = graph("editor", cx);
    keys("tab", table.cx);
    let stop = table.read(|canvas| canvas.stop.clone());
    assert!(matches!(stop, Some(Stop::Link(_))), "{stop:?}");
    // Past the connections come the cards, in their order.
    let links = table.read(|canvas| canvas.scene.wires.len());
    for _ in 0..links {
        keys("tab", table.cx);
    }
    let stop = table.read(|canvas| canvas.stop.clone());
    assert_eq!(stop, Some(Stop::Card("start".into())));
    keys("tab enter", table.cx);
    assert_eq!(table.told(), [Told::Select(Some("draft".into()))]);
    let start = table.read(|canvas| canvas.scene.card("draft").unwrap().at);
    keys("right shift-down", table.cx);
    let told = table.told();
    let [Told::Moved(first), Told::Moved(then)] = &told[..] else {
        panic!("{told:?}");
    };
    assert_eq!((first[0].1.x, first[0].1.y), (start.x + 5., start.y));
    assert_eq!((then[0].1.x, then[0].1.y), (start.x + 5., start.y + 20.));
    keys("escape", table.cx);
    assert_eq!(table.told(), [Told::Select(None)]);
}

#[gpui_kit::test]
fn the_keyboard_goes_on_from_what_was_pressed(cx: &mut TestAppContext) {
    let mut table = graph("editor", cx);
    let at = table.card("draft");
    table.click(at);
    table.told();
    let start = table.read(|canvas| canvas.scene.card("draft").unwrap().at);
    keys("down", table.cx);
    let below = Position {
        y: start.y + 5.0,
        ..start
    };
    assert_eq!(table.told(), [Told::Moved(vec![("draft".into(), below)])]);
    keys("tab", table.cx);
    let stop = table.read(|canvas| canvas.stop.clone());
    assert_eq!(stop, Some(Stop::Card("check".into())));
    // From the ground it begins with the first connection again.
    table.click(ground());
    keys("tab", table.cx);
    let stop = table.read(|canvas| canvas.stop.clone());
    assert!(matches!(stop, Some(Stop::Link(_))), "{stop:?}");
}

#[gpui_kit::test]
fn the_buttons_of_a_runs_cards_open_what_they_say(cx: &mut TestAppContext) {
    let mut table = graph("run", cx);
    let (id, button, opens) = table.read(|canvas| {
        let mut cards = canvas.scene.cards.iter();
        let placed = cards.find(|placed| !placed.shape.openers.is_empty());
        let placed = placed.expect("a card of the run opens a chat");
        let opener = &placed.shape.openers[0];
        let middle = opener.at.center();
        let at = Position {
            x: placed.at.x + f64::from(middle.x),
            y: placed.at.y + f64::from(middle.y),
        };
        (placed.card.id.clone(), at, opener.opens.clone())
    });
    let at = table.at(button);
    table.click(at);
    assert_eq!(table.told(), [Told::Open(opens)], "{id}");
    // A run's graph is not edited: its cards move for the reader alone.
    let from = table.card("draft");
    table.drag(from, from + point(px(30.), px(0.)), Modifiers::default());
    assert!(table.told().is_empty());
}

/// Hundreds of cards, each connected to the next below.
fn many(count: usize) -> Cards {
    let card = |at: usize| Card {
        id: format!("card-{at}").into(),
        at: Position {
            x: (at % 12) as f64 * 288.,
            y: (at / 12) as f64 * 160.,
        },
        icon: "bot",
        title: format!("Step number {at}").into(),
        subtitle: "Claude · opus · This computer, for as long as it takes".into(),
        ports: vec![Port {
            id: "out".into(),
            label: SharedString::default(),
        }],
        input: true,
        ..Card::default()
    };
    let link = |at: usize| Link {
        id: format!("link-{at}").into(),
        source: format!("card-{at}").into(),
        port: "out".into(),
        target: format!("card-{}", at + 12).into(),
        active: false,
    };
    Cards {
        cards: (0..count).map(card).collect(),
        links: (0..count - 12).map(link).collect(),
    }
}

#[gpui_kit::test]
fn hundreds_of_cards_move_within_a_frame(cx: &mut TestAppContext) {
    let graph = Rc::new(many(600));
    let mut table = open(
        900.,
        700.,
        move |window, cx| {
            let shows = Shows {
                graph: graph.clone(),
                editable: true,
                selected: None,
                fit: 0,
            };
            Canvas::new("Many", shows, window, cx)
        },
        cx,
    );
    let frames = 60;
    let moves = |table: &mut Table, from: Point<Pixels>| {
        table.press(from, MouseButton::Left, Modifiers::default());
        let begun = std::time::Instant::now();
        for frame in 0..frames {
            let by = point(px(-(frame as f32) * 3.), px(frame as f32 * 2.));
            table.go(from + by, Modifiers::default());
            table.cx.run_until_parked();
        }
        let each = begun.elapsed() / frames;
        table.release(from, MouseButton::Left, Modifiers::default());
        each
    };
    // A card in the middle of the canvas, and the ground beside it.
    let middle = |table: &mut Table| {
        let rect = table.read(|canvas| {
            let pen = canvas.pen.unwrap();
            let mut cards = canvas.scene.cards.iter();
            let inner = |placed: &&scene::Placed| {
                let at = pen.place(placed.rect().center());
                px(200.) < at.x && at.x < px(700.) && px(200.) < at.y && at.y < px(500.)
            };
            cards.find(inner).expect("a card is there").rect()
        });
        let beside = Position {
            x: rect.right() + 20.,
            y: rect.center().y,
        };
        (table.at(rect.center()), table.at(beside))
    };
    let (_, beside) = middle(&mut table);
    moves(&mut table, beside);
    let (_, beside) = middle(&mut table);
    let close = moves(&mut table, beside);
    let (on, _) = middle(&mut table);
    let carried = moves(&mut table, on);
    // From as far as it goes, where most of them are in sight.
    let canvas = table.canvas.clone();
    table.cx.update(|_, cx| {
        canvas.update(cx, |canvas, cx| {
            canvas.zoom_to(view::MIN_ZOOM, Position::default(), cx);
        });
    });
    settle(table.cx);
    let (_, beside) = middle(&mut table);
    let far = moves(&mut table, beside);
    println!(
        "a frame takes {close:?} close, {carried:?} with a card taken along, {far:?} from afar"
    );
    // At 240 Hz a frame has 4.2 ms, of which this test's build takes several times what the app does.
    assert!(close < Duration::from_millis(20), "{close:?}");
    assert!(carried < Duration::from_millis(20), "{carried:?}");
    assert!(far < Duration::from_millis(60), "{far:?}");
}
