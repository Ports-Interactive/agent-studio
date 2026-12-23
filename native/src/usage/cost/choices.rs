//! What the reader of the cost report chose, which the window remembers for as long as it runs, so
//! the report is as it was when it shows again (`costChoices` in src/lib/cost-report.ts).
use super::{
    facts::Facts,
    period::{Filter, Range, Split},
    rows::Measure,
};
use gpui_kit::SharedString;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub range: Range,
    /// The limit the amounts are of, as it shows; none for dollars.
    pub limit: Option<SharedString>,
    /// Amounts as rates: dollars an hour worked, or points for every $100.
    pub rate: bool,
    /// What the columns are in parts by.
    pub split: Split,
    /// The one account or model everything else is about.
    pub filter: Filter,
}

impl Choices {
    /// What the amounts are of, where the replies still have that limit.
    pub fn measure(&self, facts: &Facts) -> Measure {
        let place = self.limit.as_ref().and_then(|limit| {
            let mut limits = facts.limits.iter();
            limits.position(|known| known == limit)
        });
        place.map_or(Measure::Cost, Measure::Limit)
    }

    /// What the columns over time are in parts by: once an account or a model is chosen, the other
    /// one, and nothing once both are.
    pub fn parts(&self) -> Option<Split> {
        match (&self.filter.account, &self.filter.model) {
            (Some(_), Some(_)) => None,
            (Some(_), None) => Some(Split::Model),
            (None, Some(_)) => Some(Split::Account),
            (None, None) => Some(self.split),
        }
    }

    /// Chooses the account or model `key`, or lets go of it.
    pub fn toggle(&mut self, split: Split, key: &SharedString) {
        let chosen = match split {
            Split::Account => &mut self.filter.account,
            Split::Model => &mut self.filter.model,
        };
        *chosen = match chosen.as_ref() == Some(key) {
            true => None,
            false => Some(key.clone()),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_let_go_of_by_choosing_it_again() {
        let mut choices = Choices::default();
        assert_eq!(
            (choices.range, choices.parts()),
            (Range::Week, Some(Split::Account))
        );
        choices.toggle(Split::Account, &"claude:main".into());
        assert_eq!(choices.parts(), Some(Split::Model));
        choices.toggle(Split::Model, &"Opus 5.5".into());
        assert_eq!(choices.parts(), None);
        choices.toggle(Split::Account, &"claude:other".into());
        assert_eq!(choices.filter.account.as_deref(), Some("claude:other"));
        choices.toggle(Split::Account, &"claude:other".into());
        assert_eq!(choices.parts(), Some(Split::Account));
    }

    #[test]
    fn a_limit_that_is_gone_leaves_dollars() {
        let facts = Facts {
            limits: vec!["5-hour".into(), "Weekly".into()],
            ..Facts::default()
        };
        let of = |limit: &str| Choices {
            limit: Some(limit.to_owned().into()),
            ..Choices::default()
        };
        assert_eq!(of("Weekly").measure(&facts), Measure::Limit(1));
        assert_eq!(of("Fable weekly").measure(&facts), Measure::Cost);
        assert_eq!(Choices::default().measure(&facts), Measure::Cost);
    }
}
