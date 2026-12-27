//! What a call looked at where that is all it did: by a command that only looks, whatever its CLI calls it
//! (the core's command_reads.rs), or by a tool that reads, searches or shows a picture. Both say it
//! alike: the files with their lines, what was searched for and where, the folders and what Git was asked.
use super::{tally::Kind, visual::fact};
use crate::model::{ActivityStatus, Category, Tool};
use agent_studio_core::command_reads::{Act, Look, Reads, path_key, path_within, together};
use gpui_kit::SharedString;
use std::collections::HashSet;

/// How many lines came back of a call that ended, where they are all of one thing.
fn came(tool: &Tool) -> Option<i64> {
    let output = tool.output.as_ref()?;
    let whole = tool.status == ActivityStatus::Complete && output.stderr != Some(true);
    (whole && output.lines > 0).then_some(output.lines as i64)
}

/// What `tool` looked at; none where it did more, or is no call that looks.
pub fn looks(tool: &Tool) -> Option<Reads> {
    if let Some(own) = tool.looks() {
        let mut reads = own.clone();
        // A file it printed whole is as long as what came back.
        if let (true, Some(lines)) = (reads.plain && reads.looks[0].lines.is_empty(), came(tool)) {
            reads.looks[0].lines.push((1, lines));
        }
        return Some(reads);
    }
    let act = match Kind::of(tool) {
        _ if tool.command.as_deref().is_some_and(|own| !own.is_empty()) => return None,
        Kind::Read | Kind::Image => Act::Read,
        Kind::Files => Act::Search,
        _ => return None,
    };
    let number = |label: &str| fact(tool, label).and_then(|own| own.parse::<i64>().ok());
    let from = number("Start line").unwrap_or(1);
    let lines = match (act, came(tool), number("Line limit")) {
        (Act::Read, Some(lines), _) => vec![(from, from + lines - 1)],
        (Act::Read, None, Some(limit)) if limit > 0 => vec![(from, from + limit - 1)],
        _ => Vec::new(),
    };
    let filled = |text: &Option<SharedString>| {
        let text = text.as_ref().filter(|text| !text.is_empty());
        text.map(ToString::to_string)
    };
    Some(Reads {
        looks: vec![Look {
            act,
            path: filled(&tool.path),
            lines,
            text: filled(&tool.query),
        }],
        plain: false,
    })
}

/// What its agent said a command that only looks is for. Of a skill Codex read the detail is the record's
/// own.
pub fn purpose(tool: &Tool) -> Option<&SharedString> {
    let said = tool.detail.as_ref().filter(|text| !text.is_empty());
    said.filter(|_| tool.category != Category::Skill && tool.looks().is_some())
}

/// What several calls read, each file once with all the lines of it, by its path within `folder`.
pub fn all<'a>(calls: impl Iterator<Item = &'a Reads>, folder: Option<&str>) -> Reads {
    let read = calls.flat_map(|own| own.looks.iter().filter(|look| look.act == Act::Read));
    let within = read.map(|look| Look {
        path: look.path.as_deref().map(|path| path_within(path, folder)),
        ..look.clone()
    });
    Reads {
        looks: together(within.collect()),
        plain: false,
    }
}

/// How many files some calls read, or folders they listed: each once however often, and one for a call
/// that names none.
pub fn count<'a>(calls: impl Iterator<Item = &'a Reads>, act: Act, folder: Option<&str>) -> usize {
    let mut named: HashSet<String> = HashSet::new();
    let mut nameless = 0;
    for own in calls {
        let looks = own.looks.iter().filter(|look| look.act == act);
        let paths: Vec<&str> = looks.filter_map(|look| look.path.as_deref()).collect();
        nameless += usize::from(paths.is_empty());
        named.extend(paths.into_iter().map(|path| path_key(path, folder)));
    }
    named.len() + nameless
}

/// The file whose text is all a call brought back, and the number of its first line where that is known
/// before its computer says it.
pub fn file(tool: &Tool) -> Option<(&str, Option<u64>)> {
    if let Some(reads) = tool.looks() {
        let look = reads.looks.first().filter(|_| reads.plain)?;
        // Those counted from its end stand nobody knows where.
        let first = look.lines.first().map_or(1, |(first, _)| *first);
        return Some((look.path.as_deref()?, u64::try_from(first).ok()));
    }
    let read = tool.command.is_none() && tool.operation.as_deref() == Some("read");
    let path = tool.path.as_deref().unwrap_or_default();
    read.then_some((path, None))
}

/// Whether what a search prints tells each place by the number of its line, as far as its call says: what
/// a command of several prints nobody can tell apart.
pub fn finds(tool: &Tool) -> bool {
    let Some(command) = tool.command.as_deref().filter(|own| !own.is_empty()) else {
        return true;
    };
    let one = tool.looks().is_some_and(|reads| reads.looks.len() == 1);
    let words = || command.split_whitespace();
    let greps = words().any(|word| word == "rg" || word.ends_with("grep"));
    let numbers = |word: &str| {
        let flags = word.strip_prefix('-').unwrap_or_default();
        let short = flags.len() < 6 && flags.bytes().all(|c| c.is_ascii_alphabetic());
        word == "--line-number" || short && flags.contains('n')
    };
    let powers = |word: &str| word.eq_ignore_ascii_case("select-string");
    one && (greps && words().any(numbers) || words().any(powers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_studio_core::command_reads::Lines;
    use serde_json::{Value, json};

    fn call(more: Value) -> Tool {
        let mut call =
            json!({ "id": "a", "name": "Bash", "category": "tool", "status": "complete" });
        let more = more.as_object().unwrap().clone();
        call.as_object_mut().unwrap().extend(more);
        serde_json::from_value(call).unwrap()
    }

    fn told(tool: &Tool) -> Option<Vec<(Option<String>, Vec<Lines>)>> {
        let looks = looks(tool)?.looks.into_iter();
        Some(looks.map(|look| (look.path, look.lines)).collect())
    }

    #[test]
    fn a_file_read_whole_is_as_long_as_what_came_back() {
        let ran =
            |command: &str, output: Value| call(json!({ "command": command, "output": output }));
        let one =
            |path: &str, lines: &[(i64, i64)]| Some(vec![(Some(path.to_owned()), lines.to_vec())]);
        let forty = json!({ "lines": 40 });
        assert_eq!(
            told(&ran("cat a.rs", forty.clone())),
            one("a.rs", &[(1, 40)])
        );
        assert_eq!(
            told(&ran("sed -n 5,9p a.rs", forty.clone())),
            one("a.rs", &[(5, 9)])
        );
        // Claude Code adds a note of its own to what a command prints as an error.
        let noted = json!({ "lines": 42, "stderr": true });
        assert_eq!(told(&ran("cat a.rs", noted)), one("a.rs", &[]));
        assert_eq!(told(&ran("wc -l a.rs", forty.clone())), one("a.rs", &[]));
        assert_eq!(told(&ran("cargo test", forty.clone())), None);
        // The tool that reads says where it began.
        let read = json!({ "operation": "read", "path": "a.rs",
            "facts": [{ "label": "Start line", "value": "12" }, { "label": "Line limit", "value": "8" }] });
        assert_eq!(told(&call(read.clone())), one("a.rs", &[(12, 19)]));
        let mut ended = call(read);
        ended.output = serde_json::from_value(json!({ "lines": 3 })).unwrap();
        assert_eq!(told(&ended), one("a.rs", &[(12, 14)]));
    }

    #[test]
    fn a_file_read_by_several_calls_is_one() {
        let folder = Some("E:\\work\\one");
        let calls = [
            call(json!({ "command": "sed -n 1,40p src/a.rs" })),
            call(json!({ "command": "sed -n 41,90p /e/work/one/src/a.rs; cat src/b.rs" })),
            call(json!({ "operation": "read", "path": "E:\\work\\one\\src\\b.rs" })),
            call(json!({ "command": "cat $FILE" })),
        ];
        let reads: Vec<Reads> = calls.iter().filter_map(looks).collect();
        assert_eq!(count(reads.iter(), Act::Read, folder), 3);
        let all = all(reads.iter(), folder);
        let told: Vec<_> = all
            .looks
            .iter()
            .map(|own| (own.path.as_deref(), &*own.lines))
            .collect();
        assert_eq!(
            told,
            [(Some("src/a.rs"), &[(1, 90)][..]), (Some("src/b.rs"), &[])]
        );
    }

    #[test]
    fn what_a_file_holds_is_told_from_what_a_command_makes_of_it() {
        let of = |command: &str| {
            let tool = call(json!({ "command": command }));
            file(&tool).map(|(path, first)| (path.to_owned(), first))
        };
        assert_eq!(of("sed -n 95,330p a.rs"), Some(("a.rs".into(), Some(95))));
        assert_eq!(of("cat a.rs"), Some(("a.rs".into(), Some(1))));
        assert_eq!(of("tail -20 a.log"), Some(("a.log".into(), None)));
        assert_eq!(of("cat a.rs b.rs"), None);
        assert_eq!(of("npm test"), None);
    }

    #[test]
    fn a_search_tells_its_places_where_it_numbers_them() {
        let tells = |command: &str| finds(&call(json!({ "command": command })));
        assert!(finds(&call(json!({ "operation": "grep", "query": "foo" }))));
        for command in [
            "rg -n foo src",
            "cd /a && grep -rn foo . | head",
            "Select-String foo a.rs",
        ] {
            assert!(tells(command), "{command}");
        }
        for command in [
            "grep -c foo a.rs",
            "grep -n foo a; grep -n bar b",
            "find . -name '*.rs'",
        ] {
            assert!(!tells(command), "{command}");
        }
    }
}
