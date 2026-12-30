//! What the row of a chat shows of how that stands, as the look has it (`look::ways`): the color of its name, the
//! mark on its icon, its tag and the light beside it. The list draws its chats with it, and Customize its samples.
use crate::{
    format::Millis,
    kit::{El, el, icon},
    look::ways::{Mark, Read, Way},
    sidebar::lights::{Light, State},
};
use gpui_kit::SharedString;

/// How a chat stands, for the way its row looks.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Is {
    Works,
    Waits,
    Done,
    Asks,
    /// A stop cut its reply off, from where it goes on once its reader says so.
    CutOff,
    /// Its command waits for PowerShell, which does not start.
    Hangs,
    Failed,
    /// It does nothing, and its reader saw what it came to.
    Read,
}

impl Is {
    /// By its light, one that does nothing only where it is `listed` among those in use: History's rows look as
    /// they always did. What the app does by itself beside a chat at rest is none of its work.
    pub fn of(light: &Light, listed: bool) -> Option<Self> {
        match light.state {
            Some(State::Works) if light.aside => listed.then_some(Self::Read),
            Some(State::Works) => Some(Self::Works),
            Some(State::Waits(_)) => Some(Self::Waits),
            Some(State::Done) => Some(Self::Done),
            Some(State::Asks) => Some(Self::Asks),
            Some(State::CutOff) => Some(Self::CutOff),
            Some(State::Hangs) => Some(Self::Hangs),
            Some(State::Failed) => Some(Self::Failed),
            None => listed.then_some(Self::Read),
        }
    }

    pub fn class(self) -> &'static str {
        match self {
            Self::Works => "is-work",
            Self::Waits => "is-wait",
            Self::Done => "is-done",
            // All three go on once their reader sees to them.
            Self::Asks | Self::CutOff | Self::Hangs => "is-asks",
            Self::Failed => "is-bad",
            Self::Read => "is-read",
        }
    }

    /// Whether its row is marked, as that of what ended or asks is, and that of what was read where it keeps its
    /// marks.
    pub fn is_marked(self, way: &Way) -> bool {
        match self {
            Self::Works | Self::Waits => false,
            Self::Done | Self::Asks | Self::CutOff | Self::Hangs | Self::Failed => true,
            Self::Read => way.reads(Read::Same),
        }
    }

    fn glyph(self, size: f32) -> El {
        match self {
            Self::Asks => el("b").child("?"),
            Self::Failed | Self::Hangs => el("b").child("!"),
            Self::CutOff => icon("play", size - 1.),
            _ => icon("check", size),
        }
    }

    /// What holds its glyph, a tag or a small disc.
    fn holds(self, own: El) -> El {
        own.class_if(self == Self::CutOff, "is-cut")
    }

    fn mark(self) -> El {
        self.holds(el("i.light.mark")).child(self.glyph(9.))
    }
}

/// How long ago something was, in the fewest words.
pub fn ago(passed: Millis) -> SharedString {
    let seconds = passed.max(0) / 1000;
    match seconds {
        ..60 => "now".into(),
        60..3600 => format!("{}m ago", seconds / 60).into(),
        3600..86_400 => format!("{}h ago", seconds / 3600).into(),
        _ => format!("{}d ago", seconds / 86_400).into(),
    }
}

/// A chat as its row shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stands {
    pub is: Option<Is>,
    /// Since when, where that is known.
    pub ago: Option<SharedString>,
    /// It came to this a moment ago, before its reader's eyes.
    pub just: bool,
    /// Its row stands under another's.
    pub sub: bool,
    /// It shows its mark beside its name, not having any print it could be on.
    pub bare: bool,
}

impl Stands {
    /// The same for a row that stands for another chat too, one folded away under it that waits for its reader: since
    /// when that does is nothing of its own.
    pub fn for_another(self) -> Self {
        Self {
            is: Some(Is::Asks),
            ago: None,
            just: false,
            ..self
        }
    }

    /// Whether its row is marked. A chat nobody can say anything of, not even when it was used, is as any other.
    pub fn is_marked(&self, way: &Way) -> bool {
        let known = self.is != Some(Is::Read) || self.ago.is_some();
        known && self.is.is_some_and(|is| is.is_marked(way))
    }

    /// Whether it says what it asks, why it failed or what it came to under its name, whatever the other rows do.
    pub fn says(&self, way: &Way) -> bool {
        !self.sub && self.is_marked(way) && way.marks(Mark::Says)
    }

    /// Its row, by the classes the sheet goes by.
    pub fn row(&self, row: El, way: &Way) -> El {
        let Some(is) = self.is else {
            return row;
        };
        let marked = self.is_marked(way);
        let row = row
            .class(is.class())
            .class_if(marked, "new")
            .class_if(marked && is == Is::Read, "dim");
        match marked && self.just {
            true => row.class("just").own("--from", way.lit().from),
            false => row,
        }
    }

    /// What stands before its name, a print or an icon, with its mark on that where the look has it there.
    pub fn mark(&self, own: El, way: &Way) -> El {
        let on = self
            .is
            .filter(|_| self.is_marked(way) && way.marks(Mark::Badge));
        let Some(is) = on else {
            return own;
        };
        el("span.print-box")
            .child(own)
            .child(is.mark().class("on-print"))
    }

    /// Its name, cut short where it has no room, with what is under it.
    pub fn name(&self, name: SharedString, under: Option<SharedString>, way: &Way) -> El {
        let lit = way.lit();
        let lit = lit.letters.as_ref().filter(|_| self.is_marked(way));
        let own = el("span").child(name);
        let own = match lit {
            Some(style) => own.class("lit-name").style(style),
            None => own,
        };
        el("span.name")
            .child(own)
            .children(under.map(|under| el("small").child(under)))
    }

    /// What tells of it at the end of its row: the `light` of what works or waits, or whatever else is news there,
    /// before its tag, its mark or since when it is so. `why` shows as the pointer rests there.
    pub fn end(&self, light: Option<El>, why: &SharedString, way: &Way) -> Vec<El> {
        let is = self.is.filter(|is| !matches!(is, Is::Works | Is::Waits));
        let Some(is) = is.filter(|_| light.is_none()) else {
            return light.into_iter().collect();
        };
        let (marked, read) = (self.is_marked(way), is == Is::Read);
        let on_print = way.marks(Mark::Badge) && !self.bare;
        let told = |own: El| match why.is_empty() {
            true => own,
            false => own.title(why.clone()),
        };
        let since = || {
            let ago = self.ago.clone().filter(|_| read && way.reads(Read::Time));
            ago.map(|ago| el("span.since").child(ago))
        };
        if marked && way.marks(Mark::Tag) {
            // Where nobody noted since when, its mark stands there in the place of that.
            let glyph = (!on_print || self.ago.is_none()).then(|| is.glyph(10.));
            let ago = self.ago.clone().map(|ago| el("span").child(ago));
            let tag = is.holds(el("span.tag"));
            return vec![told(tag.children(glyph).children(ago))];
        }
        let mut end = Vec::new();
        if marked {
            end.extend((!on_print).then(|| told(is.mark())));
            end.extend(since());
            return end;
        }
        end.extend(since());
        let checked = read && self.ago.is_some() && way.reads(Read::Check);
        end.extend(checked.then(|| is.mark()));
        end
    }

    /// Whether the end of its row says since when it is so.
    pub fn says_since(&self, way: &Way) -> bool {
        match self.is {
            None | Some(Is::Works | Is::Waits) => false,
            Some(_) if self.is_marked(way) && way.marks(Mark::Tag) => true,
            Some(is) => is == Is::Read && way.reads(Read::Time),
        }
    }

    /// Since when it is so, for assistive technology: what its tag says to whoever sees that.
    pub fn told(&self) -> Option<String> {
        let ago = self.ago.as_ref()?;
        let what = match self.is? {
            Is::Asks => "asked",
            Is::CutOff => "cut off",
            Is::Hangs => "hung",
            Is::Failed => "failed",
            Is::Done | Is::Read => "finished",
            Is::Works | Is::Waits => return None,
        };
        Some(format!("{what} {ago}"))
    }

    /// The lights beside it, which lie beneath all rows.
    pub fn lights(&self, way: &Way) -> Vec<El> {
        if !self.is_marked(way) {
            return Vec::new();
        }
        let lit = way.lit();
        let each = lit.each.iter();
        each.map(|(class, style)| el(class).style(style)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::ways::{Light as Lit, SETS};

    fn told(all: &[El]) -> Vec<String> {
        all.iter().map(ToString::to_string).collect()
    }

    fn stands(is: Is) -> Stands {
        Stands {
            is: Some(is),
            ago: Some("12m ago".into()),
            ..Stands::default()
        }
    }

    #[test]
    fn how_long_ago_is_told_in_the_fewest_words() {
        let of = |seconds: Millis| ago(seconds * 1000).to_string();
        assert_eq!(
            [of(-5), of(59), of(60), of(3599)],
            ["now", "now", "1m ago", "59m ago"]
        );
        assert_eq!(
            [of(3600), of(86_399), of(86_400 * 3)],
            ["1h ago", "23h ago", "3d ago"]
        );
    }

    #[test]
    fn what_ended_has_its_tag_and_its_mark() {
        let way = Way::first();
        let none = SharedString::default();
        let print = || el("span.print");
        let done = stands(Is::Done);
        assert_eq!(told(&done.end(None, &none, &way)), ["span.tag: 12m ago"]);
        let mark = done.mark(print(), &way).to_string();
        assert!(mark.starts_with("span.print-box"), "{mark}");
        assert_eq!(done.lights(&way).len(), 1);
        // One that works has its light, and nothing of these.
        let works = stands(Is::Works);
        let light = Some(el("i.light.goes"));
        assert_eq!(told(&works.end(light, &none, &way)), ["i.light.goes: "]);
        assert_eq!(works.mark(print(), &way).to_string(), "span.print: ");
        assert!(works.lights(&way).is_empty());
        // Without prints the mark goes into the tag.
        let bare = Stands {
            bare: true,
            ..stands(Is::Asks)
        };
        assert_eq!(told(&bare.end(None, &none, &way)), ["span.tag: ? 12m ago"]);
        // And where nobody noted since when it asks.
        let asks = Stands {
            ago: None,
            ..stands(Is::Asks)
        };
        assert_eq!(told(&asks.end(None, &none, &way)), ["span.tag: ?"]);
        assert_eq!(asks.told(), None);
    }

    #[test]
    fn what_a_stop_cut_off_and_what_hangs_ask_with_a_glyph_of_their_own() {
        let none = SharedString::default();
        let bare = |is| Stands {
            bare: true,
            ..stands(is)
        };
        for (is, sign, says) in [
            (Is::CutOff, "", "cut off 12m ago"),
            (Is::Hangs, "! ", "hung 12m ago"),
        ] {
            let way = Way::first();
            let row = stands(is).row(el("div.row"), &way).to_string();
            assert!(row.starts_with("div.row.is-asks.new"), "{row}");
            assert_eq!(stands(is).told().as_deref(), Some(says));
            assert_eq!(told(&stands(is).end(None, &none, &way)).len(), 1);
            let tag = told(&bare(is).end(None, &none, &way)).remove(0);
            assert!(tag.ends_with(&format!(": {sign}12m ago")), "{tag}");
            assert_eq!(tag.contains(".is-cut"), is == Is::CutOff, "{tag}");
        }
    }

    #[test]
    fn what_was_read_keeps_its_marks_or_has_others() {
        let none = SharedString::default();
        let first = Way::first();
        let read = stands(Is::Read);
        assert_eq!(told(&read.end(None, &none, &first)), ["span.tag: 12m ago"]);
        let row = read.row(el("div.row"), &first).to_string();
        assert_eq!(row, "div.row.is-read.new.dim: ");
        let way = Way {
            read: vec![Read::Check, Read::Time],
            ..Way::first()
        };
        assert_eq!(
            read.row(el("div.row"), &way).to_string(),
            "div.row.is-read: "
        );
        assert_eq!(
            told(&read.end(None, &none, &way)),
            ["span.since: 12m ago", "i.light.mark: "]
        );
        assert!(read.lights(&way).is_empty());
        // Of one that was never used nothing is told, and of those of History neither.
        let never = Stands {
            ago: None,
            ..read.clone()
        };
        assert!(!never.is_marked(&first) && never.end(None, &none, &first).is_empty());
        let past = Stands { is: None, ..read };
        assert_eq!(past.row(el("div.row"), &first).to_string(), "div.row: ");
        assert!(past.end(None, &none, &first).is_empty());
    }

    /// What comes and goes is a light, with no word that is to be read: the lamp, where nothing else could.
    #[test]
    fn what_comes_and_goes_alone_is_a_lamp() {
        let lit = |light: &[Lit]| {
            let way = Way {
                light: light.to_vec(),
                ..Way::first()
            };
            told(&stands(Is::Done).lights(&way))
        };
        let lamp = lit(&[Lit::Halo]);
        assert_eq!(lamp.len(), 1);
        for light in [&[Lit::Breath][..], &[Lit::Letters, Lit::Breath]] {
            assert_eq!(lit(light), lamp, "{light:?}");
        }
        assert_eq!(lit(&[Lit::Strip, Lit::Breath]), lit(&[Lit::Strip]));
        assert!(lit(&[Lit::Letters]).is_empty());
    }

    #[test]
    fn a_row_says_since_when_only_where_that_shows() {
        let way = |mark: &[Mark], read: &[Read]| Way {
            mark: mark.to_vec(),
            read: read.to_vec(),
            ..Way::first()
        };
        let none = SharedString::default();
        for is in [
            Is::Works,
            Is::Done,
            Is::Asks,
            Is::CutOff,
            Is::Failed,
            Is::Read,
        ] {
            for mark in [&[][..], &[Mark::Tag], &[Mark::Badge, Mark::Says]] {
                for read in [
                    &[][..],
                    &[Read::Time],
                    &[Read::Same],
                    &[Read::Same, Read::Time],
                ] {
                    let (own, way) = (stands(is), way(mark, read));
                    let shows = told(&own.end(None, &none, &way)).concat().contains("12m");
                    assert_eq!(own.says_since(&way), shows, "{is:?} {mark:?} {read:?}");
                }
            }
        }
    }

    #[test]
    fn a_row_says_what_it_is_about_where_it_is_marked() {
        let way = Way {
            mark: vec![Mark::Says],
            light: vec![Lit::Letters],
            colors: SETS[0].all(),
            ..Way::first()
        };
        assert!(stands(Is::Asks).says(&way) && !stands(Is::Works).says(&way));
        assert!(
            !Stands {
                sub: true,
                ..stands(Is::Asks)
            }
            .says(&way)
        );
        let name = stands(Is::Asks).name("Hours".into(), Some("How large?".into()), &way);
        assert_eq!(name.to_string(), "span.name: Hours How large?");
        // Its mark stands at the end, there being neither a tag nor one on its icon.
        let end = stands(Is::Asks).end(None, &SharedString::default(), &way);
        assert_eq!(told(&end), ["i.light.mark: ?"]);
    }
}
