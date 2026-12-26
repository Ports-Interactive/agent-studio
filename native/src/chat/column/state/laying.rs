//! A frame of the column: which rows it shows, and where each lies.
use super::{
    super::{
        super::seen_end::AT_END,
        glide::{Glide, Rise},
    },
    At, BEGINS, Blank, Column, Follows, Frame, Goes, Group, HAIR, LEAST, Laid, Place, Spot, Step,
    Touch,
};
use std::time::Duration;

/// How long a page of a chat stays before it goes on by most of a view, and how much of that stays.
const STAYS: Duration = Duration::from_secs(12);
const KEEPS: f64 = 0.36;

impl Column {
    /// Begins a frame.
    pub fn begin(&mut self, frame: Frame) {
        self.frame += 1;
        if self.width != frame.width {
            self.width = frame.width;
            self.forget_heights();
        }
        // A message box that grows by a line takes the end along, and gives the room back.
        self.was_high = self.view;
        self.view = frame.height;
        self.scale = frame.scale;
        self.now = Some(frame.now);
        self.live = frame.live;
        if let Some(touch) = &self.touch {
            // What was pressed is made again, whoever keeps what opened.
            let mut messages: Vec<usize> = self.shown.iter().map(|(at, _)| at.message).collect();
            messages.extend(touch.anchors.iter().flatten().map(|(at, _)| at.message));
            messages.sort_unstable();
            messages.dedup();
            for message in messages {
                self.groups[message].stale = true;
            }
        }
    }

    /// Every row has to be measured again, as after another font: what was measured is a guess.
    pub fn forget_heights(&mut self) {
        for group in &mut self.groups {
            for row in &mut group.rows {
                (row.known, row.asked) = (false, 0);
            }
        }
    }

    /// What the frame needs next. It is laid out once nothing is.
    pub fn step(&mut self) -> Step {
        let all = if self.whole {
            self.known_whole()
        } else {
            Ok(())
        };
        match all.and_then(|()| self.lay_out()) {
            Ok(laid) => {
                // Too little stands above what is read for it to stay where it was: it comes up slowly.
                if self.falls(&laid) {
                    let now = self.now.expect("a frame began");
                    self.rise = Some(Rise::new(-laid.shift, now));
                    return self.step();
                }
                self.settle(laid);
                Step::Done
            }
            Err(step) => step,
        }
    }

    /// Whether too little stands above what is read for it to stay where it was.
    fn falls(&self, laid: &Laid) -> bool {
        let still = self.goes.is_none() && self.touch.is_none() && self.rise.is_none();
        still && laid.shift < -3. && self.follows != Follows::AtOnce && self.brings
    }

    /// How far all of it is drawn from where it lies, so that it moves by whole pixels of the display
    /// and none of its rows against another.
    pub fn nudge(&self) -> f64 {
        self.past - self.snapped(self.past)
    }

    /// The rows on screen, with where each begins from the top of the view.
    pub fn shown(&self) -> &[Spot] {
        &self.shown
    }

    fn ready(&self, message: usize) -> Result<&Group, Step> {
        let group = &self.groups[message];
        if group.stale {
            Err(Step::Make(message))
        } else {
            Ok(group)
        }
    }

    fn below(&self, at: At) -> Result<Option<At>, Step> {
        if at.row + 1 < self.ready(at.message)?.rows.len() {
            return Ok(Some(At {
                row: at.row + 1,
                ..at
            }));
        }
        for message in at.message + 1..self.groups.len() {
            if !self.ready(message)?.rows.is_empty() {
                return Ok(Some(At { message, row: 0 }));
            }
        }
        Ok(None)
    }

    fn above(&self, at: At) -> Result<Option<At>, Step> {
        if let Some(row) = at.row.checked_sub(1) {
            return Ok(Some(At { row, ..at }));
        }
        self.last_before(at.message)
    }

    /// The last row before the message at `message`.
    fn last_before(&self, message: usize) -> Result<Option<At>, Step> {
        for message in (0..message).rev() {
            if let Some(row) = self.ready(message)?.rows.len().checked_sub(1) {
                return Ok(Some(At { message, row }));
            }
        }
        Ok(None)
    }

    fn known_whole(&self) -> Result<(), Step> {
        for message in 0..self.groups.len() {
            for row in 0..self.ready(message)?.rows.len() {
                self.known(At { message, row })?;
            }
        }
        Ok(())
    }

    fn known(&self, at: At) -> Result<f64, Step> {
        let row = &self.groups[at.message].rows[at.row];
        if row.known {
            Ok(row.height)
        } else {
            Err(Step::Measure(at))
        }
    }

    /// The height of a row on screen, which is laid out afresh with every frame.
    fn fresh(&self, at: At) -> Result<f64, Step> {
        let row = &self.groups[at.message].rows[at.row];
        if row.frame == self.frame {
            Ok(row.height)
        } else {
            Err(Step::Measure(at))
        }
    }

    /// Lays the frame out from the row at `at`, which begins `y` below the top of the view.
    fn from(&self, mut at: At, mut y: f64, blank: Blank) -> Result<Laid, Step> {
        self.ready(at.message)?;
        let mut shift = 0.;
        // It may stand lower than its beginning while it comes up from there.
        let now = self.now.expect("a frame began");
        let low = self.rise.as_ref().and_then(|rise| rise.left(now));
        let low = low.unwrap_or(0.);
        loop {
            // Up to the row at the top of the view,
            while y > HAIR {
                match self.above(at)? {
                    Some(above) => {
                        at = above;
                        y -= self.known(at)?;
                    }
                    None => {
                        // or to the column's beginning, no further down than it goes.
                        let most = self.pads[0] + low;
                        if y > most {
                            shift -= y - most;
                            y = most;
                        }
                        break;
                    }
                }
            }
            while y + self.known(at)? <= 0. {
                let Some(below) = self.below(at)? else {
                    break;
                };
                y += self.known(at)?;
                at = below;
            }
            let (mut rows, mut row, mut bottom) = (Vec::new(), at, y);
            let end = loop {
                rows.push((row, bottom));
                bottom += self.fresh(row)?;
                if bottom >= self.view {
                    let last = self.below(row)?.is_none();
                    break last.then_some(bottom + self.pads[1]);
                }
                match self.below(row)? {
                    Some(below) => row = below,
                    None => break Some(bottom + self.pads[1]),
                }
            };
            let gap = end.map_or(0., |end| self.rest(row) - end);
            let laid = Laid {
                rows,
                end,
                space: 0.,
                following: false,
                shift,
                ..Laid::default()
            };
            let begins = y >= self.pads[0] - HAIR && self.above(at)?.is_none();
            if gap <= HAIR || begins {
                return Ok(laid);
            }
            let space = match blank {
                Blank::Any => gap,
                Blank::UpTo(space) => space.min(gap),
            };
            let space = if space < LEAST { 0. } else { space };
            if gap - space <= HAIR {
                return Ok(Laid { space, ..laid });
            }
            // The end stays at the bottom of the view.
            shift += gap - space;
            y += gap - space;
        }
    }

    /// Lays the frame out with the end at the bottom of the view.
    fn at_its_end(&self) -> Result<Laid, Step> {
        let Some(last) = self.last_before(self.groups.len())? else {
            return Ok(Laid {
                following: true,
                at_end: true,
                ..Laid::default()
            });
        };
        let y = -self.fresh(last)? - self.pads[1];
        let y = match self.knows_above(last) {
            true => self.rest(last) + y,
            false => self.snapped(self.view + y),
        };
        let laid = self.from(last, y, Blank::UpTo(0.))?;
        Ok(Laid {
            following: true,
            shift: 0.,
            at_end: true,
            ..laid
        })
    }

    /// Where the column's end lies in a view that shows it, whose last row is at `last`: at the bottom,
    /// up to a pixel of the display higher or lower, since a page scrolls by whole ones.
    fn rest(&self, last: At) -> f64 {
        if !self.knows_above(last) {
            return self.view;
        }
        let own = self.groups[last.message].rows[last.row].height;
        let whole = self.top_of(last) + own + self.pads[1];
        whole - self.furthest(whole)
    }

    /// How far a view scrolls over `whole`: a browser takes each to the nearest pixel of the display.
    fn furthest(&self, whole: f64) -> f64 {
        self.snapped(whole) - self.snapped(self.view)
    }

    fn snapped(&self, length: f64) -> f64 {
        (length * self.scale).round() / self.scale
    }

    /// Where the row lies that is `past` from the beginning.
    fn at_distance(&self, past: f64) -> Result<Option<Spot>, Step> {
        let mut top = self.pads[0];
        let mut found = None;
        for (message, group) in self.groups.iter().enumerate() {
            if past >= top + group.height && message + 1 < self.groups.len() {
                top += group.height;
                continue;
            }
            for (row, held) in self.ready(message)?.rows.iter().enumerate() {
                found = Some((At { message, row }, top - past));
                if past < top + held.height {
                    return Ok(found);
                }
                top += held.height;
            }
        }
        Ok(found)
    }

    /// Where `place` is now, and whether all of it is there (`findPlace`).
    fn find(&self, place: &Place) -> Result<Option<(Spot, bool)>, Step> {
        let mut groups = self.groups.iter();
        let Some(message) = groups.position(|group| group.id == place.message) else {
            return Ok(None);
        };
        let rows = &self.ready(message)?.rows;
        let mut keys = rows.iter().map(|row| &row.piece.key);
        if let Some(row) = keys.position(|key| *key == place.row) {
            return Ok(Some(((At { message, row }, place.offset), true)));
        }
        if rows.is_empty() {
            return Ok(None);
        }
        // Its message keeps its own place, though never wholly above the view's top third.
        let height = self.groups[message].height;
        let offset = place.message_offset.max((self.view / 3. - height).min(0.));
        Ok(Some(((At { message, row: 0 }, offset), false)))
    }

    fn lay_out(&self) -> Result<Laid, Step> {
        match &self.goes {
            Some(Goes::End) => return self.at_its_end(),
            Some(Goes::To(past)) => {
                if *past >= self.furthest(self.content()) - HAIR {
                    return self.at_its_end();
                }
                let Some((at, y)) = self.at_distance(*past)? else {
                    return self.at_its_end();
                };
                let laid = self.from(at, y, Blank::UpTo(0.))?;
                let by = past - self.past;
                return match by >= 0. {
                    true if self.is_at_end(&laid) => self.at_its_end(),
                    true => self.went_down(by, laid),
                    false => Ok(laid),
                };
            }
            Some(Goes::Back(place)) => {
                let Some(((at, y), _)) = self.find(place)? else {
                    return self.at_its_end();
                };
                let laid = self.from(at, y, Blank::UpTo(0.))?;
                let following = self.is_at_end(&laid);
                return Ok(Laid { following, ..laid });
            }
            _ => {}
        }
        let Some((at, y)) = self.anchor else {
            return self.at_its_end();
        };
        if let Some(Goes::By(by)) = self.goes {
            return self.scrolled(at, y, by);
        }
        if let Some(touch) = &self.touch {
            for (message, _) in touch.anchors.iter().flatten() {
                self.ready(message.message)?;
            }
            for (at, _) in &self.shown {
                self.ready(at.message)?;
                self.fresh(*at)?;
            }
            if let Some(longer) = touch.opened {
                return self.toggled(touch, longer);
            }
        }
        if let Some(glide) = &self.glide {
            return self.glided(glide, self.turn, at, y);
        }
        if self.following {
            return self.followed(at, y);
        }
        let laid = self.from(at, y, Blank::UpTo(self.space))?;
        // A chat that became shorter brings the reader to its end.
        let following = laid.shift > HAIR;
        Ok(Laid { following, ..laid })
    }

    /// Whether the end is at the bottom of the view, or in it.
    fn is_at_end(&self, laid: &Laid) -> bool {
        laid.end.is_some_and(|end| end - self.view < AT_END)
    }

    /// The reader scrolls by `by`, down where that is more than nothing.
    fn scrolled(&self, at: At, y: f64, by: f64) -> Result<Laid, Step> {
        let laid = self.from(at, y - by, Blank::UpTo(self.space))?;
        let goes_nowhere = self.past <= HAIR;
        if by < 0. {
            // The first step up is a place to read at too, however near the end.
            let following = self.following && goes_nowhere;
            return Ok(Laid {
                following,
                rests: following && self.rides(),
                ..laid
            });
        }
        if laid.space > 0. {
            let following = self.following || laid.shift > HAIR;
            return Ok(Laid { following, ..laid });
        }
        if self.is_at_end(&laid) {
            return self.at_its_end();
        }
        let now = self.now.expect("a frame began");
        match self.touch.as_ref().and_then(|touch| touch.opened) {
            // What they opened on the way is read.
            Some(longer) if longer > AT_END => Ok(laid),
            None if self.seen.reached(self.past + by, now) => {
                // The end they were going to, which has moved on meanwhile.
                self.at_its_end()
            }
            _ => self.went_down(by, laid),
        }
    }

    /// The reader went down by `by` to where `laid` shows the column, short of its end. On the way there
    /// the chat goes on by itself from here. Where it had come to rest before that, as at the beginning
    /// of a long text, they read on, and it stays where they are.
    fn went_down(&self, by: f64, laid: Laid) -> Result<Laid, Step> {
        if !self.following || self.far(&laid, by)? <= by {
            return Ok(laid);
        }
        let rests = self.rides();
        Ok(Laid {
            // A page it was not about to leave stays for its time, and is left by itself then.
            following: rests || self.follows == Follows::Page,
            rests,
            turn: self.turn.map(|turn| turn - by),
            ..laid
        })
    }

    /// Whether it goes on to its end by itself: not where it goes by the page, or not at all, unless it was
    /// sent there or a page is turning.
    fn rides(&self) -> bool {
        match self.follows {
            Follows::End | Follows::AtOnce => true,
            Follows::Page if !self.live => true,
            Follows::Page | Follows::Off => self.glide.is_some(),
        }
    }

    /// Something was opened or closed, which made the chat `longer` by so much: what is read stays, or
    /// what was pressed where that is gone. What is opened is read, and so the chat stays there, unless its
    /// end shows still. One on the way to its end goes on after anything else.
    fn toggled(&self, touch: &Touch, longer: f64) -> Result<Laid, Step> {
        // Rows it brought out of sight may be lower than they are taken for, and the chat no longer for them.
        if self.following
            && longer > AT_END
            && let Some((at, guessed)) = self.guessed()
            && longer - guessed <= AT_END
        {
            return Err(Step::Measure(at));
        }
        let anchors = touch.anchors.iter().flatten().chain(&touch.instead);
        let anchor = anchors.copied().next().or(self.anchor);
        let Some((at, y)) = anchor else {
            return self.at_its_end();
        };
        let laid = self.from(at, y, Blank::Any)?;
        let shows_all = laid.space > 0.;
        let following = match shows_all || longer <= AT_END {
            true => self.following || !shows_all && self.is_at_end(&laid),
            false => self.is_at_end(&laid),
        };
        Ok(Laid {
            following,
            rests: following && !shows_all && self.rides(),
            turn: self.turn,
            ..laid
        })
    }

    /// The first of the rows its reader's opening something brought that nobody measured yet, and how high
    /// all of those are taken to be.
    fn guessed(&self) -> Option<(At, f64)> {
        let mut found = None;
        for message in self.on_screen() {
            for (row, own) in self.groups[message].rows.iter().enumerate() {
                if own.asked == self.frame && !own.known {
                    found.get_or_insert((At { message, row }, 0.)).1 += own.height;
                }
            }
        }
        found
    }

    /// How far below the view the end of the column lies, laid out as `laid` from its first row.
    fn left(&self, laid: &Laid) -> Result<f64, Step> {
        let mut end = laid.end;
        if end.is_none()
            && let Some((last, top)) = laid.rows.last()
        {
            let (mut row, mut bottom) = (*last, top + self.known(*last)?);
            while let Some(below) = self.below(row)? {
                row = below;
                bottom += self.known(row)?;
            }
            end = Some(bottom + self.pads[1]);
        }
        Ok(end.unwrap_or(0.) - self.view)
    }

    /// How far it goes down by itself from where it stood before it went down by `by` to where `laid` shows
    /// it: to its end, though a text longer than the view shows from where it begins. One whose beginning lay
    /// above the view already, or whose end its reader asked for, is followed as it goes on.
    fn far(&self, laid: &Laid, by: f64) -> Result<f64, Step> {
        let left = self.left(laid)? + by;
        let (Some((begins, high)), Some((first, y))) = (self.last_text(), laid.rows.first()) else {
            return Ok(left);
        };
        let top = self.top_of(begins) - self.top_of(*first) + y + by;
        let is_long = high > self.view - 60.;
        let is_past = top < BEGINS - 1. || self.asked_for.as_ref() == Some(&self.named(begins));
        Ok(match is_long && !is_past {
            true => left.min(top - BEGINS),
            false => left,
        })
    }

    /// The chat follows its end. Blank space below it is filled first, and what a running reply folds
    /// away leaves some, instead of pulling everything down. What is new then moves it up slowly.
    fn followed(&self, at: At, y: f64) -> Result<Laid, Step> {
        // The message box took room from it, or gave some back.
        let grew = self.view - self.was_high;
        let room = match self.end {
            _ if self.was_high <= 0. => 0.,
            // As much as it covers of the end, or as there is above to come back.
            Some(end) if grew < 0. => -(-grew).min((end - self.view).max(0.)),
            _ => grew.clamp(0., self.past.max(0.)),
        };
        let y = y + room;
        let before = self.end.unwrap_or(self.view);
        let laid = self.from(at, y, Blank::Any)?;
        let Some(end) = laid.end.filter(|end| *end <= self.view + HAIR) else {
            return self.moves_on(at, y, laid);
        };
        let shorter = before - end;
        let gap = self.view - end;
        let space = match shorter > HAIR {
            // What folded or gave way leaves its room, whether its reply still runs or just ended.
            true if self.brings => (self.space + shorter).max(gap.min(shorter + self.space)),
            // Something that turns out lower than it was, such as a field with its lines in it.
            true if self.live => self.space,
            true => 0.,
            false => self.space,
        };
        if space < LEAST {
            return self.at_its_end();
        }
        let laid = self.from(at, y, Blank::UpTo(space))?;
        Ok(Laid {
            following: true,
            ..laid
        })
    }

    /// More came than there is room for below the view: the chat moves on as it follows.
    fn moves_on(&self, at: At, y: f64, laid: Laid) -> Result<Laid, Step> {
        let now = self.now.expect("a frame began");
        let stays = Laid {
            following: true,
            ..laid.clone()
        };
        match self.follows {
            Follows::AtOnce if self.is_held() => Ok(stays),
            Follows::AtOnce => self.at_its_end(),
            Follows::Off if self.glide.is_none() => Ok(Laid {
                following: false,
                ..laid
            }),
            Follows::Page if self.glide.is_none() && self.live => {
                let stands = self.stands.unwrap_or(now);
                let turns = now.saturating_duration_since(stands) >= STAYS;
                match turns {
                    // By most of a view, and from there on once that was read.
                    true => {
                        let turn = Some(self.view * (1. - KEEPS));
                        self.glided(&Glide::default(), turn, at, y)
                    }
                    false => Ok(stays),
                }
            }
            _ => {
                let glide = self.glide.unwrap_or_default();
                self.glided(&glide, self.turn, at, y)
            }
        }
    }

    /// The chat is on its way to its end.
    fn glided(&self, glide: &Glide, turn: Option<f64>, at: At, y: f64) -> Result<Laid, Step> {
        let is_held = self.is_held();
        if self.follows == Follows::AtOnce && !is_held {
            return self.at_its_end();
        }
        let laid = self.from(at, y, Blank::UpTo(self.space))?;
        // What was just pressed may open yet, where it is.
        if is_held || self.touch.is_some() {
            return Ok(Laid {
                following: true,
                rests: true,
                turn,
                ..laid
            });
        }
        let left = match turn {
            Some(turn) => self.left(&laid)?.min(turn),
            None => self.far(&laid, 0.)?,
        };
        let now = self.now.expect("a frame began");
        let step = glide.step(left.max(0.), self.view, now);
        let Some(own) = step else {
            // As good as there, where the end rests on a whole pixel of the display from now on.
            let laid = self.from(at, y - left.max(0.), Blank::UpTo(self.space))?;
            if laid.space == 0. && self.is_at_end(&laid) {
                return self.at_its_end();
            }
            return Ok(Laid {
                following: true,
                ..laid
            });
        };
        let laid = self.from(at, y - own.by, Blank::UpTo(self.space))?;
        Ok(Laid {
            following: true,
            step,
            turn: turn.map(|turn| turn - own.by),
            ..laid
        })
    }

    /// Takes the frame as it was laid out.
    fn settle(&mut self, laid: Laid) {
        let now = self.now.expect("a frame began");
        let goes = self.goes.take();
        let scrolls = goes.is_some();
        let moved = match goes {
            Some(Goes::By(by)) => Some(by),
            Some(_) => None,
            None => (self
                .touch
                .as_ref()
                .is_none_or(|touch| touch.opened.is_none())
                && self.glide.is_none()
                && !laid.following)
                .then_some(0.),
        };
        if let Some(Goes::Back(place)) = goes {
            // The rest of a place can come later, as when its chat is still being read.
            let whole = self
                .find(&place)
                .ok()
                .flatten()
                .is_some_and(|(_, whole)| whole);
            self.waits = (!whole && !laid.following).then_some(place);
        }
        let before = self.past;
        self.past = match laid.rows.first() {
            Some((at, y)) => self.top_of(*at) - y,
            None => 0.,
        };
        if let Some(by) = moved {
            let drift = self.past - before - (by - laid.shift);
            if drift.abs() > HAIR {
                self.drift += drift;
                self.seen.moved(drift);
            }
        }
        if let Some(touch) = &mut self.touch {
            touch.left = touch.left.saturating_sub(1);
            let opened = touch.opened.is_some();
            if opened {
                self.seen.toggled(now);
            }
            if opened || touch.left == 0 || scrolls {
                self.touch = None;
            }
        }
        // A reader who goes elsewhere has left what they opened.
        if scrolls {
            self.opened_in.clear();
        }
        match laid.step.filter(|_| !laid.at_end) {
            Some(step) => self.glide.get_or_insert_default().took(step, now),
            None if laid.rests => self.glide.get_or_insert_default().rests(),
            None => self.glide = None,
        }
        // A page that was turned stays.
        self.turn = laid.turn.filter(|_| self.glide.is_some());
        if self.turn.is_some_and(|left| left <= 0.6) {
            (self.glide, self.turn) = (None, None);
        }
        if self.rise.is_some_and(|rise| rise.left(now).is_none()) || scrolls {
            self.rise = None;
        }
        if scrolls || self.past != before || self.stands.is_none() {
            self.stands = Some(now);
        }
        self.anchor = laid.rows.first().copied();
        self.end = laid.end;
        self.space = laid.space;
        self.following = laid.following;
        self.brings = false;
        self.shown = laid.rows;
        match self.knows_below() {
            true => self.seen.note(self.range(), now),
            false => self.seen.unseen(),
        }
    }

    /// How far down it scrolls.
    pub(super) fn range(&self) -> f64 {
        self.furthest(self.content() + self.space).max(0.)
    }
}
