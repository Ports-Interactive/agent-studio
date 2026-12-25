//! What assistive technology is told of the words of the window: a page's text is there to be read
//! wherever it stands, and once, not beside a name that holds it already.
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, SharedString, Window,
    accesskit::{Node, Role},
};
use std::cell::RefCell;

thread_local! {
    /// What the elements around are called, where that is all there is to them or tells of what is in
    /// them.
    static CALLED: RefCell<Vec<Called>> = const { RefCell::new(Vec::new()) };
}

struct Called {
    name: SharedString,
    /// It is one thing, whose parts are nothing by themselves.
    whole: bool,
}

/// Whether one of `role` is one thing with all that is in it, as a button is.
fn is_whole(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::Image
            | Role::ListBoxOption
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::Meter
            | Role::ProgressIndicator
            | Role::RadioButton
            | Role::Slider
            | Role::Splitter
            | Role::Switch
            | Role::Tab
    )
}

/// Whether one of `role` is called what is in it, where nothing else is said.
pub(crate) fn is_called_by_its_words(role: Role) -> bool {
    matches!(
        role,
        Role::Cell
            | Role::ColumnHeader
            | Role::Heading
            | Role::Link
            | Role::ListBoxOption
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::Tab
            | Role::Tooltip
            | Role::TreeItem
    )
}

/// Whether the name of one of `role` tells of what is in it, and not only what that belongs to.
fn tells_of_its_parts(role: Role) -> bool {
    !matches!(
        role,
        Role::Article
            | Role::Dialog
            | Role::Form
            | Role::GenericContainer
            | Role::Group
            | Role::List
            | Role::ListBox
            | Role::Log
            | Role::Main
            | Role::Menu
            | Role::Navigation
            | Role::RadioGroup
            | Role::Region
            | Role::Row
            | Role::Search
            | Role::TabList
            | Role::TabPanel
            | Role::Table
            | Role::Tree
    )
}

/// Lays out what is in an element of `role` that is called `name`.
pub(crate) fn within_called<R>(
    called: Option<(Role, SharedString)>,
    within: impl FnOnce() -> R,
) -> R {
    let called = called.filter(|(role, _)| tells_of_its_parts(*role));
    let Some((role, name)) = called else {
        return within();
    };
    let whole = is_whole(role);
    CALLED.with_borrow_mut(|around| around.push(Called { name, whole }));
    let result = within();
    CALLED.with_borrow_mut(|around| around.pop());
    result
}

/// Whether what is laid out now stands in something that is one thing with all that is in it.
pub(crate) fn is_part_of_one() -> bool {
    CALLED.with_borrow(|around| around.iter().any(|called| called.whole))
}

/// Whether `name` holds `words`, whole ones.
fn holds(name: &str, words: &str) -> bool {
    let joins = |beside: Option<char>, own: Option<char>| {
        beside.is_some_and(char::is_alphanumeric) && own.is_some_and(char::is_alphanumeric)
    };
    name.match_indices(words).any(|(at, _)| {
        let before = name[..at].chars().next_back();
        let after = name[at + words.len()..].chars().next();
        !joins(before, words.chars().next()) && !joins(after, words.chars().next_back())
    })
}

/// `element`, which shows `words`, with assistive technology told of them unless what is around it
/// says them.
pub(crate) fn told(id: u64, words: &str, element: AnyElement) -> AnyElement {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let says_nothing = !words.contains(char::is_alphanumeric);
    let is_said = CALLED.with_borrow(|around| {
        let mut around = around.iter();
        around.any(|called| called.whole || holds(&called.name, &words))
    });
    if says_nothing || is_said {
        return element;
    }
    let words = words.into();
    Words { id, words, element }.into_any_element()
}

/// An element where it is, and what it says.
struct Words {
    id: u64,
    words: SharedString,
    element: AnyElement,
}

impl Element for Words {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Integer(self.id))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn a11y_role(&self) -> Option<Role> {
        Some(Role::Label)
    }

    fn write_a11y_info(&self, node: &mut Node) {
        node.set_label(self.words.to_string());
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.element.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.element.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        El, el,
        motion::tests::{passes, window},
    };
    use gpui_kit::TestAppContext;

    /// What assistive technology is told, sorted.
    fn told_of(shows: impl Fn() -> El + 'static, cx: &mut TestAppContext) -> Vec<String> {
        let cx = window(shows, cx);
        cx.simulate_accessibility_activation();
        passes(cx, 0);
        let tree = cx.update(|window, _| window.debug_a11y_tree_json());
        let tree: serde_json::Value = serde_json::from_str(&tree.expect("a tree")).unwrap();
        let nodes = tree["nodes"].as_object().expect("its nodes").values();
        let told = nodes.filter_map(|node| {
            let of = |part: &str| node["aria"][part].as_str();
            Some(format!("{} {}", of("role")?, of("label")?))
        });
        let mut told = told.collect::<Vec<_>>();
        told.sort();
        told
    }

    #[gpui_kit::test]
    fn the_words_of_a_page_are_told(cx: &mut TestAppContext) {
        let shows = || {
            let line = el("p").child("Left ").child(el("b").child("4 h")).child(" of 5 h");
            el("div").child(line).child(el("span").child("·")).child(el("p").child("No tray here."))
        };
        assert_eq!(told_of(shows, cx), ["Label Left 4 h of 5 h", "Label No tray here."]);
    }

    #[gpui_kit::test]
    fn what_a_name_says_is_told_once(cx: &mut TestAppContext) {
        let shows = || {
            let press = el("button").press(|_, _, _| {}).child("Stop").child(el("small").child("Ctrl+K"));
            let heading = el("h2").role("heading").child("Costs");
            let group = el("section").role("group").says("Costs").child(el("p").child("Costs"));
            el("div").child(press).child(heading).child(group)
        };
        let told = told_of(shows, cx);
        assert_eq!(told, ["Button Stop Ctrl+K", "Group Costs", "Heading Costs", "Label Costs"]);
    }

    #[test]
    fn a_name_holds_whole_words_alone() {
        assert!(holds("Weekly, 41% used", "41%"));
        assert!(holds("Weekly, 41% used", "Weekly"));
        assert!(!holds("Chats 13", "3"));
        assert!(!holds("Notes", "Note"));
    }
}
