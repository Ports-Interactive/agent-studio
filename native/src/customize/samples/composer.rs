//! The message box over the chats of the samples: empty, with something written, or while a reply runs.
use super::{Of, world::Model};
use crate::{
    customize::bars::Bar,
    kit::{El, el, icon, meter, tone},
    look::arranged::{Composer, Engine, Fable, Limits, Working},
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

/// A limit by its name, how much of it is used, and how much would be even.
type Share = (&'static str, f64, f64);

/// Who answers in a chat, and how its context and its limits stand.
struct Uses {
    model: Model,
    account: &'static str,
    /// How it reasons, by its name and how many of its steps that has.
    level: (&'static str, usize, usize),
    context: f64,
    limits: &'static [Share],
}

const FABLE: &str = "Fable weekly";

impl Uses {
    fn of(holds: Holds) -> Self {
        match holds {
            Holds::Nothing => Self {
                model: Model::Haiku,
                account: "red",
                level: ("High", 3, 3),
                context: 3.5,
                limits: &[("Weekly", 12., 57.), (FABLE, 9., 57.)],
            },
            Holds::Text => Self {
                model: Model::Sol,
                account: "red",
                level: ("High", 3, 4),
                context: 7.5,
                limits: &[("Weekly", 3., 14.)],
            },
            Holds::Running => Self {
                model: Model::Opus,
                account: "yellow",
                level: ("Max", 5, 5),
                context: 36.,
                limits: &[("Weekly", 63.4, 57.), (FABLE, 88., 57.)],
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
        let ring = (own.limits == Limits::Ring).then(|| {
            let most = uses.limits.iter().map(|own| own.1).fold(0., f64::max);
            el("button.ring").own("--v", format!("{most}%"))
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
        let share = |name: &'static str, used: f64, even: Option<f64>| {
            let tone = match even {
                Some(_) => tone(used, even),
                None => crate::kit::Tone::Plain,
            };
            let guide = even.filter(|_| how == Limits::Bars);
            el("span")
                .attr("data-tone", tone.word())
                .child(el("small").child(name))
                .child(meter(used, guide, tone))
                .child(el("b").child(format!("{}%", used.round())))
        };
        let limits = uses.limits.iter();
        let shows = |own: &&Share| self.own.fable == Fable::Always || own.0 != FABLE;
        let limits = limits.filter(shows);
        Some(
            el("button.limits")
                .class(how.word())
                .child(share("Context", uses.context, None))
                .children(limits.map(|own| share(own.0, own.1, Some(own.2)))),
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
