//! One reservation that ended: why it waited, who handed over, what was stopped for it, how busy the
//! computer was while it was open, and why other chats waited.
use super::{
    history::{History, Machine, Record, Timed, ask_says, owner_name, stop_says},
    page::{label, when},
    title,
    words::{percent, plain, plural},
};
use crate::{
    format::{self, Millis},
    kit::{self, Child, El, el, figure, ib, soft, time},
    model::HasModel,
    sidebar,
};
use gpui_kit::{App, AppContext as _, Context, IntoElement, Render, SharedString, Window};
use std::rc::Rc;

const NAME: &str = "reservation";

struct RecordDialog {
    history: Rc<History>,
    at: usize,
    read_at: Millis,
}

/// Opens the `at`th reservation of `history`, whose days are named from `read_at`.
pub fn open(history: Rc<History>, at: usize, read_at: Millis, window: &mut Window, cx: &mut App) {
    let dialog = cx.new(|_| RecordDialog {
        history,
        at,
        read_at,
    });
    kit::open_dialog(NAME, dialog, window, cx);
}

fn took(ms: Millis) -> String {
    time(ms as f64 / 1000.)
}

/// A line of a section: what it is, a few words under it, and a number at its end.
fn line(name: Vec<Child>, says: &str, under: &str, end: Option<String>) -> El {
    let whole = [Some(says.to_owned()), Some(under.to_owned()), end.clone()];
    let whole = whole.into_iter().flatten().filter(|part| !part.is_empty());
    let under = (!under.is_empty()).then(|| el("small").child(under.to_owned()));
    el("div.line")
        .role("listitem")
        .says(whole.collect::<Vec<_>>().join(", "))
        .child(
            el("span.name")
                .child(el("span").children(name))
                .children(under),
        )
        .children(end.map(|end| el("time").child(end)))
}

fn plain_line(says: impl Into<String>, under: &str, end: Option<String>) -> El {
    let says = says.into();
    line(vec![says.clone().into()], &says, under, end)
}

/// What chats ran, with how long each did.
fn ran(works: &[Timed], cx: &App) -> Vec<El> {
    let ran = works.iter().map(|work| {
        let whose = title(&work.conversation_id, cx);
        match work.hands_over() {
            true => plain_line(whose, "handing over", Some(took(work.ms))),
            false => line(
                label(&work.label),
                &plain(&work.label),
                &whose,
                Some(took(work.ms)),
            ),
        }
    });
    ran.collect()
}

/// The computer while its window was open.
fn while_open(record: &Record, machine: &Machine, cx: &App) -> Vec<El> {
    let most = |peak: f64| format!("{} at most", percent(peak));
    let wsl = if machine.inside_wsl { "with WSL" } else { "" };
    let memory = format::bytes(machine.memory_used_peak as u64);
    let all = format!("of {}", format::bytes(machine.memory_total as u64));
    let mut lines = vec![
        plain_line(
            "CPU",
            &most(machine.cpu_peak),
            Some(percent(machine.cpu_average)),
        ),
        plain_line("This chat", wsl, Some(percent(machine.holder_average))),
        plain_line(
            "Everything else",
            &most(machine.others_peak),
            Some(percent(machine.others_average)),
        ),
        plain_line("Memory", &all, Some(memory)),
    ];
    lines.extend(machine.programs.iter().map(|one| {
        let whose = owner_name(&one.owner, &|id| title(id, cx));
        let several = match one.processes {
            0 | 1 => String::new(),
            several => format!(" ×{several}"),
        };
        let under = format!(
            "{whose}, {}, {} of memory",
            most(one.cpu_peak),
            format::bytes(one.memory_peak as u64)
        );
        plain_line(
            format!("{}{several}", one.name),
            &under,
            Some(percent(one.cpu_average)),
        )
    }));
    let _ = record;
    lines
}

fn section(name: &'static str, lines: Vec<El>) -> Vec<El> {
    let head = (!lines.is_empty()).then(|| el("h4").child(name));
    head.into_iter().chain(lines).collect()
}

impl RecordDialog {
    fn body(record: &Record, cx: &App) -> Vec<El> {
        let held = &record.held;
        let open = record.window_ms.map_or("Never opened".into(), took);
        let mut figures = vec![
            figure(took(record.waited()), "Waited to start"),
            figure(open, "Measured"),
            figure(took(held.ms), "Other chats waited").title(format!(
                "{}, {}",
                plural(held.chats, "chat", "chats"),
                plural(held.refused, "command", "commands")
            )),
        ];
        if let Some(machine) = record.machine() {
            let others = figure(percent(machine.others_average), "Other programs’ CPU");
            figures.push(others.title(format!("{} at most", percent(machine.others_peak))));
        }
        let beside = record.ran_beside.iter().map(|beside| {
            let says = beside.says(&|id| title(id, cx));
            let share = beside
                .cpu()
                .map(|share| format!("{} of the CPU", percent(share)));
            line(
                label(&says),
                &plain(&says),
                share.as_deref().unwrap_or(""),
                Some(took(beside.ms())),
            )
        });
        let asks = record.asks.iter().map(|ask| {
            let read = ask.read_ms.map(|ms| format!("read after {}", took(ms)));
            let programs = ask.programs.iter().map(|program| program.says());
            let said = [ask_says(ask)].into_iter().chain(read).chain(programs);
            plain_line(
                title(&ask.conversation_id, cx),
                &said.collect::<Vec<_>>().join(", "),
                None,
            )
        });
        let stopped = record.stopped.iter().map(|stop| {
            let by =
                (stop.by != record.conversation_id).then(|| format!("by {}", title(&stop.by, cx)));
            let said = [stop_says(stop)].into_iter().chain(by);
            plain_line(
                title(&stop.conversation_id, cx),
                &said.collect::<Vec<_>>().join(", "),
                None,
            )
        });
        let frozen = record.frozen.iter().map(|held| {
            let says = match held.processes {
                0 | 1 => held.name.to_string(),
                several => format!("{} ×{several}", held.name),
            };
            plain_line(title(&held.conversation_id, cx), &says, None)
        });
        let machine = record
            .machine()
            .map(|machine| while_open(record, machine, cx));
        let mut body = vec![el("div.figures.small").children(figures)];
        body.extend(section("Ran beside it", beside.collect()));
        body.extend(section("Before it opened", ran(&record.blockers, cx)));
        body.extend(section("Handed over", asks.collect()));
        body.extend(section("Stopped", stopped.collect()));
        body.extend(section("Held until it ended", frozen.collect()));
        body.extend(section("While it was open", machine.unwrap_or_default()));
        body.extend(section("Other chats’ work", ran(&record.others, cx)));
        body.extend(section("Other chats’ idle work", ran(&record.idle, cx)));
        body.extend(section("Why other chats waited", ran(&held.causes, cx)));
        body
    }
}

impl Render for RecordDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| kit::shut_dialog(NAME, cx);
        let Some(record) = self.history.records.get(self.at).cloned() else {
            return kit::dialog(NAME, "Measurement")
                .on_close(close)
                .draw(window, cx);
        };
        let whose = title(&record.conversation_id, cx);
        let beside = match record.contaminated {
            Some(true) => " Other work ran beside it.",
            Some(false) => " Nothing heavy ran beside it.",
            None => "",
        };
        let about = format!(
            "{whose}, {}. {}.{beside}",
            when(record.asked_at, self.read_at),
            record.ended_by()
        );
        let step = |key: &'static str, glyph: &str, name: &'static str, to: Option<usize>| {
            let own = cx.weak_entity();
            let to = to.filter(|to| *to < self.history.records.len());
            ib(glyph, name)
                .key(key)
                .disabled(to.is_none())
                .press(move |_, _, cx| {
                    let _ = own.update(cx, |own, cx| {
                        own.at = to.unwrap_or(own.at);
                        cx.notify();
                    });
                })
        };
        let earlier = step(
            "earlier",
            "chevron-left",
            "The one before",
            Some(self.at + 1),
        );
        let later = step(
            "later",
            "chevron-right",
            "The one after",
            self.at.checked_sub(1),
        );
        let chat = record.conversation_id.clone();
        let known = cx.model().workspace.read(cx).row(&chat).is_some();
        let opens = soft("Open the chat")
            .key("record/chat")
            .press(move |_, _, cx| {
                kit::shut_dialog(NAME, cx);
                sidebar::open(&chat, cx);
            });
        let steps: Vec<El> = [earlier, later].into();
        let close_it = kit::cancel("Close", close);
        let dialog = kit::dialog(NAME, SharedString::from(plain(&record.purpose)))
            .on_close(close)
            .child(el("p").child(about))
            .children(Self::body(&record, cx));
        let dialog = steps
            .into_iter()
            .fold(dialog, |dialog, step| dialog.foot(step));
        let dialog = dialog.foot(el("span.gap"));
        let dialog = match known {
            true => dialog.foot(opens),
            false => dialog,
        };
        dialog.foot(close_it).draw(window, cx)
    }
}
