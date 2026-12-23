//! Words for assistive technology. What is drawn as text alone is told to nobody: a control has its
//! name, and everything else worth reading is a block that says what it holds.
use gpui_kit::{Div, ElementId, Role, SharedString, Stateful, div, prelude::*};

/// A block read as `says`, whose drawing is up to whoever makes it.
pub fn spoken(id: impl Into<ElementId>, says: impl Into<SharedString>) -> Stateful<Div> {
    // The words of a label are its value: its name goes unread.
    div().id(id).role(Role::Label).aria_value(says)
}

/// A block that says how something stands. What `failed` is read out by itself as it comes; anything else
/// is where it asks for that (`aria_live`), as nothing in what scrolls does.
pub fn spoken_state(
    id: impl Into<ElementId>,
    says: impl Into<SharedString>,
    failed: bool,
) -> Stateful<Div> {
    let role = if failed { Role::Alert } else { Role::Status };
    div().id(id).role(role).aria_label(says)
}

/// A block that begins a part of a page, called `says`.
pub fn spoken_heading(says: impl Into<SharedString>) -> Stateful<Div> {
    let says = says.into();
    div()
        .id(SharedString::from(format!("heading {says}")))
        .role(Role::Heading)
        .aria_label(says)
}

/// One thing of a list, read as `says`.
pub fn spoken_item(id: impl Into<ElementId>, says: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).role(Role::ListItem).aria_label(says)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{reads, silent, stage};
    use gpui_kit::{Live, TestAppContext};

    /// What failed is announced as it comes, and what stands for how things are where it asks for it.
    #[gpui_kit::test]
    fn what_failed_is_read_out_by_itself(cx: &mut TestAppContext) {
        let (_, cx) = stage(cx, |_, _| {
            div()
                .child(spoken_state("reads", "Loading…", false).child("Loading…"))
                .child(spoken_state("failed", "Gone.", true).child("Gone."))
                .child(
                    spoken_state("follows", "2 of 3", false)
                        .aria_live(Live::Polite)
                        .child("2 of 3"),
                )
                .child(spoken("name", "A file").child("A file"))
                .child("Nobody hears this")
                .into_any_element()
        });
        let told = reads(cx);
        for line in ["Status Loading…", "Alert Gone.", "Label A file"] {
            assert!(told.iter().any(|told| told == line), "{line}: {told:#?}");
        }
        assert_eq!(silent(cx), ["Nobody hears this"]);
        let tree = cx.update(|window, _| window.debug_a11y_tree_json().unwrap());
        let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
        let nodes = tree["nodes"].as_object().unwrap().values();
        let live = nodes.filter_map(|node| {
            let role = node["aria"]["role"].as_str()?.to_owned();
            Some((role, node["aria"]["live"].as_str()?.to_owned()))
        });
        let mut live: Vec<_> = live.collect();
        live.sort();
        let wants = [("Alert", "Assertive"), ("Status", "Polite")];
        assert_eq!(live, wants.map(|(role, live)| (role.into(), live.into())));
    }
}
