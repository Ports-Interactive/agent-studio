//! Readings on the composer, the account card and the expanded panel use the
//! same values and units. Only a selected conversation has a hatched share.
use super::*;

pub(super) struct Gauge {
    meter: Meter,
    label: String,
    reading: String,
    detail: String,
    tip: String,
    share: f64,
}

fn context_reading(context: &ContextReading) -> String {
    let Some(count) = context.reported else {
        return "Not measured yet".into();
    };
    let count = quota::token_count(count);
    if let Some(n) = context.percent {
        format!("{count} tokens, {} used", percentage(n))
    } else {
        format!("{count} tokens, capacity unknown")
    }
}

fn context_tip(context: &ContextReading, pace: &quota::ContextPace) -> String {
    let (Some(count), Some(capacity), Some(percent)) =
        (context.reported, context.capacity, context.percent)
    else {
        return if context.reported.is_some() {
            context_reading(context)
        } else {
            context.unavailable_reason.into()
        };
    };
    let mut tip = format!(
        "{} of {} tokens used ({}).",
        quota::token_count(count),
        quota::token_count(capacity),
        percentage(percent)
    );
    if let Some(mark) = context.compact_at {
        tip.push_str(&format!(" Compacts at {}.", quota::token_count(mark)));
    }
    tip.push_str(&format!(" {}. {}", pace.label, pace.advice));
    tip
}

impl Gauge {
    pub(super) fn context(
        context: &ContextReading,
        pace: &quota::ContextPace,
        layout: Density,
    ) -> Self {
        let tip = context_tip(context, pace);
        Self {
            label: "Context used".into(),
            meter: Meter::context(context, pace.tone, layout),
            reading: context_reading(context),
            detail: tip.clone(),
            tip,
            share: 0.,
        }
    }
    pub(super) fn limit(
        window: &LimitWindow,
        pace: &QuotaPace,
        layout: Density,
        now: u64,
        stale: bool,
        share: f64,
    ) -> Self {
        let label = format!("{} limit used", window.label);
        let meter = Meter::limit(window, pace, layout);
        let Some(used) = window.used_percent else {
            return Self {
                meter,
                label,
                reading: "Checking usage".into(),
                detail: pace.detail.clone(),
                tip: String::new(),
                share: 0.,
            };
        };
        let mut reading = format!("{} used", percentage(used));
        if pace.expected_percent.is_some() {
            reading.push_str(&format!(", {}", quota::recommendation(pace, now)));
        }
        let mut tip = String::new();
        if stale {
            tip.push_str("Last reported. ");
        }
        tip.push_str(&format!(
            "{}. {}.",
            quota::reset_label(&window.resets_at, now),
            pace.label
        ));
        if !pace.advice.is_empty() {
            tip.push(' ');
            tip.push_str(pace.advice);
        }
        if share > 0. {
            let amount = quota::share_label(share);
            reading.push_str(&format!(", this chat {amount}"));
            tip.push_str(&format!(" This chat {amount}."));
        }
        if stale {
            reading.push_str(", last reported");
        }
        let detail = format!("{} {}", tip, pace.detail);
        Self {
            meter,
            label,
            reading,
            detail,
            tip,
            share,
        }
    }

    pub(super) fn summary(&self) -> String {
        format!("{} {}", self.meter.name, self.reading)
    }

    pub(super) fn draw(self, id: SharedString, layout: Density, role: Role) -> Stateful<Div> {
        let Self {
            meter,
            label,
            reading,
            detail,
            tip,
            share,
        } = self;
        let amount = meter.amount;
        meter
            .draw(layout)
            .relative()
            .when(share > 0., |d| {
                d.child(
                    spend::share_pattern()
                        .absolute()
                        .bottom_0()
                        .left(relative(fraction(amount.unwrap_or_default() - share)))
                        .w(relative(fraction(share)))
                        .h(zoom_px(BAR_HEIGHT))
                        .rounded_full(),
                )
            })
            .id(id)
            .role(role)
            .aria_label(label)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .when_some(amount, |d, v| d.aria_numeric_value(v.clamp(0., 100.)))
            .aria_value(reading)
            .aria_description(detail)
            .when(!tip.is_empty(), |d| {
                d.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            })
    }
}

pub(super) fn context_summary(
    ws: &Workspace,
    context: &ContextReading,
    pace: &quota::ContextPace,
) -> Stateful<Div> {
    let p = palette();
    let value = match (context.reported, context.capacity.filter(|&n| n > 0)) {
        (Some(count), None) => format!("{} / unknown capacity", compact_tokens(count)),
        _ => context_text(context, Density::Strip),
    };
    let source = context.reported_model.as_ref().map_or_else(
        || context.source.clone(),
        |model| format!("{}. {model}", context.source),
    );
    let status = if let Some(remaining) = pace.remaining_tokens {
        format!(
            "{} · {} tokens {}",
            pace.label,
            compact_tokens(remaining),
            if context.compact_at.is_some() {
                "until compaction"
            } else {
                "left"
            }
        )
    } else if context.reported.is_some() {
        "Window size unknown".into()
    } else {
        "Awaiting a provider reading".into()
    };
    let status = if context.streaming {
        format!("{status} · Updating…")
    } else {
        status
    };
    let tip = context_tip(context, pace);
    let mut card = col()
        .w_full()
        .gap(zoom_px(8.))
        .id("reported-context")
        .role(Role::Group)
        .aria_label("Chat context")
        .aria_description(source.clone())
        .when_some(ws.inspect.as_ref(), |d, probe| {
            d.child(probe.bounds("reported-context".into()))
        })
        .child(
            row()
                .w_full()
                .flex_wrap()
                .gap(zoom_px(5.))
                .justify_between()
                .child(
                    title("Chat context", 13., p.txt)
                        .id("context-source")
                        .tooltip(move |w, cx| Tooltip::new(source.clone()).build(w, cx)),
                )
                .child(
                    label(value.clone(), 12., p.sub)
                        .id("context-value")
                        .role(Role::Label)
                        .aria_label(value)
                        .aria_description(tip.clone())
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
                ),
        );
    if let Some(percent) = context.percent {
        card = card.child(
            track(Some(percent), ink(pace.tone), None, 6.)
                .id("reported-used")
                .role(Role::Meter)
                .aria_label("Reported context used")
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(100.)
                .aria_numeric_value(percent.clamp(0., 100.))
                .aria_value(format!(
                    "{} at the last API request",
                    context_reading(context)
                )),
        );
    }
    card = card.child(
        label(status.clone(), 12., ink(pace.tone))
            .id("context-remaining")
            .role(Role::Label)
            .aria_label(status)
            .when(context.reported.is_none(), |d| {
                d.aria_description(context.unavailable_reason)
            }),
    );
    if matches!(pace.tone, PaceTone::Watch | PaceTone::Danger) {
        card = card.child(
            label(pace.advice.clone(), 12., p.sub)
                .id("context-advice")
                .role(Role::Label)
                .aria_label(pace.advice.clone()),
        );
    }
    if let Some(n) = pace.replies_to_warning.filter(|n| (1..=20).contains(n)) {
        let estimate = format!(
            "~{n} similar {} to {} (estimate)",
            if n == 1 { "exchange" } else { "exchanges" },
            if context.compact_at.is_some() {
                "compaction"
            } else {
                "80%"
            }
        );
        card = card.child(
            label(estimate.clone(), 12., p.muted)
                .id("context-estimate")
                .role(Role::Label)
                .aria_label(estimate)
                .when_some(pace.growth_per_reply, |d, tokens| {
                    let tip = format!(
                        "{} tokens per reply",
                        quota::token_count(tokens.round().max(0.) as u64)
                    );
                    d.aria_description(tip.clone())
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                }),
        );
    }
    card
}

#[cfg(test)]
mod tests {
    use super::{ContextReading, Density, context_reading, context_text};

    #[test]
    fn zero_or_unknown_capacity_never_implies_zero_usage() {
        let mut sample = ContextReading {
            reported: Some(1000),
            reported_model: None,
            unavailable_reason: "No window",
            next_capacity: None,
            capacity: Some(0),
            compact_at: None,
            source: String::new(),
            percent: None,
            calibrated: false,
            last_input: None,
            streaming: false,
        };
        for capacity in [Some(0), None] {
            sample.capacity = capacity;
            assert_eq!(context_text(&sample, Density::Strip), "1K tokens");
            assert_eq!(context_reading(&sample), "1,000 tokens, capacity unknown");
        }
        sample.reported = None;
        assert_eq!(context_reading(&sample), "Not measured yet");
        sample.reported = Some(0);
        sample.capacity = Some(200_000);
        sample.percent = Some(0.);
        assert_eq!(context_reading(&sample), "0 tokens, 0% used");
    }
}
