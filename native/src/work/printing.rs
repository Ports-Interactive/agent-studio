//! What a command prints while it runs, read from the computer that runs it for as long as something
//! shows it (asked for on 2026-12-26; the core's live_output.rs). Never saved, synced or exported.
//! What was read stays until the command's result was read too, which then shows in its place, so that
//! the lines one watches are never gone for a moment. Of those whose results nobody reads the latest
//! stay, as of the results themselves (outputs.rs).
use super::{
    lane::Lane,
    outputs::{KEPT, KEPT_BYTES, SHOWS},
};
use crate::{
    client::Host,
    model::{HasModel, Tool},
    ui::{Code, Lines as _},
};
use futures::channel::oneshot;
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, EntityId, Global, SharedString, Task, Window,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::HashMap,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

/// How long it is before more is asked for once some came: from this computer, and from another, of
/// which each answer comes through the relay.
const RESTS: Duration = Duration::from_millis(80);
const RESTS_AWAY: Duration = Duration::from_millis(700);
/// It rests so many times as long as it took to take in what came, where that is longer: a command that
/// prints without end leaves the window and its computer room for others.
const SHARE: u32 = 6;

/// Which command.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Asked {
    run: SharedString,
    tool: SharedString,
}

/// Where its reader is, as the answer before told (`live_output::Place`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Place {
    from: u64,
    seen: u64,
    known: bool,
}

/// What it printed since (`live_output::Part`).
#[derive(Debug, Deserialize)]
struct Part {
    lines: String,
    line: String,
    #[serde(flatten)]
    place: Place,
    over: bool,
}

/// What there is to show of it.
#[derive(Clone)]
pub enum Prints {
    /// Its computer has yet to say.
    Asked,
    /// Nobody can tell what it prints before it ends.
    Unknown,
    /// As far as it has come.
    Lines(Rc<Code>),
}

impl Prints {
    /// Whether there is a line of it.
    pub fn something(&self) -> Option<Rc<Code>> {
        match self {
            Self::Lines(code) if code.count() > 0 => Some(code.clone()),
            _ => None,
        }
    }
}

/// A command as far as it was read.
struct Printing {
    code: Rc<Code>,
    /// How much of its text is lines that ended: the one it is at comes again with the next answer.
    ended: usize,
    at: Option<Place>,
    /// Its computer cannot tell, as one of an earlier release.
    refused: bool,
    over: bool,
    /// Whatever shows it while more of it can come holds this, and when it was drawn last.
    held: Weak<()>,
    used: Instant,
    reads: Option<Task<()>>,
    /// Something of it is new since it was drawn last, and who waits until that is drawn.
    is_new: bool,
    waits: Option<oneshot::Sender<()>>,
}

/// The commands that were watched, until their results are read.
#[derive(Default)]
struct Kept(HashMap<Asked, Entity<Printing>>);

impl Global for Kept {}

fn asked(lane: &Lane, tool: &Tool, cx: &App) -> Option<Asked> {
    Some(Asked {
        run: lane.message(cx)?.run_id.clone()?,
        tool: tool.id.clone(),
    })
}

/// `text`, of which so much is lines that ended, with `part` after those.
fn grown(text: &str, ended: usize, part: &Part) -> (Code, usize) {
    let mut grown = String::with_capacity(ended + part.lines.len() + part.line.len());
    grown.push_str(&text[..ended]);
    grown.push_str(&part.lines);
    let ended = grown.len();
    grown.push_str(&part.line);
    (Code::new(grown), ended)
}

impl Printing {
    fn new(cx: &App) -> Self {
        Self {
            code: Rc::new(Code::new("")),
            ended: 0,
            at: None,
            refused: false,
            over: false,
            held: Weak::new(),
            used: cx.background_executor().now(),
            reads: None,
            is_new: false,
            waits: None,
        }
    }

    /// It is being drawn as far as it was read.
    fn is_drawn(&mut self, cx: &App) {
        self.used = cx.background_executor().now();
        self.is_new = false;
        if let Some(waits) = self.waits.take() {
            let _ = waits.send(());
        }
    }

    /// Hears once what came last was drawn, unless it is already. Nothing draws a window nobody sees, nor
    /// one that lies under others, so no more is read for it until it shows again.
    fn drawn(&mut self) -> Option<oneshot::Receiver<()>> {
        self.is_new.then(|| {
            let (waits, drawn) = oneshot::channel();
            self.waits = Some(waits);
            drawn
        })
    }

    fn shows(&self) -> Prints {
        match self.at {
            Some(at) if at.known => Prints::Lines(self.code.clone()),
            None if !self.refused => Prints::Asked,
            _ => Prints::Unknown,
        }
    }

    /// Something shows it, which holds what this answers for as long as it does. It is read from now on,
    /// also where it is not known yet if it `waits` for that.
    fn hold(
        &mut self,
        asked: &Asked,
        connection: Option<SharedString>,
        waits: bool,
        cx: &mut Context<Self>,
    ) -> Rc<()> {
        if let Some(held) = self.held.upgrade() {
            return held;
        }
        let held = Rc::new(());
        self.held = Rc::downgrade(&held);
        let ends = self.over || self.refused;
        if self.reads.is_none() && !ends {
            self.reads = Some(self.read(asked.clone(), connection, waits, cx));
        }
        held
    }

    /// Reads it until it is over, or nothing shows it any more.
    fn read(
        &self,
        asked: Asked,
        connection: Option<SharedString>,
        waits: bool,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let (client, host) = {
            let model = cx.model();
            let workspace = model.workspace.read(cx);
            (
                model.client.clone(),
                workspace.host_of(connection.as_deref()),
            )
        };
        let least = match host {
            Host::Here => RESTS,
            Host::Other(_) => RESTS_AWAY,
        };
        cx.spawn(async move |own, cx| {
            loop {
                let known = own.update(cx, |own, _| {
                    let shows = own.held.strong_count() > 0;
                    if !shows && let Some(reads) = own.reads.take() {
                        // It ends by itself.
                        reads.detach();
                    }
                    shows.then(|| (own.at, own.code.text().clone(), own.ended))
                });
                let Ok(Some((at, text, ended))) = known else {
                    return;
                };
                let mut arguments = json!({ "runId": asked.run, "toolId": asked.tool });
                if let Some(connection) = &connection {
                    arguments["connectionId"] = json!(connection);
                }
                if let Some(at) = at {
                    arguments["after"] = json!(at);
                }
                let answer = client
                    .at::<Part>(&host, "read_live_output", arguments)
                    .await;
                let began = cx.background_executor().now();
                // However much came, the window's thread only shows it.
                let grew = cx.background_spawn(async move {
                    let part = answer?;
                    let (code, ended) = grown(&text, ended, &part);
                    Ok::<_, String>((code, ended, part.place, part.over))
                });
                let grew = grew.await;
                let goes_on = own.update(cx, |own, cx| own.takes(grew, waits, cx));
                if !goes_on.unwrap_or(false) {
                    return;
                }
                let took = cx.background_executor().now().duration_since(began);
                let rests = least.max(took * SHARE);
                cx.background_executor().timer(rests).await;
                let drawn = own.update(cx, |own, _| own.drawn()).ok().flatten();
                if let Some(drawn) = drawn {
                    let _ = drawn.await;
                }
            }
        })
    }

    /// Takes what came in. Whether there is more to ask for.
    fn takes(
        &mut self,
        grew: Result<(Code, usize, Place, bool), String>,
        waits: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let had = (self.at, self.refused);
        let more = match grew {
            Ok((code, ended, at, over)) => {
                // Where it is as it was, nothing came.
                if self.at != Some(at) {
                    (self.code, self.ended) = (Rc::new(code), ended);
                }
                (self.at, self.over) = (Some(at), over);
                !over && (at.known || waits)
            }
            Err(_) => {
                self.refused = true;
                false
            }
        };
        if had != (self.at, self.refused) {
            self.is_new = true;
            cx.notify();
        }
        if !more && let Some(reads) = self.reads.take() {
            // It is this which ends.
            reads.detach();
        }
        more
    }
}

/// What the command of the call `tool` printed so far, which is read for as long as the element `id` that
/// shows it is drawn, and drawn again as more comes. One that runs beside its reply `waits` for
/// nothing where it is not known what it prints.
pub fn watched(
    lane: &Lane,
    tool: &Tool,
    waits: bool,
    id: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Prints {
    let Some(asked) = asked(lane, tool, cx) else {
        return Prints::Unknown;
    };
    let known = cx.default_global::<Kept>().0.get(&asked).cloned();
    let printing = known.unwrap_or_else(|| {
        trim(cx);
        let printing = cx.new(|cx| Printing::new(cx));
        let kept = &mut cx.default_global::<Kept>().0;
        kept.insert(asked.clone(), printing.clone());
        printing
    });
    let connection = lane.connection(cx);
    let of = printing.entity_id();
    window.with_global_id((ElementId::from(id), "watches").into(), |id, window| {
        window.with_element_state(id, |held: Option<(EntityId, Rc<()>)>, _| {
            let held = held.filter(|(own, _)| *own == of).unwrap_or_else(|| {
                let hold = printing.update(cx, |own, cx| own.hold(&asked, connection, waits, cx));
                (of, hold)
            });
            ((), held)
        });
    });
    printing.update(cx, |own, cx| own.is_drawn(cx));
    printing.read(cx).shows()
}

/// Lets go of those that show no more, but for the latest.
fn trim(cx: &mut App) {
    let now = cx.background_executor().now();
    let Some(Kept(kept)) = cx.try_global::<Kept>() else {
        return;
    };
    let (mut count, mut bytes, mut gone) = (kept.len(), 0, Vec::new());
    for (asked, printing) in kept {
        let own = printing.read(cx);
        let size = own.code.text().len();
        bytes += size;
        if own.held.strong_count() == 0 && now.duration_since(own.used) > SHOWS {
            gone.push((own.used, size, asked.clone()));
        }
    }
    gone.sort_by_key(|(used, ..)| *used);
    for (_, size, asked) in gone {
        if count < KEPT && bytes <= KEPT_BYTES {
            break;
        }
        cx.global_mut::<Kept>().0.remove(&asked);
        (count, bytes) = (count - 1, bytes - size);
    }
}

/// What was read of it while it ran, as long as its result was not read.
pub fn known(lane: &Lane, tool: &Tool, cx: &App) -> Option<Prints> {
    let Kept(kept) = cx.try_global::<Kept>()?;
    let printing = kept.get(&asked(lane, tool, cx)?)?;
    Some(printing.read(cx).shows())
}

/// The result of the call `tool`, which has ended, was read, and shows in the place of what was seen of it.
pub fn has_result(lane: &Lane, tool: &Tool, cx: &mut App) {
    if cx.has_global::<Kept>()
        && let Some(asked) = asked(lane, tool, cx)
    {
        cx.global_mut::<Kept>().0.remove(&asked);
    }
}

/// Lets go of what was read of the commands of these runs, of which nothing shows any more.
pub fn let_go(is: impl Fn(&str) -> bool, cx: &mut App) {
    if cx.has_global::<Kept>() {
        cx.global_mut::<Kept>().0.retain(|asked, _| !is(&asked.run));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use gpui_kit::TestAppContext;

    fn part(lines: &str, line: &str) -> Part {
        Part {
            lines: lines.into(),
            line: line.into(),
            place: Place::default(),
            over: false,
        }
    }

    #[test]
    fn the_line_it_is_at_is_told_anew_until_it_ends() {
        let (code, ended) = grown("", 0, &part("one\n", "10%"));
        assert_eq!((&**code.text(), code.count(), ended), ("one\n10%", 2, 4));
        let (code, ended) = grown(code.text(), ended, &part("", "90%"));
        assert_eq!((&**code.text(), ended), ("one\n90%", 4));
        let (code, ended) = grown(code.text(), ended, &part("100%\nend\n", ""));
        assert_eq!((&**code.text(), code.count()), ("one\n100%\nend\n", 3));
        assert_eq!(ended, code.text().len());
    }

    /// As in a window that is hidden, minimized or under others, which draws nothing.
    #[gpui_kit::test]
    fn no_more_is_read_until_what_came_was_drawn(cx: &mut TestAppContext) {
        const ASKS: &str = "read_live_output";
        let app = cx.update(|cx| Model::stage(json!({ "conversations": [] }), 0, cx));
        app.holds(ASKS);
        let asked = Asked {
            run: "run".into(),
            tool: "tool".into(),
        };
        let printing = cx.new(|cx| Printing::new(cx));
        let _held = printing.update(cx, |own, cx| own.hold(&asked, None, true, cx));
        let passes = |cx: &mut TestAppContext| {
            for _ in 0..20 {
                cx.executor().advance_clock(RESTS);
                cx.run_until_parked();
            }
        };
        let printed = |lines: &str, seen: usize| {
            Ok(
                json!({ "lines": lines, "line": "", "from": seen, "seen": seen, "known": true,
                "over": false }),
            )
        };
        passes(cx);
        app.release(ASKS, printed("one\n", 4));
        passes(cx);
        assert_eq!(app.asked(ASKS).len(), 1, "nobody saw the first line yet");
        printing.update(cx, |own, cx| own.is_drawn(cx));
        passes(cx);
        assert_eq!(app.asked(ASKS).len(), 2);
        // One that has nothing new has nothing to be drawn.
        app.release(ASKS, printed("", 4));
        passes(cx);
        assert_eq!(app.asked(ASKS).len(), 3);
    }

    #[gpui_kit::test]
    fn of_those_nobody_looks_at_any_more_the_latest_stay(cx: &mut TestAppContext) {
        let asked = |at: usize| Asked {
            run: "run".into(),
            tool: at.to_string().into(),
        };
        let held = Rc::new(());
        for at in 0..KEPT + 20 {
            cx.update(|cx| {
                let own = Rc::downgrade(&held);
                let printing = cx.new(|cx| Printing {
                    // The first shows still, however long ago it was drawn.
                    held: if at == 0 { own } else { Weak::new() },
                    ..Printing::new(cx)
                });
                let kept = &mut cx.default_global::<Kept>().0;
                kept.insert(asked(at), printing);
            });
            cx.executor().advance_clock(SHOWS);
        }
        cx.executor().advance_clock(SHOWS);
        cx.update(trim);
        let stays = |at: usize, cx: &App| cx.global::<Kept>().0.contains_key(&asked(at));
        cx.update(|cx| {
            // One more has room.
            assert_eq!(cx.global::<Kept>().0.len(), KEPT - 1);
            assert!(stays(0, cx) && !stays(1, cx) && stays(KEPT + 19, cx));
        });
    }
}
