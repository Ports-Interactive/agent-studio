//! Where the lines of the list lie while others come, leave and move, so that nothing its reader sees
//! moves that does not have to (.claude/rules/sidebar.md). Worked out from the lines as they follow one
//! another (`lines.rs`), in pixels below the top of the view. Which of them stay is changes.rs's to say.
//!
//! For whoever uses the list what leaves leaves blank room, and what comes takes such room first. Where
//! there is none, as few lines give way as can, away from what stays for sure. What lies under a row goes
//! along with it and closes up there: its room is after the last of it. Room out of sight is none. For
//! everybody else the lines follow one another alone, with no room at all.
use super::super::lines::Placed;
use std::cmp::Reverse;

/// Less than this is a rounding of the layout.
pub const HAIR: f32 = 0.05;

/// What stays where it is, whatever else gives way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stays {
    /// The list's beginning, at the top of the view.
    Beginning,
    /// This line, which begins so far below the top of the view.
    Line(usize, f32),
}

/// A line where its reader sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub line: usize,
    /// How far below the top of the view it begins.
    pub y: f32,
}

/// A line that stays where its reader sees it if it can, and how many there are with those that go
/// along with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kept {
    pub seen: Seen,
    pub lines: usize,
}

impl From<Seen> for Kept {
    fn from(seen: Seen) -> Self {
        Self { seen, lines: 1 }
    }
}

/// Lines that follow one another with no room between them but their own, and how high they are
/// together.
#[derive(Clone, Copy)]
pub struct Flow<'a> {
    pub lines: &'a [Placed],
    pub height: f32,
}

/// How the list lies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lies {
    /// Where each line begins, from the beginning of the list.
    pub tops: Vec<f32>,
    /// How high all of it is, with the blank room that keeps the view where it is at its end.
    pub height: f32,
    /// How far the view is past the list's beginning.
    pub past: f32,
    /// How high it is from its first line to its last, wherever the view is.
    pub length: f32,
    /// Room is left blank between its lines, or before the first.
    pub has_room: bool,
    /// Room is left blank at its end, which keeps the view where it is.
    pub has_end: bool,
}

/// The view the list shows in: how high it is, and how many pixels of the display one of its takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub height: f32,
    pub scale: f32,
}

impl View {
    /// `length` to the nearest pixel of the display, by which a view scrolls.
    fn snapped(self, length: f32) -> f32 {
        (length * self.scale).round() / self.scale
    }

    /// The first pixel of the display from `length` on.
    fn reached(self, length: f32) -> f32 {
        (length * self.scale - 0.01).ceil() / self.scale
    }
}

/// How far below its place among the lines alone one would have to be to stay where it is, and how
/// many do with it.
#[derive(Clone, Copy, Debug)]
struct Wants {
    line: usize,
    shift: f32,
    lines: usize,
}

/// Which of `wants`, one after another in the list, stay where they are: the most lines that can
/// together, as none is less far down than the one before it. `can` leaves out what cannot in any case.
fn holds(wants: &[Wants], can: impl Fn(&Wants) -> bool) -> Vec<bool> {
    // How many stay up to each with it, and which comes before it among them.
    let mut ways: Vec<Option<(usize, Option<usize>)>> = Vec::with_capacity(wants.len());
    for (at, own) in wants.iter().enumerate() {
        let way = can(own).then(|| {
            let fits = (0..at).filter(|before| wants[*before].shift <= own.shift + HAIR);
            let fits = fits.filter_map(|before| Some((ways[before]?.0, Reverse(before))));
            let before = fits.max();
            let lines = own.lines + before.map_or(0, |(lines, _)| lines);
            (lines, before.map(|(_, Reverse(before))| before))
        });
        ways.push(way);
    }
    let ends = (0..wants.len()).filter_map(|at| Some((ways[at]?.0, Reverse(at))));
    let mut next = ends.max().map(|(_, Reverse(at))| at);
    let mut holds = vec![false; wants.len()];
    while let Some(at) = next {
        holds[at] = true;
        next = ways[at].and_then(|(_, before)| before);
    }
    holds
}

impl Flow<'_> {
    /// Lays the lines out from what `stays`: each of `kept` where its reader sees it, as far as those
    /// can together, and every other right after the one before it. With none to keep no room is left
    /// among them.
    pub fn place(&self, stays: Stays, kept: &[Kept], view: View) -> Lies {
        let lines = self.lines;
        let Some(last) = lines.last() else {
            return Lies {
                height: self.height,
                length: self.height,
                ..Lies::default()
            };
        };
        let shifts = self.shifts(stays, kept);
        let begins = shifts[0];
        // As far as the view scrolls by whole pixels of the display.
        let past = match begins > -HAIR {
            true => 0.,
            false => view.reached(-begins),
        };
        let tidy = |shift: f32| match (shift + past).abs() < HAIR {
            true => 0.,
            false => shift + past,
        };
        let tops: Vec<f32> = (lines.iter().zip(&shifts))
            .map(|(placed, shift)| placed.top + tidy(*shift))
            .collect();
        let end = tops[tops.len() - 1] - past + self.height - last.top;
        let has_room =
            tops[0] > lines[0].top + HAIR && past <= 0. || shifts[shifts.len() - 1] - begins > HAIR;
        let has_end = past > 0. && end < view.height - HAIR;
        Lies {
            height: past + if has_end { view.height } else { end },
            length: end - begins.min(0.),
            tops,
            past,
            has_room,
            has_end,
        }
    }

    /// How far each line is below where the lines alone would have it. It never gets less from one to
    /// the next, and where it gets more there is room.
    fn shifts(&self, stays: Stays, kept: &[Kept]) -> Vec<f32> {
        let shift = |seen: Seen| seen.y - self.lines[seen.line].top;
        let mut wants: Vec<Wants> = kept
            .iter()
            .map(|Kept { seen, lines }| Wants {
                line: seen.line,
                shift: shift(*seen),
                lines: *lines,
            })
            .collect();
        let sure = match stays {
            Stays::Beginning => None,
            Stays::Line(line, y) => Some((line, shift(Seen { line, y }))),
        };
        if kept.is_empty() {
            return vec![sure.map_or(0., |(_, shift)| shift); self.lines.len()];
        }
        if let Some((line, shift)) = sure {
            let lines = 1;
            match wants.iter_mut().find(|wants| wants.line == line) {
                Some(own) => own.shift = shift,
                None => wants.push(Wants { line, shift, lines }),
            }
        }
        wants.sort_by_key(|wants| wants.line);
        let holds = holds(&wants, |wants| match sure {
            Some((line, shift)) if wants.line < line => wants.shift <= shift + HAIR,
            Some((_, shift)) => wants.shift >= shift - HAIR,
            // Nothing is above the list's beginning.
            None => wants.shift >= -HAIR,
        });
        // What gives way goes no further up than what stays below it has it.
        let mut most = f32::INFINITY;
        for (wants, holds) in wants.iter_mut().zip(&holds).rev() {
            if *holds {
                most = wants.shift;
            }
            wants.shift = wants.shift.min(most);
        }
        // What comes before the first that stays is right above it, or at the top of the view.
        let first = wants.iter().zip(&holds).find(|(_, holds)| **holds);
        let mut own = first.map_or(0., |(first, _)| first.shift.min(0.));
        let mut wants = wants.iter().peekable();
        let shifts = (0..self.lines.len()).map(|line| {
            if let Some(wants) = wants.next_if(|wants| wants.line == line)
                && wants.shift > own + HAIR
            {
                own = wants.shift;
            }
            own
        });
        shifts.collect()
    }

    /// The list that lies as `tops` says as its reader scrolled it, by whole pixels of the display, to
    /// `past` its beginning: all they see stays as they have it, and what room is out of sight closes.
    pub fn scrolled(&self, tops: &[f32], past: f32, view: View) -> Option<Lies> {
        let mut seen = in_sight(*self, tops, past, view);
        // At its beginning it has no part of a pixel before it, as it may have had further down.
        let above = tops.first()? - self.lines.first()?.top;
        if past <= HAIR && above < 1. / view.scale {
            seen.iter_mut().for_each(|seen| seen.y -= above);
        }
        let first = seen.first()?;
        let stays = Stays::Line(first.line, first.y);
        let kept: Vec<Kept> = seen.iter().map(|seen| (*seen).into()).collect();
        Some(self.place(stays, &kept, view))
    }

    /// From where the lines are laid out as the room left among them closes, where that is not their
    /// beginning: the first in sight.
    pub fn first(&self, seen: &[Seen]) -> Stays {
        // The one before it may only bound room that shows.
        let shows = |seen: &&Seen| seen.y + self.lines[seen.line].height > HAIR;
        let first = seen.iter().find(shows).or(seen.last());
        first.map_or(Stays::Beginning, |first| Stays::Line(first.line, first.y))
    }

    /// The lines with no room among them, for whoever does nothing in the list: what `stays` is where they
    /// have it to a part of a pixel, as far as the list goes on above it. Where it does not, or all of it
    /// shows from its beginning, it begins where the view does. Where it goes on no further beneath it ends
    /// where the view does, unless the `pointer`, so far below the top of the view, is at a line then: blank
    /// room at its end keeps that there, as long as it is no more than half of the view.
    pub fn closed_up(&self, stays: Stays, pointer: Option<f32>, view: View) -> Lies {
        let Stays::Line(line, y) = stays else {
            return self.alone(stays, view);
        };
        let begins = y > self.lines[line].top + HAIR;
        if begins || self.fits(view) {
            return self.alone(Stays::Beginning, view);
        }
        let lies = self.place(stays, &[], view);
        let keeps_line = pointer.is_some_and(|y| {
            let at = lies.past + y;
            let line = lies.tops.partition_point(|top| *top <= at).checked_sub(1);
            line.is_some_and(|line| at < lies.tops[line] + self.lines[line].height)
        });
        match lies.has_end && !(keeps_line && self.blank(&lies, view) <= view.height / 2.) {
            true => self.alone(stays, view),
            false => lies,
        }
    }

    /// Whether all of the lines show at the list's beginning, by whole pixels of the display as the view.
    pub fn fits(&self, view: View) -> bool {
        view.snapped(self.height) <= view.height + HAIR
    }

    /// The lines alone, with no room among them nor at their end, scrolled so that what `stays` is
    /// where it was as far as they reach.
    pub fn alone(&self, stays: Stays, view: View) -> Lies {
        let past = match stays {
            Stays::Beginning => 0.,
            Stays::Line(line, y) => view.snapped(self.lines[line].top - y),
        };
        let most = (view.snapped(self.height) - view.height).max(0.);
        Lies {
            tops: self.lines.iter().map(|placed| placed.top).collect(),
            height: self.height,
            past: past.clamp(0., most),
            length: self.height,
            has_room: false,
            has_end: false,
        }
    }

    /// How much of the view shows nothing but room that was left as the list `lies`, all of it where no
    /// line shows.
    pub fn blank(&self, lies: &Lies, view: View) -> f32 {
        let (top, bottom) = (lies.past, lies.past + view.height);
        let shows = |from: f32, to: f32| (to.min(bottom) - from.max(top)).max(0.);
        let lines = self.lines.iter().zip(&lies.tops);
        let (mut blank, mut is_bare, mut shift) = (0., true, 0.);
        for (placed, own) in lines {
            let by = own - placed.top;
            blank += shows(own - (by - shift), *own);
            is_bare &= shows(*own, own + placed.height) <= HAIR;
            shift = by;
        }
        if lies.has_end {
            blank += shows(self.height + shift, bottom);
        }
        if is_bare { view.height } else { blank }
    }
}

/// The lines of a list that lies as `tops` says which its reader sees `past` its beginning, with the
/// row above them and the line below where room between shows: that room stays as it is.
pub fn in_sight(flow: Flow, tops: &[f32], past: f32, view: View) -> Vec<Seen> {
    let lines = flow.lines;
    let bottom = |line: usize| tops[line] + lines[line].height;
    // The last that begins above the view may reach into it.
    let first = tops.partition_point(|top| *top <= past + HAIR);
    let reaches = first > 0 && bottom(first - 1) > past + HAIR;
    let first = first - usize::from(reaches);
    let last = tops.partition_point(|top| *top < past + view.height - HAIR);
    let last = last.max(first);
    let row_above = |line: usize| {
        let mut above = (0..line).rev();
        above.find(|above| !lines[*above].line.is_under())
    };
    let above = (first > 0 && first < lines.len())
        .then_some(first)
        .filter(|below| tops[*below] > past + HAIR && has_room(flow, tops, *below))
        .and_then(row_above);
    let below = (last > 0 && last < lines.len())
        .then_some(last)
        .filter(|below| {
            bottom(below - 1) < past + view.height - HAIR && has_room(flow, tops, *below)
        });
    let seen = above.into_iter().chain(first..last).chain(below);
    let seen = seen.map(|line| Seen {
        line,
        y: tops[line] - past,
    });
    seen.collect()
}

/// Whether room was left between the line and the one before it.
pub fn has_room(flow: Flow, tops: &[f32], line: usize) -> bool {
    let (Some(before), Some(own)) = (line.checked_sub(1), flow.lines.get(line)) else {
        return false;
    };
    tops[line] - tops[before] > own.top - flow.lines[before].top + HAIR
}

/// The most of the lines at `now`, in the order they were in, that are in that order still: the others
/// went elsewhere among them. Of as many, those that were first are, as what goes elsewhere by itself
/// goes up.
pub fn in_order(now: &[usize]) -> Vec<bool> {
    // From the last on, the line each begins the longest way to the end of the list from, by how long
    // that is, and the next on it: of as long ones the one that leaves the most before it.
    let mut begins: Vec<usize> = Vec::new();
    let mut next = vec![None; now.len()];
    for at in (0..now.len()).rev() {
        let longer = begins.partition_point(|begins| now[*begins] > now[at]);
        next[at] = longer.checked_sub(1).map(|longer| begins[longer]);
        match begins.get_mut(longer) {
            Some(begins) => *begins = at,
            None => begins.push(at),
        }
    }
    let mut stays = vec![false; now.len()];
    let mut at = begins.last().copied();
    while let Some(own) = at {
        stays[own] = true;
        at = next[own];
    }
    stays
}

/// How a line came into sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Came {
    /// It was in the list, out of sight.
    Aside,
    /// It came to the list.
    Anew,
    /// It came where one was that left, and shows in its place at once.
    Instead,
}

/// Lines on their way from where they showed to where they lie, and those that came, which fade in
/// meanwhile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slides {
    /// Lines by their places in the list, in that order, and how far from where they lie they set off.
    from: Vec<(usize, f32)>,
    /// Those that fade in, and how much of each showed as it set off, none of what came just now.
    fades: Vec<(usize, Option<f32>)>,
}

/// How far the line sets off that goes along with those of `from`: with the last of them that is not after it.
fn along(from: &[(usize, f32)], line: usize) -> f32 {
    let after = from.partition_point(|(known, _)| *known <= line);
    from[after.saturating_sub(1)].1
}

impl Slides {
    /// Those of a list whose reader sees `now` and saw what of it is in `before`, by the places the
    /// lines have now, in the order they had then. `came` tells how the others came into sight, and
    /// `shows` how much shows of one that was there, which may be fading in still.
    pub fn new(
        before: &[Seen],
        now: &[Seen],
        came: impl Fn(&Seen) -> Came,
        shows: impl Fn(usize) -> f32,
    ) -> Option<Self> {
        // How far each has to go, those that are out of sight by now left out.
        let ways: Vec<(usize, f32)> = (before.iter())
            .filter_map(|seen| {
                let lies = now.iter().find(|now| now.line == seen.line)?.y;
                let by = seen.y - lies;
                Some((seen.line, if by.abs() < HAIR { 0. } else { by }))
            })
            .collect();
        // What stays where it is is known for sure, then the most of the rest that passed none of that
        // nor of one another.
        let passes = |at: usize| {
            let others = ways.iter().enumerate().filter(|(_, (_, by))| *by == 0.);
            let mut others = others.map(|(other, (line, _))| (other < at, *line < ways[at].0));
            others.any(|(before, above)| before != above)
        };
        let rest = (0..ways.len()).filter(|at| ways[*at].1 != 0. && !passes(*at));
        let rest: Vec<(usize, f32)> = rest.map(|at| ways[at]).collect();
        let places: Vec<usize> = rest.iter().map(|(line, _)| *line).collect();
        let rest = rest.iter().zip(in_order(&places));
        let rest = rest.filter(|(_, stays)| *stays).map(|(way, _)| *way);
        let still = ways.iter().copied().filter(|(_, by)| *by == 0.);
        let mut from: Vec<(usize, f32)> = still.chain(rest).collect();
        from.sort_by_key(|(line, _)| *line);
        let (first, last) = (from.first()?.0, from.last()?.0);
        let goes_along = |line: usize| along(&from, line) != 0.;
        let was_seen = |line: usize| before.iter().any(|seen| seen.line == line);
        let is_known = |line: usize| from.iter().any(|(known, _)| *known == line);
        let fades = |seen: &Seen| {
            let line = seen.line;
            let is_fresh = match came(seen) {
                _ if is_known(line) => {
                    return Some(shows(line)).filter(|shows| *shows < 1.).map(Some);
                }
                // It passed those that are.
                _ if was_seen(line) => true,
                Came::Anew => true,
                // Nor would it be in the place of the other on its way there with those that move.
                Came::Instead => goes_along(line),
                // It comes in along with its neighbours, past either end of them.
                Came::Aside => (first..=last).contains(&line),
            };
            is_fresh.then_some(None)
        };
        let fades: Vec<(usize, Option<f32>)> = (now.iter())
            .filter_map(|seen| Some((seen.line, fades(seen)?)))
            .collect();
        let moves = from.iter().any(|(_, by)| *by != 0.) || !fades.is_empty();
        moves.then_some(Self { from, fades })
    }

    /// How much of the line showed as it set off, or none yet of one that came: nothing of a line that
    /// shows as it always does.
    pub fn fades(&self, line: usize) -> Option<Option<f32>> {
        let at = self.fades.binary_search_by_key(&line, |(line, _)| *line);
        at.ok().map(|at| self.fades[at].1)
    }

    /// How far from where it lies the line set off.
    pub fn set_off(&self, line: usize) -> f32 {
        if self.fades(line) == Some(None) {
            return 0.;
        }
        along(&self.from, line)
    }

    /// The furthest any of them set off.
    pub fn furthest(&self) -> f32 {
        let ways = self.from.iter().map(|(_, by)| by.abs());
        ways.fold(0., f32::max)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::sidebar::lines::Line;
    use std::rc::Rc;

    pub const VIEW: View = View {
        height: 300.,
        scale: 1.,
    };

    /// Whether both name the same line: the box of cards does so whatever cards are in it.
    pub fn is_same(one: &str, other: &str) -> bool {
        one == other || [one, other].iter().all(|name| name.starts_with('='))
    }

    /// The cards of the box `=x y`.
    pub fn cards(name: &str) -> Vec<&str> {
        let name = name.strip_prefix('=');
        name.map_or(Vec::new(), |cards| cards.split_whitespace().collect())
    }

    /// A line and how high it is: the box with the cards `=x y`, the computer `@a`, the snoozed ones `!`,
    /// the folder `A`, the row `a`, or `a.1` under it.
    fn line(name: &str) -> (Line, f32) {
        let id = name.to_owned().into();
        match name.as_bytes()[0] {
            b'=' => {
                let cards = cards(name).len() as f32;
                (Line::Backs(Rc::default()), 30. + 31. * cards + 6.)
            }
            b'@' => (Line::Section(0), 28.),
            b'!' => (Line::Snoozed, 30.),
            first if first.is_ascii_uppercase() => (Line::Folder(0, 0), 30.),
            _ if name.contains('.') => (Line::Started(id), 26.),
            _ => (Line::Draft(id), 30.),
        }
    }

    /// Which project a snoozed row is of, by the number in its name.
    pub fn project(name: &str) -> usize {
        let row = name.split('.').next().unwrap_or(name);
        let number = row.trim_start_matches(|own: char| !own.is_ascii_digit());
        number.parse::<usize>().unwrap_or(0) % 3
    }

    fn laid(names: &[&str], mut room: impl FnMut(&Line, &Line) -> f32) -> (Vec<Placed>, f32) {
        let mut lines: Vec<Placed> = Vec::new();
        for name in names {
            let (line, height) = line(name);
            let above = |before: &Placed| before.bottom() + room(&before.line, &line);
            let top = lines.last().map_or(4., above);
            lines.push(Placed { line, top, height });
        }
        let height = lines.last().map_or(4., Placed::bottom) + 8.;
        (lines, height)
    }

    /// The lines of these names one after another, 1 apart.
    pub fn lines(names: &[&str]) -> (Vec<Placed>, f32) {
        laid(names, |_, _| 1.)
    }

    /// Those lines as far apart as the sidebar has them (lines.rs): more so after what lies under a row,
    /// between two folders, between two computers, between the snoozed rows of two projects, and beneath
    /// the last of the snoozed ones, the box they stand in, unless only their heading does.
    pub fn spaced(names: &[&str]) -> (Vec<Placed>, f32) {
        // That of the snoozed row before, while the lines are among those: none once they end.
        let mut last = None;
        laid(names, |before, own| {
            let after = if before.is_under() { 2. } else { 0. };
            let parted = if let Line::Draft(id) = own
                && (last.is_some() || *before == Line::Snoozed)
            {
                let own = Some(project(id));
                let last = std::mem::replace(&mut last, own);
                if last.is_some() && last != own {
                    10.
                } else {
                    0.
                }
            } else if own.is_under() {
                0.
            } else if last.take().is_some() {
                6.
            } else {
                0.
            };
            after
                + parted
                + match (before, own) {
                    (Line::Backs(_), _) => 10.,
                    (_, Line::Section(_)) => 14.,
                    (Line::Section(_), Line::Folder(..)) => 0.,
                    (Line::Folder(..), Line::Folder(..)) => 2.,
                    (_, Line::Folder(..)) => 4.,
                    _ => 1.,
                }
        })
    }

    fn seen(line: usize, y: f32) -> Seen {
        Seen { line, y }
    }

    /// Numbers that look like chance, and are the same each time.
    pub struct Chance(pub u64);

    impl Chance {
        /// One less than `most`.
        pub fn below(&mut self, most: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % most.max(1) as u64) as usize
        }
    }

    #[test]
    fn the_view_goes_by_whole_pixels_of_the_display() {
        let view = View {
            height: 300.,
            scale: 1.5,
        };
        // 27 pixels are 40 and a half of the display's: what is between two is before the first line.
        let (lines, height) = lines(&["a", "a.1", "b", "c"]);
        let flow = Flow {
            lines: &lines,
            height,
        };
        let lies = flow.place(Stays::Line(2, 35.), &[], view);
        assert!((lies.past * 1.5 - 41.).abs() < 0.001, "{lies:?}");
        assert!((lies.tops[2] - lies.past - 35.).abs() < 0.001);
        assert!((lies.tops[0] - 4. - 1. / 3.).abs() < 0.001);
        assert!(!lies.has_room);
    }

    #[test]
    fn with_none_to_keep_no_room_is_left() {
        // As one is dragged, which stays where it is: what room there was above it is above them all.
        let (lines, height) = lines(&["a", "b", "c", "d"]);
        let flow = Flow {
            lines: &lines,
            height,
        };
        let lies = flow.place(Stays::Line(2, 150.), &[], VIEW);
        assert_eq!(lies.tops, [88., 119., 150., 181.]);
        // Once its reader left, they begin where the list does, or as far above it as they were.
        let below = [seen(0, 88.), seen(1, 119.), seen(2, 150.), seen(3, 181.)];
        let small = View {
            height: 100.,
            ..VIEW
        };
        let first = flow.first(&below);
        assert_eq!(first, Stays::Line(0, 88.));
        assert_eq!(flow.closed_up(first, None, small).past, 0.);
        let above = [Seen { line: 0, y: -40. }, Seen { line: 1, y: 20. }];
        let first = flow.first(&above);
        assert_eq!(first, Stays::Line(1, 20.));
        let closed = |stays, pointer, view| flow.closed_up(stays, pointer, view);
        assert_eq!(closed(first, None, small).past, 15.);
        assert_eq!(closed(Stays::Beginning, None, small).past, 0.);
        assert_eq!(closed(first, None, VIEW).past, 0., "it fits");
        // At its end the line under the pointer stays over blank room, which goes with that.
        let last = Stays::Line(3, 30.);
        let rests = closed(last, Some(40.), small);
        assert_eq!([rests.past, rests.height], [67., 167.]);
        assert!(rests.has_end && !rests.has_room);
        let left = closed(last, None, small);
        assert_eq!([left.past, left.height], [height - 100., height]);
        assert!(!left.has_end);
        // So it does where the pointer is at none by then, beneath the last or between two.
        for none in [90., 29.5] {
            assert_eq!(closed(last, Some(none), small), left);
        }
        // More than half of the view would look like no list, whoever is at what is left of it.
        assert_eq!(closed(Stays::Line(3, 4.), Some(14.), small), left);
    }

    #[test]
    fn a_list_fits_by_the_pixels_of_the_display() {
        // Both the lines and the view end with a whole one of those, where 473 are 591 and a quarter.
        let view = View {
            height: 472.8,
            scale: 1.25,
        };
        let (lines, _) = lines(&["a", "b"]);
        let flow = |height: f32| Flow {
            lines: &lines,
            height,
        };
        assert!(flow(473.).fits(view));
        assert!(!flow(473.5).fits(view));
        let closed = flow(473.).closed_up(Stays::Line(1, -60.), Some(-50.), view);
        assert_eq!([closed.past, closed.height], [0., 473.]);
    }

    #[test]
    fn what_a_closed_list_begins_with_stays_to_a_part_of_a_pixel() {
        // On a display at 150% a row is 46 and a half of its pixels high.
        let names = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
        let (lines, height) = lines(&names);
        let flow = Flow {
            lines: &lines,
            height,
        };
        let view = View {
            height: 100.,
            scale: 1.5,
        };
        for y in [0., 10. / 3., 7.5, -11.2] {
            let lies = flow.closed_up(Stays::Line(4, y), None, view);
            assert!(
                (lies.tops[4] - lies.past - y).abs() < 0.001,
                "{y}: {lies:?}"
            );
            assert!((lies.past * 1.5).fract() < 0.01, "{lies:?}");
            assert!(!lies.has_room && !lies.has_end, "{lies:?}");
        }
    }

    #[test]
    fn scrolled_to_its_beginning_the_list_begins_there() {
        let (lines, height) = lines(&["a", "b", "c", "d"]);
        let flow = Flow {
            lines: &lines,
            height,
        };
        let view = View {
            height: 60.,
            scale: 1.25,
        };
        // A part of a pixel further down, as one that was scrolled by whole ones may have to be.
        let tops: Vec<f32> = lines.iter().map(|placed| placed.top + 0.4).collect();
        let own = |past: f32| flow.scrolled(&tops, past, view).unwrap();
        assert_eq!(own(0.).tops[0], 4.);
        assert_eq!(own(8.).tops[1] - own(8.).past, 35.4 - 8.);
        // Room is more than that, and stays while it shows.
        let tops: Vec<f32> = lines.iter().map(|placed| placed.top + 20.).collect();
        assert_eq!(flow.scrolled(&tops, 0., view).unwrap().tops, tops);
    }

    #[test]
    fn as_many_lines_stay_as_can() {
        // Against every way there is, for a few lines that want to be anywhere.
        let mut chance = Chance(0x9e37_79b9_7f4a_7c15);
        for _ in 0..4000 {
            let wants: Vec<Wants> = (0..1 + chance.below(9))
                .map(|line| Wants {
                    line,
                    shift: chance.below(7) as f32 * 31. - 93.,
                    lines: 1 + chance.below(3),
                })
                .collect();
            let can = |wants: &Wants| wants.shift > -90.;
            let held = |of: &[bool]| {
                let own = wants.iter().zip(of).filter(|(_, holds)| **holds);
                let own: Vec<&Wants> = own.map(|(wants, _)| wants).collect();
                let fits = own.windows(2).all(|two| two[0].shift <= two[1].shift);
                let lines: usize = own.iter().map(|wants| wants.lines).sum();
                (fits && own.iter().all(|wants| can(wants))).then_some(lines)
            };
            let every = (0..1_u32 << wants.len())
                .map(|bits| (0..wants.len()).map(move |at| bits & (1 << at) != 0));
            let most = every.filter_map(|holds| held(&holds.collect::<Vec<bool>>()));
            let own = held(&holds(&wants, can));
            assert_eq!(own, most.max(), "{wants:?}");
        }
    }

    #[test]
    fn as_many_are_in_order_as_can_be() {
        assert_eq!(in_order(&[1, 2, 0, 3]), [true, true, false, true]);
        assert_eq!(in_order(&[5, 6, 0, 1, 2]), [false, false, true, true, true]);
        // Of two that changed places the one that went up went elsewhere, and so with more of them.
        assert_eq!(in_order(&[1, 0]), [true, false]);
        assert_eq!(in_order(&[2, 3, 0, 1]), [true, true, false, false]);
        assert_eq!(in_order(&[2, 1, 0]), [true, false, false]);
        assert_eq!(in_order(&[]), [false; 0]);
        let mut chance = Chance(7);
        for _ in 0..2000 {
            let mut now: Vec<usize> = (0..1 + chance.below(9)).collect();
            for at in (1..now.len()).rev() {
                now.swap(at, chance.below(at + 1));
            }
            let length = |bits: u32| {
                let own = (0..now.len()).filter(|at| bits & (1 << at) != 0);
                let own: Vec<usize> = own.map(|at| now[at]).collect();
                own.is_sorted().then_some(own.len())
            };
            let own = in_order(&now);
            let bits = own.iter().enumerate();
            let bits = bits.fold(0, |bits, (at, stays)| bits | u32::from(*stays) << at);
            let most = (0..1_u32 << now.len()).filter_map(length).max();
            assert_eq!(length(bits), most, "{now:?}");
        }
    }

    #[test]
    fn blank_room_is_what_shows_of_it() {
        let (lines, height) = lines(&["a", "b", "c", "d"]);
        let flow = Flow {
            lines: &lines,
            height,
        };
        let blank = |stays: Stays, kept: &[Seen]| {
            let kept: Vec<Kept> = kept.iter().map(|seen| (*seen).into()).collect();
            flow.blank(&flow.place(stays, &kept, VIEW), VIEW)
        };
        assert_eq!(blank(Stays::Beginning, &[]), 0.);
        // Above the first line, and between two.
        assert_eq!(blank(Stays::Beginning, &[seen(0, 54.)]), 50.);
        assert_eq!(
            blank(Stays::Beginning, &[seen(0, 4.), seen(2, 96.)]),
            30.,
            "what is between them alone is none"
        );
        // Half of it is below the view.
        assert_eq!(blank(Stays::Beginning, &[seen(3, 330.)]), 203.);
        // At the end, as far as the list was scrolled.
        assert_eq!(blank(Stays::Line(2, 4.), &[]), 300. - 73.);
        // Where no line shows all of it is, whatever is above and beneath.
        assert_eq!(blank(Stays::Line(3, -31.), &[]), 300.);
    }

    #[test]
    fn what_has_to_move_slides_and_what_comes_fades_in() {
        let all = |_: usize| 1.;
        // One came at 1, and pushed the two that were there.
        let before = [seen(0, 4.), seen(2, 35.), seen(3, 66.)];
        let now = [seen(0, 4.), seen(1, 35.), seen(2, 62.), seen(3, 93.)];
        let anew = |seen: &Seen| match seen.line {
            1 => Came::Anew,
            _ => Came::Aside,
        };
        let slides = Slides::new(&before, &now, anew, all).unwrap();
        assert_eq!([1, 2].map(|line| slides.fades(line)), [Some(None), None]);
        assert_eq!(slides.set_off(0), 0.);
        assert_eq!(slides.set_off(1), 0.);
        assert_eq!(slides.set_off(2), -27.);
        assert_eq!(slides.set_off(3), -27.);
        assert_eq!(slides.set_off(4), -27., "what follows goes along");
        assert_eq!(slides.furthest(), 27.);
        // Room closed: what was out of sight comes in with the last that was not.
        let before = [seen(4, 10.), seen(5, 90.)];
        let now = [seen(4, 10.), seen(5, 41.), seen(6, 72.)];
        let aside = |_: &Seen| Came::Aside;
        let slides = Slides::new(&before, &now, aside, all).unwrap();
        assert_eq!(slides.set_off(6), 49.);
        assert_eq!(slides.fades(6), None);
        assert_eq!(slides.set_off(3), 0.);
        // Nothing moves, and nothing is known of a list seen for the first time.
        assert_eq!(Slides::new(&now, &now, aside, all), None);
        assert_eq!(Slides::new(&[], &now, |_| Came::Anew, all), None);
        // One that was half there goes on from that, where nothing else moves too.
        let half = |line: usize| if line == 5 { 0.5 } else { 1. };
        let slides = Slides::new(&now, &now, aside, half).unwrap();
        assert_eq!(
            [4, 5].map(|line| slides.fades(line)),
            [None, Some(Some(0.5))]
        );
        // One in the place of another is there at once.
        let one_less = [seen(4, 10.), seen(6, 72.)];
        assert_eq!(Slides::new(&one_less, &now, |_| Came::Instead, all), None);
        // Not among those that move, with which it would come over the next.
        let before = [seen(0, 4.), seen(1, 128.), seen(3, 159.)];
        let now = [seen(0, 4.), seen(1, 35.), seen(2, 66.), seen(3, 95.)];
        let instead = |seen: &Seen| match seen.line {
            2 => Came::Instead,
            _ => Came::Aside,
        };
        let slides = Slides::new(&before, &now, instead, all).unwrap();
        assert_eq!(slides.fades(2), Some(None));
        assert_eq!([1, 2, 3].map(|line| slides.set_off(line)), [93., 0., 64.]);
        // One that passed others fades in where it went.
        let before = [seen(1, 4.), seen(2, 35.), seen(0, 66.)];
        let now = [seen(0, 4.), seen(1, 35.), seen(2, 66.)];
        let slides = Slides::new(&before, &now, aside, all).unwrap();
        assert_eq!(slides.fades(0), Some(None));
        assert_eq!([1, 2].map(|line| slides.set_off(line)), [-31., -31.]);
        // What did not move never fades, however many passed it: here three went above two.
        let before = [
            seen(3, 4.),
            seen(4, 35.),
            seen(0, 66.),
            seen(1, 97.),
            seen(2, 128.),
        ];
        let now = [seen(2, -27.), seen(3, 4.), seen(4, 35.), seen(5, 66.)];
        let slides = Slides::new(&before, &now, aside, all).unwrap();
        assert_eq!(
            [2, 3, 4].map(|line| slides.fades(line)),
            [Some(None), None, None]
        );
        assert_eq!([3, 4, 5].map(|line| slides.set_off(line)), [0.; 3]);
    }
}
