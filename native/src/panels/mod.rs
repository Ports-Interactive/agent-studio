//! What opens beside the chat (docs/REVAMP.md, the side panel): a page an agent made, an artifact on
//! claude.ai, a visual, a file, a sub-agent's work. All of it stands in the side panel, one thing at a
//! time (`panel/`), as large as the window (`viewers/`), or in a tab of its own.
//!
//! What draws each is held for the app's life (side_panels.rs, artifact.rs, page.rs, file.rs,
//! subagent.rs): a chat shown again has it as its reader left it. What its replies open by themselves is
//! in reports.rs, by the rules of opens.rs, and the cards that open it in a reply are in cards.rs.
pub mod artifact;
mod cards;
pub mod file;
mod found;
mod opens;
pub mod page;
mod reports;
mod side_panels;
pub mod subagent;
#[cfg(test)]
mod tests;

pub use cards::{Made, artifact_card, card, cards, writing_card};
pub use side_panels::{SidePanels, Viewer, whole};

use crate::{
    frame::{self, At, show_in_panel},
    look::arranged::Tab,
    model::{HasModel, Place},
    viewers,
};
use gpui_kit::{App, SharedString};

/// Something that opens beside a chat.
#[derive(Clone, Debug, PartialEq)]
pub enum Beside {
    /// A sub-agent's work, of the call of a message that runs or ran it.
    Subagent {
        message: SharedString,
        agent: SharedString,
    },
    /// A page a reply showed, by its id, or one of its answer's own code blocks.
    Artifact {
        message: SharedString,
        id: SharedString,
    },
    /// A visual of a reply, by its id.
    Visual {
        message: SharedString,
        id: SharedString,
    },
    /// An artifact on claude.ai, by its id there.
    Page {
        message: SharedString,
        id: SharedString,
    },
    /// A file a reply showed: the group it came in, and its place there.
    File {
        message: SharedString,
        group: SharedString,
        place: usize,
    },
}

impl Beside {
    /// The message that holds it.
    pub fn message(&self) -> &SharedString {
        match self {
            Self::Subagent { message, .. }
            | Self::Artifact { message, .. }
            | Self::Visual { message, .. }
            | Self::Page { message, .. }
            | Self::File { message, .. } => message,
        }
    }

    /// The tab it stands in, and what the panel knows it by.
    pub fn at(&self) -> (Tab, At) {
        match self {
            Self::Subagent { message, agent } => {
                (Tab::Work, At::of("agent", format!("{message}/{agent}")))
            }
            Self::Visual { message, id } => {
                (Tab::Results, At::of("visual", format!("{message}/{id}")))
            }
            Self::Artifact { message, id } => (
                Tab::Results,
                At::of("result", format!("made/{message}/{id}")),
            ),
            Self::Page { message, id } => (
                Tab::Results,
                At::of("result", format!("page/{message}/{id}")),
            ),
            Self::File {
                message,
                group,
                place,
            } => (
                Tab::Results,
                At::of("result", format!("file/{message}/{place}/{group}")),
            ),
        }
    }

    /// What stands in the panel, unless that is nothing of a message's.
    pub fn of(at: &At) -> Option<Self> {
        let own = |text: &str| SharedString::from(text.to_owned());
        let parted = |text: &str| {
            let (one, other) = text.split_once('/')?;
            Some((own(one), own(other)))
        };
        Some(match at.kind {
            "agent" => {
                let (message, agent) = parted(&at.id)?;
                Self::Subagent { message, agent }
            }
            "visual" => {
                let (message, id) = parted(&at.id)?;
                Self::Visual { message, id }
            }
            "result" => {
                let (kind, rest) = at.id.split_once('/')?;
                let (message, id) = parted(rest)?;
                match kind {
                    "made" => Self::Artifact { message, id },
                    "page" => Self::Page { message, id },
                    "file" => {
                        let (place, group) = parted(&id)?;
                        Self::File {
                            message,
                            group,
                            place: place.parse().ok()?,
                        }
                    }
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    /// The name its reply reports it by, for a page.
    fn page(&self) -> Option<SharedString> {
        match self {
            Self::Page { id, .. } => Some(id.clone()),
            Self::Artifact { message, id } => {
                let whole = format!("{message}:");
                Some(match id.starts_with(&whole) {
                    true => id.clone(),
                    false => format!("{message}:artifact:{id}").into(),
                })
            }
            _ => None,
        }
    }
}

/// Has the side panel of `chat` show `tab`, or `at` in it.
pub fn show(chat: &SharedString, tab: Tab, at: Option<At>, cx: &mut App) {
    let sides = SidePanels::of(cx);
    sides.update(cx, |sides, cx| sides.leaves(chat, at.as_ref(), cx));
    let shows = *cx.model().nav.read(cx).behind() == Place::Chat(chat.clone());
    match shows {
        true => show_in_panel(tab, at, cx),
        false => {
            let frame = cx.model().frame.clone();
            frame.update(cx, |frame, cx| {
                let panel = frame::Panel {
                    open: true,
                    shut: false,
                    tab,
                    at,
                };
                frame.change_panel(chat, |own| *own = panel, cx);
            });
        }
    }
    sides.update(cx, |sides, cx| {
        sides.keep_one_page(cx);
        cx.notify();
    });
}

/// Opens `what` beside the chat `chat`.
pub fn open(chat: &SharedString, what: Beside, cx: &mut App) {
    if let Beside::Page { message, id } = &what {
        let sides = SidePanels::of(cx);
        let shows = sides.update(cx, |sides, cx| sides.account(chat, message, cx).is_some());
        if !shows {
            if let Some(page) = side_panels::published(chat, id, cx) {
                cx.open_url(&page.url);
            }
            return;
        }
    }
    let (tab, at) = what.at();
    show(chat, tab, Some(at), cx);
}

/// Opens `what` as large as the window. A sub-agent has no such place, and opens beside the chat.
pub fn open_large(chat: &SharedString, what: Beside, cx: &mut App) {
    match &what {
        Beside::Subagent { .. } => open(chat, what, cx),
        Beside::File {
            message,
            group,
            place,
        } => viewers::open_file(chat, message, group, *place, cx),
        _ => {
            let (_, at) = what.at();
            viewers::open_page(chat, &at, cx);
        }
    }
}

/// Puts away what stands in the side panel of the chat `chat`, which shows its tab again.
pub fn close(chat: &SharedString, cx: &mut App) {
    let sides = SidePanels::of(cx);
    sides.update(cx, |sides, cx| sides.leaves(chat, None, cx));
    let frame = cx.model().frame.clone();
    frame.update(cx, |frame, cx| {
        frame.change_panel(chat, |panel| panel.at = None, cx)
    });
}

/// Whether `what` is what the side panel of the chat `chat` shows.
pub fn is_open(chat: &str, what: &Beside, cx: &App) -> bool {
    let panel = cx.model().frame.read(cx).panel(chat, cx);
    let shows = panel.open || cx.model().frame.read(cx).sheet;
    let own = what.at().1;
    shows
        && panel
            .at
            .is_some_and(|at| (at.kind, &at.id) == (own.kind, &own.id))
}

/// The chat `chat` was rewound, or its rewind taken back: its pages go as it changes.
pub fn rewound(chat: &SharedString, cx: &mut App) {
    let sides = SidePanels::of(cx);
    sides.update(cx, |sides, cx| sides.rewound(chat, cx));
}

/// Begins again with nothing open, over the app a picture stages.
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub fn begin(cx: &mut App) {
    SidePanels::begin(cx);
}
