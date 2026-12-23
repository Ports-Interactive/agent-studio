//! The words of a time report (src/lib/time-report.ts): its shares and counts, the moments its
//! timeline names, and all of it as Markdown.
use super::{
    kinds::Makeup,
    report::{Call, Measurement, Report, Step},
};
use crate::{
    format,
    usage::words::{counted, reply_time, round},
};

/// `62%`, `<1%` (`timeShare`).
pub fn share(share: f64) -> String {
    let percent = share * 100.;
    if percent > 0. && percent < 1. {
        return "<1%".into();
    }
    format!("{}%", round(percent))
}

/// `1,204 model requests, 3 retried` (`requestsText`).
pub fn requests(report: &Report) -> String {
    let count = |count: u64| format::english(count as f64, 0);
    let one = if report.requests == 1 { "" } else { "s" };
    let retried = match report.retries {
        0 => String::new(),
        retries => format!(", {} retried", count(retries)),
    };
    format!("{} model request{one}{retried}", count(report.requests))
}

/// How many of a report's measurements ran beside other heavy work (`measurementsText`).
pub fn measurements(measurements: &[Measurement]) -> String {
    let beside = measurements.iter().filter(|made| !made.clean).count();
    let count = counted(measurements.len(), "measurement", "measurements");
    match beside {
        0 => format!("{count}, all clean"),
        beside => format!("{count}, {beside} beside other heavy work"),
    }
}

/// How often a call ran and failed, where either is worth saying (`timedCallCount`).
pub fn times(call: &Call) -> String {
    let times = (call.count > 1).then(|| format!("{} times", call.count));
    let failed = (call.failed > 0).then(|| format!("{} failed", call.failed));
    let said: Vec<String> = times.into_iter().chain(failed).collect();
    said.join(", ")
}

/// A make-up in words: `Model 62%, Commands and tools 38%` (`makeupText`).
pub fn makeup(makeup: &Makeup) -> String {
    let parts = makeup
        .iter()
        .map(|part| format!("{} {}", part.family.name(), share(part.share)));
    parts.collect::<Vec<_>>().join(", ")
}

/// A moment of a reply as a timeline names it: `45s`, `12m`, `1h 5m` (`timeMark`).
pub fn mark(ms: f64) -> String {
    let seconds = round(ms / 1000.) as i64;
    let (minutes, rest) = (seconds / 60, seconds % 60);
    match (minutes, rest) {
        (0, _) => format!("{seconds}s"),
        (..60, 0) => format!("{minutes}m"),
        (..60, _) => format!("{minutes}m {rest}s"),
        _ if minutes % 60 == 0 => format!("{}h", minutes / 60),
        _ => format!("{}h {}m", minutes / 60, minutes % 60),
    }
}

/// Round steps of time, from a second to a day.
const STEPS: [f64; 17] = [
    1., 2., 5., 10., 15., 30., 60., 120., 300., 600., 900., 1800., 3600., 7200., 14_400., 43_200.,
    86_400.,
];

/// Where a timeline of `total` milliseconds marks the time: at most six round moments
/// (`timeTicks`).
pub fn ticks(total: f64) -> Vec<f64> {
    const MOST: f64 = 6.;
    const DAY: f64 = 86_400.;
    if total.is_nan() || total <= 0. {
        return Vec::new();
    }
    let step = STEPS
        .into_iter()
        .find(|seconds| total / (seconds * 1000.) <= MOST);
    let step = step.unwrap_or_else(|| (total / MOST / (DAY * 1000.)).ceil() * DAY) * 1000.;
    // A mark too near the end has no room for its name.
    let marks = (total * 0.93 / step).floor() as usize;
    (0..=marks).map(|mark| mark as f64 * step).collect()
}

/// A line as a cell of a table holds it: a pipe would end the cell.
fn cell(line: &str) -> String {
    let words: Vec<&str> = line.split_whitespace().collect();
    words.join(" ").replace('|', "\\|")
}

/// A line as code, fenced by more backticks than it holds together.
fn code(value: &str) -> String {
    let line = cell(value);
    if line.is_empty() {
        return line;
    }
    let runs = line.split(|letter| letter != '`').map(str::len);
    let fence = "`".repeat(runs.max().unwrap_or(0) + 1);
    let pad = if fence.len() > 1 { " " } else { "" };
    format!("{fence}{pad}{line}{pad}{fence}")
}

fn call_text(call: &Call) -> String {
    if call.code {
        return code(&call.title);
    }
    let detail = call.detail.as_deref().map(code).unwrap_or_default();
    let said = [cell(&call.title), detail];
    said.into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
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

/// The report as Markdown, to paste into a chat or a note (`timeReportMarkdown`): every share, the
/// steps, the sub-agents, the kinds of command, and the calls that took longest, `rows` of each
/// list, a command by the line that names it.
pub fn markdown(report: &Report, title: &str, scope: &str, rows: usize) -> String {
    let several = report.replies > 1;
    let over = match several {
        true => format!(" over {} replies", report.replies),
        false => String::new(),
    };
    let asked = match report.requests {
        0 => String::new(),
        _ => format!(", {}", requests(report)),
    };
    let missing = match report.missing {
        0 => String::new(),
        missing => format!(
            ". {} recorded no time",
            counted(missing, "reply", "replies")
        ),
    };
    let time = reply_time;
    let mut written = Written {
        lines: vec![
            format!("# Time report: {}", cell(title)),
            String::new(),
            format!("{scope}, {}{over}{asked}{missing}.", time(report.ms)),
        ],
        rows,
    };
    written.table(
        "",
        ["What the reply waited on", "Time", "Share"],
        &report.parts,
        |part| [part.kind.name().into(), time(part.ms), share(part.share)],
    );
    let step = |step: &Step| {
        let of = match several {
            true => format!(" (reply {})", step.reply),
            false => String::new(),
        };
        [
            format!("{}{of}", cell(&step.title)),
            time(step.ms),
            share(step.share),
            makeup(&step.makeup),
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
        let name = cell(&agent.name);
        let failed = match agent.failed {
            0 => String::new(),
            failed => format!(", {failed} failed"),
        };
        [
            match agent.outcome() {
                Some(outcome) if name.is_empty() => outcome.into(),
                Some(outcome) => format!("{name}, {outcome}"),
                None => name,
            },
            agent.ms.map_or("not recorded".into(), time),
            format!("{}{failed}", agent.calls),
            makeup(&agent.makeup),
        ]
    });
    let columns = ["Measurement", "Ran beside"];
    written.table("Measurements", columns, &report.measurements, |made| {
        let verdict = match made.clean {
            true => "Clean",
            false => "Beside other heavy work",
        };
        let of = match several {
            true => format!(" (reply {})", made.reply),
            false => String::new(),
        };
        let beside = made.beside.as_deref().unwrap_or("").replace('\n', "; ");
        [format!("{verdict}{of}"), cell(&beside)]
    });
    let columns = ["Kind", "Time", "Calls"];
    written.table("Commands by kind", columns, &report.commands, |group| {
        [group.name().into(), time(group.ms), group.count.to_string()]
    });
    let call = |call: &Call| {
        let count = Some(times(call)).filter(|times| !times.is_empty());
        let count = count.unwrap_or_else(|| "once".into());
        [time(call.ms), count, call_text(call)]
    };
    let columns = ["Time", "Times", "Call"];
    written.table("Longest calls", columns, &report.ran, call);
    written.table("Longest to write", columns, &report.written, call);
    if several {
        written.table(
            "Replies",
            ["Reply", "Time", "Made of"],
            &report.list,
            |reply| [cell(&reply.label), time(reply.ms), makeup(&reply.makeup)],
        );
    }
    written.lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timeline_names_round_moments() {
        assert_eq!(mark(45_000.), "45s");
        assert_eq!(mark(720_000.), "12m");
        assert_eq!(mark(725_000.), "12m 5s");
        assert_eq!(mark(3_900_000.), "1h 5m");
        assert_eq!(mark(7_200_000.), "2h");
        assert_eq!(ticks(0.), Vec::<f64>::new());
        assert_eq!(ticks(4000.), [0., 1000., 2000., 3000.]);
        assert_eq!(
            ticks(60_000.),
            [0., 10_000., 20_000., 30_000., 40_000., 50_000.]
        );
        // A mark too near the end has no room for its name.
        assert_eq!(ticks(61_000.), [0., 15_000., 30_000., 45_000.]);
        assert!(ticks(86_400_000. * 40.).len() <= 7);
    }

    #[test]
    fn code_in_a_cell_ends_neither_the_cell_nor_the_code() {
        assert_eq!(code("a | b"), "`a \\| b`");
        assert_eq!(code("echo `done`"), "`` echo `done` ``");
        assert_eq!(code("  "), "");
        assert_eq!(cell("two\n  lines"), "two lines");
    }
}
