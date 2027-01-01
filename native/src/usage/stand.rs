//! How a limit stands, as every place draws it (picked by the owner on 2026-12-31 from four ways): one bar, gray up
//! to where what is used and what is expected by now agree, with what lies between the two in the color of the pace,
//! solid where too much is used and clear where there is room; its share; and how far off that is, in words. In Now
//! it is a small column, and in the message box it can be a ring.
use super::pace::{self, Guide, Pace, State, whole};
use crate::kit::{El, Tone, el};
use gpui_kit::SharedString;

#[derive(Clone, Debug, PartialEq)]
pub struct Stand {
    /// In percent, none while that is not known yet.
    pub used: Option<f64>,
    /// All else it says goes by this, also that it is used up: an old reading of 100% is only what it was.
    pace: Pace,
    /// Its reading is only what it was.
    pub old: bool,
}

/// A share as it is written, `63%`, or a dash for one that is not known.
pub fn percent(share: Option<f64>) -> String {
    share.map_or("–".into(), |share| format!("{}%", whole(share)))
}

/// What a sign is made of, in percent: how far it is gray, and from there on up to where it has the color of the pace,
/// solid where more is used than expected.
struct Parts {
    both: f64,
    gap: Option<(f64, bool)>,
}

/// The same bar for what nothing is expected of, as a chat's context beside the limits: gray as far as it is `used`,
/// or all of that in the color it warns in.
pub fn filled(used: f64, tone: Tone) -> El {
    let used = used.clamp(0., 100.);
    el("span.pace.alone")
        .attr("data-tone", tone.word())
        .child(el("s").style(format!("width:{used}%")))
}

impl Stand {
    pub fn new(used: Option<f64>, pace: Pace, old: bool) -> Self {
        Self { used, pace, old }
    }

    /// Of a made-up account: `used` of a week whose days with today's come to `expected`.
    pub fn sample(used: f64, expected: f64) -> Self {
        let guide = Guide {
            daily: true,
            from: (expected - 100. / 7.).max(0.),
            to: expected,
            until: None,
        };
        Self::new(Some(used), pace::against(used, guide), false)
    }

    /// Nothing is left of it.
    pub fn is_full(&self) -> bool {
        self.pace.state == State::UsedUp
    }

    pub fn tone(&self) -> Tone {
        self.pace.tone().shown()
    }

    /// What is expected to be used by now, none where nothing tells.
    pub fn expected(&self) -> Option<f64> {
        self.pace.expected()
    }

    /// Its share as it is written: `63%`.
    pub fn percent(&self) -> String {
        percent(self.used)
    }

    /// Its bar.
    pub fn bar(&self) -> El {
        let Parts { both, gap } = self.parts();
        let gap = gap.map(|(to, over)| match over {
            // The bar itself shows between the two.
            true => el("u.over").style(format!(
                "left:calc({both}% + 1.334px);width:calc({}% - 1.334px)",
                to - both
            )),
            false => el("u.room").style(format!("left:{both}%;width:{}%", to - both)),
        });
        el("span.pace")
            .attr("data-tone", self.tone().word())
            .child(el("s").style(format!("width:{both}%")))
            .children(gap)
    }

    /// Its bar with what is expected written beneath it, where that is.
    pub fn marked(&self) -> El {
        let label = self.expected().map(|expected| {
            let at = expected.clamp(0., 100.);
            // As far along its own width as its place is along the bar's: so it is never outside, whatever the
            // bar's width and the size of the text.
            let label = el("small").style(format!("left:{at}%;translate:{}% 0", -at));
            label.child(format!("{}% expected", at.round()))
        });
        el("div.pace-at").child(self.bar()).children(label)
    }

    /// In the small instrument on top of the side panel, by a short name.
    pub fn tile(&self, name: impl Into<SharedString>) -> El {
        let share = self.used.map_or("…".into(), |_| self.percent());
        el("span.tile-bar.paced")
            .attr("data-tone", self.tone().word())
            .child(el("small").child(name.into()))
            .child(el("b").child(share))
            .children(self.words())
            .child(self.bar())
    }

    /// How far off it is, in the color of the pace: `6% over`. An old reading says in its place that it is one.
    pub fn words(&self) -> Option<El> {
        self.says(Pace::words)
    }

    /// The same where it stands by itself: `6% over pace`.
    pub fn sentence(&self) -> Option<El> {
        self.says(Pace::sentence)
    }

    fn says(&self, words: fn(&Pace, f64) -> Option<String>) -> Option<El> {
        let used = self.used?;
        let says = match self.old {
            true => "last reported".into(),
            false => words(&self.pace, used)?,
        };
        let own = el("em.by-pace").attr("data-tone", self.tone().word());
        Some(own.child(says))
    }

    fn parts(&self) -> Parts {
        let used = self.used.unwrap_or(0.).clamp(0., 100.);
        // One that is used up is of one color to its end.
        let expected = self.expected().filter(|_| !self.is_full());
        match expected.map(|expected| expected.clamp(0., 100.)) {
            None => Parts {
                both: used,
                gap: None,
            },
            Some(expected) => Parts {
                both: used.min(expected),
                gap: Some((used.max(expected), used > expected)),
            },
        }
    }

    /// As one small column among those of the other accounts.
    pub fn column(&self) -> El {
        let Parts { both, gap } = self.parts();
        let gap = gap.map(|(to, over)| {
            let part = el(if over { "u.over" } else { "u.room" });
            part.style(format!("bottom:{both}%;height:{}%", to - both))
        });
        el("i")
            .attr("data-tone", self.tone().word())
            .child(el("s").style(format!("height:{both}%")))
            .children(gap)
    }

    /// As a ring around the clock, which `whole` is.
    pub fn ring(&self, whole: El) -> El {
        let Parts { both, gap } = self.parts();
        let (to, over) = gap.unwrap_or((both, false));
        whole
            .class_if(over, "over")
            .attr("data-tone", self.tone().word())
            .own("--both", format!("{both}%"))
            .own("--to", format!("{to}%"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_says_how_far_off_it_is_and_has_the_color_of_that() {
        let of = |used, expected| {
            let own = Stand::sample(used, expected);
            (own.percent(), own.pace.words(used).unwrap(), own.tone())
        };
        let says = |share: &str, off: &str, tone| (share.to_owned(), off.to_owned(), tone);
        assert_eq!(of(63., 57.1), says("63%", "6% over", Tone::Warn));
        assert_eq!(of(50., 57.1), says("50%", "on pace", Tone::Even));
        assert_eq!(of(34., 57.1), says("34%", "23% under", Tone::Good));
        assert_eq!(of(100., 57.1), says("100%", "used up", Tone::Bad));
        // It reads as all of it only once that is so.
        assert_eq!(of(99.8, 57.1).0, "99%");
    }

    #[test]
    fn without_a_current_reading_nothing_is_expected() {
        // Nor is one used up of which only an old reading says so.
        for used in [63., 100.] {
            let old = Stand::new(Some(used), Pace::UNKNOWN, true);
            assert_eq!((old.expected(), old.tone()), (None, Tone::Plain));
            assert!(old.parts().gap.is_none() && !old.is_full());
            assert!(old.words().is_some(), "it says that it is old");
        }
        let unknown = |used| Stand::new(used, Pace::UNKNOWN, false);
        assert!(unknown(Some(63.)).words().is_none());
        assert_eq!(unknown(None).percent(), "–");
    }

    #[test]
    fn its_sign_is_gray_as_far_as_both_agree() {
        let of = |used, expected| {
            let Parts { both, gap } = Stand::sample(used, expected).parts();
            (both, gap)
        };
        assert_eq!(of(63., 57.), (57., Some((63., true))));
        assert_eq!(of(34., 57.), (34., Some((57., false))));
        assert_eq!(of(0., 14.), (0., Some((14., false))));
        assert_eq!(of(100., 57.), (100., None), "it is of one color");
    }
}
