//! The message box over the chats of the samples: empty, with something written, or while a reply runs.
use super::{Of, world::Model};
use crate::{
    customize::bars::Bar,
    kit::{El, Tone, el, icon},
    look::arranged::{Composer, Engine, Fable, Limits, Working},
    usage::{Filled, Share, Slot},
};

/// What the message box holds, and what its chat does.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Holds {
    #[default]
    Nothing,
    Text,
    /// Nothing, while a reply runs.
    Running,
}

/// A limit, how much of it is used, and how much is expected by now.
type Used = (Slot, f64, f64);

/// Who answers in a chat, and how its context and its limits stand.
struct Uses {
    model: Model,
    account: &'static str,
    /// How it reasons, by its name and how many of its steps that has.
    level: (&'static str, usize, usize),
    context: f64,
    limits: &'static [Used],
}

impl Uses {
    fn of(holds: Holds) -> Self {
        match holds {
            Holds::Nothing => Self {
                model: Model::Haiku,
                account: "red",
                level: ("High", 3, 3),
                context: 3.5,
                limits: &[(Slot::Weekly, 12., 29.), (Slot::FableWeekly, 9., 29.)],
            },
            Holds::Text => Self {
                model: Model::Sol,
                account: "red",
                level: ("High", 3, 4),
                context: 7.5,
                limits: &[(Slot::Weekly, 3., 14.)],
            },
            Holds::Running => Self {
                model: Model::Opus,
                account: "yellow",
                level: ("Max", 5, 5),
                context: 36.,
                limits: &[(Slot::Weekly, 63., 57.), (Slot::FableWeekly, 34., 57.)],
            },
        }
    }
}

impl Of<'_> {
    /// How a model reasons, as marks that grow, those lit it does.
    fn level(on: usize, of: usize) -> El {
        let marks = (0..of).map(|at| {
            let high = 4. + 9. * at as f32 / (of.max(2) - 1) as f32;
            let mark = el("i").style(format!("height:{high}px"));
            mark.class_if(at < on, "on")
        });
        el("span.lvl").children(marks)
    }

    fn engine(&self, uses: &Uses) -> Vec<El> {
        let (level, on, of) = uses.level;
        let model = el("button.engine")
            .child(self.print(uses.model, 17., uses.account))
            .child(el("span").child(uses.model.name()));
        let down = || icon("chevron-down", 13.);
        match self.own.engine {
            Engine::One => vec![model.child(Self::level(on, of))],
            Engine::Two => vec![
                model.child(down()),
                el("button.engine")
                    .child(Self::level(on, of))
                    .child(el("span").child(level))
                    .child(down()),
            ],
        }
    }

    pub(super) fn composer(&self, holds: Holds) -> El {
        let (own, uses) = (self.own, Uses::of(holds));
        // As high as so many lines at least, and as what is written asks for.
        let rows = if own.composer == Composer::Tall { 3 } else { 1 };
        let least = format!("min-height:calc(var(--chat-fs) * 1.55 * {rows} + 4px)");
        let text = el("textarea").style(least);
        let text = match holds {
            Holds::Text => text.child("Renew them a week earlier, and tell me when it is done."),
            Holds::Nothing => text.hint("Message"),
            Holds::Running => text.hint(match own.acts.working {
                Working::Steer => "Steers the reply",
                Working::After => "Goes out after this reply",
            }),
        };
        let first = uses.limits.iter();
        let first = first.max_by(|one, other| one.1.total_cmp(&other.1));
        let ring = first.filter(|_| own.limits == Limits::Ring);
        let ring = ring.map(|(slot, used, expected)| {
            let stand = Share::sample(*slot, *used, *expected).stand;
            stand.ring(el("button.ring"))
        });
        let runs = holds == Holds::Running;
        let send = el("button.send").class_if(runs, "stop");
        let send = send.child(icon(if runs { "circle-stop" } else { "arrow-up" }, 16.));
        let tools = el("div.tools")
            .child(self.bar(Bar::Tools))
            .child(el("span.gap"))
            .children(ring)
            .children(self.engine(&uses))
            .child(send);
        el("form.composer")
            .class(&format!("c-{}", own.composer.word()))
            .child(text)
            .child(tools)
    }

    /// The context and the limits under the message box, a line or bars of them.
    pub(super) fn limits(&self, holds: Holds) -> Option<El> {
        let how = self.own.limits;
        if matches!(how, Limits::Off | Limits::Ring) {
            return None;
        }
        let uses = Uses::of(holds);
        let limits = uses.limits.iter();
        let shows = |own: &&Used| self.own.fable == Fable::Always || own.0 != Slot::FableWeekly;
        let limits = limits.filter(shows);
        let limits = limits.map(|(slot, used, expected)| Share::sample(*slot, *used, *expected));
        let context = Filled::new(Some(uses.context), Tone::Plain, "");
        Some(
            el("button.limits")
                .class(how.word())
                .child(context.line())
                .children(limits.map(|own| own.line())),
        )
    }

    /// The message box by itself, as wide as what it stands in.
    pub(super) fn message_box(&self, holds: Holds) -> El {
        let col = el("div.col")
            .child(self.composer(holds))
            .children(self.limits(holds));
        el("div.s-box").child(el("div.below").child(col))
    }
}
