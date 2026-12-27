//! The rows of the column: what they are, how high each is as far as that is known, and where it lies.
use super::{super::super::Piece, At, Column, Group, HAIR, Made, Row, Spot, Touch};
use gpui_kit::SharedString;
use std::{collections::HashMap, ops::Range};

impl Column {
    /// The room above the first row and below the last.
    pub fn set_pads(&mut self, pads: [f64; 2]) {
        self.pads = pads;
    }

    /// Has every row laid out, for a column too short to take long: the scrollbar tells from the
    /// first how long it is, and its end rests where that of a page does.
    pub fn lay_out_whole(&mut self, whole: bool) {
        self.whole = whole;
    }

    /// Takes the chat's messages in their order, each with a guess at how high it is. Those it had
    /// keep their rows.
    pub fn set_messages(&mut self, messages: impl Iterator<Item = (SharedString, f64)>) {
        let mut held: HashMap<SharedString, (usize, Group)> = std::mem::take(&mut self.groups)
            .into_iter()
            .enumerate()
            .map(|(at, group)| (group.id.clone(), (at, group)))
            .collect();
        let mut moved = HashMap::new();
        let mut groups = Vec::with_capacity(messages.size_hint().0);
        for (id, guess) in messages {
            let group = held.remove(&id).map(|(at, group)| {
                moved.insert(at, groups.len());
                group
            });
            groups.push(group.unwrap_or(Group {
                id,
                made: Made::default(),
                stale: true,
                rows: Vec::new(),
                height: guess,
            }));
        }
        self.groups = groups;
        // Where the row the view hangs on is gone, it hangs on the first below that is not.
        let place = |at: At| {
            let message = *moved.get(&at.message)?;
            Some(At { message, ..at })
        };
        let shown = std::mem::take(&mut self.shown);
        let still = |(at, y): &Spot| Some((place(*at)?, *y));
        self.anchor = self
            .anchor
            .as_ref()
            .and_then(still)
            .or_else(|| shown.iter().find_map(still));
        self.shown = shown.iter().filter_map(still).collect();
        if let Some(touch) = &mut self.touch {
            touch.anchors = touch.anchors.map(|anchor| anchor.as_ref().and_then(still));
            touch.instead = touch.instead.as_ref().and_then(still);
        }
    }

    pub fn len(&self) -> usize {
        self.groups.len()
    }

    pub fn id(&self, message: usize) -> &SharedString {
        &self.groups[message].id
    }

    pub fn piece(&self, at: At) -> &Piece {
        &self.groups[at.message].rows[at.row].piece
    }

    /// How high a row is, once it was laid out.
    pub fn height(&self, at: At) -> Option<f64> {
        let row = &self.groups[at.message].rows[at.row];
        row.known.then_some(row.height)
    }

    /// The row below the one numbered `after`, or the first of all, and none past the last. Or the
    /// message whose rows have to be made before that is known.
    pub fn next_row(&self, after: Option<u64>) -> Result<Option<At>, usize> {
        let mut at = At { message: 0, row: 0 };
        if let Some(after) = after {
            at = At::numbered(after);
            at.row += 1;
        }
        while let Some(group) = self.groups.get(at.message) {
            if group.stale {
                return Err(at.message);
            }
            if at.row < group.rows.len() {
                return Ok(Some(at));
            }
            at = At {
                message: at.message + 1,
                row: 0,
            };
        }
        Ok(None)
    }

    /// Where the message `id` is.
    pub fn message(&self, id: &str) -> Option<usize> {
        self.groups.iter().position(|group| group.id == id)
    }

    /// The message and the row numbered `number` (`At::number`), by their names.
    pub fn names(&self, number: u64) -> Option<(SharedString, SharedString)> {
        let at = At::numbered(number);
        let group = self.groups.get(at.message)?;
        Some((group.id.clone(), group.rows.get(at.row)?.piece.key.clone()))
    }

    /// The row named `key` of the message at `message`, once its rows are made.
    pub fn row(&self, message: usize, key: &str) -> Option<At> {
        let mut rows = self.groups[message].rows.iter();
        let row = rows.position(|row| row.piece.key == key)?;
        Some(At { message, row })
    }

    /// Where the row named `key` is, among the messages whose rows are made.
    pub fn find_row(&self, key: &str) -> Option<Spot> {
        self.groups.iter().enumerate().find_map(|(message, group)| {
            let row = group.rows.iter().position(|row| row.piece.key == key)?;
            let at = At { message, row };
            Some((at, self.top_of(at) - self.past))
        })
    }

    /// What the rows of the message at `message` were made of, or none until they are made.
    pub fn generation(&self, message: usize) -> Option<u64> {
        let group = &self.groups[message];
        (!group.stale).then_some(group.made.generation)
    }

    /// The rows of the message at `message` are made again once they are near the view.
    pub fn stale(&mut self, message: usize) {
        self.groups[message].stale = true;
    }

    /// The messages whose rows are on screen.
    pub fn on_screen(&self) -> Range<usize> {
        match (self.shown.first(), self.shown.last()) {
            (Some((first, _)), Some((last, _))) => first.message..last.message + 1,
            _ => 0..0,
        }
    }

    /// Takes the rows `step` asked for, and what they were made of. Those that are the same thing as
    /// before keep their heights, and the view its place among them.
    pub fn made(&mut self, message: usize, pieces: Vec<Piece>, made: Made) {
        let (mean, frame) = (self.mean.0, self.frame);
        let group = &self.groups[message];
        let was_made = !group.rows.is_empty();
        let by_itself = made.is_by_itself(&group.made);
        let opens = was_made && made.opens(&group.made);
        // What comes into something that was open as the chat was shown is followed, as a picture is
        // that gets its size.
        let waited = was_made && made.arrived != group.made.arrived;
        if waited && self.opened_in.contains(&group.id) {
            self.arrives();
        }
        let pressed = self.pressed().filter(|at| at.message == message);
        let group = &mut self.groups[message];
        // A row never measured is about as high as others are, and the first ones of a message
        // together as high as it was taken to be, so that the column stays as long as it was.
        let share = group.height / pieces.len().max(1) as f64;
        let guess = if was_made { mean } else { mean.max(share) };
        let high = group.height;
        let old = std::mem::take(&mut group.rows);
        let mut places: HashMap<&SharedString, usize> = HashMap::with_capacity(old.len());
        for (at, row) in old.iter().enumerate() {
            places.insert(&row.piece.key, at);
        }
        let mut now = HashMap::with_capacity(pieces.len());
        let mut same = old.len() == pieces.len();
        let mut theirs = false;
        let mut rows = Vec::with_capacity(pieces.len());
        for (at, piece) in pieces.into_iter().enumerate() {
            let before = places.get(&piece.key).copied();
            same &= before == Some(at);
            if let Some(before) = before {
                now.insert(before, at);
            }
            // What one presses may keep by itself what it opened, and only its row tells of that.
            let is_pressed = pressed.is_some_and(|pressed| before == Some(pressed.row));
            let before = before.map(|before| &old[before]);
            let known =
                before.is_some_and(|before| before.known && before.piece.version == piece.version);
            let asked = match before {
                Some(before) => {
                    let opened = opens || is_pressed && !by_itself;
                    before.asked == frame || before.known && opened
                }
                None => opens,
            };
            theirs |= asked && !known;
            rows.push(Row {
                height: before.map_or(guess, |before| before.height),
                known,
                guess: before.is_none_or(|before| before.guess),
                asked: if asked && !known { frame } else { 0 },
                frame: 0,
                piece,
            });
        }
        group.height = rows.iter().map(|row| row.height).sum();
        group.rows = rows;
        (group.made, group.stale) = (made, false);
        let grew = group.height - high;
        self.brings |= was_made && (by_itself || !same);
        if let Some(touch) = &mut self.touch {
            // Rows that came and went for it, whose own heights are yet to be known.
            if opens && !same {
                *touch.opened.get_or_insert_default() += grew;
            }
            if theirs || opens && !same {
                self.opened_in.insert(self.groups[message].id.clone());
            }
        }
        if same || !was_made {
            return;
        }
        // Heights as they were tell where the rows that stay were.
        let tops: Vec<f64> = old
            .iter()
            .scan(0., |top, row| {
                let own = *top;
                *top += row.height;
                Some(own)
            })
            .collect();
        let exactly = |(at, y): Spot| match at.message == message {
            true => now.get(&at.row).map(|row| (At { message, row: *row }, y)),
            false => Some((at, y)),
        };
        // The nearest that stays, below or else above, keeps its place.
        let nearest = |(at, y): Spot| {
            if at.message != message {
                return Some((at, y));
            }
            let stays = |row: usize| {
                let new = *now.get(&row)?;
                Some((At { message, row: new }, y + tops[row] - tops[at.row]))
            };
            let below = (at.row..old.len()).find_map(stays);
            below.or_else(|| (0..at.row).rev().find_map(stays))
        };
        self.anchor = self.anchor.and_then(nearest);
        if let Some(touch) = &mut self.touch {
            if let Some((at, y)) = touch.anchors[1]
                && at.message == message
                && !now.contains_key(&at.row)
            {
                let before = (0..at.row).rev().find_map(|row| now.get(&row));
                touch.instead = before.map(|row| (At { message, row: *row }, y));
            }
            touch.anchors = touch.anchors.map(|anchor| anchor.and_then(exactly));
        }
        let shown = std::mem::take(&mut self.shown);
        self.shown = shown.into_iter().filter_map(exactly).collect();
        if self.anchor.is_none() {
            self.anchor = self.shown.first().copied();
        }
    }

    /// The row that was pressed, as long as what that opened may still come.
    fn pressed(&self) -> Option<At> {
        let [_, pressed] = self.touch.as_ref()?.anchors;
        Some(pressed?.0)
    }

    /// What something opened waited for is there: it changes heights as the press that opened it did,
    /// and what is read keeps its place.
    fn arrives(&mut self) {
        if self.touch.is_none() && self.goes.is_none() {
            self.touch = Some(Touch {
                anchors: [self.shown.first().copied(), None],
                instead: None,
                opened: None,
                left: 1,
            });
        }
    }

    /// Takes how high a row is.
    pub fn measured(&mut self, at: At, height: f32) {
        let height = f64::from(height);
        let is_pressed = self.pressed() == Some(at);
        let group = &mut self.groups[at.message];
        let row = &mut group.rows[at.row];
        let grew = height - row.height;
        // Whatever else turns out higher or lower does so by itself, however soon after a press.
        if (row.asked == self.frame || row.known && is_pressed)
            && grew.abs() > HAIR
            && let Some(touch) = &mut self.touch
        {
            *touch.opened.get_or_insert_default() += grew;
        }
        if !row.known {
            let (mean, count) = &mut self.mean;
            *count = count.saturating_add(1);
            *mean += (height - *mean) / f64::from(*count);
        }
        row.height = height;
        (row.known, row.guess, row.asked) = (true, false, 0);
        row.frame = self.frame;
        group.height += grew;
    }

    /// How high all of it is, as far as that is known.
    pub(super) fn content(&self) -> f64 {
        let rows: f64 = self.groups.iter().map(|group| group.height).sum();
        self.pads[0] + rows + self.pads[1]
    }

    /// Whether the height of every row above `at` is known.
    pub(super) fn knows_above(&self, at: At) -> bool {
        let known = |rows: &[Row]| rows.iter().all(|row| row.known);
        let above = self.groups[..at.message].iter();
        let group = &self.groups[at.message];
        above.rev().all(|group| !group.stale && known(&group.rows)) && known(&group.rows[..at.row])
    }

    /// Whether the height of every row below those on screen is known, and so where the end is.
    pub(super) fn knows_below(&self) -> bool {
        let Some((last, _)) = self.shown.last() else {
            return true;
        };
        let known = |rows: &[Row]| rows.iter().all(|row| row.known);
        let group = &self.groups[last.message];
        let below = &self.groups[last.message + 1..];
        !group.stale
            && group.rows.get(last.row + 1..).is_none_or(known)
            && below.iter().all(|group| !group.stale && known(&group.rows))
    }

    /// How far from the beginning the row at `at` begins.
    pub(super) fn top_of(&self, at: At) -> f64 {
        let above = self.groups[..at.message].iter();
        let above: f64 = above.map(|group| group.height).sum();
        let own = self.groups[at.message].rows[..at.row].iter();
        self.pads[0] + above + own.map(|row| row.height).sum::<f64>()
    }
}
