//! What compacting the chat would leave and what would go, before it is done (4C of the ways drawn on
//! 2026-12-28): the picture shows it beside what there is now.
use super::{
    history::{KINDS, NAMES, Shares, TALK},
    used::Used,
};
use crate::kit::{El, el, go, icon, tokens};
use gpui_kit::App;

/// How little of a kind is not told of among what goes, and how many names of what is read again.
const LITTLE: u64 = 900;
const NAMED: usize = 6;

fn line(kind: usize, name: &'static str, size: f64) -> El {
    let (class, _, glyph) = NAMES[kind];
    el("li")
        .class(&format!("c-{class}"))
        .child(icon(glyph, 14.))
        .child(el("span").child(name))
        .child(el("b").child(tokens(size)))
}

/// Those that are read again when needed, by their names.
fn again(read: &[&Used]) -> Option<String> {
    let names = read.iter().map(|own| own.thing.name.as_ref());
    let names: Vec<&str> = names.take(NAMED).collect();
    let more = read.len().saturating_sub(NAMED);
    let said = names.join(", ");
    let said = if more > 0 {
        format!("{said} and {more} more")
    } else {
        said
    };
    let are = if read.len() > 1 { "are" } else { "is" };
    (!read.is_empty()).then(|| format!("{said} {are} read again when needed."))
}

/// What is known of a chat that is to be compacted: what is there, about how many tokens of it are left, and what is
/// read again then.
pub struct Known<'a> {
    pub shares: &'a Shares,
    pub left: f64,
    pub read: &'a [&'a Used<'a>],
}

/// What stays and what goes, as far as it is `known`, which it is in a moment while something `waits`, and whether to do
/// it: that is asked in any case.
pub fn draw(
    known: Option<Known>,
    waits: bool,
    can: bool,
    ends: impl Fn(bool, &mut App) + Clone + 'static,
) -> El {
    let (does, stops) = (ends.clone(), ends);
    let reads = (known.is_none() && waits).then(|| el("p.none").child("Reading\u{2026}"));
    el("div.ct-before")
        .children(known.map(told).unwrap_or_default())
        .children(reads)
        .child(
            el("div.acts")
                .child(
                    go("Compact")
                        .key("compact/do")
                        .disabled(!can)
                        .press(move |_, _, cx| does(true, cx)),
                )
                .child(
                    el("button.soft")
                        .key("compact/cancel")
                        .child("Cancel")
                        .press(move |_, _, cx| stops(false, cx)),
                ),
        )
}

fn told(Known { shares, left, read }: Known) -> Vec<El> {
    let total: u64 = shares.iter().map(|own| own.all()).sum();
    let start: u64 = shares.iter().map(|own| own.stays).sum();
    let kept = (0..KINDS).filter(|kind| shares[*kind].stays > 0);
    let kept = kept.map(|kind| line(kind, NAMES[kind].1, shares[kind].stays as f64));
    let summary = (left - start as f64).max(0.);
    let mut gone: Vec<(usize, u64)> = (0..KINDS)
        .map(|kind| (kind, shares[kind].all() - shares[kind].stays))
        .filter(|(_, size)| *size > LITTLE)
        .collect();
    gone.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    let gone = gone.into_iter();
    let gone = gone.map(|(kind, size)| line(kind, NAMES[kind].1, size as f64));
    let box_of = |class: &str, name: &'static str, size: String, rows: Vec<El>| {
        el("div")
            .class(class)
            .child(el("h4").child(name).child(el("small").child(size)))
            .child(el("ul").children(rows))
    };
    let stays = box_of(
        "stays",
        "Stays",
        format!("about {}", tokens(left)),
        kept.chain([line(TALK, "A summary", summary)]).collect(),
    );
    let goes = box_of(
        "goes",
        "Goes",
        tokens(total.saturating_sub(start) as f64),
        gone.collect(),
    );
    let again = again(read).map(|says| el("p.none").child(says));
    [stays, goes].into_iter().chain(again).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::known::{Kind, Thing};

    #[test]
    fn what_is_read_again_is_named_as_far_as_that_can_be_read() {
        let thing = |name: &str| Thing {
            key: name.to_owned().into(),
            kind: Kind::Memory,
            name: name.to_owned().into(),
            path: None,
            marks: Vec::new(),
            had: Vec::new(),
            tokens: None,
            reply: "r".into(),
            account: None,
        };
        let things: Vec<Thing> = ["a", "b", "c", "d", "e", "f", "g", "h"].map(thing).into();
        let all: Vec<Used> = things.iter().map(Used::plain).collect();
        let said = |many: usize| again(&all.iter().take(many).collect::<Vec<_>>());
        assert_eq!(said(0), None);
        assert_eq!(said(1).as_deref(), Some("a is read again when needed."));
        assert_eq!(said(2).as_deref(), Some("a, b are read again when needed."));
        let eight = "a, b, c, d, e, f and 2 more are read again when needed.";
        assert_eq!(said(8).as_deref(), Some(eight));
    }
}
