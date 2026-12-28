//! What became of the lines of the list as it changed, and so which of them stay where its reader has
//! them (.claude/rules/sidebar.md). What leaves or goes elsewhere by itself leaves its room while they use
//! the list, and none else; what they take from its place, or out of a line, themself closes up there. Where
//! the lines lie then is places.rs's to work out.
use super::{
    super::lines::{Line, Placed},
    places::{Flow, HAIR, Kept, Lies, Seen, Stays, View, has_room, in_order, in_sight},
};
use std::{cmp::Reverse, collections::HashMap};

/// How the list lay before it changed, and where its reader was in it.
#[derive(Clone, Copy)]
pub struct Had<'a> {
    pub flow: Flow<'a>,
    pub tops: &'a [f32],
    pub past: f32,
    /// They were at its beginning, where what comes atop it shows.
    pub begins: bool,
    /// They do something in it, for which all that can stays where it is, over blank room.
    pub is_used: bool,
    /// How far below the top of the view the pointer is, where it is over the list.
    pub pointer: Option<f32>,
    /// The line they were at, and how far below the top of the view that was: none where the pointer is
    /// over blank room.
    pub reader: Option<(Option<usize>, f32)>,
}

impl Had<'_> {
    /// Whether that was on the line, where it is seen by now.
    fn is_at(&self, seen: &Seen) -> bool {
        let height = self.flow.lines[seen.line].height;
        self.reader
            .is_some_and(|(_, at)| (0. ..height).contains(&(at - seen.y)))
    }
}

/// How the list lies by what stays in it.
struct Laid {
    lies: Lies,
    stays: Stays,
    /// The line that stays for its reader.
    sure: Option<Seen>,
    /// How much of the view may be blank for that.
    most_blank: f32,
    by_itself: bool,
}

/// How the lines of a list are others than they were.
pub struct Changed {
    /// Where each of those there were is now.
    pub now: Vec<Option<usize>>,
    /// Those that left or went elsewhere for what their reader did to them.
    pub done: Vec<usize>,
    /// What each lay under.
    over: Vec<Option<usize>>,
    /// The line that went elsewhere and took each along, itself or what it lies under.
    with: Vec<Option<usize>>,
    /// Those that are gone from their places for what their reader did.
    taken: Vec<bool>,
    /// Those they folded or unfolded.
    folded: Vec<bool>,
    /// Those that are lower for what their reader took out of them, as the box of the chats that are back.
    cut: Vec<bool>,
}

/// What each of the lines lies under: a folder under its session, a chat under its folder, and what
/// works for a chat under its row.
fn over(lines: &[Placed]) -> Vec<Option<usize>> {
    let (mut heading, mut folder, mut row) = (None, None, None);
    let all = lines.iter().enumerate();
    let over = all.map(|(at, placed)| match &placed.line {
        Line::Folder(..) => {
            folder = Some(at);
            // Only a session holds folders: they stand beneath the pinned chats, not under those.
            heading = heading.filter(|at: &usize| matches!(lines[*at].line, Line::Section(_)));
            heading
        }
        line if line.is_heading() => {
            (heading, folder) = (Some(at), None);
            None
        }
        line if line.is_under() => row,
        _ => {
            row = Some(at);
            folder.or(heading)
        }
    });
    over.collect()
}

impl Changed {
    /// `now` tells where each of the lines there were `before` is among those `after`, `is_acted_on` and
    /// `is_folded` what their reader did to them.
    pub fn new(
        before: &[Placed],
        after: &[Placed],
        now: Vec<Option<usize>>,
        is_acted_on: impl Fn(usize) -> bool,
        is_folded: impl Fn(usize) -> bool,
    ) -> Self {
        let (was, is) = (over(before), over(after));
        // Which of those under the same as before are in their order still. Each counts as one there,
        // however much lies under it: a folder goes above another as a chat does above another chat.
        let mut among: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for (at, line) in now.iter().enumerate() {
            let under = was[at].map_or(Some(None), |over| now[over].map(Some));
            if line.is_some_and(|line| under == Some(is[line])) {
                among.entry(was[at]).or_default().push(at);
            }
        }
        let mut stays = vec![false; now.len()];
        for lines in among.into_values() {
            let places: Vec<usize> = lines.iter().filter_map(|at| now[*at]).collect();
            for (at, own) in lines.into_iter().zip(in_order(&places)) {
                stays[at] = own;
            }
        }
        let mut with: Vec<Option<usize>> = Vec::with_capacity(now.len());
        for at in 0..now.len() {
            with.push(match stays[at] {
                true => was[at].and_then(|over| with[over]),
                false => Some(at),
            });
        }
        let folded: Vec<bool> = (0..now.len()).map(is_folded).collect();
        let lower = |at: usize| {
            let line = now[at].filter(|_| stays[at]);
            line.is_some_and(|line| after[line].height < before[at].height - HAIR)
        };
        let cut = (0..now.len()).map(|at| lower(at) && is_acted_on(at));
        let cut: Vec<bool> = cut.collect();
        let done = (0..now.len()).filter(|at| cut[*at] || (!stays[*at] && is_acted_on(*at)));
        let done: Vec<usize> = done.collect();
        let mut taken = vec![false; now.len()];
        for at in done.iter().filter(|at| !cut[**at]) {
            taken[*at] = true;
        }
        for at in 0..now.len() {
            let Some(over) = was[at] else { continue };
            taken[at] |= taken[over] || (folded[over] && now[at].is_none());
        }
        // A heading leaves with the last of what it names.
        for at in (0..now.len()).rev() {
            if let Some(over) = was[at].filter(|over| taken[at] && now[*over].is_none()) {
                taken[over] = true;
            }
        }
        Self {
            now,
            done,
            over: was,
            with,
            taken,
            folded,
            cut,
        }
    }

    /// How the list lies now that it is `flow`, and whether what moves does by itself: what its reader
    /// did something to is there at once.
    pub fn lies(&self, had: &Had, flow: Flow, view: View) -> (Lies, bool) {
        if had.is_used {
            let laid = self.settled(had, flow, view);
            let lies = match flow.blank(&laid.lies, view) > laid.most_blank {
                true => flow.alone(laid.stays, view),
                false => laid.lies,
            };
            return (lies, laid.by_itself);
        }
        // Whoever does nothing in it has no room left among its lines. The one they are at stays as long as it
        // is there, and none for having been next to that, or to a gap.
        let is_there = |on: Option<usize>| on.is_some_and(|on| self.now[on].is_some());
        let had = Had {
            reader: had.reader.filter(|(on, _)| is_there(*on)),
            ..*had
        };
        let laid = self.settled(&had, flow, view);
        let stays = match had.begins {
            true => Stays::Beginning,
            false => laid.stays,
        };
        (flow.closed_up(stays, had.pointer, view), laid.by_itself)
    }

    /// As `lies`, however much of the view that leaves blank. The list goes along with the line its
    /// reader is at only while that leaves one to look at.
    fn settled(&self, had: &Had, flow: Flow, view: View) -> Laid {
        let laid = self.laid(had, flow, view, true);
        let along = laid.sure.and_then(|sure| self.with[sure.line]);
        let is_blank = flow.blank(&laid.lies, view) > laid.most_blank;
        match laid.by_itself && along.is_some() && is_blank {
            true => self.laid(had, flow, view, false),
            false => laid,
        }
    }

    /// As `settled`, where the list may go along with that line or not.
    fn laid(&self, had: &Had, flow: Flow, view: View, goes_along: bool) -> Laid {
        let shows = |seen: &Seen| {
            let bottom = seen.y + had.flow.lines[seen.line].height;
            bottom > HAIR && seen.y < view.height - HAIR
        };
        let seen = in_sight(had.flow, had.tops, had.past, view);
        let acts = |seen: &Seen| {
            let line = seen.line;
            self.taken[line] || self.folded[line] || self.cut[line]
        };
        let by_itself = !seen.iter().any(|seen| shows(seen) && acts(seen));
        // What the list goes along with, where most of what shows went elsewhere together.
        let most = self.most(seen.iter().filter(|seen| shows(seen)));
        let begins = had.begins && had.past <= HAIR;
        // What stays for sure: the line its reader is at, or the one they folded, or what comes under
        // the pointer as the row it was on is put away. One that went elsewhere only stays where most of
        // what shows went with it: it takes no others along.
        let (seen, sure) = if by_itself {
            let goes = |with: usize| goes_along && most == Some(with);
            let at = self.reader(had, &seen, |line| self.with[line].is_none_or(goes));
            (seen, at)
        } else {
            let seen = self.closed(&seen, had.flow, flow, shows);
            let folded = |seen: &&Seen| shows(seen) && self.folded[seen.line];
            let mut folded = seen.iter().filter(folded);
            let folded = folded.find(|seen| self.now[seen.line].is_some());
            let is_put_away = |line: usize| self.taken[line] && self.now[line].is_none();
            let was_on = had.reader.and_then(|(on, _)| on);
            let next = was_on.filter(|on| is_put_away(*on));
            let next = next.and_then(|_| self.reader(had, &seen, |line| self.stands(line, had)));
            let sure = folded.copied().or(next.filter(|next| had.is_at(next)));
            (seen, sure)
        };
        let along = match sure {
            Some(sure) => self.with[sure.line],
            None if begins || !by_itself => None,
            None => most,
        };
        let kept = self.kept(&seen, along, sure, had);
        let first = kept
            .iter()
            .find(|(seen, _)| shows(seen) && self.with[seen.line] == along);
        let place = |seen: Seen| {
            let line = self.now[seen.line];
            line.map_or(Stays::Beginning, |line| Stays::Line(line, seen.y))
        };
        let stays = match (sure, first) {
            (Some(sure), _) => place(sure),
            (None, _) if begins => Stays::Beginning,
            (None, Some((first, _))) => place(*first),
            (None, None) => self.near(&seen, had),
        };
        let kept: Vec<Kept> = kept.into_iter().map(|(_, kept)| kept).collect();
        // More room than lines looks like no list at all, but around the line its reader is at, and as
        // they take one after another away: the next they press is under the pointer, or none is.
        let is_at = sure.is_some_and(|sure| had.is_at(&sure)) && along.is_none();
        Laid {
            lies: flow.place(stays, &kept, view),
            stays,
            sure,
            most_blank: match is_at || (!by_itself && had.reader.is_some()) {
                true => view.height - HAIR,
                false => view.height / 2.,
            },
            by_itself,
        }
    }

    /// Whether the line is where it was among its neighbours, which may have gone elsewhere with it: not
    /// so where it went by itself, or its own row did.
    fn stands(&self, line: usize, had: &Had) -> bool {
        let is_under = had.flow.lines[line].line.is_under();
        let row = self.over[line].filter(|_| is_under).unwrap_or(line);
        !self.with[line].is_some_and(|with| with == line || with == row)
    }

    /// The line its reader is at, or the nearest to there where that left, of those that `stand`. None
    /// where theirs is there still and does not.
    fn reader(&self, had: &Had, seen: &[Seen], stand: impl Fn(usize) -> bool) -> Option<Seen> {
        let (on, at) = had.reader?;
        let is_there = |seen: &&Seen| self.now[seen.line].is_some() && stand(seen.line);
        let mut stand = seen.iter().filter(is_there).copied();
        if let Some(on) = on.filter(|on| self.now[*on].is_some()) {
            return stand.find(|seen| seen.line == on);
        }
        let away = |seen: &Seen| {
            let end = seen.y + had.flow.lines[seen.line].height;
            (seen.y - at).max(at - end).max(0.)
        };
        // What is as near below as above is what would come to where it left.
        let stand = stand.rev();
        stand.min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// `seen` as they close up after what their reader took, in the list as it is `now`: the next of them
    /// is where the first taken was, or right after what was folded or cut, but no nearer to the line above
    /// it than the two alone. There is more between two folders than between two of their rows.
    fn closed(
        &self,
        seen: &[Seen],
        flow: Flow,
        now: Flow,
        shows: impl Fn(&Seen) -> bool,
    ) -> Vec<Seen> {
        let (mut up, mut from, mut last) = (0., None, None::<Seen>);
        // The last that stays above, by its place now.
        let mut above = None::<Seen>;
        let closed = seen.iter().map(|own| {
            let line = own.line;
            if !self.taken[line] {
                let place = self.now[line].filter(|_| self.with[line].is_none());
                if let Some(from) = from.take() {
                    let above = above.zip(place).filter(|(above, line)| above.line < *line);
                    let least = above.map_or(f32::MIN, |(above, line)| {
                        above.y + now.lines[line].top - now.lines[above.line].top
                    });
                    up = own.y - least.max(from);
                }
                let y = own.y - up;
                above = place.map(|line| Seen { line, y }).or(above);
                let cut = self.now[line].filter(|_| self.cut[line]);
                from = cut.map(|line| y + now.lines[line].height);
            } else if from.is_none() && shows(own) {
                let folded = last.filter(|last| self.folded[last.line]);
                let after = |last: Seen| last.y + flow.lines[line].top - flow.lines[last.line].top;
                from = Some(folded.map_or(own.y, after) - up);
            }
            last = Some(*own);
            Seen {
                y: own.y - up,
                ..*own
            }
        });
        closed.collect()
    }

    /// What most of `seen` went along with, unless as many went nowhere.
    fn most<'a>(&self, seen: impl Iterator<Item = &'a Seen>) -> Option<usize> {
        let mut lines: HashMap<Option<usize>, usize> = HashMap::new();
        for seen in seen.filter(|seen| self.now[seen.line].is_some()) {
            *lines.entry(self.with[seen.line]).or_default() += 1;
        }
        let stay = lines.remove(&None).unwrap_or(0);
        let most = lines
            .into_iter()
            .max_by_key(|(with, lines)| (*lines, Reverse(*with)));
        most.filter(|(_, lines)| *lines > stay)
            .and_then(|(with, _)| with)
    }

    /// Those of `seen` that stay where they are if they can, by the places they have now: what went
    /// nowhere, and what went `along`. What lies under a row goes along with it, or with the first of
    /// that which shows, but for the line that is `sure` to stay and for what already lies apart.
    fn kept(
        &self,
        seen: &[Seen],
        along: Option<usize>,
        sure: Option<Seen>,
        had: &Had,
    ) -> Vec<(Seen, Kept)> {
        let mut kept: Vec<(Seen, Kept)> = Vec::new();
        let mut row = None;
        for own in seen {
            let (Some(line), with) = (self.now[own.line], self.with[own.line]) else {
                continue;
            };
            if self.taken[own.line] || (with.is_some() && with != along) {
                continue;
            }
            let is_under = had.flow.lines[own.line].line.is_under();
            let of = if is_under {
                self.over[own.line]
            } else {
                Some(own.line)
            };
            let is_apart = is_under && has_room(had.flow, had.tops, own.line);
            let is_sure = sure.is_some_and(|sure| sure.line == own.line);
            match kept
                .last_mut()
                .filter(|_| of == row && !is_apart && !is_sure)
            {
                Some((_, row)) => row.lines += 1,
                None => kept.push((*own, Seen { line, ..*own }.into())),
            }
            row = of;
        }
        kept
    }

    /// The nearest line to what was in sight that stays, where none of that does: one above it where it
    /// was, or one from below in the place of the first.
    fn near(&self, seen: &[Seen], had: &Had) -> Stays {
        let first = seen.first().copied().unwrap_or(Seen { line: 0, y: 0. });
        let find = |line: usize| self.now[line].filter(|_| self.with[line].is_none());
        let above = (0..first.line).rev();
        let above = above.map(|line| (line, had.tops[line] - had.past));
        let below = (first.line..self.now.len()).map(|line| (line, first.y));
        let near = above.chain(below);
        let mut near = near.filter_map(|(line, y)| Some(Stays::Line(find(line)?, y)));
        near.next().unwrap_or(Stays::Beginning)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::places::tests::{Chance, VIEW, cards, is_same, lines, project, spaced},
        *,
    };

    /// How far apart the lines of a list are: `lines` or `spaced`.
    type Lay = fn(&[&str]) -> (Vec<Placed>, f32);

    /// A list as its reader has it.
    #[derive(Clone, Debug)]
    struct List {
        names: Vec<String>,
        lines: Vec<Placed>,
        height: f32,
        lies: Lies,
        begins: bool,
        view: View,
        lay: Lay,
    }

    /// What changes the list, and where its reader is.
    #[derive(Clone, Debug, Default)]
    struct Does {
        /// The line they are at.
        at: Option<String>,
        /// How far below the top of the view the pointer is, where that is at none or not in its middle.
        over: Option<f32>,
        /// They are there with the keyboard.
        is_keyed: bool,
        /// They do nothing in it: the pointer rests there, or is elsewhere.
        is_idle: bool,
        acts: Vec<String>,
        folds: Vec<String>,
    }

    impl Does {
        fn at(name: &str) -> Self {
            Self {
                at: Some(name.into()),
                ..Self::default()
            }
        }

        fn acts(name: &str) -> Self {
            Self {
                acts: vec![name.into()],
                ..Self::default()
            }
        }

        fn folds(name: &str) -> Self {
            Self {
                folds: vec![name.into()],
                ..Self::default()
            }
        }

        fn idle(self) -> Self {
            Self {
                is_idle: true,
                ..self
            }
        }
    }

    impl List {
        fn new(names: &[&str], past: f32) -> Self {
            Self::laid(names, past, lines)
        }

        fn laid(names: &[&str], past: f32, lay: Lay) -> Self {
            let (lines, height) = lay(names);
            let flow = Flow {
                lines: &lines,
                height,
            };
            let lies = flow.place(Stays::Line(0, 4. - past), &[], VIEW);
            assert_eq!(lies.past, past);
            Self {
                names: names.iter().map(|name| (*name).to_owned()).collect(),
                lines,
                height,
                lies,
                begins: past == 0.,
                view: VIEW,
                lay,
            }
        }

        fn flow(&self) -> Flow<'_> {
            Flow {
                lines: &self.lines,
                height: self.height,
            }
        }

        fn line(&self, of: &str) -> Option<usize> {
            self.names.iter().position(|name| is_same(name, of))
        }

        fn seen(&self) -> Vec<Seen> {
            in_sight(self.flow(), &self.lies.tops, self.lies.past, self.view)
        }

        fn y(&self, of: &str) -> f32 {
            self.lies.tops[self.line(of).unwrap()] - self.lies.past
        }

        /// How far below the top of the view its last line ends.
        fn ends(&self) -> f32 {
            let last = self.lines.len() - 1;
            self.lies.tops[last] + self.lines[last].height - self.lies.past
        }

        fn changed(&self, to: &[Placed], names: &[&str], does: &Does) -> Changed {
            let place = |name: &String| names.iter().position(|own| is_same(own, name));
            let now = self.names.iter().map(place).collect();
            let is = |of: &[String], line: usize| of.contains(&self.names[line]);
            // What they do to a card is done to its box once that lacks it.
            let left = names.iter().flat_map(|name| cards(name));
            let left: Vec<&str> = left.collect();
            let acts = |line: usize| {
                let gone = cards(&self.names[line]).into_iter();
                let mut gone = gone.filter(|card| !left.contains(card));
                is(&does.acts, line) || gone.any(|card| does.acts.iter().any(|own| own == card))
            };
            Changed::new(&self.lines, to, now, acts, |line| is(&does.folds, line))
        }

        /// The list holds `names` from now on.
        fn goes(&self, names: &[&str], does: Does) -> Self {
            self.goes_so(names, does).0
        }

        /// As `goes`, with what stayed for its reader, and whether all of its room closed, as that was
        /// too much.
        fn goes_so(&self, names: &[&str], does: Does) -> (Self, Option<Seen>, bool) {
            let (lines, height) = (self.lay)(names);
            let flow = Flow {
                lines: &lines,
                height,
            };
            let changed = self.changed(&lines, names, &does);
            let on = does.at.as_deref().map(|at| self.line(at).unwrap());
            let middle = |on: usize| self.lies.tops[on] - self.lies.past + 13.;
            let at = does.over.or(on.map(middle));
            // Beneath the last line they are at none, nor next to any.
            let reader = at.filter(|at| *at < self.ends()).map(|at| (on, at));
            let had = Had {
                flow: self.flow(),
                tops: &self.lies.tops,
                past: self.lies.past,
                begins: self.begins,
                is_used: !does.is_idle,
                pointer: at.filter(|_| !does.is_keyed),
                reader,
            };
            let laid = changed.settled(&had, flow, self.view);
            let is_alone = flow.blank(&laid.lies, self.view) > laid.most_blank;
            let (lies, _) = changed.lies(&had, flow, self.view);
            let to = Self {
                names: names.iter().map(|name| (*name).to_owned()).collect(),
                lines,
                height,
                begins: self.begins || lies.past <= 0.,
                lies,
                view: self.view,
                lay: self.lay,
            };
            (to, laid.sure, is_alone)
        }

        fn now(&self, names: &[&str]) -> Self {
            self.goes(names, Does::default())
        }

        /// Its reader scrolls it, as far as it goes.
        fn scrolled(&self, past: f32) -> Self {
            let past = past.clamp(0., (self.lies.height - self.view.height).max(0.));
            let past = (past * self.view.scale).round() / self.view.scale;
            let seen = in_sight(self.flow(), &self.lies.tops, past, self.view);
            let lies = self.flow().scrolled(&self.lies.tops, past, self.view);
            let to = Self {
                lies: lies.unwrap(),
                begins: past <= HAIR,
                ..self.clone()
            };
            // At its beginning it has no part of a pixel before it, as it may have had scrolled.
            let hair = match past == 0. {
                true => 1. / self.view.scale + 0.001,
                false => 0.06,
            };
            for seen in seen {
                let y = to.lies.tops[seen.line] - to.lies.past;
                assert!((y - seen.y).abs() < hair, "{seen:?} went to {y} at {past}");
            }
            to
        }

        /// Its reader goes elsewhere, for which the room left in it closes.
        fn left(&self) -> Self {
            self.closes(self.flow().first(&self.seen()), None)
        }

        /// They rest at the line `of`, for which it closes around that.
        fn rests(&self, of: &str) -> Self {
            let y = self.y(of);
            self.closes(Stays::Line(self.line(of).unwrap(), y), Some(y + 13.))
        }

        fn closes(&self, stays: Stays, pointer: Option<f32>) -> Self {
            let stays = if self.begins { Stays::Beginning } else { stays };
            let lies = self.flow().closed_up(stays, pointer, self.view);
            Self {
                begins: lies.past <= 0.,
                lies,
                ..self.clone()
            }
        }

        /// Whether a line of it is so far below the top of the view, or `near` there.
        fn is_at(&self, y: f32, near: f32) -> bool {
            let lines = self.lines.iter().zip(&self.lies.tops);
            let mut lines = lines.map(|(own, top)| (top - self.lies.past, own.height));
            lines.any(|(top, height)| (top - near..top + height + near).contains(&y))
        }

        /// The room beneath its last line, which is one of its own.
        fn beneath(&self) -> f32 {
            self.height - self.lines[self.lines.len() - 1].bottom()
        }

        /// How much further each line is from the one before it than the two alone.
        fn room(&self) -> Vec<f32> {
            let tops = self.lies.tops.windows(2).zip(self.lines.windows(2));
            let room = tops.map(|(lies, own)| lies[1] - lies[0] - (own[1].top - own[0].top));
            room.collect()
        }

        /// What shows of it, and where.
        fn told(&self) -> String {
            let seen = self.seen().into_iter();
            let seen = seen.map(|seen| format!("{} {}", self.names[seen.line], seen.y));
            let seen = seen.collect::<Vec<_>>().join(", ");
            format!("{} of {}: {seen}", self.lies.past, self.lies.height)
        }

        fn is_out(&self, seen: &Seen) -> bool {
            let bottom = seen.y + self.lines[seen.line].height;
            bottom <= HAIR || seen.y >= self.view.height - HAIR
        }

        /// Whether each row both show is where it was, but for those named.
        #[track_caller]
        fn stands(&self, before: &Self, but: &[&str]) {
            let mut same = 0;
            for seen in before.seen() {
                let name = before.names[seen.line].as_str();
                let is_under = before.lines[seen.line].line.is_under();
                if is_under || but.contains(&name) || self.line(name).is_none() {
                    continue;
                }
                let y = self.y(name);
                assert!((y - seen.y).abs() < 0.01, "{name}: {} to {y}", seen.y);
                same += 1;
            }
            assert!(same > 0);
            assert!(self.lies.tops.is_sorted());
        }
    }

    /// `count` rows, c1 and on.
    fn rows(count: usize) -> Vec<String> {
        (1..=count).map(|at| format!("c{at}")).collect()
    }

    fn names(all: &[String]) -> Vec<&str> {
        all.iter().map(String::as_str).collect()
    }

    /// `all` with `row` first.
    fn atop<'a>(row: &'a str, all: &[&'a str]) -> Vec<&'a str> {
        let others = all.iter().copied().filter(|name| *name != row);
        std::iter::once(row).chain(others).collect()
    }

    #[test]
    fn what_leaves_leaves_its_room_which_the_next_takes() {
        let list = List::new(&["a", "a.1", "a.2", "b", "c", "d"], 0.);
        let one = list.now(&["a", "a.2", "b", "c", "d"]);
        one.stands(&list, &[]);
        assert_eq!(one.y("a.2"), list.y("a.1"), "it closes up under its row");
        assert!(one.lies.has_room);
        let none = one.now(&["a", "b", "c", "d"]);
        none.stands(&list, &[]);
        let more = none.now(&["a", "a.3", "a.4", "b", "c", "d"]);
        more.stands(&list, &[]);
        assert!(!more.lies.has_room);
        assert_eq!(more.lies.height, list.lies.height);
        let too_many = more.now(&["a", "a.3", "a.4", "a.5", "b", "c", "d"]);
        assert_eq!(too_many.y("a"), list.y("a"));
        assert_eq!(too_many.y("b"), list.y("b") + 27.);
        // A row between others leaves its room too, and what follows takes what of it is needed.
        let left = list.now(&["a", "a.1", "a.2", "b", "d"]);
        left.stands(&list, &[]);
        let came = left.now(&["a", "a.1", "a.2", "a.3", "b", "d"]);
        assert_eq!(came.y("b"), list.y("b") + 27.);
        assert_eq!(came.y("d"), list.y("d"), "the room took it all");
    }

    #[test]
    fn a_line_that_stays_has_the_others_give_way_from_it() {
        let list = List::new(&["a", "b", "c", "d"], 0.);
        let more = list.goes(&["a", "a.1", "b", "c", "d"], Does::at("c"));
        more.stands(&list, &["a"]);
        assert_eq!(more.y("a"), list.y("a") - 27.);
        assert_eq!(more.lies.past, 27.);
        // The list is no longer for that, though its view has to be kept from its beginning.
        assert_eq!(more.lies.length, more.height);
        assert_eq!(more.lies.height, 27. + VIEW.height);
        // Room above what stays takes what comes as well, however far up.
        let list = List::new(&["a", "b", "c", "d", "e"], 0.);
        let left = list.now(&["a", "c", "d", "e"]);
        let came = left.goes(&["a", "c", "c.1", "d", "e"], Does::at("d"));
        came.stands(&list, &["c"]);
        assert_eq!(came.y("c"), list.y("c") - 27., "no further than it has to");
        // One under a row stays by itself, and its row with those above it goes up.
        let list = List::new(&["a", "a.1", "a.2", "b"], 0.);
        let one = list.goes(&["a", "a.2", "b"], Does::at("a.2"));
        assert_eq!(one.y("a.2"), list.y("a.2"));
        one.stands(&list, &[]);
        let next = one.now(&["a", "a.2", "a.3", "b"]);
        assert_eq!(next.y("a.2"), list.y("a.2"), "and later too");
        let more = list.goes(&["a", "a.1", "a.3", "a.2", "b"], Does::at("a.2"));
        assert_eq!(more.y("a.2"), list.y("a.2"));
        assert_eq!(more.y("a"), list.y("a") - 27.);
        assert_eq!(more.y("a.1"), list.y("a.1") - 27.);
    }

    #[test]
    fn a_scrolled_list_stays_whatever_comes_or_goes_above() {
        let all = rows(24);
        let list = List::new(&names(&all), 200.);
        let mut fewer = names(&all);
        fewer.drain(1..4);
        let after = list.now(&fewer);
        after.stands(&list, &[]);
        assert!(!after.lies.has_room);
        assert_eq!(after.lies.past, 200. - 3. * 31.);
        assert_eq!(after.lies.height, after.height);
        let mut more = names(&all);
        more.splice(1..1, ["c1.1", "c1.2", "c1.3"]);
        let after = list.now(&more);
        after.stands(&list, &[]);
        assert_eq!(after.lies.past, 200. + 3. * 27.);
        // More left above than the list was scrolled by: what is too much shows blank at its top.
        let fewer = names(&all)[7..].to_vec();
        let after = list.now(&fewer);
        after.stands(&list, &[]);
        assert_eq!(after.lies.past, 0.);
        assert!(after.lies.has_room);
    }

    #[test]
    fn its_end_stays_as_it_gets_shorter() {
        let all = rows(24);
        let (_, height) = lines(&names(&all));
        let list = List::new(&names(&all), height - VIEW.height);
        let after = list.now(&names(&all[..22]));
        after.stands(&list, &[]);
        assert_eq!(after.lies.past, list.lies.past);
        assert_eq!(after.lies.height, list.lies.height, "blank room is beneath");
        assert_eq!(after.lies.length, after.height);
        // Scrolled up by ten, there are ten less of it.
        let up = after.scrolled(after.lies.past - 10.);
        assert_eq!(up.lies.height, after.lies.height - 10.);
        assert_eq!(up.lies.past, after.lies.past - 10.);
    }

    #[test]
    fn room_out_of_sight_closes_and_what_shows_of_it_stays() {
        let all = rows(24);
        let list = List::new(&names(&all), 0.);
        let mut fewer = names(&all);
        fewer.drain(2..4);
        let left = list.now(&fewer);
        left.stands(&list, &[]);
        let y = list.y("c5");
        // The room is 62 high, from beneath c2 on.
        let part = left.scrolled(100.);
        assert_eq!(part.y("c5"), y - 100.);
        assert!(part.lies.has_room, "part of it shows");
        assert_eq!(part.lies.past, 100.);
        let hair = left.scrolled(y - 1.);
        assert_eq!(hair.y("c5"), 1.);
        assert!(hair.lies.has_room, "and a last pixel of it");
        let gone = left.scrolled(y);
        assert_eq!(gone.y("c5"), 0.);
        assert!(!gone.lies.has_room);
        assert_eq!(gone.lies.past, y - 62.);
    }

    #[test]
    fn a_row_used_again_moves_none_it_passes_where_there_is_room() {
        let list = List::new(&["a", "a.1", "a.2", "a.3", "b", "c", "d", "e", "f"], 0.);
        let left = list.now(&["a", "b", "c", "d", "e", "f"]);
        left.stands(&list, &[]);
        let used = left.now(&["e", "a", "b", "c", "d", "f"]);
        used.stands(&list, &["a", "e"]);
        assert_eq!([used.y("e"), used.y("a")], [4., 35.]);
        // With none, only those it passes give way, into the place it left.
        let list = List::new(&["a", "b", "c", "d", "e"], 0.);
        let used = list.now(&["d", "a", "b", "c", "e"]);
        assert!(!used.lies.has_room);
        assert_eq!([used.y("d"), used.y("a"), used.y("e")], [4., 35., 128.]);
        // The line its reader is at stays, and those above it, up from where the other left.
        let used = list.goes(&["d", "a", "b", "c", "e"], Does::at("b"));
        used.stands(&list, &["d"]);
        assert_eq!(used.y("d"), -27.);
        // In a scrolled list as well, however many that passes.
        let all = rows(40);
        let list = List::new(&names(&all), 250.);
        let used = list.now(&atop("c13", &names(&all)));
        used.stands(&list, &["c13"]);
        assert_eq!(used.lies.past, 281.);
        assert!(used.lies.has_room);
    }

    #[test]
    fn what_its_reader_is_at_goes_nowhere_with_what_passes_it() {
        // One with more under it than there are rows it passes.
        let list = List::new(&["a", "b", "c", "c.1", "c.2", "c.3", "d"], 0.);
        let used = list.goes(&["c", "c.1", "c.2", "c.3", "a", "b", "d"], Does::at("b"));
        used.stands(&list, &["c"]);
        // What they are at goes by itself: the others stay, also where it passed none that shows.
        let all = rows(40);
        let list = List::new(&names(&all), 225.);
        assert_eq!(list.names[list.seen()[0].line], "c8");
        let used = list.goes(&atop("c8", &names(&all)), Does::at("c8"));
        used.stands(&list, &["c8"]);
        // Where it left nothing comes to be under them.
        let left = names(&all)[10..].to_vec();
        let at = Does {
            over: Some(18.),
            ..Does::default()
        };
        let used = List::new(&left, 0.).goes(&left[1..], at.clone());
        assert_eq!(used.y("c12"), 35.);
        let again = used.goes(&atop("c14", &left[1..]), at);
        assert_eq!(again.y("c12"), 35., "nor later");
    }

    #[test]
    fn folders_that_change_places_leave_the_rest_where_it_is() {
        let of = |folder: &str, count: usize| {
            let rows = (1..=count).map(|at| format!("{}{at}", folder.to_lowercase()));
            std::iter::once(folder.to_owned())
                .chain(rows)
                .collect::<Vec<_>>()
        };
        let (a, b, c) = (of("A", 3), of("B", 6), of("C", 30));
        let (first, then) = ([&a[..], &b, &c].concat(), [&b[..], &a, &c].concat());
        // From the beginning the one that went up is atop, larger or not, with no room left.
        let list = List::new(&names(&first), 0.);
        let up = list.now(&names(&then));
        assert_eq!([up.y("B"), up.y("A")], [4., 4. + 7. * 31.]);
        assert!(!up.lies.has_room);
        // A row in it stays under the pointer, with all of it.
        let up = list.goes(&names(&then), Does::at("b3"));
        assert_eq!(up.y("b3"), list.y("b3"));
        assert_eq!([up.y("B"), up.y("b6")], [list.y("B"), list.y("b6")]);
        // Scrolled, the list goes with what most of what shows does: here with the folder, whose rows
        // stay, and with the rest where few of it show.
        let up = list.scrolled(130.);
        let went = up.now(&names(&then));
        assert_eq!(went.y("b3"), up.y("b3"));
        assert!(!went.lies.has_room);
        let down = list.scrolled(280.);
        let went = down.now(&names(&then));
        for row in ["C", "c1", "c5"] {
            assert_eq!(went.y(row), down.y(row));
        }
    }

    #[test]
    fn a_row_its_reader_puts_away_gives_its_place_to_the_next() {
        // Beneath room that was left, which stays.
        let list = List::new(&["a", "a.1", "a.2", "a.3", "b", "c", "d"], 0.);
        let left = list.now(&["a", "b", "c", "d"]);
        let put = left.goes(&["a", "c", "d"], Does::acts("b"));
        assert_eq!(put.y("a"), list.y("a"));
        assert_eq!([put.y("c"), put.y("d")], [list.y("b"), list.y("c")]);
        // And above room, which goes, as the next would not be there else.
        let left = list.now(&["a", "a.1", "a.2", "a.3", "b", "d"]);
        let put = left.goes(&["a", "a.1", "a.2", "a.3", "d"], Does::acts("b"));
        assert_eq!(put.y("d"), list.y("b"));
        // One under a row has the others under it come up, and what follows.
        let put = list.goes(&["a", "a.1", "a.3", "b", "c", "d"], Does::acts("a.2"));
        assert_eq!(put.y("a.3"), list.y("a.2"));
        assert_eq!(put.y("b"), list.y("b") - 27.);
        // Its folder may go below another for it, which comes above then: what is next is still there for
        // the pointer, which pressed the row, and for one elsewhere the list is at its beginning.
        let list = List::new(&["B", "x", "b", "c", "A", "a", "C", "d"], 0.);
        let to = ["A", "a", "B", "b", "c", "C", "d"];
        let does = Does {
            at: Some("x".into()),
            ..Does::acts("x")
        };
        let put = list.goes(&to, does);
        assert_eq!([put.y("B"), put.y("b")], [list.y("B"), list.y("x")]);
        assert_eq!([put.y("c"), put.y("C")], [list.y("b"), list.y("a")]);
        let put = list.goes(&to, Does::acts("x"));
        assert_eq!([put.y("A"), put.y("B"), put.y("C")], [4., 66., 159.]);
        // With the last row of a folder its heading goes.
        let list = List::new(&["A", "a", "B", "b", "C", "c"], 0.);
        let put = list.goes(&["A", "a", "C", "c"], Does::acts("b"));
        assert_eq!([put.y("a"), put.y("C")], [list.y("a"), list.y("B")]);
        assert!(!put.lies.has_room);
    }

    #[test]
    fn a_card_its_reader_puts_away_leaves_no_room_in_its_box_nor_beneath() {
        let list = List::laid(&["=u v w", "A", "a", "a.1", "b", "B", "c"], 0., spaced);
        let rest = ["A", "a", "a.1", "b", "B", "c"];
        let goes = |list: &List, cards: &str, does: Does| {
            let box_ = [&[cards][..], &rest].concat();
            let to = if cards == "=" { &box_[1..] } else { &box_ };
            list.goes(to, does)
        };
        // One after another, wherever the pointer is, down to the box itself.
        let mut left = list.clone();
        for (card, cards) in [("v", "=u w"), ("w", "=u"), ("u", "=")] {
            for does in [
                Does::acts(card),
                Does {
                    at: Some("=".into()),
                    ..Does::acts(card)
                },
            ] {
                let put = goes(&left, cards, does);
                assert!(!put.lies.has_room, "room is left for {card}");
                assert_eq!([put.lies.past, put.lies.height], [0., put.height]);
                assert_eq!(put.y("A"), put.lines[put.line("A").unwrap()].top);
            }
            left = goes(&left, cards, Does::acts(card));
        }
        assert_eq!(left.y("A"), 4.);
        // By itself, as another device has it, each leaves its room, which goes once its reader puts away
        // another.
        let one = goes(&list, "=u w", Does::default());
        one.stands(&list, &["="]);
        assert_eq!(one.room()[0], 31.);
        assert_eq!(goes(&one, "=u", Does::acts("w")).room(), [0.; 6]);
        let none = goes(&list, "=", Does::default());
        none.stands(&list, &[]);
        // Room further down stays, where the reader may be.
        let ended = list.now(&["=u v w", "A", "a", "b", "B", "c"]);
        let put = ended.goes(&["=u w", "A", "a", "b", "B", "c"], Does::acts("v"));
        assert_eq!(put.y("b"), list.y("b") - 31.);
        assert_eq!(put.y("A"), list.y("A") - 31.);
        // One that comes back has the rest go down.
        let back = goes(&one, "=u v w", Does::acts("v"));
        assert_eq!(back.y("A"), list.y("A"));
        assert_eq!(back.room(), [0.; 6]);
        // Scrolled, the box stays where it is and the rest comes up to it.
        let many = rows(20);
        let all = [&["=u v w", "A"][..], &names(&many)].concat();
        let list = List::laid(&all, 0., spaced).scrolled(40.);
        let put = list.goes(
            &[&["=u w", "A"][..], &names(&many)].concat(),
            Does::acts("v"),
        );
        assert_eq!([put.y("="), put.y("A")], [list.y("="), list.y("A") - 31.]);
        assert!(!put.lies.has_room);
    }

    #[test]
    fn for_whoever_does_something_else_nothing_that_leaves_leaves_room() {
        let list = List::laid(&["A", "a", "a.1", "a.2", "b", "B", "c"], 0., spaced);
        let elsewhere = |list: &List, names: &[&str]| list.goes(names, Does::default().idle());
        let one = elsewhere(&list, &["A", "a", "a.2", "b", "B", "c"]);
        assert_eq!(one.room(), [0.; 5]);
        assert_eq!([one.y("a"), one.y("a.2")], [list.y("a"), list.y("a.1")]);
        assert_eq!(one.y("b"), list.y("b") - 29.);
        // Room that was left before goes with the next that does.
        let left = list.now(&["A", "a", "b", "B", "c"]);
        assert!(left.lies.has_room);
        let next = elsewhere(&left, &["A", "a", "b", "c"]);
        assert_eq!(next.room(), [0.; 3]);
        assert_eq!([next.lies.past, next.lies.height], [0., next.height]);
        // Scrolled, what shows first stays, whatever leaves above it, and what is beneath comes up to it.
        let all = rows(40);
        let list = List::new(&names(&all), 0.).scrolled(250.);
        let fewer = |gone: &[&str]| -> Vec<&str> {
            let kept = names(&all).into_iter();
            kept.filter(|name| !gone.contains(name)).collect()
        };
        let after = elsewhere(&list, &fewer(&["c2", "c12", "c14"]));
        assert_eq!(
            [after.y("c10"), after.y("c11")],
            [list.y("c10"), list.y("c11")]
        );
        assert_eq!(
            [after.y("c13"), after.y("c15")],
            [list.y("c12"), list.y("c13")]
        );
        assert_eq!(after.lies.past, 219.);
        assert!(!after.lies.has_room);
        // At its end, it ends where the view does.
        let list = list.scrolled(list.height);
        let after = elsewhere(&list, &names(&all[..37]));
        assert_eq!(after.lies.past, after.height - VIEW.height);
        assert!(!after.lies.has_end);
        // What they do from elsewhere closes up as ever.
        let list = List::new(&["a", "b", "c", "d"], 0.);
        let put = list.goes(&["a", "c", "d"], Does::acts("b").idle());
        assert_eq!([put.y("a"), put.y("c")], [list.y("a"), list.y("b")]);
    }

    #[test]
    fn room_closes_around_the_row_the_pointer_rests_at() {
        let all = rows(40);
        let list = List::new(&names(&all), 0.).scrolled(250.);
        let without = |gone: &[&str]| -> Vec<&str> {
            let kept = names(&all).into_iter();
            kept.filter(|name| !gone.contains(name)).collect()
        };
        // In a list that was scrolled it stays, as room above it and beneath it closes.
        let fewer = without(&["c10", "c12", "c15"]);
        let left = list.goes(&fewer, Does::at("c13"));
        left.stands(&list, &[]);
        for rests in [left.rests("c13"), list.goes(&fewer, Does::at("c13").idle())] {
            assert_eq!(rests.y("c13"), list.y("c13"));
            assert_eq!(
                [rests.y("c11"), rests.y("c14")],
                [list.y("c12"), list.y("c14")]
            );
            assert_eq!(rests.y("c16"), list.y("c15"));
            assert!(!rests.lies.has_room);
        }
        // At its end it does over blank room, which goes with the pointer.
        let list = list.scrolled(list.height);
        let own = list.goes(&names(&all[..38]), Does::at("c35").idle());
        assert_eq!(own.y("c35"), list.y("c35"));
        assert!(own.lies.has_end && !own.lies.has_room);
        assert_eq!(own.left().lies.past, own.height - VIEW.height);
        // The keyboard goes along with its row, which needs none.
        let keyed = Does {
            is_keyed: true,
            ..Does::at("c35").idle()
        };
        let own = list.goes(&names(&all[..38]), keyed);
        assert_eq!(own.lies.past, own.height - VIEW.height);
        assert!(!own.lies.has_end);
        // Nor does the pointer keep any where its row goes and none comes there. What shows first stays then, as
        // one comes back above that row.
        let fewer = list.now(&without(&["c35"])).left();
        let as_many = fewer.goes(&names(&all[..39]), Does::at("c40").idle());
        assert_eq!(as_many.y("c34"), fewer.y("c34"));
        assert_eq!(as_many.y("c36"), fewer.y("c36") + 31.);
        assert!(!as_many.lies.has_end);
        // From its beginning the list begins there, also as what came atop it had what was above the row
        // go up.
        let few = List::new(&["a", "a.1", "a.2", "b", "c", "d"], 0.);
        let left = few.goes(&["a", "b", "c", "d"], Does::at("c"));
        left.stands(&few, &[]);
        assert_eq!(left.rests("c").room(), [0.; 3]);
        assert_eq!(left.rests("c").lies.past, 0.);
        let more = ["z", "a", "a.1", "a.2", "b", "c", "d"];
        let atop = few.goes(&more, Does::at("c"));
        assert_eq!([atop.y("c"), atop.lies.past], [few.y("c"), 31.]);
        let rests = atop.rests("c");
        assert_eq!([rests.y("z"), rests.y("c")], [4., few.y("c") + 31.]);
        let atop = few.goes(&more, Does::at("c").idle());
        assert_eq!([atop.y("z"), atop.lies.past], [4., 0.]);
        // In the gap between two folders it is at none, for which what shows first stays.
        let folders: Vec<String> = (0..12)
            .map(|at| format!("a{at}"))
            .chain(["B".into()])
            .chain((0..20).map(|at| format!("b{at}")))
            .collect();
        let list = List::laid(&names(&folders), 0., spaced).scrolled(150.);
        let gap = list.y("B") - 3.;
        assert!(gap > list.y("a11") + 28., "{}", list.told());
        let fewer: Vec<&str> = names(&folders)
            .into_iter()
            .filter(|own| *own != "a9")
            .collect();
        let between = Does {
            over: Some(gap),
            ..Does::default()
        };
        let own = list.goes(&fewer, between.idle());
        assert_eq!(own.y("a6"), list.y("a6"), "{}", own.told());
        assert_eq!(own.y("B"), list.y("B") - 31.);
        // As far as it was scrolled, where that is less than what closes above the row.
        let list = List::new(&names(&all), 0.).scrolled(20.);
        let rests = list.goes(&without(&["c2", "c3"]), Does::at("c5").idle());
        assert_eq!([rests.lies.past, rests.y("c5")], [0., 4. + 2. * 31.]);
    }

    #[test]
    fn the_last_row_of_a_group_leaves_all_above_it_where_it_is() {
        // What follows is further from the row above it than another row of its group was.
        let names = [
            "@p", "A", "a", "a.1", "a.2", "b", "B", "c", "d", "@l", "C", "e",
        ];
        let list = List::laid(&names, 0., spaced);
        for (gone, next) in [("a.2", "b"), ("b", "B"), ("d", "@l")] {
            let left: Vec<&str> = names.into_iter().filter(|name| *name != gone).collect();
            let does = Does {
                at: Some(gone.into()),
                ..Does::acts(gone)
            };
            for does in [does, Does::acts(gone)] {
                let put = list.goes(&left, does);
                let (to, own) = (list.line(gone).unwrap(), put.line(next).unwrap());
                for name in &names[..to] {
                    assert_eq!(put.y(name), list.y(name), "{name} as {gone} went");
                }
                let alone = put.lines[own].top - put.lines[own - 1].top;
                assert_eq!(put.y(next), put.y(names[to - 1]) + alone);
            }
        }
    }

    #[test]
    fn what_is_put_away_holds_only_what_comes_under_the_pointer() {
        // The one chat of its folder, as another device has a folder further down stand first.
        let on = |list: &List, down: f32| Does {
            at: Some("x".into()),
            over: Some(list.y("x") + down),
            ..Does::acts("x")
        };
        let work = ["w1", "w2", "w3", "w4", "w5"];
        let from = [&["S", "x", "T", "W"][..], &work].concat();
        let list = List::laid(&from, 0., spaced);
        let to = [&["W"][..], &work, &["T"]].concat();
        // Beneath the folder that is next, which comes to where its own was.
        let none = list.goes(&to, on(&list, 1.));
        assert_eq!([none.lies.past, none.y("W")], [0., 4.]);
        assert!(!none.lies.has_room);
        // Nor where there is more to look at after that.
        let more = rows(12);
        let more = names(&more);
        let from = [&["S", "x", "T", "U"][..], &more, &["W", "w1"]].concat();
        let long = List::laid(&from, 0., spaced);
        let first = [&["W", "w1", "T", "U"][..], &more].concat();
        let none = long.goes(&first, on(&long, 0.5));
        assert_eq!([none.lies.past, none.y("W")], [0., 4.]);
        // Another device put it away: what is next to it stays while that leaves a list to look at.
        let left = list.goes(&to, Does::at("x"));
        assert!(left.flow().blank(&left.lies, VIEW) <= VIEW.height / 2.);
        // The first chat of a folder, which goes below another without it, or below two: the next of
        // its own comes there.
        let from = [&["S", "x", "s", "T", "t", "U", "u"][..], &more].concat();
        let list = List::laid(&from, 0., spaced);
        for to in [
            ["T", "t", "S", "s", "U", "u"],
            ["T", "t", "U", "u", "S", "s"],
        ] {
            let put = list.goes(&[&to[..], &more].concat(), on(&list, 13.));
            assert_eq!(put.y("s"), list.y("x"), "{to:?}");
        }
    }

    #[test]
    fn a_folder_that_goes_takes_no_list_along_that_shows_more_of_others() {
        let many = rows(20);
        let many = names(&many);
        let from = [&["A"][..], &many, &["B", "x", "y", "C", "z"]].concat();
        let to = [&["B", "y", "x", "A"][..], &many, &["C", "z"]].concat();
        // The pointer is on the folder, or on a row of it, near the end of what shows.
        let list = List::laid(&from, 0., spaced);
        let list = list.scrolled(
            list.line("C")
                .map(|line| list.lines[line].top - 270.)
                .unwrap(),
        );
        for at in ["B", "x"] {
            let used = list.goes(&to, Does::at(at));
            for still in ["c14", "c20", "C"] {
                assert_eq!(
                    used.y(still),
                    list.y(still),
                    "{still} with {at} under the pointer"
                );
            }
            assert!(used.y("B") < 0., "it is atop");
        }
        // At the list's beginning too, where most of what shows would be blank for it.
        let few = [&["A"][..], &many[..7], &["B", "x", "y"]].concat();
        let used = [&["B", "y", "x", "A"][..], &many[..7]].concat();
        let list = List::laid(&few, 0., spaced).goes(&used, Does::at("B"));
        assert_eq!([list.y("B"), list.lies.past], [4., 0.]);
        assert!(!list.lies.has_room);
    }

    #[test]
    fn a_scrolled_list_stays_with_what_most_of_it_did() {
        let many = rows(20);
        let many = names(&many);
        let scrolled = |from: &[&str], top: &str, y: f32| {
            let list = List::laid(from, 0., spaced);
            list.scrolled(list.lines[list.line(top).unwrap()].top - y)
        };
        let is_still = |after: &List, list: &List, names: &[&str]| {
            for name in names {
                let (was, is) = (list.y(name), after.y(name));
                assert!((was - is).abs() < 0.01, "{name} went from {was} to {is}");
            }
        };
        // The folder that fills it goes above another, as one of its chats is used: what is under the
        // pointer stays, and so does the rest, but for what the chat passed above that.
        let from = [&["A", "a", "b", "B"][..], &many, &["C", "c"]].concat();
        let mut to = [&["B", "c15"][..], &many, &["A", "a", "b", "C", "c"]].concat();
        to.remove(to.iter().rposition(|name| *name == "c15").unwrap());
        let list = scrolled(&from, "B", 0.);
        let used = list.goes(&to, Does::at("c3"));
        is_still(&used, &list, &["c1", "c2", "c3", "c4", "c8"]);
        // The folder the pointer is on goes above the one before it: that takes the room it left, and
        // nothing else moves. So it is with one that goes below two, its first chat being deleted.
        let first = many[..10].to_vec();
        let from = [
            &["Z"][..],
            &first,
            &["S", "s", "t", "T", "u", "v", "W", "w", "x"],
        ]
        .concat();
        let list = scrolled(&from, "S", 90.);
        let to = [
            &["Z"][..],
            &first,
            &["T", "u", "v", "S", "s", "t", "W", "w", "x"],
        ]
        .concat();
        for at in ["T", "u"] {
            is_still(
                &list.goes(&to, Does::at(at)),
                &list,
                &["c9", "c10", "W", "w"],
            );
        }
        let to = [
            &["Z"][..],
            &first,
            &["T", "u", "v", "W", "w", "x", "S", "t"],
        ]
        .concat();
        let left = list.goes(&to, Does::at("t"));
        is_still(&left, &list, &["c9", "c10", "T", "u", "v", "W"]);
        // Nor does the list go along with one that goes atop it all, into blank room.
        let from = [
            &["S"][..],
            &many[..12],
            &["T", "t", "W", "w", "x", "y", "z"],
        ]
        .concat();
        let list = scrolled(&from, "T", 250.);
        let to = [
            &["T", "t", "S"][..],
            &many[..12],
            &["W", "w", "x", "y", "z"],
        ]
        .concat();
        let left = list.goes(&to, Does::at("T"));
        is_still(&left, &list, &["c6", "c9", "c12"]);
    }

    #[test]
    fn one_put_away_after_another_brings_nothing_down() {
        // At the end of the list, always at the same place.
        let all = rows(40);
        let mut left = names(&all);
        let mut list = List::laid(&left, 0., spaced);
        list = list.scrolled(list.height);
        let own = list.seen().into_iter().find(|seen| seen.y > 60.).unwrap();
        let first = own.line;
        while left.len() > first {
            let name = left[first];
            assert_eq!(list.y(name), own.y);
            left.remove(first);
            let does = Does {
                at: Some(name.into()),
                ..Does::acts(name)
            };
            let put = list.goes(&left, does);
            for above in &left[first - 2..first] {
                assert_eq!(put.y(above), list.y(above), "{above} as {name} went");
            }
            list = put;
        }
        // Once they left there is a list to look at again.
        assert!(list.flow().blank(&list.lies, VIEW) > 200.);
        let away = list.left();
        assert_eq!(away.lies.past, away.height - VIEW.height);
    }

    #[test]
    fn a_folder_that_goes_above_another_is_all_that_moves_for_it() {
        let names = ["A", "a", "b", "B", "c", "d", "C", "e"];
        let list = List::laid(&names, 0., spaced);
        let to = ["B", "c", "d", "A", "a", "b", "C", "e"];
        for does in [Does::at("B"), Does::at("d"), Does::default()] {
            let moved = list.goes(&to, does);
            assert_eq!(
                [moved.y("B"), moved.y("C"), moved.y("e")],
                [4., list.y("C"), list.y("e")]
            );
        }
    }

    #[test]
    fn a_row_its_reader_pins_takes_no_other_along() {
        let all = rows(40);
        let pinned = |list: &List, row: &str| {
            let to = atop(row, &names(&all));
            list.goes(&to, Does::acts(row))
        };
        // The first in sight, out of sight from there: the next is in its place.
        let list = List::new(&names(&all), 225.);
        assert_eq!(list.names[list.seen()[0].line], "c8");
        let put = pinned(&list, "c8");
        assert_eq!(put.y("c9"), list.y("c8"));
        assert_eq!(put.y("c12"), list.y("c11"));
        // One further down, with those above it where they are.
        let put = pinned(&list, "c12");
        assert_eq!(put.y("c9"), list.y("c9"));
        assert_eq!(put.y("c13"), list.y("c12"));
        // One with more under it than there are rows above it.
        let mut with = names(&all);
        with.splice(10..10, ["c10.1", "c10.2", "c10.3"]);
        let list = List::new(&with, 260.);
        assert_eq!(list.names[list.seen()[0].line], "c9");
        let mut to = vec!["c10", "c10.1", "c10.2", "c10.3"];
        to.extend(names(&all).into_iter().filter(|name| *name != "c10"));
        let put = list.goes(&to, Does::acts("c10"));
        assert_eq!(put.y("c9"), list.y("c9"));
        assert_eq!(put.y("c11"), list.y("c10"));
        // At the beginning those it passes go down, and room there is takes it.
        let list = List::new(&["a", "a.1", "a.2", "b", "c", "d", "e"], 0.);
        let left = list.now(&["a", "b", "c", "d", "e"]);
        let put = left.goes(&["d", "a", "b", "c", "e"], Does::acts("d"));
        assert_eq!([put.y("d"), put.y("a")], [4., 35.]);
        assert_eq!([put.y("b"), put.y("c")], [list.y("b"), list.y("c")]);
        assert_eq!(put.y("e"), list.y("d"));
    }

    #[test]
    fn a_row_its_reader_snoozes_goes_atop_and_takes_no_other_along() {
        let few = ["!", "x", "@a", "A", "a", "b", "c", "B", "d"];
        let to = ["!", "b", "x", "@a", "A", "a", "c", "B", "d"];
        // From the beginning those it passes go down, and none that is beneath it.
        let list = List::laid(&few, 0., spaced);
        let put = list.goes(&to, Does::acts("b"));
        assert_eq!([put.y("!"), put.y("b")], [list.y("!"), list.y("x")]);
        assert_eq!(put.y("a"), list.y("b"));
        assert_eq!([put.y("c"), put.y("d")], [list.y("c"), list.y("d")]);
        assert!(!put.lies.has_room);
        // Woken, it leaves its place there to the next.
        let back = put.goes(&few, Does::acts("b"));
        assert_eq!(back.y("x"), put.y("b"));
        assert_eq!([back.y("b"), back.y("c")], [list.y("b"), list.y("c")]);
        // Folded, they leave no room, and nor does their heading as the last of them is woken.
        let folded = put.goes(&["!", "@a", "A", "a"], Does::folds("!"));
        assert_eq!(folded.y("@a"), put.y("b") + 13.);
        assert!(!folded.lies.has_room);
        let last = List::laid(&["!", "x", "@a", "A", "a"], 0., spaced);
        let woken = last.goes(&["@a", "A", "x", "a"], Does::acts("x"));
        assert_eq!([woken.y("@a"), woken.y("a")], [4., last.y("a") - 50.]);
        // Scrolled, the next comes in its place and the heading of the first there is, out of sight, moves
        // none.
        let all = rows(40);
        let all = [&["@a", "A"][..], &names(&all)].concat();
        let list = List::laid(&all, 0., spaced).scrolled(260.);
        let row = list.names[list.seen()[3].line].clone();
        let next = list.names[list.seen()[4].line].clone();
        let above = list.names[list.seen()[2].line].clone();
        let others = all.iter().copied().filter(|name| *name != row);
        let to: Vec<&str> = ["!", &row].into_iter().chain(others).collect();
        let put = list.goes(&to, Does::acts(&row));
        assert_eq!(
            [put.y(&above), put.y(&next)],
            [list.y(&above), list.y(&row)]
        );
        // By itself, as another device has it, it leaves its room.
        let left = list.now(&to);
        left.stands(&list, &[&row]);
    }

    #[test]
    fn snoozed_rows_of_a_project_close_up_among_themselves() {
        // Of two projects, the second of which begins with c1.
        let all = ["!", "c3", "c6", "c9", "c1", "c4", "@a", "A", "a"];
        let without = |row: &str| -> Vec<&str> {
            let others = all.iter().copied();
            others.filter(|own| *own != row).collect()
        };
        let list = List::laid(&all, 0., spaced);
        assert_eq!(list.y("c1") - list.y("c9"), 30. + 11.);
        // The next of it comes where the first was, and nothing above goes.
        let first = list.goes(&without("c1"), Does::acts("c1"));
        assert_eq!(first.y("c4"), list.y("c1"));
        assert_eq!(first.y("c9"), list.y("c9"));
        // With the last of one the next begins, as far from those above as it has to be.
        let last = list.goes(&without("c9"), Does::acts("c9"));
        assert_eq!(last.y("c6"), list.y("c6"));
        assert_eq!(last.y("c1"), list.y("c9") + 10.);
        // By itself, as another device has it, each leaves its room.
        for row in ["c1", "c9", "c3"] {
            list.now(&without(row)).stands(&list, &[]);
        }
    }

    #[test]
    fn what_its_reader_folds_stays_as_the_rest_closes_up_to_it() {
        let list = List::new(&["A", "a", "b", "c", "d", "B", "e", "f"], 0.);
        let left = list.now(&["A", "a", "c", "B", "e", "f"]);
        left.stands(&list, &[]);
        let folded = left.goes(&["A", "B", "e", "f"], Does::folds("A"));
        assert_eq!([folded.y("A"), folded.y("B")], [4., 35.]);
        assert!(!folded.lies.has_room);
        let unfolded = folded.goes(&["A", "a", "c", "B", "e", "f"], Does::folds("A"));
        assert_eq!([unfolded.y("A"), unfolded.y("B")], [4., 97.]);
        // Whatever comes above it meanwhile.
        let more = list.goes(&["A", "z", "a", "b", "c", "d", "B"], Does::folds("B"));
        assert_eq!(more.y("B"), list.y("B"));
        // Scrolled, it stays too, though what it pushes is more than what is above it.
        let all = rows(30);
        let rest = names(&all);
        let with = [&["A", "B", "b"][..], &rest].concat();
        let list = List::new(&with, 10.);
        let open = [&["A", "a", "B", "b"][..], &rest].concat();
        let unfolded = list.goes(&open, Does::folds("A"));
        assert_eq!(unfolded.y("A"), list.y("A"));
        assert_eq!(unfolded.y("c1"), list.y("c1") + 31.);
    }

    #[test]
    fn a_list_never_shows_more_room_than_lines() {
        // All that shows leaves: what is above comes down to there, else what is below comes up.
        let mut all = vec!["a"];
        let run: Vec<String> = (1..=12).map(|at| format!("a.{at}")).collect();
        let rest = rows(20);
        let before = [&["a"][..], &names(&run), &names(&rest)].concat();
        all.extend(names(&rest));
        let shows = |list: &List| list.seen().len() > 7 && !list.lies.has_room;
        assert!(shows(&List::new(&before, 0.).now(&all)));
        assert!(shows(&List::new(&before, 40.).now(&all)));
        let first = [&names(&run)[..], &names(&rest)].concat();
        assert!(shows(&List::new(&first, 0.).now(&names(&rest))));
        assert!(shows(&List::new(&first, 10.).now(&names(&rest))));
        // Scrolled, the next comes where the first was, whatever else came above it meanwhile.
        let all = rows(40);
        let list = List::new(&names(&all), 283.);
        assert_eq!(list.names[list.seen()[0].line], "c10");
        let mut fewer = names(&all);
        fewer.splice(9..25, []);
        fewer.splice(2..2, ["c2.1", "c2.2"]);
        let after = list.now(&fewer);
        assert_eq!(after.y("c26"), list.y("c10"));
        // And at its end what is above comes down.
        let all = rows(30);
        let list = List::new(&names(&all), 30. * 31. + 11. - VIEW.height);
        let after = list.now(&names(&all[..22]));
        assert_eq!(after.lies.past, 22. * 31. + 11. - VIEW.height);
        assert!(!after.lies.has_end);
        // The one its reader folds stays all the same.
        let before = [&["A"][..], &names(&all)].concat();
        let list = List::new(&before, 0.).goes(&["A"], Does::folds("A"));
        assert_eq!(list.y("A"), 4.);
    }

    // ---- Whatever happens to it --------------------------------------------------------------------

    /// A row and what lies under it.
    type Row = (String, Vec<String>);

    #[derive(Clone, Debug)]
    struct Folder {
        name: String,
        computer: usize,
        is_folded: bool,
        rows: Vec<Row>,
    }

    /// The folders of a sidebar in their order, each computer standing by its first, the computers
    /// folded away. Atop them all is the box of the cards, as in Chats, or else the snoozed rows by project,
    /// which fold away too, as in History.
    #[derive(Clone, Debug, Default)]
    struct Many {
        has_cards: bool,
        cards: Vec<String>,
        folders: Vec<Folder>,
        folded: Vec<usize>,
        snoozed: Vec<Row>,
        is_shut: bool,
        named: usize,
    }

    impl Many {
        /// A list of so many rows, some with others under them.
        fn new(rows: usize, chance: &mut Chance) -> Self {
            let mut many = Self {
                has_cards: chance.below(2) == 0,
                ..Self::default()
            };
            for _ in 0..rows {
                let folder = many.comes(chance);
                if chance.below(4) == 0 {
                    let row = &mut many.folders[folder].rows[0];
                    let under = (1..=1 + chance.below(3)).map(|at| format!("{}.0{at}", row.0));
                    row.1.extend(under);
                }
            }
            many
        }

        /// A row comes atop those of a folder, which it answers: one that stays where it is, a new one
        /// after the others, or one that is back in its place among them.
        fn comes(&mut self, chance: &mut Chance) -> usize {
            let row = (self.name("c"), Vec::new());
            let is_new =
                self.folders.is_empty() || (self.folders.len() < 7 && chance.below(3) == 0);
            let at = match is_new && chance.below(2) == 0 {
                true => self.folders.len(),
                false => chance.below(self.folders.len()),
            };
            if is_new {
                let folder = Folder {
                    name: self.name("F"),
                    computer: chance.below(3),
                    is_folded: false,
                    rows: Vec::new(),
                };
                self.folders.insert(at, folder);
            }
            self.folders[at].rows.insert(0, row);
            at
        }

        fn name(&mut self, kind: &str) -> String {
            self.named += 1;
            format!("{kind}{}", self.named)
        }

        fn names(&self) -> Vec<String> {
            let mut computers: Vec<usize> = Vec::new();
            for folder in &self.folders {
                if !computers.contains(&folder.computer) {
                    computers.push(folder.computer);
                }
            }
            let mut names = Vec::new();
            names.extend((!self.cards.is_empty()).then(|| format!("={}", self.cards.join(" "))));
            names.extend((!self.snoozed.is_empty()).then(|| "!".to_owned()));
            let snoozed = self.snoozed.iter().filter(|_| !self.is_shut);
            names.extend(
                snoozed.flat_map(|(row, under)| std::iter::once(row).chain(under).cloned()),
            );
            for computer in computers {
                names.push(format!("@{computer}"));
                let own = self.folders.iter().filter(|own| own.computer == computer);
                for folder in own.filter(|_| !self.folded.contains(&computer)) {
                    names.push(folder.name.clone());
                    let rows = folder.rows.iter().filter(|_| !folder.is_folded);
                    names.extend(
                        rows.flat_map(|(row, under)| std::iter::once(row).chain(under).cloned()),
                    );
                }
            }
            names
        }

        /// A place among the rows.
        fn row(&self, chance: &mut Chance) -> Option<(usize, usize)> {
            let folder = chance.below(self.folders.len());
            let rows = self.folders.get(folder)?.rows.len();
            Some((folder, chance.below(rows)))
        }

        fn take(&mut self, (folder, row): (usize, usize)) -> Row {
            let row = self.folders[folder].rows.remove(row);
            if self.folders[folder].rows.is_empty() {
                self.folders.remove(folder);
            }
            row
        }

        /// One thing that happens, and what its reader did for it.
        fn step(&mut self, chance: &mut Chance) -> Does {
            let mut does = Does::default();
            // As many come as leave.
            let kind = chance.below(16);
            // A card comes, by itself or as its reader takes back what they did, or goes for them or by itself.
            if self.has_cards && kind > 11 {
                if self.cards.is_empty() || chance.below(5) < 2 {
                    let card = self.name("k");
                    does.acts
                        .extend((chance.below(3) == 0).then(|| card.clone()));
                    self.cards.insert(chance.below(self.cards.len() + 1), card);
                } else {
                    let card = self.cards.remove(chance.below(self.cards.len()));
                    does.acts.extend((kind < 15).then_some(card));
                }
                return does;
            }
            let Some(at) = self.row(chance).filter(|_| kind > 1) else {
                self.comes(chance);
                return does;
            };
            let named = self.folders[at.0].rows[at.1].0.clone();
            match kind {
                // It is used again, or is first of its folder for what its user did.
                2 | 3 => {
                    let rows = &mut self.folders[at.0].rows;
                    let row = rows.remove(at.1);
                    rows.insert(0, row);
                    does.acts.extend((kind == 2).then_some(named));
                }
                // Another device has its folder stand elsewhere.
                4 => {
                    let folder = self.folders.remove(at.0);
                    let to = chance.below(self.folders.len() + 1);
                    self.folders.insert(to, folder);
                }
                // One works for it, or is done.
                5 | 6 => {
                    let name = self.name(&format!("{named}."));
                    self.folders[at.0].rows[at.1].1.push(name);
                }
                7 | 8 => {
                    let under = &mut self.folders[at.0].rows[at.1].1;
                    if !under.is_empty() {
                        let gone = under.remove(chance.below(under.len()));
                        does.acts.extend((chance.below(4) == 0).then_some(gone));
                    }
                }
                // It leaves, for which its folder may go below the next: it was the first one there.
                9 | 10 => {
                    let folders = self.folders.len();
                    self.take(at);
                    let is_there = self.folders.len() == folders;
                    if is_there && at.0 + 1 < folders && chance.below(6) == 0 {
                        self.folders.swap(at.0, at.0 + 1);
                    }
                    does.acts.extend((kind == 9).then_some(named));
                }
                // It goes to another folder.
                11 => {
                    let computer = self.folders[at.0].computer;
                    let row = self.take(at);
                    if self.folders.is_empty() {
                        self.folders.push(Folder {
                            name: "F0".into(),
                            computer,
                            is_folded: false,
                            rows: vec![row],
                        });
                    } else {
                        let folder = chance.below(self.folders.len());
                        let rows = &mut self.folders[folder].rows;
                        rows.insert(chance.below(rows.len() + 1), row);
                    }
                }
                // It is snoozed, and one that was is no more, by its reader or elsewhere.
                12 | 13 => {
                    let row = self.take(at);
                    // The first of its project.
                    let own = |row: &Row| project(&row.0);
                    let before = |other: &&Row| own(other) < own(&row);
                    let to = self.snoozed.iter().take_while(before).count();
                    self.snoozed.insert(to, row);
                    does.acts.extend((kind == 12).then_some(named));
                }
                14 if !self.snoozed.is_empty() => {
                    let row = self.snoozed.remove(chance.below(self.snoozed.len()));
                    does.acts
                        .extend((chance.below(2) == 0).then(|| row.0.clone()));
                    let rows = &mut self.folders[at.0].rows;
                    rows.insert(chance.below(rows.len() + 1), row);
                }
                _ if !self.snoozed.is_empty() && chance.below(6) == 0 => {
                    self.is_shut = !self.is_shut;
                    does.folds.push("!".into());
                }
                _ if chance.below(4) == 0 => {
                    let computer = self.folders[at.0].computer;
                    let folded = self.folded.iter().position(|own| *own == computer);
                    match folded {
                        Some(at) => _ = self.folded.remove(at),
                        None => self.folded.push(computer),
                    }
                    does.folds.push(format!("@{computer}"));
                }
                _ => {
                    let folder = &mut self.folders[at.0];
                    folder.is_folded = !folder.is_folded;
                    does.folds.push(folder.name.clone());
                }
            }
            does
        }
    }

    #[test]
    fn whatever_happens_the_list_holds() {
        let times = happens(0x2545_f491_4f6c_dd1d, 900);
        // What seldom happens shows nothing.
        let kinds = [
            "at", "beside", "left", "alone", "other", "taken", "put away", "folded", "cut",
            "rests", "idle", "idle at",
        ];
        let few = kinds
            .iter()
            .filter(|kind| times.get(**kind).is_none_or(|times| *times < 50));
        assert_eq!(few.count(), 0, "{times:?}");
    }

    #[test]
    #[ignore = "takes a minute"]
    fn whatever_happens_the_list_holds_for_long() {
        std::thread::scope(|all| {
            for part in 0..8 {
                all.spawn(move || {
                    for seed in 1..=25 {
                        let seed: u64 = part * 25 + seed;
                        happens(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15), 300);
                    }
                });
            }
        });
    }

    /// Has things happen to so many lists, and answers how often what did.
    fn happens(seed: u64, lists: usize) -> HashMap<&'static str, usize> {
        let mut chance = Chance(seed);
        let mut times: HashMap<&str, usize> = HashMap::new();
        for round in 0..lists {
            let count = 2 + chance.below(60);
            let mut many = Many::new(count, &mut chance);
            let mut list = List::laid(&names(&many.names()), 0., spaced);
            list.view.scale = [1., 1.25, 1.5][round % 3];
            list = list.scrolled(0.);
            for _ in 0..40 {
                // Its reader scrolls, or goes elsewhere.
                match chance.below(6) {
                    0 | 1 => {
                        list = list.scrolled(chance.below(list.lies.height as usize) as f32);
                    }
                    2 => {
                        let stays = list.flow().first(&list.seen());
                        let left = list.left();
                        check_closed(&list, &left, stays, None);
                        list = left;
                    }
                    3 => {
                        let seen = list.seen().into_iter().filter(|seen| !list.is_out(seen));
                        let seen: Vec<Seen> = seen.collect();
                        if let Some(own) = seen.get(chance.below(seen.len())) {
                            let rests = list.rests(&list.names[own.line]);
                            let stays = Stays::Line(own.line, own.y);
                            check_closed(&list, &rests, stays, Some(own.y + 13.));
                            list = rests;
                            *times.entry("rests").or_default() += 1;
                        }
                    }
                    _ => {}
                }
                let mut next = many.clone();
                let mut does = next.step(&mut chance);
                does.is_idle = chance.below(3) == 0;
                // What they do to a row they mostly do with the pointer on it.
                let acts = does.acts.first().filter(|_| chance.below(3) > 0);
                let acts = acts.filter(|acts| {
                    let own = list.seen().into_iter().filter(|seen| !list.is_out(seen));
                    let mut own = own.map(|seen| &list.names[seen.line]);
                    own.any(|name| name == *acts)
                });
                let acts = acts.cloned();
                if next.names().is_empty() {
                    continue;
                }
                if acts.is_some() {
                    does.at = acts;
                } else if chance.below(3) == 0 {
                    let over = chance.below(300) as f32 + 0.5;
                    let mut seen = list.seen().into_iter();
                    let on = seen.find(|seen| {
                        let down = over - seen.y;
                        (0. ..list.lines[seen.line].height).contains(&down)
                    });
                    does.at = on.map(|on| list.names[on.line].clone());
                    let is_at_none = does.is_idle || over < list.ends();
                    does.over = (does.at.is_none() && is_at_none).then_some(over);
                    does.is_keyed = does.is_idle && does.at.is_some() && chance.below(4) == 0;
                }
                let to = next.names();
                let (after, sure, is_alone) = list.goes_so(&names(&to), does.clone());
                let kind = match does.is_idle {
                    true => check_idle(&list, &after, &does),
                    false => check(&list, &after, &does, sure, is_alone),
                };
                *times.entry(kind).or_default() += 1;
                (many, list) = (next, after);
            }
        }
        times
    }

    /// Whether `after` is as it should be for whoever does nothing in the list, by what happened `before`:
    /// what they rest at stays, unless that went elsewhere, or else the first in sight that did not.
    fn check_idle(before: &List, after: &List, does: &Does) -> &'static str {
        let changed = before.changed(&after.lines, &names(&after.names), does);
        let is_there = |seen: &Seen| {
            let went = changed.taken[seen.line] || changed.with[seen.line].is_some();
            changed.now[seen.line].is_some() && !went && !before.is_out(seen)
        };
        let acts = |seen: &Seen| {
            let line = seen.line;
            let acts = changed.taken[line] || changed.folded[line] || changed.cut[line];
            acts && !before.is_out(seen)
        };
        let seen = before.seen();
        let own = does.at.as_ref().and_then(|at| before.line(at));
        let own = own.and_then(|own| seen.iter().find(|seen| seen.line == own));
        let is_by_itself = !seen.iter().any(acts);
        let own = own.filter(|own| is_by_itself && is_there(own));
        // With nobody at any the first does, but what most of what shows went along with takes the list along,
        // and the one they are at with it.
        let first = seen.iter().find(|seen| is_there(seen));
        let along = changed.most(seen.iter().filter(|seen| !before.is_out(seen)));
        let first = first.filter(|_| along.is_none());
        let stays = own.or(first).filter(|_| is_by_itself);
        let place = |seen: &Seen| Stays::Line(changed.now[seen.line].unwrap(), seen.y);
        let stays = match before.begins {
            true => Some(Stays::Beginning),
            false => stays.map(place),
        };
        let at = does.at.as_ref().map(|at| before.y(at) + 13.);
        let pointer = does.over.or(at).filter(|_| !does.is_keyed);
        match stays {
            Some(stays) => check_closed(before, after, stays, pointer),
            None => check_lines(before, after, pointer),
        }
        if own.is_some() { "idle at" } else { "idle" }
    }

    /// Whether `after` is the list `before` with no room among its lines, from its beginning if its reader was
    /// there, and else around what `stays` as far as the list goes on.
    fn check_closed(before: &List, after: &List, stays: Stays, pointer: Option<f32>) {
        check_lines(before, after, pointer);
        let what = || format!("{stays:?}\n{}\n{}", before.told(), after.told());
        let (lies, view) = (&after.lies, after.view);
        let fits = after.height <= view.height + HAIR;
        let Stays::Line(line, y) = stays.filter_line(before.begins || fits) else {
            assert_eq!(lies.past, 0., "it is not at its beginning: {}", what());
            return;
        };
        let by = lies.tops[line] - lies.past - y;
        let is_still = by.abs() < 0.01;
        let is_at_end = lies.past > after.height - view.height - 0.99;
        // Where the list goes on no further above it that goes up, and else it comes down with the end.
        let may_move = (lies.past <= 0. && by < 0.01) || (is_at_end && by > -0.99);
        assert!(is_still || may_move, "it moved by {by}: {}", what());
        // The end kept it where the pointer is at a line then, unless too much of the view was blank for that.
        if is_still || lies.past <= 0. {
            return;
        }
        let is_at = pointer.is_some_and(|y| after.is_at(y + by, -HAIR));
        let blank = view.height - (after.ends() - by) - after.beneath();
        assert!(!is_at || blank > view.height / 2., "{blank}: {}", what());
    }

    /// Whether the lines of `after` follow one another alone, and no room is left but at its end for the line the
    /// `pointer` is at: nothing has it closed up again.
    fn check_lines(before: &List, after: &List, pointer: Option<f32>) {
        let what = || format!("{}\n{}", before.told(), after.told());
        let lies = &after.lies;
        let room = after.room();
        let is_alone = room.iter().all(|room| room.abs() < 0.1);
        assert!(is_alone, "room is left: {}", what());
        // By less than a pixel of the display, where what stays is between two.
        let first = lies.tops[0] - after.lines[0].top;
        let is_first = (0. ..0.99).contains(&first) && (first < 0.01 || lies.past > 0.);
        assert!(is_first, "it begins {first} further down: {}", what());
        let blank = after.flow().blank(lies, after.view);
        assert!(blank <= after.view.height / 2., "it is bare: {}", what());
        let is_at = pointer.is_some_and(|y| after.is_at(y, HAIR));
        assert!(is_at || !lies.has_end, "it ends too early: {}", what());
        let is_whole = after.begins || after.flow().fits(after.view);
        assert!(!is_whole || lies.past <= HAIR, "it has gone up: {}", what());
        let reach = (lies.height - after.view.height).max(0.);
        assert!(lies.past < reach + 0.99, "it is past its end: {}", what());
    }

    impl Stays {
        /// Its line, or the beginning where that is what counts.
        fn filter_line(self, begins: bool) -> Self {
            if begins { Self::Beginning } else { self }
        }
    }

    /// Whether `after` is as it should be, by what happened `before`: answers what that was. `sure` is
    /// what stayed for its reader, and all room may have closed for being too much.
    fn check(
        before: &List,
        after: &List,
        does: &Does,
        sure: Option<Seen>,
        is_alone: bool,
    ) -> &'static str {
        let what = || {
            let begins = before.begins;
            format!("{does:?}, {begins}\n{}\n{}", before.told(), after.told())
        };
        let (flow, lies, view) = (after.flow(), &after.lies, before.view);
        let least = |line: usize| flow.lines[line].top - flow.lines[line - 1].top - 2. * HAIR;
        let tops = &lies.tops;
        let fits = (1..tops.len()).all(|line| tops[line] - tops[line - 1] >= least(line));
        assert!(fits, "lines lie over one another: {}", what());
        let height = (lies.height * view.scale).round() / view.scale;
        let reach = (height - view.height).max(0.);
        assert!(lies.past <= reach + 0.01, "it is past its end: {}", what());
        let blank = flow.blank(lies, view);
        assert!(blank < view.height, "it is bare: {}", what());
        if is_alone {
            assert!(!lies.has_room && !lies.has_end, "room is left: {}", what());
            return "alone";
        }
        let changed = before.changed(&after.lines, &names(&after.names), does);
        let seen = before.seen();
        let shows = |seen: &&Seen| !before.is_out(seen);
        let y = |line: usize| tops[line] - lies.past;
        let is_still = |seen: &Seen| {
            let now = changed.now[seen.line];
            now.is_none_or(|now| (y(now) - seen.y).abs() < 0.12)
        };
        let begins = before.begins && before.lies.past <= HAIR;
        let goes = |line: usize| changed.with[line].is_some();
        let went = |line: usize| changed.now[line].is_some() && goes(line);
        let some_went = (0..before.names.len()).any(went);
        // With the first that is snoozed comes their heading, which shows where the list begins.
        let is_led = |list: &List| list.names[0] == "!";
        let came_atop = begins && is_led(after) && !is_led(before);
        // The lines that went nowhere, whether others passed them or not.
        let is_quiet = |seen: &&Seen| changed.now[seen.line].is_some() && !goes(seen.line);
        let quiet: Vec<&Seen> = seen.iter().filter(shows).filter(is_quiet).collect();
        let is_under = |seen: &Seen| before.lines[seen.line].line.is_under();
        let rows = quiet.iter().copied().filter(|seen| !is_under(seen));
        let rows: Vec<&Seen> = rows.collect();
        // The box of the cards its reader took one from stays, and what follows is right beneath it.
        let cut = seen
            .iter()
            .filter(shows)
            .find(|seen| changed.cut[seen.line]);
        if let Some(cut) = cut {
            let line = changed.now[cut.line].unwrap();
            assert!(is_still(cut), "its box moved: {}", what());
            let room = after.room().get(line).copied().unwrap_or(0.);
            assert!(room < 0.1, "room is left beneath its box: {}", what());
            return "cut";
        }
        let acts = |seen: &&&Seen| changed.taken[seen.line] || changed.folded[seen.line];
        if let Some(act) = seen.iter().filter(shows).find(|seen| acts(&seen)) {
            if changed.folded[act.line] {
                let above = quiet.iter().filter(|seen| seen.line <= act.line);
                let still = above.copied().all(is_still);
                assert!(still, "it folded elsewhere: {}", what());
                return "folded";
            }
            if !does.folds.is_empty() {
                // By a heading that does not show.
                return "other";
            }
            // One put away has all above it stay, and the next in its place, or as near to that as it is
            // to the line above it alone. For the pointer that was on it that is so too where its
            // folder went below another.
            let is_at = does.at.as_ref() == Some(&before.names[act.line]);
            let is_away = changed.now[act.line].is_none();
            let mut above = None;
            for own in quiet.iter().filter(|_| is_away) {
                let now = changed.now[own.line].unwrap();
                if own.line < act.line {
                    let may_move = some_went || came_atop;
                    assert!(may_move || is_still(own), "it moved above: {}", what());
                    above = Some(now);
                    continue;
                }
                let alone = |above: usize| y(above) + flow.lines[now].top - flow.lines[above].top;
                let to = above.map_or(act.y, |above| act.y.max(alone(above)));
                // The pointer is where the middle of the one put away was.
                let comes = (to..to + flow.lines[now].height).contains(&(act.y + 13.));
                // What was next may have gone elsewhere, and left its room as well.
                let is_next = !came_atop && !(act.line..own.line).any(went);
                if is_next && !is_under(own) && (!some_went || (is_at && comes)) {
                    let away = (y(now) - to).abs();
                    assert!(away < 0.12, "the next is {away} from {to}: {}", what());
                }
                break;
            }
            return if is_at && is_away {
                "put away"
            } else {
                "taken"
            };
        }
        // What is under the pointer stays, unless it went elsewhere, and else what is beside it.
        let is_held = sure.as_ref().is_none_or(is_still);
        assert!(is_held, "{sure:?} moved: {}", what());
        if let Some(at) = &does.at {
            let on = before.line(at).unwrap();
            let is_there = changed.now[on].is_some();
            let is_sure = sure.is_some_and(|sure| sure.line == on);
            assert!(
                is_sure || goes(on) || !is_there,
                "{at} was let go: {}",
                what()
            );
            return "at";
        }
        if does.over.is_some() {
            let is_sure = sure.is_some() || quiet.is_empty();
            assert!(is_sure, "nothing is held: {}", what());
            return "beside";
        }
        if begins {
            assert_eq!(lies.past, 0., "it left its beginning: {}", what());
        }
        // As few move as can: none for what only left, and no more than where nothing is held.
        let moved = rows.iter().filter(|seen| !is_still(seen)).count();
        let came = after.names.iter().any(|name| !before.names.contains(name));
        if !came && !some_went {
            assert_eq!(moved, 0, "it moved as some left: {}", what());
            return "left";
        }
        let first = quiet.first();
        let first = first.map(|seen| Stays::Line(changed.now[seen.line].unwrap(), seen.y));
        let stays = if begins {
            Some(Stays::Beginning)
        } else {
            first
        };
        let along = changed.most(seen.iter().filter(shows));
        if let Some(stays) = stays.filter(|_| begins || along.is_none()) {
            let plain = flow.place(stays, &[], view);
            let moved = |lies: &Lies| {
                let ways = quiet.iter().map(|seen| {
                    let now = changed.now[seen.line].unwrap();
                    (lies.tops[now] - lies.past - seen.y).abs()
                });
                ways.filter(|way| *way > 0.12).count()
            };
            let (moved, most) = (moved(lies), moved(&plain));
            assert!(moved <= most, "{moved} of {most}: {}", what());
        }
        "other"
    }
}
