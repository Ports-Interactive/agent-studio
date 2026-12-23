//! A screen's page as it is drawn: its bar, with its name, where it runs and what can be done with it,
//! over what is wrong and the frame of its page.
use super::page::ScreenPage;
use crate::{
    look::HasLook,
    model::{HasModel, Place},
    ui::{Button, Hinted, TextStyles, aloud, icon, measured, spinner},
    web::web_view,
};
use gpui_kit::{
    AnyElement, App, Context, Div, IntoElement, ParentElement, Render, Role, SharedString, Styled,
    Window, div, prelude::*, px,
};

/// The names of its parts, and of itself.
const ID: &str = "screen";

fn name(part: &str) -> SharedString {
    format!("{ID}/{part}").into()
}

/// What stands between the bar and the frame, by the name `part`: what is wrong, behind a mark.
fn told(part: &str, text: String, role: Role, cx: &App) -> gpui_kit::Stateful<Div> {
    let look = cx.look();
    let ink = match role {
        Role::Alert => look.danger,
        _ => look.text_muted,
    };
    div()
        .id(name(part))
        .role(role)
        .aria_label(text.clone())
        .flex()
        .flex_none()
        .items_center()
        .text_size(look.text_sm)
        .leading(look.leading_snug)
        .child(icon("circle-alert", 15.).color(ink))
        .child(div().min_w(px(0.)).child(text))
}

impl ScreenPage {
    fn heading(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let listed = self.listed(cx).unwrap_or_default();
        let mut line = format!("{} · {}", self.computer(cx), listed.folder_name());
        if !listed.description.is_empty() {
            line.push_str(&format!(" · {}", listed.description));
        }
        let title = self.title(cx);
        let named = div()
            .id(name("title"))
            .role(Role::Heading)
            .aria_label(title.clone())
            .one_line()
            .text_size(look.text_lg)
            .leading(look.leading_tight)
            .weight(600.)
            .letter_spacing(look.tracking_tight, &look)
            .child(crate::ui::cut(title));
        let stands = div()
            .id(name("where"))
            .role(Role::Paragraph)
            .aria_label(line.clone())
            .one_line()
            .text_size(look.text_sm)
            .leading(look.leading_normal)
            .text_color(look.text_muted)
            .when(!listed.folder.is_empty(), |line| {
                line.hint(listed.folder.clone())
            })
            .child(crate::ui::cut(line));
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_w(px(0.))
            .child(icon("layout-dashboard", 17.).color(look.accent_strong))
            .child(
                div()
                    .min_w(px(0.))
                    .child(measured(name("title"), named))
                    .child(measured(name("where"), stands)),
            )
    }

    /// What its page waits for, each named once.
    fn waits_for(&self) -> Option<String> {
        let mut names: Vec<&str> = Vec::new();
        for (_, name) in &self.waits {
            if !names.contains(&&**name) {
                names.push(name);
            }
        }
        (!names.is_empty()).then(|| format!("Calling {}", names.join(", ")))
    }

    fn tools(&self, online: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let there = online && self.detail.is_some();
        let waits = self.waits_for().map(|waits| {
            div()
                .id(name("waits"))
                .role(Role::Status)
                .aria_label(waits.clone())
                .flex()
                .items_center()
                .gap(px(6.))
                .mr(px(8.))
                .max_w(look.text_px(220.))
                .overflow_hidden()
                .whitespace_nowrap()
                .sized(look.text_sm, &look)
                .text_color(look.text_muted)
                .child(spinner(13., look.text_muted, cx))
                .child(waits)
        });
        let jobs = match self.running() {
            0 => Button::icon(name("jobs"), icon("square-terminal", 16.), "Jobs"),
            running => {
                let says = format!("Jobs, {running} running");
                Button::icon(name("jobs"), icon("loader-circle", 16.).spins(true), says)
                    .hint(format!("Jobs · {running} running"))
                    .rests(look.accent_strong)
            }
        };
        let jobs = jobs
            .disabled(!there)
            .on_click(cx.listener(|page, _, _, cx| page.show_jobs(cx)));
        let creator = self.listed(cx).map(|listed| listed.conversation_id);
        let creator = creator.filter(|id| cx.model().workspace.read(cx).row(id).is_some());
        let creator = creator.map(|chat| {
            let says = "Open the chat that made this screen";
            Button::icon(name("chat"), icon("message-square", 16.), says)
                .hint("Open the chat that made it")
                .on_click(move |_, _, cx| {
                    let nav = cx.model().nav.clone();
                    nav.update(cx, |nav, cx| nav.go(Place::Chat(chat.clone()), cx));
                })
        });
        let reload = Button::icon(
            name("reload"),
            icon("rotate-ccw", 16.),
            "Reload this screen",
        )
        .hint("Reload")
        .disabled(!online || self.loading)
        .on_click(cx.listener(|page, _, _, cx| page.load(true, cx)));
        let delete = Button::icon(name("delete"), icon("trash", 16.), "Delete this screen")
            .hint("Delete screen")
            .disabled(!there)
            .on_click(cx.listener(|page, _, _, cx| page.ask_to_delete(cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .children(waits)
            .child(jobs)
            .children(creator)
            .child(reload)
            .child(delete)
    }

    /// Its page, or that it opens.
    fn frame(&self, online: bool, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let round = (look.radius_xl - px(1.)).max(px(0.));
        let opens = self.loading || (online && self.error.is_none());
        let content = match &self.web {
            Some(web) => {
                let page = web_view(web)
                    .named(format!("{} screen", self.title(cx)))
                    .rounded(round)
                    .on(look.bg_sidebar);
                Some(page.into_any_element())
            }
            None => opens.then(|| {
                div()
                    .id(name("opens"))
                    .role(Role::Status)
                    .px(px(24.))
                    .py(px(20.))
                    .text_size(look.text_sm)
                    .leading(look.leading_normal)
                    .text_color(look.text_muted)
                    .child(aloud("Opening screen…"))
                    .into_any_element()
            }),
        };
        let frame = div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .overflow_hidden()
            .children(content);
        measured(name("frame"), frame).into_any_element()
    }
}

impl Render for ScreenPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let online = self.is_online(cx);
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .min_w(px(0.))
            .child(self.heading(cx))
            .child(self.tools(online, cx));
        let offline = (!online).then(|| {
            let says = format!("{} is offline.", self.computer(cx));
            let line = told("offline", says, Role::Status, cx)
                .gap(px(9.))
                .w_full()
                .px(px(12.))
                .py(px(8.))
                .border_1()
                .border_color(look.border_strong)
                .rounded(look.radius_lg)
                .bg(look.surface_1)
                .text_color(look.text_secondary);
            measured(name("offline"), line)
        });
        let error = self.error.clone().map(|error| {
            let line = told("error", error.to_string(), Role::Alert, cx)
                .gap(px(8.))
                .px(px(20.))
                .py(px(9.))
                .border_b_1()
                .border_color(look.danger_border)
                .bg(look.danger_soft)
                .text_color(look.danger);
            measured(name("error"), line)
        });
        let frame = self.frame(online, cx);
        div()
            .id(ID)
            .role(Role::Region)
            .aria_label(self.title(cx))
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .px(px(20.))
            .pt(px(12.))
            .pb(px(16.))
            .gap(px(10.))
            .child(measured(name("bar"), bar))
            .children(offline)
            .children(error)
            .child(frame)
    }
}
