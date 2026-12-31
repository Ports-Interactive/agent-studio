//! A frame of the column: which rows it shows, and where each lies.
use super::{
    super::{
        super::seen_end::AT_END,
        glide::{Glide, JOINS, Rise},
    },
    Asks, At, BEGINS, Back, Blank, CATCHES_UP, Column, FAR, Follows, Frame, Goes, Group, HAIR,
    LEAST, Laid, Place, Row, STAYS, Spot, Step, Touch, UNDER,
};

/// How much of the view stays as a page of a chat turns.
const KEEPS: f64 = 0.36;

impl Column {
    /// Begins a frame.
    pub fn begin(&mut self, frame: Frame) {
        self.frame += 1;
        if self.width != frame.width {
            self.width = frame.width;
            self.forget_heights();
        }
        self.view = frame.height;
        self.scale = frame.scale;
        self.now = Some(frame.now);
        self.live = frame.live;
        let is_over = |until| frame.now >= until;
        self.back = self.back.filter(|back| !back.until.is_some_and(is_over));
        self.sent
            .take_if(|sent| sent.drawn && is_over(sent.at + JOINS));
        // A reply that ended has no more pages.
        if self.is_tied() {
            self.turn = None;
        }
        // A message box that grows by a line takes the end along, and gives the room back. What that takes
        // out of sight at the top was read.
        if self.view < self.was_high && !self.holds() {
            self.stays = None;
        }
        // The last message came into sight for a reader who asked for the end, and so which text is last there.
        let sees_end = self.end.is_some() || self.on_screen().end == self.groups.len();
        let asked = |asks: &Asks| asks.since + 1 < self.frame;
        if sees_end && self.asks.as_ref().is_some_and(asked) {
            // One that began in a message since is yet to be read.
            let text = self.last_begun().filter(|at| self.passes(at.message));
            self.reads = text.map(|at| self.named(at));
            self.asks = None;
        }
        // What a reply came to under a press is gone to from here, or shows from where it begins if that was out
        // of sight.
        if self.comes
            && !self.is_pressed()
            && self.goes.is_none()
            && let Some(at) = self.answer_row()
            && self.top_of(at) < self.past
        {
            self.anchor = Some((at, BEGINS));
        }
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
        // What was coming up into its place is there.
        if self.catches_up() {
            self.rise = None;
        }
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

    /// Whether it rests at the beginning of a text, and so short of its end.
    fn holds(&self) -> bool {
        let is_at_end = self.end.is_some_and(|end| end - self.was_high < AT_END);
        self.stays.is_some() && !is_at_end && self.is_tied() && self.glide.is_none()
    }

    /// Whether too little stands above what is read for it to stay where it was.
    fn falls(&self, laid: &Laid) -> bool {
        let still = self.goes.is_none() && self.touch.is_none() && self.rise.is_none();
        let seen = self.back.is_none_or(|back| !back.unseen) && !self.catches_up();
        still && laid.shift < -3. && seen && !self.is_still() && self.brings
    }

    /// How far all of it is drawn from where it lies, so that it moves by whole pixels of the display
    /// and none of its rows against another.
    pub fn nudge(&self) -> f64 {
        self.nudge
    }

    /// Works out the nudge of a frame that shows `rows`. Rows the frame before showed too move by whole pixels from
    /// where they were drawn, which is what they stay as they were drawn by. Others lie where the view being so far
    /// from the beginning has them, as in a page. That is a guess until all above was laid out, and turns out another
    /// part of a pixel with each row that comes into sight up there: whoever went by it had all in sight drawn again.
    fn nudges(&mut self, rows: &[Spot]) {
        let nudge = |(at, y): &Spot| {
            let (_, was) = self.shown.iter().find(|(own, _)| own == at)?;
            let drawn = was + self.nudge;
            // One that did not move stays, though it lies just between two pixels.
            let rests = (y - was).abs() < HAIR;
            let by = if rests {
                0.
            } else {
                self.snapped(y + self.phase - drawn)
            };
            Some(drawn + by - y)
        };
        // Those above and below one that came to be higher go apart by another part of a pixel: as many as can be stay
        // as they were drawn.
        let nudges: Vec<f64> = rows.iter().filter_map(nudge).collect();
        let alike = |nudge: &f64| {
            nudges
                .iter()
                .filter(|own| (*own - nudge).abs() < HAIR)
                .count()
        };
        self.nudge = match nudges.iter().max_by_key(|nudge| alike(nudge)) {
            Some(nudge) => *nudge,
            None => {
                self.phase = self.past - self.snapped(self.past);
                self.phase
            }
        };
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

    /// Lays the frame out where what `reply` came to begins, or the next that did if that shows whole above more, and
    /// with the end where all of it shows there, or none came to anything.
    fn at_answer(&self, reply: &str) -> Result<Laid, Step> {
        let first = self.groups.iter().rposition(|group| group.id == reply);
        for message in first.unwrap_or(self.groups.len())..self.groups.len() {
            let Some(row) = self.ready(message)?.answer else {
                continue;
            };
            let at = At { message, row };
            self.knows_from(at)?;
            if message + 1 < self.groups.len() && !self.reaches_past(at) {
                continue;
            }
            let laid = self.from(at, BEGINS, Blank::UpTo(0.))?;
            if !self.is_at_end(&laid) {
                return Ok(laid);
            }
            // It may turn out longer yet.
            let begins = Some(at);
            return Ok(Laid {
                begins,
                ..self.at_its_end()?
            });
        }
        self.at_its_end()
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
        if let Some(row) = rows.iter().position(|row| row.piece.key == place.row) {
            return Ok(Some(((At { message, row }, place.offset), true)));
        }
        if let Some((text, offset)) = &place.text {
            let begins = |row: &Row| row.piece.begins && row.piece.text.as_ref() == Some(text);
            if let Some(row) = rows.iter().position(begins) {
                return Ok(Some(((At { message, row }, *offset), true)));
            }
        }
        if rows.is_empty() {
            return Ok(None);
        }
        if place.row.is_empty() {
            return Ok(Some(((At { message, row: 0 }, place.offset), true)));
        }
        // Its message keeps its own place, though never wholly above the view's top third.
        let height = self.groups[message].height;
        let offset = place.message_offset.max((self.view / 3. - height).min(0.));
        Ok(Some(((At { message, row: 0 }, offset), false)))
    }

    /// Has as much of a message laid out from the row at `at` on as tells whether the view shows all of that, which
    /// no guess does.
    fn knows_from(&self, at: At) -> Result<(), Step> {
        let mut high = BEGINS;
        for row in at.row..self.ready(at.message)?.rows.len() {
            if high > self.view {
                break;
            }
            high += self.known(At { row, ..at })?;
        }
        Ok(())
    }

    fn lay_out(&self) -> Result<Laid, Step> {
        // Before the next message is made, which can have come to an answer as well.
        if let Some(at) = self.answer_row() {
            self.knows_from(at)?;
        }
        for message in self.since() {
            self.ready(message)?;
        }
        match &self.goes {
            Some(Goes::End) => return self.at_its_end(),
            Some(Goes::To { past, up }) => {
                if *past >= self.furthest(self.content()) - HAIR {
                    return self.at_its_end();
                }
                let Some((at, y)) = self.at_distance(*past)? else {
                    return self.at_its_end();
                };
                let laid = self.from(at, y, Blank::UpTo(0.))?;
                return match up {
                    true => Ok(laid),
                    false if self.is_at_end(&laid) => self.at_its_end(),
                    false => self.went_down(past - self.past, laid),
                };
            }
            Some(Goes::Back(place)) => {
                let Some(((at, y), _)) = self.find(place)? else {
                    return self.at_its_end();
                };
                let laid = self.from(at, y, Blank::UpTo(place.space))?;
                let following = place.follows || self.is_at_end(&laid);
                return Ok(Laid { following, ..laid });
            }
            Some(Goes::Answer(reply)) => return self.at_answer(reply),
            _ => {}
        }
        let Some((at, y)) = self.anchor else {
            return match self.catches_up() {
                true => self.caught_up(None),
                false => self.at_its_end(),
            };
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
        if self.catches_up() {
            return self.caught_up(self.anchor);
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
                rests: self.rests().filter(|_| following),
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
        if !self.following {
            return Ok(laid);
        }
        let left = self.far(&laid, by)?.0 - by;
        if left <= 0. {
            return Ok(laid);
        }
        let (glide, sent) = (self.glide.unwrap_or_default(), self.hurries_now(self.turn));
        let rests = self.rides().then(|| glide.held(left, by, sent));
        Ok(Laid {
            // A page it was not about to leave stays for its time, and is left by itself then.
            following: rests.is_some() || self.follows == Follows::Page,
            rests,
            turn: self.turn.map(|turn| turn - by),
            ..laid
        })
    }

    /// Whether it goes to its end by itself as more comes: not by the page, or not at all.
    fn is_tied(&self) -> bool {
        match self.follows {
            Follows::End | Follows::AtOnce => true,
            Follows::Page => !self.live,
            Follows::Off => false,
        }
    }

    /// Whether it stays where it is until the page it shows was read.
    fn waits_for_page(&self) -> bool {
        self.glide.is_none() && self.live && self.answer_at().is_none()
    }

    /// Whether it goes on by itself now: tied to its end, or sent there, or a page is turning.
    fn rides(&self) -> bool {
        self.is_tied() || self.glide.is_some()
    }

    /// How it goes on from a frame in which something else moved it, where it does by itself.
    fn rests(&self) -> Option<Glide> {
        let glide = self.glide.unwrap_or_default();
        self.rides().then(|| glide.rests())
    }

    /// Whether it goes quickly to all that is there by now, for its reader has just sent something. A page is turned
    /// no quicker for what shows further down.
    fn hurries_now(&self, turn: Option<f64>) -> bool {
        self.sent.is_some() && turn.is_none()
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
            false => self.is_at_end(&laid) || self.following && self.goes_on(touch),
        };
        Ok(Laid {
            following,
            rests: self.rests().filter(|_| following && !shows_all),
            turn: self.turn,
            ..laid
        })
    }

    /// Whether what was pressed grows by itself at the chat's end, with no more than a line below it. Its
    /// reader opened it to see that come, so the chat goes on following its end.
    fn goes_on(&self, touch: &Touch) -> bool {
        let Some((at, _)) = touch.anchors[1] else {
            return false;
        };
        let rows = &self.groups[at.message].rows;
        if rows.get(at.row).is_none_or(|row| !row.piece.goes_on) {
            return false;
        }
        let own = rows[at.row + 1..].iter().map(|row| row.height);
        let later = self.groups[at.message + 1..].iter();
        let below: f64 = own.chain(later.map(|group| group.height)).sum();
        below < FAR
    }

    /// The first of the rows its reader's opening something brought that nobody ever measured, and how high all
    /// of those are taken to be.
    fn guessed(&self) -> Option<(At, f64)> {
        let mut found = None;
        for message in self.on_screen() {
            for (row, own) in self.groups[message].rows.iter().enumerate() {
                if own.asked == self.frame && own.guess {
                    found.get_or_insert((At { message, row }, 0.)).1 += own.height;
                }
            }
        }
        found
    }

    /// How far below the top of the view the row at `at` begins, laid out as `laid`, on screen or not.
    fn lies(&self, laid: &Laid, at: At) -> Option<f64> {
        let (first, y) = laid.rows.first()?;
        Some(self.top_of(at) - self.top_of(*first) + y)
    }

    /// Whether the column's end shows where the row at `at` begins at the top of the view. No more than a view of
    /// it is laid out for that.
    fn ends_from(&self, at: At) -> Result<bool, Step> {
        let (mut row, mut bottom) = (at, BEGINS + self.known(at)?);
        while bottom <= self.view {
            let Some(below) = self.below(row)? else {
                return Ok(bottom + self.pads[1] - self.view < AT_END);
            };
            row = below;
            bottom += self.known(row)?;
        }
        Ok(false)
    }

    /// How far below where it rests the end of the column lies, laid out as `laid` from its first row.
    fn left(&self, laid: &Laid) -> Result<f64, Step> {
        let Some(&(mut row, top)) = laid.rows.last() else {
            return Ok(0.);
        };
        let end = match laid.end {
            Some(end) => end,
            None => {
                let mut bottom = top + self.known(row)?;
                while let Some(below) = self.below(row)? {
                    row = below;
                    bottom += self.known(row)?;
                }
                bottom + self.pads[1]
            }
        };
        Ok(end - self.rest(row))
    }

    /// How far it goes down by itself from where it stood before it went down by `by` to where `laid` shows
    /// it: to its end, but no further than to where its last text begins, or what its reply came to, which it
    /// tells then. What is done after a text that shows whole from there is followed, though, and so is one
    /// whose reader asked for its end or went on in it, so that it begins out of sight.
    fn far(&self, laid: &Laid, by: f64) -> Result<(f64, Option<At>), Step> {
        let hung = laid.rows.first().map(|(first, y)| (*first, y + by));
        match self.stops_at(hung)? {
            Some((at, top)) => Ok((top - BEGINS, Some(at))),
            None => Ok((self.left(laid)? + by, None)),
        }
    }

    /// What it goes no further than the beginning of by itself (`far`), and how far below the top of the view that is
    /// where the view hangs on the row `hung` says, unless it goes to its end. Of what came no more is laid out for
    /// that than a view of it.
    fn stops_at(&self, hung: Option<Spot>) -> Result<Option<Spot>, Step> {
        let lies = |at: At| hung.map(|(own, y)| self.top_of(at) - self.top_of(own) + y);
        // Where nothing is left of what showed, all is yet to come.
        let top = |at: At| lies(at).unwrap_or(f64::INFINITY);
        if let Some(at) = self.answer_at() {
            return Ok((!self.ends_from(at)?).then(|| (at, top(at))));
        }
        if let Some(last) = self.groups.len().checked_sub(1) {
            self.ready(last)?;
        }
        let Some((begins, _)) = self.last_text() else {
            return Ok(None);
        };
        let top = top(begins);
        let is_behind = top < 0. && !self.is_named(&self.stays, begins) && !self.is_new(begins);
        let is_passed = self.passes(begins.message)
            || self.follows == Follows::AtOnce
            || self.reads_on(begins)
            || is_behind;
        let goes_on =
            is_passed || self.live && self.shows_whole(begins)? || self.ends_from(begins)?;
        Ok((!goes_on).then_some((begins, top)))
    }

    /// Whether the text that begins with the row at `at` shows whole from there, and what stands below it with it.
    fn shows_whole(&self, at: At) -> Result<bool, Step> {
        let rows = &self.groups[at.message].rows;
        let own = rows[at.row..].iter().take_while(|row| row.piece.words);
        let ends = at.row + own.count();
        let (mut high, mut under) = (BEGINS, self.pads[1]);
        for row in at.row..rows.len() {
            if high > self.view || row >= ends && under >= UNDER {
                break;
            }
            let own = self.known(At { row, ..at })?;
            match row < ends {
                true => high += own,
                false => under += own,
            }
        }
        Ok(high + under.min(UNDER) <= self.view)
    }

    /// How much further down a chat that follows its end lies in a view that became higher, or up in a lower one: the
    /// message box gave room back, or took some. A text that is read from its beginning stays.
    fn room(&self) -> f64 {
        let grew = self.view - self.was_high;
        match self.end {
            _ if self.was_high <= 0. || self.holds() || self.comes || self.looks => 0.,
            // As much as it covers of the end, or as there is above to come back.
            Some(end) if grew < 0. => -(-grew).min((end - self.view).max(0.)),
            _ => grew.clamp(0., self.past.max(0.)),
        }
    }

    /// The chat follows its end. Blank space below it is filled first, and what a running reply folds
    /// away leaves some, instead of pulling everything down. What is new then moves it up slowly.
    fn followed(&self, at: At, y: f64) -> Result<Laid, Step> {
        let y = y + self.room();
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
            Follows::AtOnce if self.answer_at().is_none() => self.at_its_end(),
            Follows::Off if self.glide.is_none() => Ok(Laid {
                following: false,
                ..laid
            }),
            Follows::Page if self.waits_for_page() => {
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

    /// How much of what a running reply folds away, or what gave way, leaves its room below the end of a chat that is
    /// on its way there (`followed`): by how much nearer the end came to the top of the view.
    fn folded(&self, at: At, y: f64) -> Result<f64, Step> {
        if !self.brings {
            return Ok(0.);
        }
        let end = self.from(at, y, Blank::Any)?.end;
        let nearer = end.map(|end| self.was_long - self.past - end);
        Ok(nearer.unwrap_or(0.).max(0.))
    }

    /// The chat is on its way to its end.
    fn glided(&self, glide: &Glide, turn: Option<f64>, at: At, y: f64) -> Result<Laid, Step> {
        let (is_held, at_once) = (self.is_held(), self.is_still());
        if at_once && !is_held && self.answer_at().is_none() {
            return self.at_its_end();
        }
        let space = self.space + self.folded(at, y)?;
        let laid = self.from(at, y, Blank::UpTo(space))?;
        let (left, begins) = match turn {
            Some(turn) => (self.left(&laid)?.min(turn), None),
            None => self.far(&laid, 0.)?,
        };
        let sent = self.hurries_now(turn);
        // What was just pressed may open yet, where it is.
        if self.is_pressed() {
            return Ok(Laid {
                following: true,
                rests: Some(glide.held(left.max(0.), 0., sent)),
                turn,
                ..laid
            });
        }
        // The chat may have too little above it for it to stand as far down as it was to.
        let (y, shift) = (self.lies(&laid, at).unwrap_or(y), laid.shift);
        let now = self.now.expect("a frame began");
        let step = glide.step(left.max(0.), self.view, now, sent);
        // A page that was turning as nobody saw it has turned by now.
        let is_back = |back: Back| back.unseen && back.frame == self.frame;
        let turned = turn.is_some() && self.back.is_some_and(is_back);
        let step = step.filter(|_| !at_once && !turned);
        let Some(own) = step else {
            // As good as there, where the end rests on a whole pixel of the display from now on.
            let laid = self.from(at, y - left.max(0.), Blank::UpTo(space))?;
            if laid.space == 0. && self.is_at_end(&laid) {
                return self.at_its_end();
            }
            return Ok(Laid {
                // What a reply came to is read from here on, whatever comes after it.
                following: self.answer_at().is_none() || begins.is_none(),
                shift: shift + laid.shift,
                begins,
                ..laid
            });
        };
        let laid = self.from(at, y - own.by, Blank::UpTo(space))?;
        Ok(Laid {
            following: true,
            shift: shift + laid.shift,
            step,
            turn: turn.map(|turn| turn - own.by),
            begins,
            ..laid
        })
    }

    /// The chat where what is new leads it by itself, for a reader who was away as that came: nobody saw it set off
    /// from where it `hung`, and what lies between the two is not laid out.
    fn caught_up(&self, hung: Option<Spot>) -> Result<Laid, Step> {
        let hung = hung.map(|(at, y)| (at, y + self.room()));
        if let Some((at, y)) = hung {
            self.ready(at.message)?;
            // What its reader made room below stays where it is until that is filled, as long as any of it is there.
            if self.space >= LEAST && y + self.known(at)? > 0. {
                let laid = self.from(at, y, Blank::Any)?;
                if laid.space > 0. {
                    return Ok(Laid {
                        following: true,
                        ..laid
                    });
                }
            }
        }
        let Some((begins, top)) = self.stops_at(hung)? else {
            return self.at_its_end();
        };
        let is_answer = self.answer_at().is_some();
        // One they saw that something has taken further up is read there.
        let stays = hung.filter(|_| !is_answer && top <= BEGINS && !self.is_new(begins));
        let (at, y) = stays.unwrap_or((begins, BEGINS));
        let laid = self.from(at, y, Blank::UpTo(0.))?;
        Ok(Laid {
            // What a reply came to is read from here on, whatever comes after it.
            following: !is_answer,
            begins: Some(begins),
            ..laid
        })
    }

    /// Takes the frame as it was laid out.
    fn settle(&mut self, laid: Laid) {
        let now = self.now.expect("a frame began");
        let was_pressed = self.is_pressed();
        let goes = self.goes.take();
        let scrolls = goes.is_some();
        let comes_back = matches!(goes, Some(Goes::Answer(_)));
        let goes_down = match goes {
            Some(Goes::By(by)) => by > 0.,
            Some(Goes::To { up, .. }) => !up,
            _ => false,
        };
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
        self.nudges(&laid.rows);
        if let Some(by) = moved {
            let drift = self.past - before - (by - laid.shift);
            if drift.abs() > HAIR {
                self.drift += drift;
                self.seen.moved(drift);
            }
        }
        // What it hung on until now, where its reader left it there.
        let hangs = !scrolls && (self.looks || !laid.following);
        let mut hung = self.anchor.filter(|_| hangs);
        if let Some(touch) = &mut self.touch {
            touch.left = touch.left.saturating_sub(1);
            let opened = touch.opened.is_some();
            hung = hung.filter(|_| !opened);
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
            None => self.glide = laid.rests,
        }
        if let Some(sent) = &mut self.sent {
            sent.drawn = true;
        }
        // A page that was turned stays.
        self.turn = laid.turn.filter(|_| self.glide.is_some());
        if self.turn.is_some_and(|left| left <= 0.6) {
            (self.glide, self.turn) = (None, None);
        }
        self.asks.take_if(|_| !laid.following);
        // They go elsewhere than to what they looked at.
        self.looks &= !scrolls;
        // It stands where it was going by itself: the ends that showed on the way are none its reader goes to.
        if self.answer.is_some() && !laid.following && !scrolls {
            self.seen.unseen();
        }
        // What a reply came to is gone to until its reader goes on, or something else passes it.
        self.comes &= was_pressed;
        let stands = |at: At| self.comes || self.top_of(at) >= self.past - HAIR;
        let stands = self.answer_at().is_some_and(stands);
        if !laid.following || !stands || scrolls && self.is_at_end(&laid) {
            (self.answer, self.comes) = (None, false);
        }
        if comes_back && let Some(at) = laid.begins {
            self.answer = Some(self.named(at));
        }
        let mut last = self.groups.iter().rev().map(|group| group.id.clone());
        self.last = Some([last.next(), last.next()]);
        if goes_down
            && let Some(at) = self.last_begun()
            && self.top_of(at) < self.past
        {
            self.reads = Some(self.named(at));
        }
        let goes_on = laid.step.is_some() && laid.begins.is_none();
        let goes_on = goes_on || scrolls || self.is_at_end(&laid);
        let text = laid.following.then(|| self.last_text()).flatten();
        self.stays = text.and_then(|(at, _)| {
            let shows = self.top_of(at) >= self.past;
            (shows || !goes_on && self.is_named(&self.stays, at)).then(|| self.named(at))
        });
        if self.rise.is_some_and(|rise| rise.left(now).is_none()) || scrolls {
            self.rise = None;
        }
        if scrolls || self.past != before || self.stands.is_none() {
            self.stands = Some(now);
        }
        // A text it stands at the beginning of keeps its place, whatever becomes of what shows above that.
        let mut rows = laid.rows.iter();
        let begins = laid.begins.filter(|_| laid.step.is_none());
        let holds = begins.or(hung.map(|(at, _)| at));
        let holds = rows.find(|(at, _)| holds == Some(*at));
        self.anchor = holds.or(laid.rows.first()).copied();
        // What came while its reader was away waits under a press, and has its time once that is over.
        let presses = self.held || self.touch.is_some();
        if let Some(back) = &mut self.back {
            let until = back.until.unwrap_or(now + CATCHES_UP);
            back.until = (!presses).then_some(until);
        }
        (self.end, self.was_high, self.was_long) = (laid.end, self.view, self.content());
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
