//! What the parts of the page say alike: sizes, times, and what a file is.
use super::data::{Agent, Flag, Item, Kind, Loads, Look, Off, Used};
use crate::{
    format,
    kit::{El, el, many},
};
use gpui_kit::SharedString;

const DAY: i64 = 24 * 60 * 60;

/// So many tokens in a column: 850, 5.6K, 65K, 1.2M.
pub fn size(tokens: u64) -> String {
    match tokens {
        0..1000 => tokens.to_string(),
        1000..9950 => format!("{:.1}K", tokens as f64 / 1000.),
        9950..999_500 => format!("{}K", (tokens as f64 / 1000.).round()),
        _ => format!("{:.1}M", tokens as f64 / 1e6),
    }
}

/// How long ago something was: Today, Yesterday, 9 days, 3 weeks, 4 months.
pub fn ago(at: i64, now: i64) -> String {
    let of = |at: i64| format::start_of_day(at * 1000) / 1000;
    match (of(now) - of(at) + DAY / 2) / DAY {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        days @ 2..14 => format!("{days} days"),
        days @ 14..60 => format!("{} weeks", (days as f64 / 7.).round()),
        days => format!("{} months", (days as f64 / 30.).round()),
    }
}

/// The same within a sentence: today, 5 weeks ago.
pub fn since(at: i64, now: i64) -> String {
    match ago(at, now).as_str() {
        day @ ("Today" | "Yesterday") => day.to_lowercase(),
        long => format!("{long} ago"),
    }
}

/// The day something was on, with its year where that is long ago: Dec 5.
pub fn day(at: i64, now: i64) -> String {
    let look = match now - at > 300 * DAY {
        true => format::Look::Date,
        false => format::Look::MonthDay,
    };
    format::time(at * 1000, look)
}

/// `path` as its computer's own programs write it, which chats name their folders by.
pub fn native(path: &str) -> String {
    match path.get(1..2) == Some(":") {
        true => path.replace('/', "\\"),
        false => path.to_owned(),
    }
}

pub fn icon_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Instructions => "file-text",
        Kind::List => "list",
        Kind::Rule => "signpost",
        Kind::Memory => "brain",
        Kind::Skill => "sparkles",
    }
}

pub fn loaded(loads: Loads) -> &'static str {
    match loads {
        Loads::Start => "At every start",
        Loads::Touch => "With certain files",
        Loads::Look => "When looked up",
        Loads::Use => "When used",
    }
}

/// The same in a column of the table.
pub fn loaded_short(loads: Loads) -> &'static str {
    match loads {
        Loads::Start => "Every start",
        _ => loaded(loads),
    }
}

/// What a file does to be used.
fn done(kind: Kind) -> &'static str {
    match kind {
        Kind::Skill => "used",
        Kind::Rule | Kind::Instructions => "loaded",
        Kind::Memory | Kind::List => "read",
    }
}

pub fn flag(flag: Flag, kind: Kind) -> &'static str {
    match flag {
        Flag::Never if kind == Kind::Memory => "Never read",
        Flag::Never => "Never loaded",
        Flag::Unused => "Never used",
        Flag::Lost => "Not in its list",
        Flag::Dead => "Links to nothing",
        Flag::Long => "Too long to read at once",
        Flag::Large => "Large",
        Flag::Near => "Near its limit",
        Flag::Cut => "Cut at its limit",
        Flag::Nowhere => "For no file there is",
        Flag::Same => "Said twice",
    }
}

pub fn off(off: Off) -> &'static str {
    match off {
        Off::Off => "Off",
        Off::Name => "Name only",
    }
}

/// Which project a file is for, by its name.
pub fn of(item: &Item, look: &Look) -> SharedString {
    if let Some(project) = look.project_of(item) {
        return project.name.clone();
    }
    match (&item.within, item.agent, item.kind) {
        (Some(around), ..) => {
            let name = around.rsplit('/').next().unwrap_or(around);
            format!("Projects in {name}").into()
        }
        (None, Agent::Codex, _) => "Every project of Codex".into(),
        _ => "Every project".into(),
    }
}

/// How often it was used by week, the last one last.
pub fn spark(weeks: &[u32]) -> El {
    let most = weeks.iter().copied().max().unwrap_or(0).max(1);
    let bars = weeks.iter().map(|count| {
        let high = match count {
            0 => 8.,
            count => (f64::from(*count) / f64::from(most) * 100.).max(18.),
        };
        el("i")
            .class_if(*count == 0, "no")
            .style(format!("height:{high}%"))
    });
    el("span.cx-spark").children(bars.collect::<Vec<_>>())
}

/// How a file was used, in a few words, and whether that is something to look at.
pub enum Use {
    /// By so many chats, the last of them then.
    Chats(usize, i64),
    /// Every chat has it.
    Every,
    Says(&'static str),
    Warns(&'static str),
}

/// The same, for one of a look that has `counted` every chat once: until then nobody knows what was never used.
pub fn used(item: &Item, counted: bool) -> Use {
    let Used { chats, last, .. } = &item.used;
    if let Some(own) = item.off {
        return Use::Says(off(own));
    }
    if item.loads == Loads::Start {
        return Use::Every;
    }
    match (chats, last) {
        (0, _) | (_, None) => match item
            .flags
            .iter()
            .find(|own| matches!(own, Flag::Never | Flag::Unused))
        {
            Some(own) => Use::Warns(flag(*own, item.kind)),
            None if item.has(Flag::Nowhere) => Use::Warns(flag(Flag::Nowhere, item.kind)),
            None if !counted => Use::Says("Counting"),
            // Written so lately that nobody could have read it yet.
            None if item.agent == Agent::Claude => Use::Says("New"),
            None => Use::Says("Not read yet"),
        },
        (chats, Some(last)) => Use::Chats(*chats, *last),
    }
}

/// The same as a cell at the end of a row.
pub fn used_cell(item: &Item, counted: bool, now: i64) -> El {
    let own = el("span.cx-used");
    match used(item, counted) {
        Use::Chats(chats, last) => own
            .title(capital(&by(item.kind, chats, &since(last, now))))
            .child(el("b").child(format::count(chats as i64)))
            .child(el("small").child(ago(last, now))),
        Use::Every => own.class("one").child(el("small").child("Every chat")),
        Use::Says(says) => own.class("one").child(el("small").child(says)),
        Use::Warns(says) => own
            .class("one")
            .class("never")
            .child(el("small").child(says)),
    }
}

/// How many chats used one of a kind, and when the last did.
fn by(kind: Kind, chats: usize, last: &str) -> String {
    let chats = many(chats, "chat", "chats");
    format!("{} by {chats}, last {last}", done(kind))
}

/// What the same is told as aloud, in the words that show.
pub fn used_says(item: &Item, counted: bool, now: i64) -> String {
    match used(item, counted) {
        Use::Chats(chats, last) => by(item.kind, chats, &ago(last, now)),
        Use::Every => "Every chat has it".into(),
        Use::Says(says) | Use::Warns(says) => says.into(),
    }
}

pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    format!("{}{}", first.unwrap_or_default(), letters.as_str())
}

/// Several files of a kind, or of several.
pub fn count_of(items: &[&Item]) -> String {
    let count = items.len();
    let first = items.first().map(|item| item.kind);
    let same = items.iter().all(|item| Some(item.kind) == first);
    match first.filter(|_| same) {
        Some(Kind::Memory) => many(count, "memory", "memories"),
        Some(Kind::Rule) => many(count, "rule", "rules"),
        Some(Kind::Skill) => many(count, "skill", "skills"),
        _ => many(count, "file", "files"),
    }
}

pub fn sum(items: &[&Item]) -> u64 {
    items.iter().map(|item| item.tokens).sum()
}

/// A number of tokens with what it is of.
pub fn tokens(count: u64) -> String {
    let word = if count == 1 { "token" } else { "tokens" };
    format!("{} {word}", size(count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_keep_to_a_column() {
        let all = [0, 999, 1000, 5649, 9949, 9950, 65_400, 999_400, 1_351_000];
        let all = all.map(size);
        assert_eq!(
            all,
            [
                "0", "999", "1.0K", "5.6K", "9.9K", "10K", "65K", "999K", "1.4M"
            ]
        );
    }

    #[test]
    fn a_day_is_told_by_the_calendar() {
        let noon = format::start_of_day(1_798_400_000_000) / 1000 + DAY / 2;
        assert_eq!(ago(noon - 3600, noon), "Today");
        assert_eq!(ago(noon - DAY / 2 - 60, noon), "Yesterday");
        assert_eq!(ago(noon - 9 * DAY, noon), "9 days");
        assert_eq!(ago(noon - 20 * DAY, noon), "3 weeks");
        assert_eq!(ago(noon - 100 * DAY, noon), "3 months");
        assert_eq!(ago(noon + 3600, noon), "Today");
        assert_eq!(
            (since(noon, noon), since(noon - 9 * DAY, noon)),
            ("today".into(), "9 days ago".into())
        );
    }

    #[test]
    fn what_nobody_read_is_told_by_what_it_is() {
        let of = |kind, flags: &[Flag], agent| Item {
            kind,
            flags: flags.into(),
            agent,
            ..Item::default()
        };
        let says = |item: &Item| used_says(item, true, 0);
        assert_eq!(
            says(&of(Kind::Memory, &[Flag::Never], Agent::Claude)),
            "Never read"
        );
        assert_eq!(
            says(&of(Kind::Skill, &[Flag::Unused], Agent::Claude)),
            "Never used"
        );
        assert_eq!(says(&of(Kind::Memory, &[], Agent::Claude)), "New");
        // Before every chat was read once that is not known of any.
        let new = of(Kind::Memory, &[], Agent::Claude);
        assert_eq!(used_says(&new, false, 0), "Counting");
        assert_eq!(says(&of(Kind::Memory, &[], Agent::Codex)), "Not read yet");
        let off = Item {
            off: Some(Off::Name),
            ..of(Kind::Skill, &[Flag::Unused], Agent::Claude)
        };
        assert_eq!(says(&off), "Name only");
        let read = Item {
            used: Used {
                chats: 1,
                last: Some(0),
                ..Used::default()
            },
            ..Item::default()
        };
        assert_eq!(says(&read), "read by 1 chat, last Today");
    }
}
