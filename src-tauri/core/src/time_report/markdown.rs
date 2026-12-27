//! A time report in words, as Copy report writes it (`timeReportMarkdown` in
//! src/lib/time-report.ts): every share, the steps, the sub-agents, the kinds of reading and of
//! command, and the calls that took longest.
use super::{
    kinds::Makeup,
    reading::{Call, Report, Step},
};
use crate::{command_kind::Kind, command_reads::Act, workflows::js};

/// A time as the app writes it: `4.6s`, `28m 31s`, `1h 7m 32s` (`formatReplyTime`).
pub(super) fn time(ms: f64) -> String {
    let tenths = (ms / 100.).round();
    if tenths < 600. {
        return format!("{:.1}s", tenths / 10.);
    }
    let seconds = (ms / 1000.).round() as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    match hours {
        0 => format!("{minutes}m {seconds}s"),
        _ => format!("{hours}h {minutes}m {seconds}s"),
    }
}

/// `62%`, `<1%` (`timeShare`).
fn share(share: f64) -> String {
    let percent = share * 100.;
    if percent > 0. && percent < 1. {
        return "<1%".into();
    }
    format!("{}%", percent.round())
}

/// A make-up in words: `Model 62%, Commands and tools 38%` (`makeupText`).
pub(super) fn made_of(makeup: &Makeup) -> String {
    let parts = makeup.iter();
    let parts = parts.map(|(family, part)| format!("{} {}", family.name(), share(*part)));
    parts.collect::<Vec<_>>().join(", ")
}

/// A count as English writes it: `1,204`.
fn grouped(count: f64) -> String {
    let digits = format!("{count:.0}");
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `1,204 model requests, 3 retried` (`requestsText`).
fn requests(report: &Report) -> String {
    let some = if report.requests == 1. { "" } else { "s" };
    let retried = match report.retries > 0. {
        true => format!(", {} retried", grouped(report.retries)),
        false => String::new(),
    };
    format!("{} model request{some}{retried}", grouped(report.requests))
}

/// What the commands of a kind did (`commandNames`).
fn group(kind: Kind) -> &'static str {
    match kind {
        Kind::Test => "Tests",
        Kind::Build => "Builds and checks",
        Kind::Lint => "Lint and format",
        Kind::Git => "Git",
        Kind::PullRequest => "Pull requests",
        Kind::Package => "Packages",
        Kind::Server => "Servers",
        Kind::Script => "Scripts",
        Kind::Container => "Containers",
        Kind::Network => "Network",
        Kind::Remote => "Remote computers",
        Kind::List => "Listing files",
        Kind::Read => "Reading files",
        Kind::Search => "Searching",
        Kind::Delete => "Deleting",
        Kind::Create => "Creating",
        Kind::Move => "Moving",
        Kind::Process => "Processes",
        Kind::Wait => "Waiting",
        Kind::Write => "Writing files",
        Kind::AgentCli => "Agent CLIs",
        Kind::Terminal => "Other commands",
    }
}

/// What calls that only looked did (`readNames`).
fn looked(act: Act) -> &'static str {
    match act {
        Act::Read => "Reading files",
        Act::Search => "Searching",
        Act::List => "Listing files",
        Act::Git => "Git",
    }
}

/// How many letters of a line a table shows, with … where it goes on. Copy report has them all; an
/// agent reads every one of them, and a command of one line can be as long as a file.
#[derive(Clone, Copy)]
pub(super) struct Lines(pub usize);

impl Lines {
    pub fn cut(self, line: &str) -> String {
        match js::head(line, self.0) {
            short if short.len() < line.len() => format!("{}…", short.trim_end()),
            whole => whole.to_owned(),
        }
    }

    /// A line as a cell of a table holds it: a pipe would end the cell.
    fn cell(self, line: &str) -> String {
        let words = line.split(js::space).filter(|word| !word.is_empty());
        let line = words.collect::<Vec<_>>().join(" ");
        self.cut(&line).replace('|', "\\|")
    }

    /// A line as code, fenced by more backticks than it holds together.
    fn code(self, value: &str) -> String {
        let line = self.cell(value);
        if line.is_empty() {
            return line;
        }
        let runs = line.split(|letter| letter != '`').map(str::len);
        let fence = "`".repeat(runs.max().unwrap_or(0) + 1);
        let pad = if fence.len() > 1 { " " } else { "" };
        format!("{fence}{pad}{line}{pad}{fence}")
    }

    fn call(self, call: &Call) -> [String; 3] {
        let several = (call.count > 1).then(|| format!("{} times", call.count));
        let failed = (call.failed > 0).then(|| format!("{} failed", call.failed));
        let times: Vec<String> = several.into_iter().chain(failed).collect();
        let shown = &call.shown;
        let detail = shown.detail.as_deref().map(|detail| self.code(detail));
        let said = match shown.code {
            true => vec![self.code(&shown.title)],
            false => vec![self.cell(&shown.title), detail.unwrap_or_default()],
        };
        let said: Vec<String> = said.into_iter().filter(|text| !text.is_empty()).collect();
        [
            time(call.ms),
            match times.is_empty() {
                true => "once".into(),
                false => times.join(", "),
            },
            said.join(" "),
        ]
    }
}

/// Lines of Markdown, with at most `rows` of each list.
struct Written {
    lines: Vec<String>,
    rows: usize,
}

impl Written {
    fn table<T, const N: usize>(
        &mut self,
        heading: &str,
        columns: [&str; N],
        items: &[T],
        row: impl Fn(&T) -> [String; N],
    ) {
        if items.is_empty() {
            return;
        }
        // Numbers read from the right, names from the left.
        let align = columns.map(|column| match column {
            "Time" | "Share" | "Calls" => "---:",
            _ => "---",
        });
        self.lines.push(String::new());
        if !heading.is_empty() {
            self.lines.extend([format!("## {heading}"), String::new()]);
        }
        self.lines.push(format!("| {} |", columns.join(" | ")));
        self.lines.push(format!("| {} |", align.join(" | ")));
        let shown = items.iter().take(self.rows);
        self.lines
            .extend(shown.map(|item| format!("| {} |", row(item).join(" | "))));
        if items.len() > self.rows {
            let more = format!("{} more not listed.", items.len() - self.rows);
            self.lines.extend([String::new(), more]);
        }
    }
}

/// The report as Markdown: `scope` says what of the chat called `title` it covers, and each list has
/// at most `rows` rows. One of a reply still running says that it holds its time so far, which the
/// windows' never do.
pub(super) fn markdown(
    report: &Report,
    title: &str,
    scope: &str,
    rows: usize,
    lines: Lines,
) -> String {
    let cell = |line: &str| lines.cell(line);
    let call = |of: &Call| lines.call(of);
    let several = report.replies > 1;
    let mut covers = format!("{scope}, {}", time(report.ms));
    if report.running {
        covers += " so far";
    }
    if several {
        covers += &format!(" over {} replies", report.replies);
    }
    if report.requests > 0. {
        covers += &format!(", {}", requests(report));
    }
    if report.missing > 0 {
        let replies = if report.missing == 1 {
            "reply"
        } else {
            "replies"
        };
        covers += &format!(". {} {replies} recorded no time", report.missing);
    }
    let mut written = Written {
        lines: vec![
            format!("# Time report: {}", cell(title)),
            String::new(),
            format!("{covers}."),
        ],
        rows,
    };
    written.table(
        "",
        ["What the reply waited on", "Time", "Share"],
        &report.parts,
        |part| [part.kind.name().into(), time(part.ms), share(part.share)],
    );
    let of = |reply: usize| match several {
        true => format!(" (reply {reply})"),
        false => String::new(),
    };
    let step = |step: &Step| {
        [
            format!("{}{}", cell(&step.title), of(step.reply)),
            time(step.ms),
            share(step.share),
            made_of(&step.makeup),
        ]
    };
    let columns = ["Step", "Time", "Share", "Made of"];
    written.table("Plan steps", columns, &report.steps, step);
    let mut notes = report.notes.clone();
    notes.sort_by(|one, other| other.ms.total_cmp(&one.ms));
    let columns = ["Began with", "Time", "Share", "Made of"];
    written.table("Stretches by note", columns, &notes, step);
    let columns = ["Sub-agent", "Time", "Calls", "Made of"];
    written.table("Sub-agents", columns, &report.agents, |agent| {
        let named = [cell(&agent.name), agent.outcome.to_owned()];
        let named: Vec<String> = named.into_iter().filter(|text| !text.is_empty()).collect();
        let failed = match agent.failed {
            0 => String::new(),
            failed => format!(", {failed} failed"),
        };
        [
            named.join(", "),
            agent.ms.map_or("not recorded".into(), time),
            format!("{}{failed}", agent.calls),
            made_of(&agent.makeup),
        ]
    });
    let columns = ["Measurement", "Ran beside"];
    written.table("Measurements", columns, &report.measurements, |made| {
        let verdict = match made.clean {
            true => "Clean",
            false => "Beside other heavy work",
        };
        let beside = made.beside.as_deref().unwrap_or("").replace('\n', "; ");
        [format!("{verdict}{}", of(made.reply)), cell(&beside)]
    });
    let columns = ["Kind", "Time", "Calls"];
    written.table("Reading by kind", columns, &report.reading, |own| {
        [looked(own.kind).into(), time(own.ms), own.count.to_string()]
    });
    written.table("Commands by kind", columns, &report.commands, |own| {
        [group(own.kind).into(), time(own.ms), own.count.to_string()]
    });
    let columns = ["Time", "Times", "Call"];
    written.table("Longest calls", columns, &report.ran, call);
    written.table("Longest to write", columns, &report.written, call);
    if several {
        written.table(
            "Replies",
            ["Reply", "Time", "Made of"],
            &report.list,
            |reply| [cell(&reply.label), time(reply.ms), made_of(&reply.makeup)],
        );
    }
    written.lines.join("\n") + "\n"
}
