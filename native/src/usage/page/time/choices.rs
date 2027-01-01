//! What the reader of the page Time chose, which the window remembers for as long as it runs, so that the page is as
//! it was when it shows again. The period is the one of Costs.
use super::facts::Model;
use crate::{format::Millis, usage::estimate::records::Cause};
use gpui_kit::SharedString;

/// What the picture is of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Figure {
    #[default]
    Average,
    /// The one in the middle: half of them took less. A few very long ones hardly move it.
    Typical,
    All,
    User,
    Computer,
}

impl Figure {
    pub const ALL: [Self; 5] = [
        Self::Average,
        Self::Typical,
        Self::All,
        Self::User,
        Self::Computer,
    ];

    pub fn name(self, per: Per) -> &'static str {
        match (self, per) {
            (Self::Average, Per::Chat) => "Average chat",
            (Self::Average, Per::Reply) => "Average reply",
            (Self::Typical, Per::Chat) => "Typical chat",
            (Self::Typical, Per::Reply) => "Typical reply",
            (Self::All, _) => "All replies",
            (Self::User, _) => "Waiting for you",
            (Self::Computer, _) => "Waiting for the computer",
        }
    }

    /// It is what one of them took, and not all of them together.
    pub fn is_of_one(self) -> bool {
        matches!(self, Self::Average | Self::Typical)
    }

    /// What the time went to adds up to it.
    pub fn has_causes(self) -> bool {
        matches!(self, Self::Average | Self::All)
    }
}

/// What an average is of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Per {
    #[default]
    Chat,
    Reply,
}

/// What stands in the picture in a color of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Model,
    Reading,
    Work,
    Hold,
    Rest,
    Unknown,
    /// What is told apart by nothing.
    One,
}

impl Group {
    /// Those that tell the time apart, from the lowest on.
    pub const CAUSES: [Self; 6] = [
        Self::Model,
        Self::Reading,
        Self::Work,
        Self::Hold,
        Self::Rest,
        Self::Unknown,
    ];

    pub fn of(cause: Cause) -> Self {
        match cause {
            Cause::Model => Self::Model,
            Cause::Reading => Self::Reading,
            Cause::Work => Self::Work,
            Cause::User | Cause::Computer | Cause::Background => Self::Hold,
            Cause::Rest => Self::Rest,
            Cause::Unknown => Self::Unknown,
        }
    }

    /// What its hint says: what a press on it does, which has it `alone` or not, and what is to be known of it.
    pub fn hint(self, alone: bool) -> String {
        let presses = match alone {
            true => "Show all of it".to_owned(),
            false => format!("Only {}", self.name()),
        };
        match self {
            Self::Reading => format!("{presses}\nOlder replies count theirs as Commands"),
            Self::Unknown => {
                format!("{presses}\nReplies from before this was recorded, or cut off")
            }
            _ => presses,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Model => "Model",
            Self::Reading => "Reading",
            Self::Work => "Commands",
            Self::Hold => "Waiting",
            Self::Rest => "The rest",
            Self::Unknown => "Not recorded",
            Self::One => "",
        }
    }
}

pub fn cause_name(cause: Cause) -> &'static str {
    match cause {
        Cause::User => "Waiting for you",
        Cause::Computer => "Waiting for the computer",
        Cause::Background => "Background work",
        cause => Group::of(cause).name(),
    }
}

/// What the differences are told apart by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum List {
    #[default]
    Causes,
    Models,
    Projects,
}

impl List {
    /// Those a figure has.
    pub fn of(figure: Figure) -> &'static [Self] {
        match figure.has_causes() {
            true => &[Self::Causes, Self::Models, Self::Projects],
            false => &[Self::Models, Self::Projects],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Causes => "Causes",
            Self::Models => "Models",
            Self::Projects => "Projects",
        }
    }
}

/// A project that was chosen: what it is known by, and its name, which it has also once none of its chats is there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Named {
    pub key: SharedString,
    pub name: SharedString,
}

/// The one model and the one project that everything is about; none for all of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Only {
    pub model: Option<Model>,
    pub project: Option<Named>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub figure: Figure,
    pub per: Per,
    pub only: Only,
    /// Columns rather than lines.
    pub columns: bool,
    /// The one color that shows alone.
    pub group: Option<Group>,
    /// The piece of the time that is lit, by when it begins.
    pub lit: Option<Millis>,
    pub list: List,
    /// Every row of a list shows, however many.
    pub all: bool,
    /// How many more of the longest chats show than at first.
    pub more: usize,
}

impl Choices {
    /// The list that shows of those the figure has.
    pub fn listed(&self) -> List {
        let own = List::of(self.figure);
        match own.contains(&self.list) {
            true => self.list,
            false => own[0],
        }
    }

    /// The color that shows alone, where the figure has several.
    pub fn alone(&self) -> Option<Group> {
        self.group.filter(|_| self.figure.has_causes())
    }

    pub fn choose_group(&mut self, group: Group) {
        self.group = (self.group != Some(group)).then_some(group);
    }

    pub fn light(&mut self, piece: Millis) {
        self.lit = (self.lit != Some(piece)).then_some(piece);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_figure_lacks_does_not_show_and_comes_back_with_one_that_has_it() {
        let mut own = Choices::default();
        own.choose_group(Group::Work);
        assert_eq!(
            (own.listed(), own.alone()),
            (List::Causes, Some(Group::Work))
        );
        own.figure = Figure::Typical;
        assert_eq!((own.listed(), own.alone()), (List::Models, None));
        own.list = List::Projects;
        assert_eq!(own.listed(), List::Projects);
        (own.figure, own.list) = (Figure::All, List::Causes);
        assert_eq!(
            (own.listed(), own.alone()),
            (List::Causes, Some(Group::Work))
        );
        own.choose_group(Group::Work);
        assert_eq!(own.group, None);
        own.light(5);
        own.light(7);
        assert_eq!(own.lit, Some(7));
        own.light(7);
        assert_eq!(own.lit, None);
    }

    #[test]
    fn every_cause_has_a_color_and_a_name() {
        for cause in Cause::ALL {
            assert!(Group::CAUSES.contains(&Group::of(cause)));
            assert!(!cause_name(cause).is_empty());
        }
    }
}
