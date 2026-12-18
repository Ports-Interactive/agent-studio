use super::*;
use std::fmt::Write;

fn cell(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}
fn code(text: &str) -> String {
    let text = cell(text);
    if text.is_empty() {
        return text;
    }
    let count = text
        .split(|c| c != '\x60')
        .map(str::len)
        .max()
        .unwrap_or_default()
        + 1;
    let fence = "\x60".repeat(count);
    let pad = if count > 1 { " " } else { "" };
    format!("{fence}{pad}{text}{pad}{fence}")
}
fn call_text(call: &TimedCall) -> String {
    if call.code {
        return code(&call.title);
    }
    let title = cell(&call.title);
    let detail = call.detail.as_deref().map(code).unwrap_or_default();
    [title, detail]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
struct Document {
    body: String,
    rows: usize,
}
impl Document {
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
        self.body.push('\n');
        if !heading.is_empty() {
            writeln!(self.body, "## {heading}\n").unwrap();
        }
        writeln!(self.body, "| {} |", columns.join(" | ")).unwrap();
        let marks = columns.map(|column| {
            if matches!(column, "Time" | "Share" | "Calls") {
                "---:"
            } else {
                "---"
            }
        });
        writeln!(self.body, "| {} |", marks.join(" | ")).unwrap();
        for item in items.iter().take(self.rows) {
            writeln!(self.body, "| {} |", row(item).join(" | ")).unwrap();
        }
        if items.len() > self.rows {
            writeln!(self.body, "\n{} more not listed.", items.len() - self.rows).unwrap();
        }
    }
}

/// Full Markdown by default. To request the short 1.x copy summary pass
/// Some(20). Every shortened table mentions the number of remaining rows.
pub fn time_report_markdown(
    report: &TimeReport,
    title: &str,
    scope: &str,
    rows: Option<usize>,
) -> String {
    let several = report.replies > 1;
    let mut body = format!(
        "# Time report: {}\n\n{scope}, {}",
        cell(title),
        format_reply_time(report.ms)
    );
    if several {
        write!(body, " over {} replies", report.replies).unwrap();
    }
    if report.requests > 0 {
        write!(body, ", {}", requests_text(report)).unwrap();
    }
    if report.missing > 0 {
        let noun = if report.missing == 1 {
            "reply"
        } else {
            "replies"
        };
        write!(body, ". {} {noun} recorded no time", report.missing).unwrap();
    }
    body.push_str(".\n");
    let mut doc = Document {
        body,
        rows: rows.unwrap_or(usize::MAX),
    };
    doc.table(
        "",
        ["What the reply waited on", "Time", "Share"],
        &report.parts,
        |part| {
            [
                part.name.clone(),
                format_reply_time(part.ms),
                time_share(part.share),
            ]
        },
    );
    let reply = |n| {
        if several {
            format!(" (reply {n})")
        } else {
            String::new()
        }
    };
    let step = |s: &TimeStep| {
        [
            cell(&s.title) + &reply(s.reply),
            format_reply_time(s.ms),
            time_share(s.share),
            makeup_text(&s.makeup),
        ]
    };
    doc.table(
        "Plan steps",
        ["Step", "Time", "Share", "Made of"],
        &report.steps,
        step,
    );
    let mut notes = report.notes.iter().collect::<Vec<_>>();
    notes.sort_by_key(|s| std::cmp::Reverse(s.ms));
    doc.table(
        "Stretches by note",
        ["Began with", "Time", "Share", "Made of"],
        &notes,
        |n| step(n),
    );
    doc.table(
        "Sub-agents",
        ["Sub-agent", "Time", "Calls", "Made of"],
        &report.agents,
        |agent| {
            let mut name = cell(&agent.name);
            let outcome = agent_outcome(agent);
            if !outcome.is_empty() {
                if !name.is_empty() {
                    name.push_str(", ");
                }
                name.push_str(outcome);
            }
            let mut count = agent.calls.to_string();
            if agent.failed > 0 {
                write!(count, ", {} failed", agent.failed).unwrap();
            }
            [
                name,
                agent
                    .ms
                    .map(format_reply_time)
                    .unwrap_or_else(|| "not recorded".into()),
                count,
                makeup_text(&agent.makeup),
            ]
        },
    );
    doc.table(
        "Measurements",
        ["Measurement", "Ran beside"],
        &report.measurements,
        |m| {
            let result = if m.clean {
                "Clean"
            } else {
                "Beside other heavy work"
            };
            [
                result.to_owned() + &reply(m.reply),
                cell(&m.beside.as_deref().unwrap_or_default().replace('\n', "; ")),
            ]
        },
    );
    doc.table(
        "Commands by kind",
        ["Kind", "Time", "Calls"],
        &report.commands,
        |g| [g.name.clone(), format_reply_time(g.ms), g.count.to_string()],
    );
    let call = |c: &TimedCall| {
        let count = timed_call_count(c);
        [
            format_reply_time(c.ms),
            if count.is_empty() {
                "once".into()
            } else {
                count
            },
            call_text(c),
        ]
    };
    doc.table(
        "Longest calls",
        ["Time", "Times", "Call"],
        &report.ran,
        call,
    );
    doc.table(
        "Longest to write",
        ["Time", "Times", "Call"],
        &report.written,
        call,
    );
    if several {
        doc.table(
            "Replies",
            ["Reply", "Time", "Made of"],
            &report.list,
            |item| {
                [
                    cell(&item.label),
                    format_reply_time(item.ms),
                    makeup_text(&item.makeup),
                ]
            },
        );
    }
    doc.body
}
