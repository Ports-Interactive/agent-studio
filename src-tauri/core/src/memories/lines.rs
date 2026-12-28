//! Where a line of a list goes back to, whatever others made of that list since.

/// Where the line goes among `now` that stood at `at` among `was`: by the nearest to it that is still there with all
/// that stood between them, before it or after it, and otherwise by the nearest. A line that stands twice tells nothing
/// by itself, and the end of a list stays its end. None where nothing is left that says it.
pub fn place_of(at: usize, was: &[&str], now: &[&str]) -> Option<usize> {
    let once = |own: &str, all: &[&str]| {
        let mut found = all.iter().enumerate().filter(|(_, line)| **line == own);
        let (first, more) = (found.next()?.0, found.next());
        (!own.trim().is_empty() && more.is_none()).then_some(first)
    };
    let at = at.min(was.len());
    let stands = |own: usize| once(was[own], was).and_then(|_| Some((own, once(was[own], now)?)));
    // What stands twice, or says nothing, is still between them where it was. Each is how far away that is, whether all
    // of it is there, and the place it says.
    let before = (0..at).rev().find_map(stands).map(|(own, place)| {
        let between = &was[own + 1..at];
        let mut found = place + 1;
        for line in between {
            found += usize::from(now.get(found) == Some(line));
        }
        (at - own, found == place + 1 + between.len(), found)
    });
    let after = (at + 1..was.len()).find_map(stands);
    let after = after.or(before.map(|_| (was.len(), now.len())));
    let after = after.map(|(own, place)| {
        let between = &was[(at + 1).min(own)..own];
        let mut found = place;
        for line in between.iter().rev() {
            found -= usize::from(found > 0 && now[found - 1] == *line);
        }
        (own - at, found + between.len() == place, found)
    });
    // The end says less than a line that is still there does: others go on writing behind it.
    let is_end = !(at + 1..was.len()).any(|own| stands(own).is_some());
    let near = |own: &(usize, bool, usize), is_end: bool| match own.1 {
        true => (u8::from(is_end), own.0),
        false => (2, own.0),
    };
    let first = before.as_ref().map(|own| near(own, false));
    let last = after.as_ref().map(|own| near(own, is_end));
    match (first, last) {
        (Some(first), Some(last)) if first <= last => before,
        (Some(_), None) => before,
        _ => after,
    }
    .map(|(_, _, place)| place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_goes_back_among_those_it_stood_among() {
        for (was, at, now, place) in [
            // Under its own heading, whatever came or went before that.
            ("# A|- a|# B|- b", 1, "# A|# B|- c", 1),
            ("# A|- a|# B|- b", 3, "# A|# B|- c", 2),
            ("# A|# B|- b", 2, "# C|- c|# A|- a|# B", 5),
            // What is empty, or stands twice, is still between them.
            ("# A||- a|- b", 2, "# A||- b", 2),
            ("- a||# B", 0, "|# B|- b", 0),
            // A line right beside it says more than the end does, and the end more than one that is gone.
            ("# A||- a", 2, "# A||# B||- b", 2),
            ("# A|- a|# B|- b", 3, "# A|- a|# C", 3),
        ] {
            let lines = |own: &'static str| own.split('|').collect::<Vec<_>>();
            assert_eq!(
                place_of(at, &lines(was), &lines(now)),
                Some(place),
                "{was} {now}"
            );
        }
        assert_eq!(place_of(1, &["- a", "- b"], &["- c"]), None);
    }
}
