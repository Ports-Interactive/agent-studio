//! All that is known of the chat's context and its account's limits, over the composer: a card each,
//! what the chat used and cost, and the account's credits.
use super::{
    Shown,
    chat::chat_spend,
    compaction::compaction,
    strip::{LINE, fill_color, shares, tokens},
};
use crate::{
    format::{self, Look, Millis},
    look::HasLook,
    model::{HasModel, Provider},
    motion::entering,
    ui::{
        Button, Hinted, TextStyles, container_width, faded, icon, measured, opaque, scroll_box,
        spoken, spoken_heading,
    },
    usage::{
        controls::{Whose, controls},
        credit_view::{Reads, credits},
        estimate::share_label,
        figures::{Figures, beside, line, middled},
        limits::{checked_label, percentage, reset_label, reset_time},
        meter_bar::{chat_key, meter_bar},
        pace::State,
        shown::{Limit, as_meter, pace_mark},
        state,
        width::columns,
    },
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, IntoElement, ParentElement, Pixels, Role, SharedString,
    Stateful, Styled, Window, div, prelude::*, px, relative,
};

/// How far over the composer they lie.
const GAP: Pixels = px(6.);
const BUDGET: &str = "Remaining share of the full limit available per hour or day until reset.";

/// The details of the panel, while they show: the last child of the box around the composer, which is
/// placed relatively, over which they lie `inset` from its sides (`--composer-inset`). `above` is how
/// high the chat over the composer is, which they stay within.
pub fn details(
    inset: Pixels,
    above: Option<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if !state::state(cx).read(cx).open {
        return None;
    }
    let shown = Shown::now(cx)?;
    let look = cx.look();
    let view = window.viewport_size().height;
    // A long draft makes the composer higher: they stay within the conversation above it.
    let within = above.unwrap_or(view) - px(12.);
    let most = look
        .page_px(480.)
        .min((view - px(400.)).max(px(140.)))
        .min(within);
    // Its border is of whole pixels of the display.
    let border = px(2. * look.scale.floor().max(1.) / look.scale);
    let content = content(&shown, window, cx);
    let id = ElementId::from("usage-details");
    let appeared = entering(&id, look.duration, window, cx);
    let surface = div()
        .id(id)
        .role(Role::Region)
        .aria_label("Usage details")
        .occlude()
        .w_full()
        .max_h(most)
        .flex()
        .flex_col()
        .overflow_hidden()
        .border_1()
        .border_color(look.border_strong)
        .rounded(look.radius_2xl)
        .bg(look.surface_overlay)
        .shadow(look.shadow_lg.clone())
        .interface_text(&look)
        .child(
            scroll_box("usage-details-scroll")
                .max_h(most - border)
                .child(div().p(px(16.)).child(content)),
        );
    // They lie over what scrolls, on a surface of their own.
    let surface = opaque(measured("usage-details", surface));
    let surface = faded(surface, appeared).reaching(px(40.));
    let over = div()
        .absolute()
        .left(inset)
        .right(inset)
        .bottom(relative(1.))
        .pb(GAP)
        .child(surface);
    Some(over.into_any_element())
}

fn moment(at: Millis) -> String {
    format::time(at, Look::Moment)
}

/// `.usage-card`.
pub fn card(cx: &App) -> Div {
    let look = cx.look();
    div()
        .min_w(px(0.))
        .px(px(13.))
        .py(px(12.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.hover)
}

/// `.usage-card-heading`: what a card is about, and what is to be known of it.
pub fn card_heading(
    says: &SharedString,
    name: impl IntoElement,
    end: Option<AnyElement>,
    cx: &App,
) -> Div {
    let look = cx.look();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .mb(px(8.))
        .sized(look.text_xs, &look)
        .weight(500.)
        .text_color(look.text_muted)
        .child(spoken_heading(says.clone()).child(name))
        .children(end)
}

/// A card's paragraph, read as `says`.
pub fn card_line(
    id: impl Into<ElementId>,
    says: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let look = cx.look();
    spoken(id, says)
        .mt(px(6.))
        .mb(px(2.))
        .text_size(look.text_xs)
        .line_height(line(look.text_xs, look.leading_normal))
        .text_color(look.text_secondary)
}

/// A card's number, with what it is of in small print after it, read as `says`.
fn number(
    id: impl Into<ElementId>,
    says: String,
    value: String,
    of: Option<String>,
    cx: &App,
) -> Stateful<Div> {
    let look = cx.look();
    // The space between them is one of the number's.
    let value = match &of {
        Some(_) => format!("{value}\u{a0}"),
        None => value,
    };
    spoken(id, says)
        .flex()
        .flex_wrap()
        .sized(look.text_xl, &look)
        .weight(600.)
        .figures_spaced(look.tracking_tighter, &look)
        .text_color(look.text)
        .child(value)
        .children(of.map(|of| small(of, cx)))
}

/// Small print on the line of a card's number.
fn small(text: String, cx: &App) -> Div {
    let look = cx.look();
    beside(div(), look.text_xs, look.text_xl, &look)
        .weight(500.)
        .figures(&look)
        .text_color(look.text_muted)
        .child(text)
}

/// What more there is to say of a card, under a hairline (`.pace-details`).
fn more(cx: &App) -> Div {
    div()
        .mt(px(10.))
        .pt(px(9.))
        .border_t_1()
        .border_color(cx.look().border)
}

fn context_card(shown: &Shown, cx: &App) -> AnyElement {
    let look = cx.look();
    let (context, room) = (&shown.context, &shown.room);
    let short = |count: f64| format::compact(count);
    let source = format!("{}. {}", context.source, context.model);
    let name = div()
        .id("context-source")
        .hint(source)
        .child("Chat context");
    let of = context.tokens.map(
        |_| match context.capacity.filter(|capacity| *capacity > 0.) {
            Some(capacity) => format!("/ {}", short(capacity)),
            None => "/ unknown capacity".into(),
        },
    );
    let value = context.tokens.map_or("Not measured yet".into(), short);
    let whole = context
        .tokens
        .map(|used| format!("{} input tokens", tokens(used)));
    let read = format!("{value} {}", of.as_deref().unwrap_or(""));
    let value = number("context-value", read, value, of, cx)
        .when_some(whole, |this, whole| this.hint(whole));
    let bar = context.percent().map(|percent| {
        let used = tokens(context.tokens.unwrap_or(0.));
        let share = percentage(percent);
        as_meter(
            div().mt(px(10.)),
            "context-bar",
            "Reported context used".into(),
            Some(percent),
            format!("{used} tokens, {share} used at the last API request"),
        )
        .child(measured(
            "usage-details/context/bar",
            meter_bar(shares(context), fill_color(room, cx)),
        ))
    });
    let says = match (context.tokens, room.left) {
        (None, _) => "Awaiting a provider reading".into(),
        (_, None) => "Window size unknown".into(),
        (_, Some(left)) if context.compacts_at.is_some() => {
            format!("{} tokens until compaction", short(left))
        }
        (_, Some(left)) => format!("{} tokens left", short(left)),
    };
    let updating = context
        .updating
        .then(|| div().text_color(look.text_muted).child("\u{a0}· Updating…"));
    let missing = context.tokens.is_none().then_some(context.missing);
    let read = match context.updating {
        true => format!("{says} · Updating…"),
        false => says.clone(),
    };
    let says = card_line("context-left", read, cx)
        .flex()
        .when_some(missing, |this, missing| this.hint(missing))
        .child(says)
        .children(updating);
    let guided = room.is_guided().then(|| {
        let advice = room.tone().warns().then(|| {
            let advice = room.advice.clone();
            card_line("context-advice", advice.clone(), cx).child(advice)
        });
        let soon = room.soon().map(|count| {
            let exchanges = if count == 1 { "exchange" } else { "exchanges" };
            let mark = if context.compacts_at.is_some() {
                "compaction"
            } else {
                "80%"
            };
            let says = format!("~{count} similar {exchanges} to {mark} (estimate)");
            card_line("context-soon", says.clone(), cx)
                .text_color(look.text_muted)
                .child(says)
        });
        more(cx).children(advice).children(soon)
    });
    let card = card(cx)
        .child(card_heading(&"Chat context".into(), name, None, cx))
        .child(value)
        .children(bar)
        .child(says)
        .children(guided);
    measured("usage-details/context", card).into_any_element()
}

fn limit_card(shown: &Shown, limit: &Limit, cx: &App) -> AnyElement {
    let look = cx.look();
    let id = limit.window.id.clone();
    let own =
        |name: &str| ElementId::from(SharedString::from(format!("usage-details/{id}/{name}")));
    let old = limit.old.then(|| {
        spoken(own("old"), "Last reported")
            .sized(look.text_xs, &look)
            .leading(look.leading_snug)
            .child("Last reported")
            .into_any_element()
    });
    let used = limit.used();
    let value = match used {
        // The space between them is the small print's.
        Some(used) => {
            let used = percentage(used);
            number(own("value"), format!("{used} used"), used, None, cx)
                .child(small("\u{a0}used".into(), cx))
        }
        None => number(
            own("value"),
            "Checking…".into(),
            "Checking…".into(),
            None,
            cx,
        ),
    };
    let label = &limit.window.label;
    let bar = used.map(|_| {
        as_meter(
            div().mt(px(10.)),
            own("meter"),
            format!("{label} limit used"),
            used,
            limit.bar_value(shown.now),
        )
        .when_some(limit.bar_title(shown.now), |this, title| this.hint(title))
        .child(measured(own("bar").to_string(), limit.bar(cx)))
    });
    let resets = used.map(|_| {
        let at = reset_time(&limit.window.resets_at).map(moment);
        let says = reset_label(&limit.window.resets_at, shown.now);
        card_line(own("reset"), says.clone(), cx)
            .when_some(at, |this, at| this.hint(at))
            .child(says)
    });
    let share = (used.is_some() && limit.share > 0.).then(|| {
        let says = format!("This chat {}", share_label(limit.share));
        card_line(own("share"), says.clone(), cx)
            .mt(px(2.))
            .flex()
            .items_center()
            .gap(px(6.))
            .figures(&look)
            .child(chat_key(cx))
            .child(says)
    });
    let reached = limit.pace.state == State::Exhausted;
    let budget = limit.pace.budget.filter(|_| !reached).map(|budget| {
        let says = format!("Budget: {}/{}", percentage(budget.share), budget.unit);
        card_line(own("budget"), says.clone(), cx)
            .hint(BUDGET)
            .child(says)
    });
    let advice = limit.pace.advice;
    let advice = reached.then(|| card_line(own("advice"), advice, cx).child(advice));
    // An arrow in a line of its own.
    let [above, high] = middled(look.control_px(18.), look.text_md, cx);
    let mark = pace_mark(own("pace"), &limit.pace, limit.pace.detail.clone(), cx);
    let details = more(cx)
        .child(div().flex().h(high).pt(above).child(mark))
        .children(budget)
        .children(advice);
    let card = card(cx)
        .child(card_heading(label, label.clone(), old, cx))
        .child(value)
        .children(bar)
        .children(resets)
        .children(share)
        .child(details);
    measured(format!("usage-details/{id}"), card).into_any_element()
}

fn content(shown: &Shown, window: &mut Window, cx: &mut App) -> Div {
    let look = cx.look();
    let provider = shown.settings.provider;
    let read = match &shown.snapshot {
        Some(snapshot) => checked_label(snapshot.checked_at, shown.now),
        None => "No account reading yet".into(),
    };
    let close = Button::icon("close-usage", icon("x", 14.), "Close usage details")
        .side(look.control_sm)
        .on_click(|_, _, cx| {
            let usage = state::state(cx);
            usage.update(cx, |usage, cx| usage.show(false, cx));
        });
    let heading = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(14.))
        .mb(px(12.))
        .child(
            spoken("usage-of", format!("{} usage", provider.name()))
                .sized(look.text_base, &look)
                .weight(600.)
                .child(format!("{} usage", provider.name())),
        )
        .child(
            spoken("usage-read", read.clone())
                .ml_auto()
                .sized(look.text_xs, &look)
                .text_color(look.text_muted)
                .child(read),
        )
        .child(close);
    let error = shown.error.clone().map(|error| {
        spoken("usage-error", error.clone())
            .mt(px(6.))
            .mb(px(12.))
            .text_size(look.text_sm)
            .leading(look.leading_normal)
            .text_color(look.warning)
            .child(error)
    });
    let compacts = matches!(provider, Provider::Claude | Provider::Codex);
    let mut cards = vec![context_card(shown, cx)];
    if compacts {
        cards.push(compaction(shown, window, cx));
    }
    cards.extend(
        shown
            .limits
            .iter()
            .map(|limit| limit_card(shown, limit, cx)),
    );
    let (wide, watch) = container_width(&"usage-cards".into(), window, cx);
    // Until they were drawn once, as wide as the line under the composer leaves them.
    let (line, _) = container_width(&LINE.into(), window, cx);
    let wide = wide.unwrap_or_else(|| line.unwrap_or(px(800.)) - px(34.));
    let cards = columns(wide, look.text_px(160.), [px(8.); 2], cards);
    let spent = shown.chat.clone().filter(|_| compacts);
    let spent = spent.map(|chat| chat_spend(&chat, &shown.used, wide, window, cx));
    let reads = Reads {
        loading: shown.checking,
        stale: shown.is_stale(),
        in_panel: true,
    };
    let snapshot = shown.snapshot.as_ref();
    // Within its card's border and padding.
    let credits = credits(provider, snapshot, reads, wide - px(28.), cx);
    let credits = credits.map(|credits| {
        let connection = shown.settings.connection_id.clone();
        let more = connection.and_then(|connection| {
            let fleet = &cx.model().workspace.read(cx).settings().fleet;
            let name = fleet
                .account_of(&connection)
                .map(|account| account.name.clone());
            let whose = Whose {
                provider,
                name: name.unwrap_or("this Codex account".into()),
                disabled: shown.error.is_some() || !shown.ready,
                in_panel: true,
                connection,
            };
            controls(&"usage-account".into(), whose, snapshot, window, cx)
        });
        let card = card(cx).child(credits).children(more);
        div()
            .mt(px(8.))
            .child(measured("usage-details/credits", card))
    });
    div()
        .relative()
        .child(watch)
        .child(heading)
        .children(error)
        .child(cards)
        .children(spent)
        .children(credits)
}
