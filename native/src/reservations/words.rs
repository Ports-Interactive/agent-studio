//! How what this computer is held for reads: the broker's labels, a description with its command in
//! backticks, and times and shares in few letters (`pc-reservations.ts`).
use crate::format::{self, Look, Millis};
use gpui_kit::SharedString;

/// One of something, or several.
pub fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// How long something took, as a reply's footer says it.
pub fn took(ms: Millis) -> String {
    format::reply_time(ms as f64)
}

/// How long something goes on that began at `at`, as a running reply counts it.
pub fn since(at: Millis, now: Millis) -> String {
    format::elapsed((now - at).max(0))
}

/// A share in percent: a tenth of one below ten.
pub fn percent(value: f64) -> String {
    match value < 10. {
        true => format!("{}%", format::fixed(value, 1)),
        false => format!("{}%", value.round()),
    }
}

/// The time of day at `at`.
pub fn clock(at: Millis) -> String {
    format::time(at, Look::Time2)
}

/// `text` as a sentence begins.
pub fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// A label without the marks around its command, for hover text and names.
pub fn plain(label: &str) -> String {
    label.replace('`', "")
}

/// The parts of a label in turn, and whether each is code.
pub fn parts(label: &str) -> impl Iterator<Item = (&str, bool)> {
    let parts = label.split('`').enumerate();
    let parts = parts.map(|(at, part)| (part, at % 2 == 1));
    parts.filter(|(part, _)| !part.is_empty())
}

/// What a command first goes to a folder with, before what it is for: `cd <folder> &&`. Answers what
/// comes after it.
fn after_folder(command: &str) -> Option<&str> {
    let verbs = ["cd", "pushd", "set-location"];
    let rest = verbs.iter().find_map(|verb| {
        let said = command.get(..verb.len())?;
        said.eq_ignore_ascii_case(verb)
            .then(|| &command[verb.len()..])
    })?;
    let folder = rest.trim_start();
    if folder.len() == rest.len() {
        return None;
    }
    let quoted = ['"', '\''].into_iter().find_map(|quote| {
        let inside = folder.strip_prefix(quote)?;
        Some(&inside[inside.find(quote)? + 1..])
    });
    let ends = |letter: char| letter.is_whitespace() || letter == ';' || letter == '&';
    let bare = folder.find(ends).filter(|at| *at > 0);
    let bare = bare.map(|at| &folder[at..]);
    let goes_on = |rest: &'_ str| {
        let rest = rest.trim_start();
        let joined = ["&&", ";"].into_iter();
        let next = joined.filter_map(|join| rest.strip_prefix(join)).next()?;
        let next = next.trim_start();
        // Going there is not all it does.
        (!next.is_empty() && !next.starts_with('`')).then_some(next.len())
    };
    let left = [quoted, bare].into_iter().flatten().find_map(goes_on)?;
    Some(&command[command.len() - left..])
}

/// A label for a single line: its command without the folder it first goes to, which would take the
/// room of what it runs.
pub fn short_label(label: &str) -> String {
    let commands = label.match_indices('`').map(|(at, _)| at + 1);
    let short = commands
        .filter_map(|at| Some((at, after_folder(&label[at..])?)))
        .next();
    match short {
        Some((at, rest)) => format!("{}{rest}", &label[..at]),
        None => label.to_owned(),
    }
}

/// A command's description, or the command itself where it has none.
pub fn described(label: &str) -> String {
    let short = short_label(label);
    let mut parts = short.split('`');
    let description = parts.next().unwrap_or_default().trim();
    match description.is_empty() {
        true => parts.next().unwrap_or_default().trim().to_owned(),
        false => description.to_owned(),
    }
}

/// How the id a repository's merge trains go by begins, in place of a chat's.
const TRAIN: &str = "train:";

/// Whether an id stands for a repository's merge train, whose name then says what it runs.
pub fn is_train(id: &str) -> bool {
    id.starts_with(TRAIN)
}

/// The name of a chat, or of a repository's merge train where its id stands for one.
pub fn named(id: &str, title: &dyn Fn(&str) -> SharedString) -> SharedString {
    match id.strip_prefix(TRAIN) {
        Some(repository) => format!("Merge train of {repository}").into(),
        None => title(id),
    }
}

/// Whose job goes by an id at the reservations' gate, in place of a chat: a workflow's or a run's
/// command, or a screen's action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job<'a> {
    Workflow(&'a str),
    Screen(&'a str),
}

pub fn job(id: &str) -> Option<Job<'_>> {
    let owner = |rest: &'_ str| rest.split(':').next().map_or(0, str::len);
    let of = |kind: &str| {
        let rest = id.strip_prefix(kind)?;
        let owner = &rest[..owner(rest)];
        (!owner.is_empty()).then_some(owner)
    };
    of("workflow:")
        .map(Job::Workflow)
        .or_else(|| of("screen:").map(Job::Screen))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_shares_read_as_the_page_writes_them() {
        assert_eq!(took(20_847), "20.8s");
        assert_eq!(took(3_661_000), "1h 1m 1s");
        assert_eq!([percent(2.8), percent(39.5)], ["2.8%", "40%"]);
        assert_eq!(sentence("its reply ended"), "Its reply ended");
    }

    #[test]
    fn a_single_line_leaves_out_the_folder_a_command_first_goes_to() {
        let short = [
            (
                "Lint `cd /c/Users/me/next && cargo clippy`",
                "Lint `cargo clippy`",
            ),
            (
                r#"`Set-Location "D:\My games"; Tools\Build.ps1`"#,
                r"`Tools\Build.ps1`",
            ),
            ("`cd '/home/me/a b' && make`", "`make`"),
            ("`cd a;make`", "`make`"),
            // Going there is all it does, or not what comes first.
            ("`cd /c/Users/me/next`", "`cd /c/Users/me/next`"),
            ("`cd /c/Users/me/next && `", "`cd /c/Users/me/next && `"),
            ("`make && cd out`", "`make && cd out`"),
            ("Go to cd x && y", "Go to cd x && y"),
            ("`cdrom && y`", "`cdrom && y`"),
        ];
        for (label, wanted) in short {
            assert_eq!(short_label(label), wanted);
        }
        assert_eq!(described("Build it `cd a && make`"), "Build it");
        assert_eq!(described("`cd a && make`"), "make");
        let parts: Vec<_> = parts("Build it `make` now").collect();
        assert_eq!(
            parts,
            [("Build it ", false), ("make", true), (" now", false)]
        );
    }

    #[test]
    fn an_id_says_whose_it_is() {
        let title = |id: &str| SharedString::from(id.to_uppercase());
        assert_eq!(named("ui", &title), "UI");
        let train = "train:github.com/simpx-tech/bluevox";
        assert_eq!(
            named(train, &title),
            "Merge train of github.com/simpx-tech/bluevox"
        );
        assert_eq!(job("workflow:run-1:job-2"), Some(Job::Workflow("run-1")));
        assert_eq!(
            job("screen:build-board:j"),
            Some(Job::Screen("build-board"))
        );
        for none in ["run-1", train, "workflow:"] {
            assert_eq!(job(none), None);
        }
    }
}
