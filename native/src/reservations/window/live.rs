//! What is waited for now, a card each: who holds it, what that holder waits on, and who waits for it
//! with what they asked to run.
use super::{
    super::{
        active::{turn_note, work_kind},
        drawn::{figures, going_on, label, opens},
        hold::slot_reason,
        hold_card::turn_says,
        signs::{self, Tool},
        title,
        words::{self, clock, plain, plural, short_label},
    },
    ReservationsWindow,
    parts::{self, card, cut_short, heading, subheading},
};
use crate::{
    format,
    look::{HasLook, Tokens},
    model::{
        HasModel,
        reservations::{Phase, Reservation, Scope, Snapshot, Train, Turn},
    },
    ui::{
        Button, Flow, Hinted, TextStyles, flow, icon, part, quiet_button, report_part, spoken,
        spoken_item,
    },
};
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, IntoElement, ParentElement, Role, SharedString,
    Stateful, Styled, Window, div, prelude::*, px, relative,
};

/// What a row of a live card stands for.
#[derive(Clone, Copy, PartialEq)]
enum Sign {
    /// A chat that waits, in the warning color.
    Wait,
    /// Work it waits on.
    Work,
    /// Work under way.
    Tool(Tool),
}

/// One chat's work or wait in a live card: whose, what it runs or waits to run, and for how long.
struct Entry {
    sign: Sign,
    chat: Option<SharedString>,
    what: Option<SharedString>,
    since: Option<i64>,
    besides: Option<String>,
}

impl Entry {
    fn of(sign: Sign, chat: &SharedString, what: impl Into<SharedString>) -> Self {
        Self {
            sign,
            chat: Some(chat.clone()),
            what: Some(what.into()),
            since: None,
            besides: None,
        }
    }

    fn since(mut self, at: i64) -> Self {
        self.since = Some(at);
        self
    }

    fn besides(mut self, besides: Option<impl Into<String>>) -> Self {
        self.besides = besides.map(Into::into);
        self
    }
}

/// Who holds what a card is of.
struct Holder<'a> {
    chat: &'a SharedString,
    /// What stands before its name.
    by: &'static str,
    /// It holds what renders alone.
    gpu: bool,
    stands: &'static str,
    /// What it holds it for goes on.
    runs: bool,
    /// For how long, and what that is.
    since: (&'static str, String),
}

/// How a reservation stands, in a word or two.
fn phase(reservation: &Reservation) -> &'static str {
    match reservation.phase {
        Phase::Open => "Measuring",
        Phase::Draining => "Waiting to start",
        Phase::Lull => "Waiting for a lull",
        Phase::Queued => "In line",
    }
}

/// What the measurement holding the computer means for other chats now.
fn state(reservation: &Reservation) -> String {
    let held = match (reservation.scope, reservation.phase) {
        (Scope::Gpu, _) => "Other chats' games, editors and browser tests wait",
        // What may end before the work it waits for runs on until then.
        (Scope::Computer, Phase::Draining) => "Other chats' new heavy work waits",
        (Scope::Computer, _) => "Other chats' new commands and tool calls wait",
    };
    match (reservation.phase, reservation.holds_at) {
        (Phase::Open, _) => {
            let about = reservation.minutes.filter(|minutes| *minutes > 0.);
            let about = about.map(|minutes| format!(", in about {} min", minutes.round()));
            format!(
                "{held} until it releases the computer{}.",
                about.unwrap_or_default()
            )
        }
        (Phase::Draining, _) => format!("{held}. It measures once the work below ends."),
        (_, Some(at)) => format!(
            "Other chats work on until none runs heavy work, or until {}.",
            clock(at)
        ),
        _ => "Other chats work on until none runs heavy work.".into(),
    }
}

/// A named reservation as a heading has it.
pub fn turn_heading(name: &str, landing: bool) -> SharedString {
    let repository = name.strip_prefix("the landing of ").filter(|_| landing);
    match repository {
        Some(repository) => format!("Landing of {repository}").into(),
        None => name.to_owned().into(),
    }
}

/// `.tag`: how what a card is of stands.
fn tag(text: &'static str, runs: bool, look: &Tokens) -> Stateful<Div> {
    let (ground, color) = match runs {
        true => (look.accent_soft, look.accent_text),
        false => (look.warning_soft, look.warning),
    };
    spoken("state", text)
        .flex_none()
        .px(px(7.))
        .rounded(look.radius_full)
        .bg(ground)
        .text_color(color)
        .text_size(look.text_2xs)
        .line_height(look.text_px(18.))
        .weight(600.)
        .child(text)
}

/// A line of a card that takes as many as it needs.
fn said(id: &'static str, words: Flow, above: f32, look: &Tokens) -> Stateful<Div> {
    spoken(id, words.says())
        .mt(px(above))
        .child(words.leading(look.leading_normal))
}

impl ReservationsWindow {
    /// Opens the chat `chat`, in the window's place.
    pub(super) fn open_chat(&self, chat: &SharedString, cx: &mut App) {
        super::close(cx);
        super::super::drawn::go_to(chat, cx);
    }

    /// The button that opens a chat a card is of.
    pub(super) fn chat_button(
        &self,
        id: ElementId,
        chat: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let known = opens(chat, cx);
        let chat = chat.clone();
        quiet_button(part(&id, "open"), "Open chat")
            .leading(icon("message-square", 13.))
            .disabled(!known)
            .on_click(cx.listener(move |this, _, _, cx| this.open_chat(&chat, cx)))
    }

    /// Whose a card is, how it stands, and since when.
    fn head(&self, id: &ElementId, holder: Holder, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let name = title(holder.chat, cx);
        let words = flow(look.text_sm, look.text, &look);
        let words = words.said(holder.by, 400., look.text_muted).words(&name);
        let since = holder.since;
        let words = match holder.gpu {
            true => words.said(" · GPU work only", 400., look.text_muted),
            false => words,
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_w(px(0.))
            .child(tag(holder.stands, holder.runs, &look))
            .child(
                spoken("whose", words.says())
                    .flex_auto()
                    .min_w(px(0.))
                    .child(cut_short(part(id, "name"), words, name.to_string())),
            )
            .child(
                figures(since.1.clone(), &look)
                    .text_color(look.text)
                    .id(part(id, "since"))
                    .role(Role::Label)
                    .aria_value(format!("{} {}", since.0, since.1))
                    .hint(since.0),
            )
            .child(self.chat_button(id.clone(), holder.chat, cx))
    }

    fn entry(&self, id: ElementId, entry: Entry, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let waits = entry.sign == Sign::Wait;
        let color = if waits { look.warning } else { look.text_muted };
        let sign = match entry.sign {
            Sign::Wait => icon("hourglass", 13.).color(color).into_any_element(),
            Sign::Work => icon("cpu", 13.).color(color).into_any_element(),
            Sign::Tool(tool) => signs::work(part(&id, "sign"), tool, 13., color)
                .stands()
                .into_any_element(),
        };
        let name = entry.chat.as_ref().map(|chat| title(chat, cx));
        let since = entry.since.map(|at| going_on(at, cx));
        let says = [
            name.clone().map(String::from),
            entry.what.as_ref().map(|what| plain(what)),
            entry.besides.clone(),
            since.clone(),
        ];
        let says = says.into_iter().flatten().collect::<Vec<_>>().join(" ");
        let who = name.clone().map(|name| {
            let words = flow(look.text_sm, look.text, &look).weight(500.);
            div()
                .flex_initial()
                .min_w(px(0.))
                .max_w(relative(0.38))
                .child(cut_short(part(&id, "who"), words.words(&name), name.into()))
        });
        let what = entry.what.map(|what| {
            let words = flow(look.text_sm, look.text_secondary, &look);
            let words = label(words, &short_label(&what), look.text_secondary);
            div()
                .flex_1()
                .min_w(px(0.))
                .child(cut_short(part(&id, "what"), words, plain(&what)))
        });
        let besides = entry.besides.map(|besides| {
            let words = flow(look.text_xs, look.text_muted, &look);
            div()
                .flex_initial()
                .min_w(px(0.))
                .child(words.words(besides).one_line())
        });
        let since = since.map(|since| figures(since, &look).ml_auto().text_color(look.text));
        let known = entry.chat.filter(|chat| opens(chat, cx));
        let open = known.zip(name).map(|(chat, name)| {
            Button::icon(
                part(&id, "open"),
                icon("message-square", 13.),
                format!("Open {name}"),
            )
            .hint("Open chat")
            .side(look.control_px(26.))
            .on_click(cx.listener(move |this, _, _, cx| this.open_chat(&chat, cx)))
        });
        let ground = if waits {
            look.warning_soft
        } else {
            look.surface_2
        };
        spoken_item(id, says)
            .flex()
            .items_center()
            .gap(px(8.))
            .min_w(px(0.))
            .min_h(px(30.))
            .py(px(3.))
            .pr(px(4.))
            .pl(px(9.))
            .rounded(look.radius_md)
            .bg(ground)
            .child(sign)
            .children(who)
            .children(what)
            .children(besides)
            .children(since)
            .children(open)
            .into_any_element()
    }

    /// Rows of a card under a heading, or nothing where there are none.
    fn entries(
        &self,
        id: &ElementId,
        named: String,
        entries: Vec<Entry>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if entries.is_empty() {
            return None;
        }
        let id = part(id, named.clone());
        let entries = entries.into_iter().enumerate();
        let entries: Vec<AnyElement> = entries
            .map(|(at, entry)| self.entry(part(&id, at.to_string()), entry, cx))
            .collect();
        let look = cx.look();
        Some(
            div()
                .child(subheading(named, 12., 5., &look))
                .child(div().flex().flex_col().gap(px(3.)).children(entries)),
        )
    }

    /// The cards of what is held or waited for now.
    pub(super) fn live(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = cx.model().reservations.read(cx).now().clone();
        let mut cards: Vec<(SharedString, SharedString, Div)> = Vec::new();
        if let Some(first) = now.reservations.first() {
            let drawn = self.computer(&now, first, cx);
            cards.push(("computer".into(), "The computer".into(), drawn));
        }
        if let Some(drawn) = self.builds(&now, cx) {
            cards.push(("builds".into(), "Builds and runs".into(), drawn));
        }
        let mut names: Vec<&Turn> = Vec::new();
        for turn in &now.turns {
            if !names.iter().any(|known| known.same_name(turn)) {
                names.push(turn);
            }
        }
        for first in names {
            let same = now.turns.iter().filter(|turn| turn.same_name(first));
            let heading = turn_heading(&first.name, first.landing);
            let drawn = self.turns(heading.clone(), &same.collect::<Vec<_>>(), cx);
            cards.push((format!("turn/{}", first.id).into(), heading, drawn));
        }
        for train in &now.trains {
            let named = format!("Merge train of {}", train.repository);
            let drawn = self.train(train, cx);
            cards.push((train.id.clone(), named.into(), drawn));
        }
        cards
            .into_iter()
            .map(|(id, named, card)| {
                let id = ElementId::from(id);
                let card = card.id(part(&id, "card")).role(Role::Region);
                let card = crate::ui::measured(crate::ui::name_of(&id), card.aria_label(named));
                report_part(id, card, window, cx)
            })
            .collect()
    }

    fn computer(&self, now: &Snapshot, first: &Reservation, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let id = ElementId::from("computer");
        let measures = first.phase == Phase::Open;
        let since = first.opened_at.unwrap_or(first.asked_at);
        let passed = cx.clock() - since;
        let since = words::took(passed.max(0));
        let named = if measures {
            "Measuring for"
        } else {
            "Reserved for"
        };
        let holder = Holder {
            chat: &first.conversation_id,
            by: "Reserved by ",
            gpu: first.scope == Scope::Gpu,
            stands: phase(first),
            runs: measures,
            since: (named, since),
        };
        let head = self.head(&id, holder, cx);
        let blockers = first.waiting_for.iter().filter(|_| !measures);
        let blockers = blockers.map(|blocker| Entry {
            sign: Sign::Work,
            chat: Some(blocker.conversation_id.clone()),
            what: (!blocker.hand_over).then(|| blocker.label.clone()),
            since: blocker.since,
            besides: blocker
                .hand_over
                .then(|| "Asked to hand over what it holds".into()),
        });
        // Earliest first, each with what it asked to run where that is told.
        let waits: Vec<Entry> = if now.waits.is_empty() {
            let waiting = now.waiting.iter().map(|chat| Entry {
                what: None,
                ..Entry::of(Sign::Wait, chat, "")
            });
            waiting.collect()
        } else {
            let waits = now.waits.iter().map(|wait| Entry {
                what: wait.label.clone(),
                ..Entry::of(Sign::Wait, &wait.conversation_id, "").since(wait.since)
            });
            waits.collect()
        };
        let queued = now.reservations.iter().skip(1).map(|next| {
            let purpose = next.purpose.clone();
            Entry::of(Sign::Wait, &next.conversation_id, purpose).since(next.asked_at)
        });
        let (blockers, queued): (Vec<_>, Vec<_>) = (blockers.collect(), queued.collect());
        let waiting = format!("Waiting for it · {}", waits.len());
        let next = format!("Next to reserve it · {}", queued.len());
        card(&look)
            .child(heading("gauge", "The computer", None, &look))
            .child(head)
            .child(said(
                "purpose",
                parts::words(look.text, &look).words(&first.purpose),
                6.,
                &look,
            ))
            .child(said(
                "says",
                parts::words(look.text_secondary, &look).words(state(first)),
                4.,
                &look,
            ))
            .children(self.entries(&id, "Its measurement waits for".into(), blockers, cx))
            .children(self.entries(&id, waiting, waits, cx))
            .children(self.entries(&id, next, queued, cx))
    }

    pub(super) fn builds(&self, now: &Snapshot, cx: &mut Context<Self>) -> Option<Div> {
        let look = cx.look();
        let id = ElementId::from("builds");
        let mut running: Vec<Entry> = now
            .works
            .iter()
            .map(|work| {
                let tool = Tool::of(work_kind(work)).unwrap_or(Tool::Hammer);
                let entry = Entry::of(Sign::Tool(tool), &work.conversation_id, work.label.clone());
                let size = work.bytes.filter(|size| *size > 0);
                let entry = entry.since(work.since);
                Entry {
                    // A merge train's name says what it runs.
                    what: entry
                        .what
                        .clone()
                        .filter(|_| !words::is_train(&work.conversation_id)),
                    ..entry.besides(size.map(format::bytes))
                }
            })
            .collect();
        // Then the builds none of them stands for, such as one outside Agent Studio.
        for build in now.builds.iter().flat_map(|builds| &builds.running) {
            let chat = build.conversation_id.as_ref();
            let told = chat.is_some_and(|chat| {
                let mut works = now.works.iter();
                works.any(|work| work.conversation_id == *chat)
            });
            if !told {
                running.push(Entry {
                    sign: Sign::Tool(Tool::Hammer),
                    chat: chat.cloned(),
                    what: Some(build.label.clone()),
                    since: None,
                    besides: None,
                });
            }
        }
        if running.is_empty() && now.slots.is_empty() {
            return None;
        }
        let builds = now.builds.as_ref();
        let at_once = builds.map(|builds| builds.slots).or(now.build_slots);
        let at_once = at_once.filter(|slots| *slots > 0).map(|slots| {
            let free = builds.and_then(|builds| builds.available);
            let free = free.map(|free| format!(" · {} free", format::bytes(free)));
            format!(
                "{} at once{}",
                plural(slots, "build", "builds"),
                free.unwrap_or_default()
            )
        });
        let waiting = now.slots.iter().map(|slot| {
            let besides = match slot.granted {
                true => Some("Room kept for it".to_owned()),
                false => slot_reason(slot, &now.slots, builds),
            };
            Entry::of(Sign::Wait, &slot.conversation_id, slot.label.clone())
                .since(slot.since)
                .besides(besides)
        });
        let waiting: Vec<Entry> = waiting.collect();
        let runs = format!("Running · {}", running.len());
        let waits = format!("Waiting · {}", waiting.len());
        Some(
            card(&look)
                .child(heading("hammer", "Builds and runs", at_once, &look))
                .children(self.entries(&id, runs, running, cx))
                .children(self.entries(&id, waits, waiting, cx)),
        )
    }

    /// A named reservation: its holder, then the chats in line for it.
    fn turns(&self, named: SharedString, turns: &[&Turn], cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let id = ElementId::from(named.clone());
        let holder = turns.iter().find(|turn| turn.granted_at.is_some());
        let held = holder.map(|holder| {
            let since = holder.granted_at.map(|at| going_on(at, cx));
            let held = Holder {
                chat: &holder.conversation_id,
                by: "By ",
                gpu: false,
                stands: "Held",
                runs: true,
                since: ("Held for", since.unwrap_or_default()),
            };
            let head = self.head(&id, held, cx);
            let note = turn_note(holder, cx.clock()).map(|note| {
                let note = turn_says(&note, holder.is_stalled(), 12., &look);
                note.mt(px(4.)).leading(look.leading_normal)
            });
            let purpose = parts::words(look.text, &look).words(&holder.purpose);
            div()
                .child(head)
                .child(said("purpose", purpose, 6., &look))
                .children(note)
        });
        let queued = turns.iter().filter(|turn| turn.granted_at.is_none());
        let queued = queued.map(|turn| {
            let purpose = turn.purpose.clone();
            Entry::of(Sign::Wait, &turn.conversation_id, purpose).since(turn.asked_at)
        });
        let queued: Vec<Entry> = queued.collect();
        let waits = format!("Waiting for it · {}", queued.len());
        card(&look)
            .child(heading("git-merge", named, None, &look))
            .children(held)
            .children(self.entries(&id, waits, queued, cx))
    }

    fn train(&self, train: &Train, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let id = ElementId::from(train.id.clone());
        let entry = |sign, car: &crate::model::reservations::Car| {
            let what = format!("`{}` {}", car.branch, car.purpose);
            Entry::of(sign, &car.conversation_id, what)
        };
        let riding = train.cars.iter().filter(|car| car.riding);
        let riding: Vec<Entry> = riding
            .map(|car| entry(Sign::Tool(Tool::Train), car))
            .collect();
        let next = train.cars.iter().filter(|car| !car.riding);
        let next: Vec<Entry> = next
            .map(|car| entry(Sign::Wait, car).since(car.queued_at))
            .collect();
        let says = match train.started_at {
            Some(_) => format!(
                "Landing {}: one merge, one pipeline, one push.",
                plural(riding.len(), "branch", "branches")
            ),
            None => "The next train waits for the landing turn and a build slot.".into(),
        };
        let since = train.started_at.map(|at| going_on(at, cx));
        let rides = format!("On the train · {}", since.unwrap_or_default());
        let waits = format!("Waiting for the next · {}", next.len());
        let repository = Some(train.repository.to_string());
        card(&look)
            .child(heading("git-merge", "Merge train", repository, &look))
            .child(said(
                "says",
                parts::words(look.text_secondary, &look).words(says),
                4.,
                &look,
            ))
            .children(self.entries(&id, rides, riding, cx))
            .children(self.entries(&id, waits, next, cx))
    }

    /// Whether nothing at all is held, run or waited for now.
    pub(super) fn is_free(&self, cx: &App) -> bool {
        let now = cx.model().reservations.read(cx).now();
        now.reservations.is_empty()
            && now.turns.is_empty()
            && now.slots.is_empty()
            && now.works.is_empty()
            && now.trains.is_empty()
            && now
                .builds
                .as_ref()
                .is_none_or(|builds| builds.running.is_empty())
    }
}
