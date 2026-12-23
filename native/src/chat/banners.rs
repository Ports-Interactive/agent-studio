//! What a chat says of itself around its messages: over its toolbar, the work or the chat it belongs
//! to; under it, what the next message changes; and in the composer's place, whose chat it is that
//! takes nothing from the user.
use super::{page::ChatPage, reply::color_of, switches::differ};
use crate::{
    look::HasLook,
    model::{Chat, ChatSettings, HasModel, Provider, names},
    motion::entering,
    ui::{Button, Kind, TextStyles, account_dot, faded, icon, measured},
    workflows,
};
use gpui_kit::{
    AnyElement, App, FontWeight, HighlightStyle, InteractiveElement, IntoElement, ParentElement,
    Role, SharedString, Styled, StyledText, Window, div, prelude::*, px,
};

/// Words that name `strong` last, in one line.
fn named(before: &str, strong: &str) -> impl IntoElement + use<> {
    let words = SharedString::from(format!("{before}{strong}"));
    let bold = HighlightStyle {
        font_weight: Some(FontWeight(700.)),
        ..HighlightStyle::default()
    };
    let range = before.len()..words.len();
    let words = StyledText::new(words).with_highlights([(range, bold)]);
    div().flex_1().one_line().child(words)
}

/// A line over the toolbar, with what it leads to at its end (`.workflow-banner`).
fn banner(
    id: &'static str,
    mark: &'static str,
    [before, strong]: [&str; 2],
    action: &'static str,
    act: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let look = cx.look();
    let line = div()
        .id(id)
        .role(Role::Note)
        .aria_label(format!("{before}{strong}"))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .mt(px(8.))
        .mx(px(16.))
        .px(px(10.))
        .py(px(6.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.surface_1)
        .text_color(look.text_secondary)
        .sized(look.text_sm, &look)
        .child(icon(mark, 14.).color(look.accent_strong))
        .child(named(before, strong))
        .child(
            Button::new(SharedString::from(format!("{id}/open")), action)
                .kind(Kind::Text)
                .on_click(move |_, window, cx| act(window, cx)),
        );
    measured(id, line).into_any_element()
}

impl ChatPage {
    /// The lines over the toolbar, each naming what the chat belongs to.
    pub(super) fn banners(&self, chat: &Chat, cx: &App) -> Vec<AnyElement> {
        let workspace = cx.model().workspace.read(cx);
        let mut banners = Vec::new();
        // A workflow's own chat shows beside its graph instead.
        let run = workflows::run_of(&chat.id, cx)
            .filter(|_| self.card().is_none() && !workflows::read_only(&chat.id, cx));
        if let Some(run) = run {
            let id = run.id.clone();
            banners.push(banner(
                "of-workflow",
                "workflow",
                ["Workflow · ", &run.title],
                "Open workflow",
                move |_, cx| workflows::open(&id, cx),
                cx,
            ));
        }
        let mut comparisons = workspace.settings().comparisons.iter();
        let place = comparisons.find_map(|comparison| {
            let mut runs = comparison.runs.iter();
            let at = runs.position(|run| run.conversation_id == chat.id)?;
            Some((comparison, at))
        });
        if let Some((comparison, at)) = place {
            let words = format!("Run {} of {}", at + 1, comparison.runs.len());
            let id = comparison.id.clone();
            banners.push(banner(
                "of-comparison",
                "columns-3",
                [&words, ""],
                "Back to comparison",
                move |_, cx| Self::open_comparison(&id, cx),
                cx,
            ));
        }
        let starter = chat.started_by.as_ref();
        let starter = starter.and_then(|by| Some((by, workspace.row(&by.chat_id)?)));
        if let Some((by, starter)) = starter {
            let words = match by.apart {
                Some(true) => "Started by ",
                _ => "Sub-chat of ",
            };
            let id = starter.id.clone();
            banners.push(banner(
                "of-chat",
                "corner-down-right",
                [words, &starter.title],
                "Open chat",
                move |_, cx| super::open_chat(id.clone(), cx),
                cx,
            ));
        }
        banners
    }
}

/// What the next message goes with that the chat's last reply, or the one that runs, did not.
struct Changed {
    /// Another account takes it.
    account: Option<SharedString>,
    /// Its model, reasoning and speed.
    settings: Option<String>,
    /// The reply that runs goes on for good, so it is a reply of its that comes next.
    persists: bool,
}

fn changed(chat: &Chat, next: &ChatSettings, cx: &mut App) -> Option<Changed> {
    let mut replies = chat.messages.iter().rev().filter(|it| it.is_reply());
    let last = replies
        .clone()
        .find_map(|reply| reply.settings.as_ref()?.connection_id.clone());
    let account = next.connection_id.clone();
    let account = account.filter(|next| last.is_some_and(|last| last != *next));
    let runs = replies.find(|reply| reply.is_running());
    let runs = runs.and_then(|reply| reply.settings.as_deref()).cloned();
    let settings = runs.as_ref().and_then(|runs| {
        // Another account is named apart.
        let same_account = ChatSettings {
            connection_id: runs.connection_id.clone(),
            ..next.clone()
        };
        differ(runs, &same_account).then(|| runs.fast() != next.fast())
    });
    if account.is_none() && settings.is_none() {
        return None;
    }
    let settings = settings.map(|speed| {
        let accounts = cx.model().accounts.clone();
        let models = accounts.update(cx, |accounts, cx| {
            accounts.models(next.provider, next.connection_id.as_ref(), cx)
        });
        let model = names::selected_model_name(&next.model, &models);
        let words = format!("{model} · {}", names::effort_name(next));
        match speed {
            true => format!("{words} · {}", names::speed_name(next)),
            false => words,
        }
    });
    Some(Changed {
        account,
        settings,
        persists: runs.is_some_and(|runs| runs.provider == Provider::Codex && runs.persists()),
    })
}

/// The line under the toolbar that says what the next message changes (`.next-reply-settings`).
pub fn next_message(
    chat: &gpui_kit::Entity<Chat>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let next = cx.model().next.read(cx).settings(cx);
    let changed = chat.update(cx, |chat, cx| changed(chat, &next, cx))?;
    let look = cx.look();
    let shown = entering(&"next-message".into(), look.duration, window, cx);
    let account = changed.account.map(|connection| {
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        let name = fleet.account_of(&connection);
        let name = name.map_or("Another".into(), |account| account.name.clone());
        let color = color_of(&connection, &look, cx);
        (color, format!("{name} account"))
    });
    let words = match (&account, changed.settings) {
        (Some((_, account)), Some(settings)) => format!("{account} · {settings}"),
        (Some((_, account)), None) => account.clone(),
        (None, settings) => settings.unwrap_or_default(),
    };
    let before = if changed.persists {
        "Next reply:\u{a0}"
    } else {
        "Next message:\u{a0}"
    };
    let dot = account.map(|(color, _)| div().flex_none().mr(px(5.)).child(account_dot(color)));
    let line = div()
        .id("next-message")
        .role(Role::Status)
        .aria_label(format!("{before}{words}"))
        .flex()
        .flex_none()
        .items_center()
        .px(px(20.))
        .py(px(6.))
        .border_b_1()
        .border_color(look.border)
        .bg(look.surface_1)
        .text_color(look.text_muted)
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .child(div().flex_none().child(before))
        .children(dot)
        .child(div().min_w(px(0.)).child(words));
    Some(faded(measured("next-message", line), shown).into_any_element())
}

impl ChatPage {
    /// What stands in the composer's place in a chat that takes nothing from the user: whose it is,
    /// or the way back to the chat that leads its workflow (`.workflow-owned`).
    pub(super) fn owned(&self, chat: &Chat, cx: &App) -> AnyElement {
        let look = cx.look();
        let run = workflows::run_of(&chat.id, cx);
        let title = run.as_ref().map(|run| run.title.clone());
        let home = self.card().and_then(|card| card.home.clone());
        let line = div()
            .id("of-run")
            .role(Role::Note)
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(44.))
            .px(px(12.))
            .py(px(8.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .bg(look.surface_1)
            .text_color(look.text_secondary)
            .sized(look.text_sm, &look)
            .map(|this| match home {
                Some((name, go)) => this.child(
                    Button::new("workflow-home", name)
                        .kind(Kind::Text)
                        .leading(icon("arrow-left", 14.))
                        .on_click(move |_, window, cx| go(window, cx)),
                ),
                None => {
                    let mark = match run.is_some_and(|run| run.dynamic) {
                        true => "target",
                        false => "workflow",
                    };
                    this.child(icon(mark, 15.).color(look.accent_strong))
                }
            })
            .child(named(
                "Part of ",
                title.as_ref().map_or("a workflow", |title| title.as_ref()),
            ));
        measured("of-run", line).into_any_element()
    }
}
