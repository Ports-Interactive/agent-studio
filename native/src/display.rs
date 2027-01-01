//! What the display showed of a window that moves, for the checks. When the window's thread drew its frames says nothing of
//! that: one that comes a moment too late for the compositor is shown a whole frame of the display's later, or never.
use gpui_kit::ShownFrames;
use std::fmt;

/// What the system tells as the window is free to draw its next frame.
#[derive(Clone, Copy, Debug)]
pub struct Told {
    pub frames: ShownFrames,
    /// For how many frames of the display the compositor was late itself by then.
    pub missed: u32,
}

/// The compositor, by what it tells of its own frames. Now and then it is late itself, as while the graphics card is busy, and
/// every window on the display stands still then.
#[derive(Debug, Default)]
pub struct Compositor {
    shown: Option<u32>,
    pub missed: u32,
}

impl Compositor {
    /// It brought a frame with the one of the display that has the number `refresh`, so many later than it was for. Of the
    /// display's frames before that, to the last it brought one with, it had nothing to bring for the others.
    pub fn brought(&mut self, refresh: u32, late: u32) {
        let before = self.shown.replace(refresh);
        let without = before.map_or(0, |before| refresh.saturating_sub(before.saturating_add(1)));
        self.missed += without.min(late);
    }
}

/// What the display showed while the window moved. `still` and `unseen` are the least it can have been: of two of its
/// frames that went by while the window drew none, one that showed nothing new and one of the window's that came in the
/// place of another cancel each other out.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// So many times the system told of it, from one that the window was free to draw to the next.
    pub times: u32,
    /// So many frames of the display's own went by,
    pub of: u32,
    /// of which these had nothing new to show, though the window moved,
    pub still: u32,
    /// and of them the compositor was late for these itself.
    pub missed: u32,
    /// So many frames the window drew,
    pub drawn: u32,
    /// of which nobody saw these: another was drawn over it before there was room, or the next came in its place.
    pub unseen: u32,
}

impl Shown {
    /// By what was told each time the window was free to draw, if it was. It moves for as long as it draws a frame each
    /// time. None where the system told of none of that.
    pub fn of(told: &[Option<Told>]) -> Option<Self> {
        let (mut all, mut movement) = (Self::default(), Self::default());
        // The last frame that was handed over before what moves now began to, and what was handed over while it is counted.
        let (mut rested, mut handed) = (None, 0);
        for pair in told.windows(2) {
            let both = pair[0].zip(pair[1]).filter(|(was, is)| {
                is.frames.drawn > was.frames.drawn && is.frames.handed >= was.frames.handed
            });
            let Some((before, after)) = both else {
                all.ends(std::mem::take(&mut movement), std::mem::take(&mut handed));
                rested = None;
                continue;
            };
            let (was, is) = (before.frames, after.frames);
            // What stands there until its first frame shows was at rest.
            if was.shown <= *rested.get_or_insert(was.handed) {
                continue;
            }
            let passed = is.refresh.saturating_sub(was.refresh);
            let came = is.shown.saturating_sub(was.shown);
            movement.times += 1;
            movement.of += passed;
            movement.still += passed.saturating_sub(came);
            movement.missed += after.missed - before.missed;
            movement.drawn += is.drawn - was.drawn;
            movement.unseen += came.saturating_sub(passed);
            handed += is.handed - was.handed;
        }
        all.ends(movement, handed);
        (all.of > 0).then_some(all)
    }

    /// A movement is over, in which so many frames were handed over.
    fn ends(&mut self, movement: Self, handed: u32) {
        self.times += movement.times;
        self.of += movement.of;
        self.still += movement.still;
        // What it was late for while another moved leaves nothing of this one excused.
        self.missed += movement.missed.min(movement.still);
        self.drawn += movement.drawn;
        self.unseen += movement.unseen + movement.drawn.saturating_sub(handed);
    }

    /// Of a hundred frames of the display, how many had nothing new to show.
    pub fn stood_still(&self) -> f64 {
        share(self.still, self.of)
    }

    /// And how many the compositor was late for itself.
    pub fn was_late(&self) -> f64 {
        share(self.missed, self.of)
    }

    /// Of a hundred frames of the window, how many nobody saw.
    pub fn went_unseen(&self) -> f64 {
        share(self.unseen, self.drawn)
    }
}

fn share(part: u32, of: u32) -> f64 {
    f64::from(part) * 100. / f64::from(of.max(1))
}

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "of {} frames of the display {:.1}% had nothing new, {:.1}% since the compositor was late itself, and of {} the \
             window drew {:.1}% were never seen",
            self.of,
            self.stood_still(),
            self.was_late(),
            self.drawn,
            self.went_unseen(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One after another: how many frames of the display went by, how many the window drew meanwhile and handed over, how
    /// many new ones showed, and how many the compositor was late for.
    fn told(times: impl IntoIterator<Item = [u32; 5]>) -> Vec<Option<Told>> {
        let frames = ShownFrames {
            drawn: 10,
            handed: 10,
            shown: 10,
            refresh: 100,
        };
        let mut now = Told { frames, missed: 7 };
        let mut all = vec![Some(now)];
        for [passed, drew, handed, came, missed] in times {
            now.frames.refresh += passed;
            now.frames.drawn += drew;
            now.frames.handed += handed;
            now.frames.shown += came;
            now.missed += missed;
            all.push(Some(now));
        }
        all
    }

    /// As it goes along: each time a frame is drawn, and one is shown that was drawn two before.
    const GOES: [u32; 5] = [1, 1, 1, 1, 0];
    /// Nothing new shows, for the window's own sake.
    const STILL: [u32; 5] = [1, 1, 1, 0, 0];

    /// A movement of so many frames, from the first that shows on.
    fn moves(frames: usize) -> Vec<[u32; 5]> {
        [vec![STILL; 2], vec![GOES; frames]].concat()
    }

    /// What is on its way as it ends shows while it rests.
    fn rests(long: usize) -> Vec<[u32; 5]> {
        [vec![[1, 0, 0, 1, 0]; 2], vec![[1, 0, 0, 0, 0]; long]].concat()
    }

    /// What showed of it, as [times, of, still, missed, drawn, unseen].
    fn shown(times: &[Vec<[u32; 5]>]) -> Option<[u32; 6]> {
        let all = Shown::of(&told(times.concat()))?;
        Some([
            all.times, all.of, all.still, all.missed, all.drawn, all.unseen,
        ])
    }

    #[test]
    fn what_moves_is_told_from_what_rests() {
        assert_eq!(shown(&[rests(50)]), None);
        assert_eq!(shown(&[moves(40)]), Some([39, 39, 0, 0, 39, 0]));
        let twice = [moves(40), rests(50), moves(30)];
        assert_eq!(shown(&twice), Some([68, 68, 0, 0, 68, 0]));
        // One that the display never showed anything of.
        assert_eq!(shown(&[vec![STILL; 40]]), None);
        assert_eq!(Shown::of(&[]), None);
    }

    /// The display has shown all there was by then, as it has of a window that rests.
    #[test]
    fn a_window_that_was_late_while_it_moved_did_not_rest() {
        // A frame that took 104 ms, after which there is none on its way.
        let stall = vec![[25, 1, 1, 2, 0], STILL, STILL];
        let all = Shown::of(&told([moves(400), stall, moves(400)].concat())).unwrap();
        assert_eq!((all.still, all.missed), (23 + 2 + 2, 0));
        assert!(all.stood_still() > 2.5, "{all}");
    }

    #[test]
    fn a_frame_nobody_saw_is_one_of_those_drawn() {
        // The next came in its place.
        let passed_over = vec![STILL, [1, 1, 1, 2, 0]];
        let all = shown(&[moves(40), passed_over, vec![GOES; 9]]);
        assert_eq!(all, Some([50, 50, 1, 0, 50, 1]));
        // Or another was drawn over it, since there was no room.
        let no_room = vec![[1, 1, 0, 1, 0]; 30];
        let all = Shown::of(&told([moves(11), no_room].concat())).unwrap();
        assert_eq!((all.drawn, all.unseen), (40, 30));
        assert_eq!(all.went_unseen(), 75.);
        // Never more than there are.
        let jumps = [moves(2), vec![[1, 1, 1, 3, 0]]].concat();
        let all = Shown::of(&told(jumps)).unwrap();
        assert!(all.went_unseen() <= 100., "{all}");
    }

    #[test]
    fn what_the_compositor_was_late_for_is_told_apart() {
        let late = vec![[1, 1, 1, 0, 1], STILL];
        let all = shown(&[moves(40), late, vec![GOES; 38]]);
        assert_eq!(all, Some([79, 79, 2, 1, 79, 0]));
        // Not for another movement, which it was late for and that showed all.
        let first = [moves(200), vec![STILL; 20], vec![GOES; 200]].concat();
        let other = [moves(200), vec![[1, 1, 1, 1, 1]; 5], vec![GOES; 215]].concat();
        let all = shown(&[first, rests(60), other]).unwrap();
        assert_eq!((all[2], all[3]), (20, 0));
    }

    /// Between two readings far apart anything may have been.
    #[test]
    fn what_the_system_did_not_tell_of_is_not_counted() {
        let mut readings = told(moves(40));
        let last = told(moves(900)).pop().unwrap();
        readings.extend(vec![None; 898]);
        readings.push(last);
        assert_eq!(Shown::of(&readings).unwrap().times, 39);
    }

    #[test]
    fn the_compositor_is_late_only_for_what_it_was_to_bring() {
        let mut own = Compositor::default();
        let mut missed = |refresh, late| {
            own.brought(refresh, late);
            own.missed
        };
        assert_eq!([missed(100, 0), missed(101, 0)], [0, 0]);
        assert_eq!(missed(103, 1), 1);
        // It stays behind, and nothing stands still for that.
        assert_eq!([missed(104, 1), missed(105, 1)], [1, 1]);
        // No window had anything for it, and then it was late for the next.
        assert_eq!(missed(140, 0), 1);
        assert_eq!(missed(150, 2), 3);
    }
}
