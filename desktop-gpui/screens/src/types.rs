use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

/// One execution computer. WSL places managed by it use the same screen
/// store, but each group and screen keeps its own environment identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Computer {
    pub id: String,
    pub name: String,
    pub environment: String,
    pub places: Vec<String>,
    pub online: bool,
}

impl Computer {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        environment: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            environment: environment.into(),
            online: true,
            places: vec![],
        }
    }

    pub fn owns(&self, environment: &str) -> bool {
        self.environment == environment || self.places.iter().any(|p| p == environment)
    }

    pub(crate) fn validate(computers: &[Self]) -> Result<(), String> {
        let mut ids = HashSet::new();
        let mut places = HashSet::new();
        for computer in computers {
            if computer.id.is_empty() || !ids.insert(&computer.id) {
                return Err("Unknown screen computer.".into());
            }
            for place in std::iter::once(&computer.environment).chain(&computer.places) {
                if !valid_id(place) || !places.insert(place) {
                    return Err("Unknown screen environment.".into());
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    pub id: String,
    pub revision: u64,
    pub title: String,
    pub description: String,
    pub environment_id: String,
    pub project: String,
    pub folder: String,
    pub conversation_id: String,
    pub created_at: String,
    pub updated_at: String,
    pub commands: u64,
    #[serde(default)]
    pub tools: u64,
    #[serde(default)]
    pub running: u64,
    pub group: Option<String>,
}

impl Screen {
    pub fn folder_name(&self) -> &str {
        if self.project.is_empty() {
            return "Standalone";
        }
        let path = self.project.trim_end_matches(['\\', '/']);
        if path.is_empty() {
            &self.project
        } else {
            path.rsplit(['\\', '/']).next().unwrap_or(path)
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub environment_id: String,
    pub name: String,
    pub parent: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Screen(String),
    Group(String),
}

impl Item {
    pub fn id(&self) -> &str {
        match self {
            Self::Screen(id) | Self::Group(id) => id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Parent, screen, or environment determines the place. If none is given,
    /// use this computer's main environment. With a screen, file it in the new
    /// group after receiving the host-generated group id.
    Create {
        name: String,
        parent: Option<String>,
        screen: Option<String>,
        environment: Option<String>,
    },
    Rename {
        group: String,
        name: String,
    },
    Move {
        item: Item,
        parent: Option<String>,
    },
    /// Lift the contents up one level. The host merges same-named groups.
    Ungroup {
        group: String,
    },
    Delete {
        screen: String,
    },
}

impl Edit {
    pub fn new_group(name: impl Into<String>, parent: Option<String>) -> Self {
        Self::Create {
            name: name.into(),
            parent,
            screen: None,
            environment: None,
        }
    }
    pub fn group_with(name: impl Into<String>, screen: impl Into<String>) -> Self {
        Self::Create {
            name: name.into(),
            parent: None,
            screen: Some(screen.into()),
            environment: None,
        }
    }

    pub(crate) fn request(&self, environment: &str) -> Value {
        let mut wire = match self {
            Self::Create { name, parent, .. } => {
                json!({"op":"createGroup","name":name,"environmentId":environment,"parent":parent})
            }
            Self::Rename { group, name } => json!({"op":"renameGroup","group":group,"name":name}),
            Self::Move {
                item: Item::Group(group),
                parent,
            } => json!({"op":"moveGroup","group":group,"parent":parent}),
            Self::Move {
                item: Item::Screen(id),
                parent,
            } => json!({"op":"moveScreen","id":id,"group":parent}),
            Self::Ungroup { group } => json!({"op":"deleteGroup","group":group}),
            Self::Delete { screen } => json!({"op":"delete","id":screen}),
        };
        // The 1.x relay validates optional properties strictly, including omission.
        wire.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        wire
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Computer,
    Group,
    Screen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub kind: Kind,
    pub computer: String,
    pub environment: String,
    pub id: String,
    pub title: String,
    pub depth: usize,
    pub parent: Option<String>,
    pub folded: bool,
    pub running: u64,
    pub online: bool,
    pub groupable: bool,
}

impl Row {
    pub fn item(&self) -> Option<Item> {
        match self.kind {
            Kind::Computer => None,
            Kind::Group => Some(Item::Group(self.id.clone())),
            Kind::Screen => Some(Item::Screen(self.id.clone())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub group: Option<String>,
    pub name: String,
    pub depth: usize,
    pub current: bool,
}

#[derive(Deserialize)]
pub(crate) struct Listed {
    pub screens: Vec<Screen>,
    pub groups: Option<Vec<Group>>,
}

#[derive(Deserialize)]
pub(crate) struct Regrouped {
    pub groups: Vec<Group>,
    pub members: BTreeMap<String, String>,
    pub group: Option<Group>,
}

#[derive(Clone, Debug)]
pub struct Shelf {
    pub computer: Computer,
    pub screens: Vec<Screen>,
    pub groups: Vec<Group>,
    /// A host without the groups field predates organization support.
    pub groupable: bool,
    pub listed: bool,
    pub loading: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub(crate) refresh_pending: bool,
}

impl Shelf {
    pub(crate) fn new(computer: Computer) -> Self {
        Self {
            computer,
            screens: vec![],
            groups: vec![],
            groupable: false,
            listed: false,
            loading: false,
            saving: false,
            error: None,
            refresh_pending: false,
        }
    }

    pub fn screen(&self, id: &str) -> Option<&Screen> {
        self.screens.iter().find(|s| s.id == id)
    }
    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|s| s.id == id)
    }
    pub fn available(&self) -> bool {
        self.computer.online && self.groupable && !self.saving
    }
    pub(crate) fn set_running(&mut self, id: &str, running: u64) {
        if let Some(screen) = self.screens.iter_mut().find(|s| s.id == id) {
            screen.running = running;
        }
    }
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

pub(crate) const OFFLINE: &str = "This computer is offline.";
pub(crate) const MISSING: &str = "This screen is no longer on this computer.";
pub(crate) const GONE: &str = "This group is no longer on this computer.";
pub(crate) const WRONG: &str = "That group holds another computer's screens.";
pub(crate) const INVALID: &str = "Invalid screen response.";
