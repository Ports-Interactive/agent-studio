//! Screens go in groups and groups in groups, named in place and moved by menu, key or drag.
use super::*;
use crate::screens::groups::{Node, Section};
use gpui_kit::{Modifiers, MouseButton, Pixels, Point, point, px};

const TITLES: [&str; 5] = [
    "Bluevox editor",
    "CityBuilder editor",
    "NationGame editor",
    "Ticket queue",
    "Daily work log",
];

/// The screens of a computer, the newest first, each known by its title.
fn editors() -> Vec<Value> {
    let screens = TITLES.iter().rev();
    screens.map(|title| screen(title, title, PAGE)).collect()
}

/// What the list shows, those a group holds between brackets.
fn outline(sections: &[Section]) -> String {
    fn list(groups: &[Node], screens: &[super::super::calls::Listed]) -> String {
        let groups = groups
            .iter()
            .map(|node| format!("{}({})", node.group.name, list(&node.groups, &node.screens)));
        let screens = screens.iter().map(|screen| screen.title.to_string());
        groups.chain(screens).collect::<Vec<_>>().join(", ")
    }
    let sections = sections.iter();
    let parts = sections.map(|section| list(&section.groups, &section.screens));
    parts.collect::<Vec<_>>().join(" | ")
}

impl Window_<'_> {
    fn tree(&mut self) -> String {
        self.cx.update(|_, cx| {
            let shelves = Shelves::of(cx);
            let shown = shelves.read(cx).tree(cx);
            let sections: Vec<Section> = shown.into_iter().map(|shown| shown.section).collect();
            outline(&sections)
        })
    }

    /// The key of the group of this name in the tree.
    fn group(&mut self, name: &str) -> String {
        let found = self.cx.update(|_, cx| {
            let groups = Shelves::of(cx).read(cx).groups();
            groups.into_iter().find(|group| group.name == name)
        });
        format!("group:{}", found.expect("there is such a group").id)
    }

    fn types(&mut self, name: &str) {
        self.cx.simulate_input(name);
        keys("enter", self.cx);
    }

    fn new_group(&mut self, name: &str) {
        click("screens/new", self.cx);
        assert_eq!(focused(self.cx), None, "a field shows it by itself");
        assert!(self.is("screens/naming") && !self.is("screens/new"));
        self.types(name);
    }

    fn point(&mut self, name: &str) -> Point<Pixels> {
        let place = place(name, self.cx).unwrap_or_else(|| panic!("there is no {name}"));
        self.cx
            .simulate_mouse_move(place.center(), None, Modifiers::default());
        settle(self.cx);
        place.center()
    }

    /// Opens the menu of what is named with the pointer.
    pub fn asks(&mut self, name: &str) {
        let at = self.point(name);
        self.cx
            .simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        self.cx
            .simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        settle(self.cx);
        assert!(self.is("menu"), "{name} has a menu");
    }

    /// Presses `from` and drags it over `to`, step by step.
    fn drags(&mut self, from: &str, to: &str) {
        let at = self.point(from);
        let end = place(to, self.cx).unwrap().center();
        let held = Some(MouseButton::Left);
        self.cx
            .simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        for step in 1..=10 {
            let by = (end - at) * (step as f32 / 10.);
            self.cx
                .simulate_mouse_move(at + by, held, Modifiers::default());
            settle(self.cx);
        }
    }

    fn lets_go(&mut self, over: &str) {
        let at = place(over, self.cx).unwrap().center();
        self.cx
            .simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        settle(self.cx);
    }

    fn focus(&mut self) -> Option<String> {
        // Whatever took the keyboard shows it once a key was used, one that does nothing here.
        keys("f13", self.cx);
        focused(self.cx)
    }
}

#[gpui_kit::test]
fn screens_go_in_groups_named_in_their_place(cx: &mut TestAppContext) {
    let mut window = open(editors(), cx);
    let newest = "Daily work log, Ticket queue, NationGame editor, CityBuilder editor, \
                  Bluevox editor";
    assert_eq!(window.tree(), newest);
    window.new_group("Unreal editors");
    assert_eq!(window.tree(), format!("Unreal editors(), {newest}"));
    let unreal = window.group("Unreal editors");
    assert_eq!(
        window.focus().as_deref(),
        Some(&*unreal),
        "what is named has it"
    );
    // A screen's menu moves it, and the keyboard opens the same one and follows the screen.
    window.asks("screen:Bluevox editor");
    let text = window.text();
    assert!(text.contains("Menu Screen"), "{text}");
    window.chooses("Unreal editors");
    assert!(!window.is("menu"));
    keys("shift-f10", window.cx);
    assert!(window.is("menu"), "it kept the keyboard");
    keys("escape", window.cx);
    assert_eq!(window.focus().as_deref(), Some("screen:Bluevox editor"));
    // The one it is in is checked, and asks nothing of its computer.
    keys("shift-f10 u enter", window.cx);
    assert_eq!(window.keeper.asked("moveScreen").len(), 1);
    window.asks("screen:NationGame editor");
    window.chooses("Unreal editors");
    assert_eq!(
        window.tree(),
        "Unreal editors(NationGame editor, Bluevox editor), Daily work log, Ticket queue, \
         CityBuilder editor"
    );
    assert_eq!(window.focus().as_deref(), Some("screen:NationGame editor"));
    // A group inside a group, from the group's menu.
    window.asks(&unreal);
    window.chooses("New group inside");
    window.types("Builds");
    let builds = window.group("Builds");
    assert_eq!(window.focus().as_deref(), Some(&*builds));
    assert!(
        window
            .tree()
            .starts_with("Unreal editors(Builds(), NationGame editor,")
    );
    // A new group for a screen that has it at once.
    window.asks("screen:Daily work log");
    window.chooses("New group");
    window.types("Linear");
    assert!(window.tree().contains("Linear(Daily work log)"));
    // Renamed in place: what is typed takes the place of the name it had.
    click(&format!("{builds}/more"), window.cx);
    window.chooses("Rename");
    window.types("Build tools");
    assert_eq!(window.focus().as_deref(), Some(&*builds));
    assert!(window.tree().contains("Unreal editors(Build tools(),"));
    assert_eq!(
        window.keeper.regrouped(),
        [
            "createGroup",
            "moveScreen",
            "moveScreen",
            "createGroup",
            "createGroup",
            "moveScreen",
            "renameGroup"
        ]
    );
    // Taking a group away leaves what it held a level up.
    window.asks(&unreal);
    window.chooses("Ungroup");
    assert_eq!(
        window.tree(),
        "Build tools(), Linear(Daily work log), Ticket queue, NationGame editor, \
         CityBuilder editor, Bluevox editor"
    );
    assert_eq!(window.focus().as_deref(), Some(&*builds), "it held that");
}

/// The name a group is given is written where the one it has stands, and nothing beside or below it moves.
#[gpui_kit::test]
fn a_group_is_renamed_where_its_name_stands(cx: &mut TestAppContext) {
    let mut window = open(editors(), cx);
    window.new_group("Unreal editors");
    let editors = window.group("Unreal editors");
    let texts = |window: &mut Window_<'_>| {
        window
            .cx
            .simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::default());
        settle(window.cx);
        let mut all = window.cx.update(|window, _| window.drawn_texts());
        // A field is no text of the window's.
        all.retain(|(text, _)| text != "Unreal editors");
        all
    };
    let stood = place(&editors, window.cx).unwrap();
    let before = texts(&mut window);
    window.asks(&editors);
    window.chooses("Rename");
    let field = place("screens/naming", window.cx).unwrap();
    assert_eq!((field.top(), field.left()), (stood.top(), stood.left()));
    assert_eq!(texts(&mut window), before);
    keys("escape", window.cx);
    assert_eq!(texts(&mut window), before);
}

#[gpui_kit::test]
fn a_name_that_is_taken_is_refused_in_its_place(cx: &mut TestAppContext) {
    let mut window = open(editors(), cx);
    window.new_group("Unreal editors");
    window.new_group("unreal EDITORS");
    let text = window.text();
    let taken = "A group named unreal EDITORS is already there.";
    assert!(text.contains(taken), "{text}");
    assert!(window.is("screens/naming"));
    // Escape leaves it, and the keyboard goes back to where it was.
    keys("escape", window.cx);
    assert!(!window.is("screens/naming"));
    assert_eq!(window.focus().as_deref(), Some("screens/new"));
    // A name of nothing names nothing.
    click("screens/new", window.cx);
    window.types("  ");
    assert!(!window.is("screens/naming"));
    assert_eq!(window.keeper.regrouped(), ["createGroup", "createGroup"]);
    // One the keyboard leaves is saved, and that stays where it went.
    click("screens/new", window.cx);
    window.cx.simulate_input("Edvisor");
    click("write", window.cx);
    assert!(!window.is("screens/naming"));
    assert!(window.tree().starts_with("Edvisor(), Unreal editors(),"));
    keys("tab shift-tab", window.cx);
    assert_eq!(window.focus().as_deref(), Some("write"));
}

#[gpui_kit::test]
fn a_drag_lands_in_the_group_under_the_pointer(cx: &mut TestAppContext) {
    let mut window = open(editors(), cx);
    window.new_group("Unreal editors");
    window.new_group("Edvisor");
    let (unreal, edvisor) = (window.group("Unreal editors"), window.group("Edvisor"));
    window.drags("screen:CityBuilder editor", &unreal);
    window.lets_go(&unreal);
    assert!(window.tree().contains("Unreal editors(CityBuilder editor)"));
    // The press that dragged it opened nothing.
    assert_eq!(window.shown(), Place::Chat("chat".into()));
    // A group goes with all it holds, and folds nothing.
    window.drags(&unreal, &edvisor);
    window.lets_go(&edvisor);
    assert_eq!(
        window.tree(),
        "Edvisor(Unreal editors(CityBuilder editor)), Daily work log, Ticket queue, \
         NationGame editor, Bluevox editor"
    );
    assert!(window.is("screen:CityBuilder editor"));
    // It never goes into itself, nor to where it is: both are no place for it.
    let before = window.keeper.regrouped().len();
    window.drags(&edvisor, &unreal);
    window.lets_go(&unreal);
    window.drags("screen:Ticket queue", "screen:Daily work log");
    window.lets_go("screen:Daily work log");
    assert_eq!(window.keeper.regrouped().len(), before);
    window.asks(&edvisor);
    assert_eq!(window.entry("None"), None, "there is no other group for it");
    keys("escape", window.cx);
    // Escape puts it back.
    window.drags("screen:Ticket queue", &edvisor);
    keys("escape", window.cx);
    window.lets_go(&edvisor);
    assert_eq!(window.keeper.regrouped().len(), before);
    // Out of its groups again.
    window.drags("screen:CityBuilder editor", "screens/new");
    window.lets_go("screens/new");
    assert!(window.tree().starts_with("Edvisor(Unreal editors()), "));
    // What is let go of is pressed again as before.
    click("screen:Ticket queue", window.cx);
    let shown = window.shown();
    assert!(matches!(shown, Place::Screen { id, .. } if id == "Ticket queue"));
}

#[gpui_kit::test]
fn what_goes_into_a_folded_group_unfolds_it(cx: &mut TestAppContext) {
    let mut window = open(editors(), cx);
    window.new_group("Unreal editors");
    let unreal = window.group("Unreal editors");
    window.asks("screen:Bluevox editor");
    window.chooses("Unreal editors");
    click(&unreal, window.cx);
    assert!(!window.is("screen:Bluevox editor"));
    window.asks("screen:NationGame editor");
    window.chooses("Unreal editors");
    assert!(window.is("screen:NationGame editor") && window.is("screen:Bluevox editor"));
}

#[gpui_kit::test]
fn a_refused_move_says_why_and_goes_back(cx: &mut TestAppContext) {
    let mut window = open(editors(), cx);
    window.new_group("Unreal editors");
    window
        .keeper
        .refuses(Some("Cannot save the screen groups."));
    let before = window.tree();
    window.asks("screen:Bluevox editor");
    window.chooses("Unreal editors");
    let told = window
        .cx
        .update(|_, cx| cx.model().nav.read(cx).notice().cloned());
    assert_eq!(told.as_deref(), Some("Cannot save the screen groups."));
    assert_eq!(window.tree(), before);
    assert!(
        window.keeper.asked("list").len() > 1,
        "its list was read again"
    );
}

#[gpui_kit::test]
fn a_computer_of_an_earlier_release_has_no_groups(cx: &mut TestAppContext) {
    let mut window = open(vec![], cx);
    window.keeper.is_old();
    for title in TITLES {
        window.keeper.adds(screen(title, title, PAGE));
    }
    // The list read before is not read again until it is a while old.
    assert_eq!(window.count(), Some(0));
    for _ in 0..30 {
        settle(window.cx);
    }
    window.cx.update(|_, cx| {
        let shelves = Shelves::of(cx);
        shelves.update(cx, |shelves, cx| shelves.refresh_all(cx));
    });
    settle(window.cx);
    assert_eq!(window.count(), Some(5));
    assert!(!window.is("screens/new"));
    window.asks("screen:Bluevox editor");
    assert_eq!(window.entry("None"), None);
    assert!(window.entry("Delete").is_some());
}

/// The screens of every computer stand in one list, which says of those elsewhere where that is.
#[gpui_kit::test]
fn a_new_group_goes_on_the_computer_that_is_chosen(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    let keeper = Keeper::new(vec![{
        let mut own = screen("far", "Builds", PAGE);
        own["environmentId"] = "away".into();
        own["updatedAt"] = "2026-12-22T13:00:00.000Z".into();
        own
    }]);
    keeper.stand_apart(&window.staged);
    let presence = |online: bool| {
        let peers = json!({ "peers": [{ "environmentId": "away", "online": online }],
            "work": [] });
        move |_: &Value| Ok::<_, String>(peers.clone())
    };
    window.staged.answers("relay_devices", presence(true));
    for _ in 0..10 {
        settle(window.cx);
    }
    let text = window.text();
    assert!(text.contains("Button Builds, Laptop"), "{text}");
    assert!(text.contains("Button My pull requests"), "{text}");
    // The newest first, whichever computer keeps them.
    let far = place("screen:far", window.cx).unwrap();
    assert!(far.top() < place("screen:prs", window.cx).unwrap().top());
    click("screens/new", window.cx);
    window.chooses("Laptop");
    window.types("Servers");
    assert_eq!(keeper.regrouped(), ["createGroup"]);
    assert!(window.keeper.regrouped().is_empty());
    let servers = window.group("Servers");
    let text = window.text();
    assert!(
        text.contains("Button Servers, Laptop") && text.contains("Empty"),
        "{text}"
    );
    // It takes what is on its own computer alone.
    window.drags("screen:prs", &servers);
    window.lets_go(&servers);
    assert!(window.keeper.regrouped().is_empty());
    window.drags("screen:far", &servers);
    window.lets_go(&servers);
    assert_eq!(keeper.regrouped(), ["createGroup", "moveScreen"]);
    assert!(
        window.text().contains("Button Builds\n"),
        "its group says where it is"
    );
    // Where that is not there nothing of it changes, and it says so.
    window.staged.answers("relay_devices", presence(false));
    for _ in 0..10 {
        settle(window.cx);
    }
    let text = window.text();
    assert!(text.contains("Button Servers, Laptop, offline"), "{text}");
    window.asks("screen:far");
    let off = disabled(window.cx);
    for entry in ["MenuItem Rename", "MenuItem New group", "MenuItem Delete"] {
        assert!(off.contains(&entry.to_owned()), "{entry}: {off:?}");
    }
}

#[gpui_kit::test]
fn a_screen_opens_in_a_tab_of_its_own_with_the_middle_button(cx: &mut TestAppContext) {
    let mut window = open(editors(), cx);
    let tabs = |window: &mut Window_| {
        let count = window
            .cx
            .update(|_, cx| cx.model().nav.read(cx).tabs().len());
        (count, window.shown())
    };
    click("screen:Ticket queue", window.cx);
    let (before, _) = tabs(&mut window);
    let at = window.point("screen:Daily work log");
    let none = Modifiers::default();
    window.cx.simulate_mouse_down(at, MouseButton::Middle, none);
    window.cx.simulate_mouse_up(at, MouseButton::Middle, none);
    settle(window.cx);
    let (after, shown) = tabs(&mut window);
    assert_eq!(after, before + 1);
    assert!(matches!(shown, Place::Screen { id, .. } if id == "Daily work log"));
}

/// From its own page a screen goes into a new group whatever the list at the side shows.
#[gpui_kit::test]
fn a_new_group_is_named_from_the_head_of_a_screen(cx: &mut TestAppContext) {
    let mut window = open(vec![prs()], cx);
    window.open_screen("prs", PAGE);
    window.asks_of_it("New group");
    assert!(window.is("name") && window.text().contains("Dialog New group"));
    window.types("Mine");
    assert!(!window.is("name"));
    assert_eq!(window.tree(), "Mine(My pull requests)");
    window.asks_of_it("None");
    assert_eq!(window.tree(), "Mine(), My pull requests");
}

#[gpui_kit::test]
fn a_long_tree_follows_what_has_the_keyboard_and_what_is_dragged(cx: &mut TestAppContext) {
    let many = (0..60).map(|at| {
        let title = format!("Screen {at}");
        screen(&title, &title, PAGE)
    });
    let mut window = open(many.collect(), cx);
    // What begins a group is at its end, and is named there.
    window.cx.update(|_, cx| {
        let tree = Tree::of(cx);
        tree.update(cx, |tree, cx| tree.wants("screens/new", cx));
    });
    settle(window.cx);
    window.new_group("Aside");
    let aside = window.group("Aside");
    // The last is out of sight, and comes into view with the keyboard as it moves into the group.
    let top = place("screen:Screen 59", window.cx).unwrap().top();
    assert!(top > px(700.));
    window.cx.update(|_, cx| {
        let tree = Tree::of(cx);
        tree.update(cx, |tree, cx| tree.wants("screen:Screen 59", cx));
    });
    settle(window.cx);
    let last = place("screen:Screen 59", window.cx).unwrap();
    assert!(last.bottom() <= px(700.), "{last:?}");
    // Held at the upper edge, the list goes on to its beginning.
    let at = last.center();
    let held = Some(MouseButton::Left);
    window
        .cx
        .simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    for y in [600., 300., 5.] {
        window
            .cx
            .simulate_mouse_move(point(at.x, px(y)), held, Modifiers::default());
        for _ in 0..4 {
            settle(window.cx);
        }
    }
    let first = place(&aside, window.cx).unwrap();
    assert!(first.top() >= px(0.), "{first:?}");
    window
        .cx
        .simulate_mouse_move(first.center(), held, Modifiers::default());
    settle(window.cx);
    window.lets_go(&aside);
    assert!(window.tree().starts_with("Aside(Screen 59), Screen 0,"));
}
