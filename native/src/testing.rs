//! A window that is never shown, for the tests of what it holds: what a test draws in it, and the
//! keyboard, the pointer and the clock.
use crate::{
    kit::{El, el},
    look::{self, HasLook},
    model::HasModel,
    ui::{self, Measures},
};
use gpui_kit::{
    AnyElement, AnyView, App, AppContext, Bounds, Context, ElementId, Entity, IntoElement,
    KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, OperatingSystem,
    ParentElement, Pixels, Render, ScrollDelta, ScrollEvent, SharedString, Styled, TestAppContext,
    TransformationMatrix, VisualTestContext, Window, accesskit, base::Root, div, point, px, size,
};
use std::{collections::BTreeMap, time::Duration};

type Draws = Box<dyn FnMut(&mut Window, &mut Context<Stage>) -> AnyElement>;

/// A view that draws what a test gives it, each time anew.
pub struct Stage(Draws);

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child((self.0)(window, cx))
    }
}

pub fn stage(
    cx: &mut TestAppContext,
    draw: impl FnMut(&mut Window, &mut Context<Stage>) -> AnyElement + 'static,
) -> (Entity<Stage>, &mut VisualTestContext) {
    cx.update(|cx| {
        look::init(&BTreeMap::new(), None, cx);
        ui::init(cx);
        cx.set_global(Measures::default());
    });
    let mut view = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let stage = cx.new(|_| Stage(Box::new(draw)));
        view = Some(stage.clone());
        Root::new(stage, window, cx)
    });
    cx.simulate_resize(size(px(900.), px(700.)));
    // Only a window in front tells its fields that they were left.
    cx.update(|window, _| window.activate_window());
    settle(cx);
    (view.unwrap(), cx)
}

/// A button that is found, and pressed, by `id`.
pub fn button(id: impl Into<ElementId>, name: impl Into<SharedString>) -> El {
    el("button").key(id).tab(true).child(name.into())
}

/// Has a window without the shell, which says when a place can be seen, show each as it goes there.
pub fn shows_at_once(cx: &mut App) {
    let nav = cx.model().nav.clone();
    cx.observe(&nav, |nav, cx| nav.update(cx, |nav, cx| nav.came(cx)))
        .detach();
}

/// A window as large as most, that shows what is opened over it, as the shell lays it there.
pub fn stage_over(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_, cx) = stage(cx, |_, cx| {
        let nav = cx.model().nav.read(cx);
        let over: Vec<_> = nav.over().map(|(_, view)| view.clone()).collect();
        let page = crate::kit::page(cx);
        let page = over.into_iter().fold(page, |page, view| page.put(view));
        page.put(crate::kit::over(cx)).into_any_element()
    });
    cx.simulate_resize(size(px(1200.), px(1000.)));
    settle(cx);
    cx
}

/// A window high enough for all of a page, which holds the one `make` makes as the shell lays it, with
/// what is opened over it.
pub fn stage_page(
    cx: &mut TestAppContext,
    make: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
) -> &mut VisualTestContext {
    use crate::kit::{self, el};
    let mut made = None;
    let (_, cx) = stage(cx, move |window, cx| {
        let shown = made.get_or_insert_with(|| make(window, cx)).clone();
        let main = el("main.main").key("main").put(shown);
        let sheet = el("div.sheet").key("sheet").child(main);
        let nav = cx.model().nav.read(cx);
        let over: Vec<_> = nav.over().map(|(_, view)| view.clone()).collect();
        let page = kit::page(cx).child(el("div.win.no-side").child(sheet));
        let page = over.into_iter().fold(page, |page, view| page.put(view));
        page.put(kit::over(cx)).into_any_element()
    });
    cx.simulate_resize(size(px(1200.), px(3000.)));
    settle(cx);
    cx
}

/// What the window tells for a moment, if anything.
pub fn told_now(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        crate::kit::over(cx)
            .read(cx)
            .toast()
            .map(|toast| toast.text.to_string())
    })
}

/// Chooses the entry `name` of the menu or the list that opens at `at`.
pub fn choose(at: &str, name: &str, cx: &mut VisualTestContext) {
    click(at, cx);
    click(&format!("menu/{name}"), cx);
}

/// The numbers of `line` to a thousandth: what is moved as it was drawn is off by less than that.
fn near(line: &str) -> String {
    let mut told = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(|letter: char| letter.is_ascii_digit()) {
        let (before, number) = rest.split_at(at);
        let is_part = |letter: char| letter.is_ascii_digit() || letter == '.';
        let end = number.find(|letter| !is_part(letter));
        let (number, after) = number.split_at(end.unwrap_or(number.len()));
        told.push_str(before);
        match number.parse::<f64>() {
            Ok(value) => told.push_str(&((value * 1000.).round() / 1000.).to_string()),
            _ => told.push_str(number),
        }
        rest = after;
    }
    told + rest
}

/// Whether two lines tell of the same but for the last places of their numbers, which are lost where one is worked
/// out from how the other was seen at another size.
fn is_near(one: &str, other: &str) -> bool {
    let parts = |line: &str| -> (String, Vec<f64>) {
        let is_part = |letter: char| letter.is_ascii_digit() || letter == '.';
        let numbers = line.split(|letter| !is_part(letter));
        let numbers = numbers.filter_map(|number| number.parse().ok()).collect();
        (line.replace(is_part, ""), numbers)
    };
    let ((one, these), (other, those)) = (parts(one), parts(other));
    let mut both = these.iter().zip(&those);
    one == other
        && these.len() == those.len()
        && both.all(|(one, other)| (one - other).abs() < 0.01)
}

/// What the last frame shows, a line for each thing drawn, whatever its number in the order they were
/// drawn in.
pub fn shapes(window: &Window) -> Vec<String> {
    let scene = window.rendered_scene();
    // What clips a thing counts only where the thing is: whether that ends on a pixel or a hair beside it, by which it
    // takes the next one in as well, makes no difference elsewhere.
    macro_rules! cut {
        ($kind:ident) => {
            scene.$kind.iter().map(|own| {
                let mut own = own.clone();
                own.content_mask.bounds = own.content_mask.bounds.intersect(&own.bounds);
                format!("{own:?}")
            })
        };
    }
    // One that is turned or scaled reaches elsewhere than it was laid out.
    macro_rules! cut_as_it_lies {
        ($kind:ident) => {
            scene.$kind.iter().map(|own| {
                let mut own = *own;
                if own.transformation == TransformationMatrix::unit() {
                    own.content_mask.bounds = own.content_mask.bounds.intersect(&own.bounds);
                }
                format!("{own:?}")
            })
        };
    }
    let mut lines = Vec::new();
    lines.extend(scene.shadows.iter().map(|own| {
        let mut own = *own;
        // It is drawn as far around as three times how blurred it is.
        let reach = own.bounds.dilate(own.blur_radius * 3.);
        own.content_mask.bounds = own.content_mask.bounds.intersect(&reach);
        // One that nothing is cut out of has no place for that.
        if own.cut == false.into() {
            (own.cut_bounds, own.cut_corner_radii) = Default::default();
        }
        format!("{own:?}")
    }));
    lines.extend(cut!(quads));
    lines.extend(cut!(underlines));
    lines.extend(cut_as_it_lies!(monochrome_sprites));
    lines.extend(cut_as_it_lies!(subpixel_sprites));
    lines.extend(cut!(polychrome_sprites));
    let mut lines: Vec<String> = lines
        .iter()
        .map(|line| match line.split_once(", ") {
            Some((_, rest)) => near(rest),
            None => near(line),
        })
        .collect();
    // The tests' own text system draws no letter.
    let texts = window.drawn_texts().into_iter();
    lines.extend(texts.map(|(text, at)| near(&format!("{text:?} at {at:?}"))));
    lines.sort_unstable();
    lines
}

/// What the window shows once nothing more comes of what was done but with time.
pub fn drawn(cx: &mut VisualTestContext) -> Vec<String> {
    // Some things are known only once a frame laid them out, and come with the one after it.
    const FRAMES: usize = 6;
    comes_to_rest(cx);
    for _ in 0..FRAMES {
        cx.update(|window, cx| window.simulate_next_frame(cx));
        comes_to_rest(cx);
    }
    cx.update(|window, _| shapes(window))
}

/// The thumbs of the scrollbars that show, each where it lies and whether it has the pointer: what is drawn
/// in their two colors.
pub fn thumbs(cx: &mut VisualTestContext) -> Vec<(Bounds<Pixels>, bool)> {
    cx.update(|window, cx| {
        let (look, scale) = (cx.look(), window.scale_factor());
        let mut own: Vec<(Bounds<Pixels>, bool)> = Vec::new();
        for quad in &window.rendered_scene().quads {
            let bounds = quad.bounds.map(|side| px(side.as_f32() / scale));
            let color = quad.background.as_solid();
            let has_pointer = color == Some(look.scrollbar_held());
            let is_one = (has_pointer || color == Some(look.scrollbar))
                // Others may have such a color.
                && bounds.size.width.min(bounds.size.height) < px(9.);
            // In a box with round corners it is drawn in several parts.
            if is_one && !own.contains(&(bounds, has_pointer)) {
                own.push((bounds, has_pointer));
            }
        }
        own
    })
}

/// Whether the frame that follows what a test just did, in which each part that seems not to have
/// changed is kept as it was drawn (`ui::kept`), is the one a window drawn whole shows: one that is
/// not kept something that is out of date.
#[track_caller]
fn check_what_is_kept(cx: &mut VisualTestContext) {
    if cx.update(|window, cx| crate::text::is_gathering(window, cx)) {
        // Each drawing comes to more of the chat, and to how long that is.
        return;
    }
    // Draws anew all that is not kept.
    cx.update(|window, cx| {
        if let Some(root) = window.root::<Root>().flatten() {
            root.update(cx, |_, cx| cx.notify());
        }
    });
    let sizes = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let places = cx.try_global::<Measures>();
            let places = places.map(|places| places.0.clone()).unwrap_or_default();
            let size = |(name, place): (_, Bounds<Pixels>)| (name, place.size);
            places.into_iter().map(size).collect::<BTreeMap<_, _>>()
        })
    };
    let (kept, before) = (drawn(cx), sizes(cx));
    // What goes on by itself, as a chat's glide to its end does with every frame, is another by now.
    if drawn(cx) != kept {
        return;
    }
    cx.update(|window, _| window.refresh());
    let (whole, after) = (drawn(cx), sizes(cx));
    // Each stands against one of the others, so that what is drawn twice is told apart from what is drawn once.
    let beyond = |these: &[String], others: &[String]| -> Vec<String> {
        let mut left: BTreeMap<&str, usize> = BTreeMap::new();
        for other in others {
            *left.entry(other).or_default() += 1;
        }
        let these = these.iter().filter(|line| {
            let known = left.get_mut(line.as_str()).filter(|count| **count > 0);
            known.map(|count| *count -= 1).is_none()
        });
        these.cloned().collect()
    };
    let (kept, whole) = (beyond(&kept, &whole), beyond(&whole, &kept));
    let mut others = whole.clone();
    let mut stands = |own: &String| {
        let at = others.iter().position(|other| is_near(own, other));
        at.map(|at| others.swap_remove(at)).is_some()
    };
    let is_same = kept.len() == whole.len() && kept.iter().all(&mut stands);
    let few = |these: &[String]| these.iter().take(20).cloned().collect::<Vec<_>>();
    assert!(
        is_same,
        "a part of the window was kept that is out of date: it shows {:#?} for {:#?}, and these were of another size: {:#?}",
        few(&kept),
        few(&whole),
        before
            .iter()
            .filter(|(name, size)| after.get(*name) != Some(size))
            .map(|(name, size)| (name, size, after.get(name)))
            .collect::<Vec<_>>(),
    );
}

/// Does all there is to do now. What calls for more of itself without end would hang there: it fails, and
/// says what of the window that draws.
#[track_caller]
fn comes_to_rest(cx: &mut VisualTestContext) {
    const ENOUGH: usize = 100_000;
    for _ in 0..ENOUGH {
        if !cx.executor().tick() {
            return;
        }
    }
    panic!("it never comes to rest, and draws {:?}", crate::ui::drawn());
}

/// Lets everything that moves come to its end.
#[track_caller]
pub fn settle(cx: &mut VisualTestContext) {
    check_what_is_kept(cx);
    for _ in 0..12 {
        cx.executor().advance_clock(Duration::from_millis(50));
        comes_to_rest(cx);
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
        });
        comes_to_rest(cx);
    }
}

pub fn place(name: &str, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.update(|_, cx| cx.global_mut::<Measures>().0.clear());
    cx.update(|window, _| window.refresh());
    comes_to_rest(cx);
    cx.update(|_, cx| cx.global::<Measures>().0.get(name).copied())
}

/// Has all of the text that is called `name` chosen by three clicks, and answers what is copied of it.
pub fn chosen(name: &str, cx: &mut VisualTestContext) -> Option<String> {
    let at = place(&format!("{name}/0"), cx).unwrap_or_else(|| panic!("there is no {name}"));
    let position = at.origin + point(px(4.), px(6.));
    let button = MouseButton::Left;
    cx.simulate_mouse_move(position, None, Modifiers::default());
    for click_count in 1..=3 {
        cx.simulate_event(MouseDownEvent {
            position,
            button,
            click_count,
            ..MouseDownEvent::default()
        });
        cx.simulate_event(MouseUpEvent {
            position,
            button,
            click_count,
            ..MouseUpEvent::default()
        });
    }
    settle(cx);
    let copies = match cfg!(target_os = "macos") {
        true => "cmd-c",
        false => "ctrl-c",
    };
    keys(copies, cx);
    cx.read_from_clipboard().and_then(|copied| copied.text())
}

/// Where everything is whose name begins with `names`.
pub fn places(names: &str, cx: &mut VisualTestContext) -> Vec<(String, Bounds<Pixels>)> {
    place(names, cx);
    cx.update(|_, cx| {
        let measured = cx.global::<Measures>().0.iter();
        let named = measured.filter(|(name, _)| name.starts_with(names));
        named.map(|(name, at)| (name.to_string(), *at)).collect()
    })
}

#[track_caller]
pub fn click(name: &str, cx: &mut VisualTestContext) {
    let place = place(name, cx).unwrap_or_else(|| {
        let near = name.split(['/', ':']).next().unwrap_or(name);
        let near: Vec<String> = places(near, cx).into_iter().map(|(name, _)| name).collect();
        panic!("there is no {name}, of {near:?}")
    });
    let window = cx.update(|window, _| Bounds::new(point(px(0.), px(0.)), window.viewport_size()));
    assert!(
        window.contains(&place.center()),
        "{name} lies out of the window, at {place:?}"
    );
    cx.simulate_mouse_move(place.center(), None, Modifiers::default());
    cx.simulate_click(place.center(), Modifiers::default());
    settle(cx);
}

/// Turns the wheel over `name` by so many pixels, down where that is more than nothing.
pub fn wheel(name: &str, by: f32, cx: &mut VisualTestContext) {
    let place = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    cx.simulate_mouse_move(place.center(), None, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: place.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
        ..ScrollEvent::default()
    });
    settle(cx);
}

/// Turns the wheel over `name` by so many notches at once, down where that is more than nothing.
pub fn turn(name: &str, notches: f32, cx: &mut VisualTestContext) {
    crate::wheel::forget_movement();
    let place = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    cx.simulate_mouse_move(place.center(), None, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: place.center(),
        // Windows tells of three lines a notch, up for more than none.
        delta: ScrollDelta::Lines(point(0., -3. * notches)),
        ..ScrollEvent::default()
    });
    settle(cx);
}

/// Presses keys one after another and lets go of each, as a click from the keyboard waits for. Ctrl
/// is ⌘ on a Mac, as what the window hears is there (`frame::keys`).
pub fn keys(keys: &str, cx: &mut VisualTestContext) {
    let keys = match cfg!(target_os = "macos") {
        true => keys.replace("ctrl-", "cmd-"),
        false => keys.to_owned(),
    };
    for key in keys.split(' ') {
        cx.simulate_keystrokes(key);
        let keystroke = Keystroke::parse_with_os(key, OperatingSystem::Windows).unwrap();
        cx.simulate_event(KeyUpEvent { keystroke });
        settle(cx);
    }
}

/// The control that shows it has the keyboard.
pub fn focused(cx: &mut VisualTestContext) -> Option<String> {
    place("", cx);
    cx.update(|_, cx| {
        let names = cx.global::<Measures>().0.keys();
        let mut on = names.filter_map(|name| name.strip_prefix("focus on "));
        on.next().map(Into::into)
    })
}

/// Chooses all of a field's text.
pub fn choose_all(cx: &mut VisualTestContext) {
    keys(
        if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        },
        cx,
    );
}

/// Everything assistive technology reads in the window now, or once that rests, a line for each thing: its
/// role, its name and its value, in the order they stand.
pub fn reads(cx: &mut VisualTestContext) -> Vec<String> {
    cx.simulate_accessibility_activation();
    cx.update(|window, _| window.refresh());
    comes_to_rest(cx);
    while cx.update(|window, _| window.has_yet_to_tell()) {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        comes_to_rest(cx);
    }
    told(cx)
}

/// The texts the window draws in sight that assistive technology is told nowhere: whoever does not see
/// them does not know of them. Marks and dots between words say nothing to begin with.
pub fn silent(cx: &mut VisualTestContext) -> Vec<String> {
    silent_from(px(0.), cx)
}

/// The same of what lies right of `left` alone, as a page does beside the list.
pub fn silent_from(left: Pixels, cx: &mut VisualTestContext) -> Vec<String> {
    // Its lines may be others there than here.
    let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut told: Vec<String> = reads(cx).iter().map(|line| flat(line)).collect();
    for (_, node) in told_nodes(cx) {
        let beside = ["placeholder", "description"].map(|own| node["aria"][own].as_str().map(flat));
        told.extend(beside.into_iter().flatten());
    }
    let drawn = cx.update(|window, _| window.drawn_texts());
    let is_told = |text: &str| {
        // One that is cut where its room ends is told whole.
        let cut = text.trim().ends_with('…');
        let text = &*flat(text.trim().trim_end_matches('…'));
        // `2/5` is told as 2 of 5.
        let written = text.split_once('/').filter(|(one, all)| {
            let count =
                |part: &str| !part.is_empty() && part.chars().all(|own| own.is_ascii_digit());
            count(one) && count(all)
        });
        let written = written.map(|(one, all)| format!("{one} of {all}"));
        let text = written.as_deref().unwrap_or(text);
        let within = |line: &String| {
            line.match_indices(text).any(|(at, _)| {
                let before = line[..at].chars().next_back();
                let after = line[at + text.len()..].chars().next();
                let joins = |beside: Option<char>, own: Option<char>| {
                    beside.is_some_and(char::is_alphanumeric)
                        && own.is_some_and(char::is_alphanumeric)
                };
                !joins(before, text.chars().next())
                    && (cut || text.len() > 3 || !joins(after, text.chars().next_back()))
            })
        };
        !text.contains(char::is_alphanumeric) || told.iter().any(within)
    };
    let drawn = drawn
        .into_iter()
        .filter(|(_, at)| at.left() >= left)
        .map(|(text, _)| text);
    drawn.filter(|text| !is_told(text)).collect()
}

/// What the last frame told assistive technology, as `reads` has it, with nothing drawn again.
pub fn told(cx: &mut VisualTestContext) -> Vec<String> {
    let nodes = told_nodes(cx).into_iter();
    nodes.map(|(line, _)| line).collect()
}

/// As `told`, each with where it lies in the display's pixels: left, top, right and bottom.
pub fn told_at(cx: &mut VisualTestContext) -> Vec<(String, Vec<i64>)> {
    let nodes = told_nodes(cx).into_iter();
    let at = |node: &serde_json::Value| {
        let edges = node["bounds"].as_array().into_iter().flatten();
        let edges = edges.filter_map(|edge| Some(edge.as_f64()?.round() as i64));
        edges.collect()
    };
    nodes.map(|(line, node)| (line, at(&node))).collect()
}

/// Has assistive technology press the button `name`, by what it was told last.
#[track_caller]
pub fn presses_aloud(name: &str, cx: &mut VisualTestContext) {
    presses_node(node_called(name, cx), cx);
}

/// What it knows the button `name` by.
#[track_caller]
pub fn node_called(name: &str, cx: &mut VisualTestContext) -> accesskit::NodeId {
    let nodes = told_nodes(cx).into_iter();
    let mut named = nodes.filter(|(_, node)| node["aria"]["label"] == name);
    let (_, node) = named.next().unwrap_or_else(|| panic!("there is no {name}"));
    accesskit::NodeId(node["accesskit_id"].as_str().unwrap().parse().unwrap())
}

pub fn presses_node(node: accesskit::NodeId, cx: &mut VisualTestContext) {
    cx.simulate_accessibility_action(node, accesskit::Action::Click);
    cx.run_until_parked();
}

/// What assistive technology is told beside the names of things, as what shows while the pointer rests on
/// them.
pub fn described(cx: &mut VisualTestContext) -> Vec<String> {
    reads(cx);
    let nodes = told_nodes(cx).into_iter();
    let nodes =
        nodes.filter_map(|(_, node)| Some(node["aria"]["description"].as_str()?.to_owned()));
    nodes.collect()
}

/// What assistive technology is told that cannot be used now, as `reads` has it.
pub fn disabled(cx: &mut VisualTestContext) -> Vec<String> {
    reads(cx);
    let nodes = told_nodes(cx).into_iter();
    let nodes = nodes.filter(|(_, node)| node["aria"]["disabled"] == true);
    nodes.map(|(line, _)| line).collect()
}

/// What assistive technology is told that is pressed now, by its name alone.
pub fn pressed(cx: &mut VisualTestContext) -> Vec<String> {
    reads(cx);
    let nodes = told_nodes(cx).into_iter();
    let nodes = nodes.filter(|(_, node)| node["aria"]["toggled"] == "True");
    nodes
        .filter_map(|(_, node)| Some(node["aria"]["label"].as_str()?.to_owned()))
        .collect()
}

/// The controls that take no press of assistive technology now though none is told so: each either
/// can be used or says that it cannot. What a canvas paints is told by nodes of its own, which the
/// keyboard alone presses.
pub fn dead(cx: &mut VisualTestContext) -> Vec<String> {
    const CONTROLS: [&str; 10] = [
        "Button",
        "CheckBox",
        "ComboBox",
        "Link",
        "ListBoxOption",
        "MenuItem",
        "MenuItemRadio",
        "RadioButton",
        "Switch",
        "Tab",
    ];
    let nodes = told_nodes(cx).into_iter();
    let nodes = nodes.filter(|(_, node)| node["synthetic"] != true);
    let nodes = nodes.filter(|(_, node)| {
        let aria = &node["aria"];
        let role = aria["role"].as_str().unwrap_or_default();
        let takes = |action: &str| {
            let mut actions = aria["on_action"].as_array().into_iter().flatten();
            actions.any(|own| own == action)
        };
        let usable = ["Click", "Expand", "Collapse"].into_iter().any(takes);
        // The chosen one of several has nothing more to do.
        let chosen = role == "RadioButton" && aria["toggled"] == "True";
        CONTROLS.contains(&role) && !usable && !chosen && aria["disabled"] != true
    });
    nodes.map(|(line, _)| line).collect()
}

/// What assistive technology was told last.
fn last_told(cx: &mut VisualTestContext) -> serde_json::Value {
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    serde_json::from_str(&tree.expect("a tree")).unwrap()
}

/// How often it was told of the window.
pub fn times_told(cx: &mut VisualTestContext) -> u64 {
    let tree = last_told(cx);
    tree["frame"]["frame_number"].as_u64().expect("its number")
}

/// Each thing the last frame told, as `reads` has it, with all that was told of it.
fn told_nodes(cx: &mut VisualTestContext) -> Vec<(String, serde_json::Value)> {
    type Nodes = serde_json::Map<String, serde_json::Value>;
    fn walk(id: &str, nodes: &Nodes, lines: &mut Vec<(String, serde_json::Value)>) {
        let node = &nodes[id];
        let aria = &node["aria"];
        let mut line = aria["role"].as_str().unwrap_or_default().to_owned();
        for part in ["label", "value"] {
            if let Some(text) = aria[part].as_str().filter(|text| !text.is_empty()) {
                line = format!("{line} {text}");
            }
        }
        // Text is what it holds: Windows calls one that has a label alone nothing.
        let called = aria["role"] == "Label" && aria["label"].is_string();
        assert!(!called, "{line} is read out as nothing");
        lines.push((line, node.clone()));
        for child in node["children"].as_array().into_iter().flatten() {
            walk(child.as_str().unwrap_or_default(), nodes, lines);
        }
    }
    let tree = last_told(cx);
    let nodes = tree["nodes"].as_object().expect("its nodes");
    let mut lines = Vec::new();
    walk(tree["root"].as_str().expect("its root"), nodes, &mut lines);
    lines
}
