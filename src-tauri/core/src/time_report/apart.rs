//! Tells what a reply read apart from its commands and tools where its computer did not yet
//! (`withReading` in src/lib/time-report.ts): the ledgers of replies from before 2026-12-26, whose
//! version is the first, count a command that only looks as a command and a read as a tool. How much of
//! the two was reading is told by the times the reply's own calls took.
use super::{kinds::Kind, reading::Slice};

/// A call of the reply's own agent that ended.
pub(super) struct Own {
    /// It ran a command, whose time counted as that and not as a tool's.
    pub command: bool,
    pub reads: bool,
    /// When it ran, or for how long where that is not known.
    pub run: Result<(f64, f64), f64>,
}

impl Own {
    fn ms(&self) -> f64 {
        match self.run {
            Ok((from, to)) => to - from,
            Err(ms) => ms,
        }
    }
}

pub(super) fn tell_reading(spent: &mut Vec<(Kind, f64)>, slices: &mut [Slice], calls: &[Own]) {
    let mut reading = 0.;
    for (kind, command) in [(Kind::Commands, true), (Kind::Tools, false)] {
        let of = |reads: bool| {
            let calls = calls.iter().filter(|call| call.command == command);
            let calls = calls.filter(|call| call.reads || !reads);
            calls.map(Own::ms).sum::<f64>()
        };
        let (all, read) = (of(false), of(true));
        let Some((_, ms)) = spent.iter_mut().find(|(known, _)| *known == kind) else {
            continue;
        };
        if read > 0. {
            let read = (*ms * read / all).round();
            *ms -= read;
            reading += read;
        }
    }
    if reading == 0. {
        return;
    }
    spent.retain(|(_, ms)| *ms > 0.);
    spent.push((Kind::Reading, reading));
    // A stretch goes to reading where that took more of it than the other calls did.
    let mut told = vec![(0., 0.); slices.len()];
    for call in calls {
        let Ok((from, to)) = call.run else { continue };
        let first = slices.partition_point(|slice| slice.start + slice.ms <= from);
        let over = slices[first..].iter().zip(&mut told[first..]);
        for (slice, (read, other)) in over.take_while(|(slice, _)| slice.start < to) {
            let overlap = to.min(slice.start + slice.ms) - from.max(slice.start);
            *(if call.reads { read } else { other }) += overlap;
        }
    }
    for (slice, (read, other)) in slices.iter_mut().zip(told) {
        if matches!(slice.kind, Kind::Commands | Kind::Tools) && read > other {
            slice.kind = Kind::Reading;
        }
    }
}
