//! The parts of the window one can customize, as the list of Settings has them, and what each lets one choose, in tabs.
use super::{
    choices::{BEHAVES, COLORS, Choice, LETTERS, PARTS, SHAPE},
    templates,
};
use crate::{
    frame,
    kit::{El, el, icon},
    look::{self, ways},
};
use gpui_kit::{App, SharedString};

/// A part by its name and its icon.
pub struct Named {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
}

const fn named(id: &'static str, name: &'static str, icon: &'static str) -> Named {
    Named { id, name, icon }
}

/// Everything there is to customize, in the order it is listed: the window with all in it, its parts, and what it
/// does.
pub const NAMED: [Named; 11] = [
    named("window", "Whole window", "app-window"),
    named("sidebar", "Sidebar", "menu"),
    named("row", "Chats in the list", "message-square"),
    named("footer", "Foot of the sidebar", "panel-bottom"),
    named("tabs", "Tabs above", "folder"),
    named("header", "Head of the chat", "type"),
    named("messages", "Messages", "scroll-text"),
    named("composer", "Message box", "text-cursor-input"),
    named("panel", "Side panel", "panel-right"),
    named("now", "Now", "inbox"),
    named("do", "Behavior", "keyboard"),
];

/// The one `id` names, a smaller one by the one it belongs to.
pub fn part(id: &str) -> &'static Named {
    let own = match id {
        "live" => "messages",
        "limits" => "composer",
        "lists" => "sidebar",
        own => own,
    };
    NAMED
        .iter()
        .find(|part| part.id == own)
        .unwrap_or(&NAMED[1])
}

/// Those whose name holds `sought`.
pub fn named_as(sought: &str) -> Vec<&'static Named> {
    let sought = sought.trim().to_lowercase();
    let named = |part: &&Named| part.name.to_lowercase().contains(&sought);
    NAMED.iter().filter(named).collect()
}

/// These parts as the list of Settings has them, each with a mark where something of it was changed.
pub fn entries(parts: Vec<&'static Named>, cx: &App) -> Vec<El> {
    let (own, now) = (look::chosen(cx), frame::customized(cx));
    let entry = |part: &'static Named| {
        let (id, on) = (part.id, now == Some(part.id));
        let changed = templates::is_changed(&own, id);
        let says = match changed {
            true => format!("{}, changed", part.name),
            false => part.name.to_owned(),
        };
        let entry = el("button")
            .key(SharedString::from(format!("customize/part/{id}")))
            .says(says)
            .class_if(on, "on")
            .class_if(matches!(id, "do" | "sidebar"), "d-apart")
            .child(icon(part.icon, 15.))
            .child(el("span").child(part.name))
            .children(changed.then(|| el("i.d-touched").title("Changed")))
            .press(move |_, _, cx| frame::customize(id, cx));
        match on {
            true => entry.attr("aria-current", "true"),
            false => entry,
        }
    };
    parts.into_iter().map(entry).collect()
}

/// What one tab of a part lets one choose.
pub enum Holds {
    Options(&'static [Choice]),
    /// Things the window does, by their names. `apart`: each is called as it is by itself beside a part.
    Acts {
        acts: &'static [&'static str],
        apart: bool,
    },
    /// The ways of the rows for one of the states their chats can be in.
    Ways(Of),
    /// The color of every state.
    States,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Of {
    Work,
    Mark,
    Read,
    Light,
}

pub struct Group {
    pub id: &'static str,
    pub name: &'static str,
    pub holds: Holds,
}

/// What the part `id` lets one choose.
pub fn groups(id: &str) -> Vec<Group> {
    let group = |id, name, holds| Group { id, name, holds };
    let own = PARTS.iter().find(|part| part.id == id);
    match id {
        "window" => vec![
            group("colors", "Colors", Holds::Options(&COLORS)),
            group("letters", "Letters", Holds::Options(&LETTERS)),
            group("shape", "Shape", Holds::Options(&SHAPE)),
        ],
        "do" => {
            let behaves = BEHAVES.iter();
            let acts = |acts| Holds::Acts { acts, apart: false };
            behaves
                .map(|(name, all)| group(*name, *name, acts(all)))
                .collect()
        }
        "row" => {
            let mut all = vec![
                group("work", "At work", Holds::Ways(Of::Work)),
                group("mark", "Finished", Holds::Ways(Of::Mark)),
                group("read", "Read", Holds::Ways(Of::Read)),
                group("light", "Light", Holds::Ways(Of::Light)),
                group("colors", "Colors", Holds::States),
            ];
            let row = own.map(|own| group("row", "Row", Holds::Options(own.options)));
            let does = own.map(|own| {
                let holds = Holds::Acts {
                    acts: own.does,
                    apart: true,
                };
                group("does", "Press", holds)
            });
            all.extend(row.into_iter().chain(does));
            all
        }
        _ => own
            .into_iter()
            .flat_map(|own| {
                let look = group("look", "Look", Holds::Options(own.options));
                let does = (!own.does.is_empty()).then(|| {
                    let holds = Holds::Acts {
                        acts: own.does,
                        apart: true,
                    };
                    group("does", "What it does", holds)
                });
                std::iter::once(look).chain(does)
            })
            .collect(),
    }
}

impl Of {
    /// Where the look keeps the ways of it.
    pub fn path(self) -> &'static str {
        match self {
            Self::Work => "row.way.work",
            Self::Mark => "row.way.mark",
            Self::Read => "row.way.read",
            Self::Light => "row.way.light",
        }
    }

    /// Every way there is for it, as the look calls it and by its name.
    pub fn all(self) -> Vec<(&'static str, &'static str)> {
        match self {
            Self::Work => ways::AtWork::ALL
                .iter()
                .map(|own| (own.word(), own.name()))
                .collect(),
            Self::Mark => ways::Mark::ALL
                .iter()
                .map(|own| (own.word(), own.name()))
                .collect(),
            Self::Read => ways::Read::ALL
                .iter()
                .map(|own| (own.word(), own.name()))
                .collect(),
            Self::Light => ways::Light::ALL
                .iter()
                .map(|own| (own.word(), own.name()))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::has_icon;

    #[test]
    fn every_part_has_its_name_its_icon_and_something_to_choose() {
        for own in &NAMED {
            assert!(has_icon(own.icon), "{}", own.icon);
            assert!(!groups(own.id).is_empty(), "{}", own.id);
        }
        for own in &PARTS {
            assert_eq!(part(own.id).id, own.id, "each part of the window is listed");
        }
        assert_eq!(
            (part("live").id, part("limits").id),
            ("messages", "composer")
        );
    }
}
