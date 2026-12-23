//! How the import looks: what narrows the list, the chats of it, and what came of reading and importing
//! them.
use super::{ImportDialog, NAME, account_name, cause, counted, open_chat, when};
use crate::{
    history::{close, imports::Listed},
    look::HasLook,
    model::{HasModel, folder_name},
    ui::{
        Button, Hinted, Kind, TextStyles, Width, checkbox, dialog, dialog_actions, dialog_text,
        faded, field, icon, measured, picker, provider_color, provider_glyph, provider_tile, rows,
        scroll_box, selectable, spinner,
    },
};
use agent_studio_core::sends::places;
use gpui_kit::{
    AnyElement, Context, IntoElement, ParentElement, Render, Role, SharedString, Styled, Window,
    div, prelude::*, px,
};

/// How much of a chat shows that is here already.
const HERE: f32 = 0.72;

impl ImportDialog {
    /// The search, the account, and which chats are listed.
    fn toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let query = self.query(window, cx);
        // Its sign stands nearer to the edge than a field's words do.
        let sign = icon("search", 15.).color(look.text_muted);
        let search = field("import/search", "Search chats", &query)
            .before(div().ml(px(-2.)).child(sign))
            .clears()
            .labelled();
        let choose = cx.processor(|dialog: &mut Self, account, _, cx| {
            dialog.account = account;
            dialog.arrange(cx);
        });
        let account = picker(
            "import/account",
            "Account",
            self.accounts.clone(),
            self.account.clone(),
        )
        .field()
        .disabled(self.chats.is_empty())
        .on_change(move |id, window, cx| choose(id.clone(), window, cx));
        let studio = cx.processor(|dialog: &mut Self, shows, _, cx| {
            dialog.shows_studio = shows;
            dialog.arrange(cx);
        });
        let own = "Show chats Agent Studio started";
        let again = Button::icon(
            "import/again",
            icon("refresh-cw", 16.),
            "Read the chats again",
        )
        .disabled(self.progress.is_some() || self.loading)
        .on_click(cx.listener(|dialog, _, _, cx| dialog.load(cx)));
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_grow(1.)
                    .flex_basis(look.text_px(220.))
                    .min_w(px(0.))
                    .child(search),
            )
            .child(
                div()
                    .flex_basis(look.text_px(240.))
                    .min_w(px(180.))
                    .child(account),
            )
            .child(
                checkbox("import/studio", own, self.shows_studio)
                    .text(look.text_sm)
                    .apart(px(7.))
                    .on_change(studio),
            )
            .child(again)
    }

    /// Choosing all that shows, and how much that is.
    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let choosable = self.choosable();
        let mut chosen = choosable.iter().map(|key| self.selected.contains(key));
        let all = !choosable.is_empty() && chosen.clone().all(|chosen| chosen);
        let some = chosen.any(|chosen| chosen);
        let choose = cx.processor(|dialog: &mut Self, all, _, cx| dialog.choose_all(all, cx));
        let every = checkbox("import/all", "Select all shown", all)
            .mixed(some && !all)
            .text(look.text_sm)
            .colored(look.text_secondary)
            .apart(px(7.))
            .disabled(self.progress.is_some() || choosable.is_empty())
            .on_change(choose);
        let says = match (self.loading, self.reading) {
            (true, 0) => "Reading chats on this computer…".into(),
            (true, 1) => "Reading chats on this computer (1 place left)…".into(),
            (true, left) => format!("Reading chats on this computer ({left} places left)…"),
            (false, _) => counted(self.shown.len()),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(10.))
            .child(every)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .sized(look.text_sm, &look)
                    .text_color(look.text_muted)
                    .whitespace_nowrap()
                    .when(self.loading, |this| {
                        this.child(spinner(14., look.text_muted, cx))
                    })
                    .child(says),
            )
    }

    /// What is said of a chat beneath its title, a dot between each two.
    fn details(&self, chat: &Listed, cx: &Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let folder = match folder_name(&chat.path) {
            "" => "No folder".into(),
            folder => folder.to_owned(),
        };
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        let account = (self.account == super::ALL).then(|| account_name(chat, fleet).to_string());
        let model = chat.model.as_deref().map(places::model_name);
        let archived = chat.archived.then(|| "Archived".to_owned());
        let origin = chat.origin.name(chat.provider).to_owned();
        let more = [Some(origin), account, model, archived];
        let faint = look.text_faint;
        let more = more.into_iter().flatten().map(|said| {
            div()
                .flex()
                .child(div().mx(px(6.)).text_color(faint).child("·"))
                .child(said)
        });
        div()
            .flex()
            .flex_wrap()
            .gap_y(px(2.))
            .min_w(px(0.))
            .sized(look.text_sm, &look)
            .text_color(look.text_muted)
            .whitespace_nowrap()
            .child(
                div()
                    .id(SharedString::from(format!("import/{}/folder", chat.key)))
                    .hint(chat.path.clone())
                    .child(folder),
            )
            .children(more)
    }

    /// The listed chat `chat`, the `at`th that shows.
    fn row(&self, chat: &Listed, at: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let busy = self.progress.is_some();
        let holds = self.conversation_of(chat);
        let id = |part: &str| SharedString::from(format!("import/{}/{part}", chat.key));
        let key = chat.key.clone();
        let choose = cx.processor(move |dialog: &mut Self, chosen, _, cx| {
            dialog.choose(&key, chosen, cx);
        });
        let chooses = checkbox(
            id("chosen"),
            format!("Import {}", chat.title),
            self.selected.contains(&chat.key),
        )
        .bare()
        .disabled(busy || !self.can_choose(chat))
        .on_change(choose);
        let glyph = provider_glyph(chat.provider);
        let color = provider_color(chat.provider);
        let title = div()
            .id(id("title"))
            .sized(look.text_base, &look)
            .weight(500.)
            .text_color(look.text)
            .truncate()
            .child(chat.title.clone())
            .when_some(chat.preview.clone(), |this, preview| this.hint(preview));
        let warns = chat.unavailable.as_ref().filter(|_| holds.is_none());
        let warns = warns.map(|why| {
            let read = match chat.location {
                Some(_) => " It can still be imported to read.",
                None => "",
            };
            // Its middle on the first line's.
            let lower = look.text_px(8.) - look.control_px(6.);
            div()
                .flex()
                .items_start()
                .gap(px(5.))
                .sized(look.text_sm, &look)
                .text_color(look.warning)
                .child(
                    div()
                        .flex_none()
                        .mt(lower)
                        .child(icon("triangle-alert", 12.).color(look.warning)),
                )
                .child(div().flex_1().min_w(px(0.)).child(format!("{why}{read}")))
        });
        let here = holds.clone().map(|holds| {
            let taken = chat.imported || self.imported.contains_key(&chat.key);
            let open = Button::new(id("open"), "Open")
                .kind(Kind::Text)
                .says(format!("Open {}", chat.title))
                .disabled(busy)
                .on_click(move |_, _, cx| open_chat(holds.clone(), cx));
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .sized(look.text_sm, &look)
                .text_color(look.text_secondary)
                .whitespace_nowrap()
                .child(if taken { "Imported" } else { "In Agent Studio" })
                .child(open)
        });
        let hover = look.hover;
        // Where nothing holds it yet, the room of saying so stays.
        let here = div().flex_none().children(here);
        let row = div()
            .id(id("row"))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(8.))
            .rounded(look.radius_md)
            .hover(move |this| this.bg(hover))
            .child(div().flex_none().child(chooses))
            .child(provider_tile([28., 15.], look.radius_sm, glyph, color, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_col()
                    .min_w(px(0.))
                    .gap(px(3.))
                    .child(title)
                    .child(self.details(chat, cx))
                    .children(warns),
            )
            .child(
                div()
                    .flex_none()
                    .sized(look.text_sm, &look)
                    .text_color(look.text_muted)
                    .whitespace_nowrap()
                    .child(when(chat, cx.model().clock.read(cx).now())),
            )
            .child(here);
        let row = measured(format!("chat at {}", at + 1), row);
        faded(row, if holds.is_some() { HERE } else { 1. })
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let framed = |this: gpui_kit::Div| {
            this.border_1()
                .border_color(look.border)
                .rounded(look.radius_lg)
                .bg(look.surface_sunken)
        };
        if self.shown.is_empty() {
            let says = match (self.loading, self.chats.is_empty()) {
                (true, _) => "",
                (false, true) => "No chats found on this computer.",
                (false, false) => "No chats match.",
            };
            return framed(div())
                .flex_1()
                .min_h(px(120.))
                .px(px(16.))
                .py(px(32.))
                .text_center()
                .text_color(look.text_muted)
                .text_size(look.text_base)
                .leading(look.leading_normal)
                .child(says)
                .into_any_element();
        }
        let (dialog, shown) = (cx.entity(), self.shown.clone());
        let last = shown.len() - 1;
        let list = rows("import/list", &self.rows, move |at, _, cx| {
            dialog.update(cx, |dialog, cx| {
                // One that has gone since is there no more with the next frame.
                let chat = shown.get(at).and_then(|at| dialog.chats.get(*at));
                let row = chat.cloned().map(|chat| dialog.row(&chat, at, cx));
                div()
                    .px(px(4.))
                    .when(at == 0, |this| this.pt(px(4.)))
                    .when(at == last, |this| this.pb(px(4.)))
                    .children(row)
                    .into_any_element()
            })
        });
        framed(div())
            .id("import/chats")
            .role(Role::List)
            .aria_label("Chats to import")
            .flex()
            .flex_1()
            .flex_col()
            .min_h(px(120.))
            .overflow_hidden()
            .child(list.flex_1().min_h(px(0.)))
            .into_any_element()
    }

    /// What could not be read or imported, a line for each.
    fn troubles(
        &self,
        name: &'static str,
        lines: &[SharedString],
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if lines.is_empty() {
            return None;
        }
        let look = cx.look();
        let lines = lines.iter().enumerate().map(|(at, line)| {
            let id = SharedString::from(format!("{name}/{at}"));
            div().child(selectable(id, cause(line).to_owned()))
        });
        let lines = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(12.))
            .py(px(9.))
            .text_size(look.text_sm)
            .leading(look.leading_normal)
            .text_color(look.danger)
            .children(lines);
        let banner = scroll_box(name)
            .flex_none()
            .max_h(px(120.))
            .border_1()
            .border_color(look.danger_border)
            .rounded(look.radius_md)
            .bg(look.danger_soft)
            .child(lines);
        Some(measured(name, banner))
    }

    fn actions(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let count = self.selected.len();
        let says = match self.progress {
            Some(progress) => {
                let at = (progress.done + 1).min(progress.of);
                format!("Importing {at} of {}…", progress.of)
            }
            None => format!("Import {}", counted(count)),
        };
        let ends = match self.progress {
            Some(_) => {
                let label = match self.stopping {
                    true => "Stopping…",
                    false => "Stop after this chat",
                };
                Button::new("import/stop", label)
                    .disabled(self.stopping)
                    .on_click(cx.listener(|dialog, _, _, cx| {
                        dialog.stopping = true;
                        cx.notify();
                    }))
            }
            None => Button::new("import/close", "Close").on_click(|_, _, cx| close(NAME, cx)),
        };
        dialog_actions(cx)
            .flex_none()
            .children(self.summary.clone().map(|summary| {
                div()
                    .mr_auto()
                    .self_center()
                    .sized(look.text_sm, &look)
                    .text_color(look.text_secondary)
                    .child(summary)
            }))
            .child(ends)
            .child(
                Button::new("import/confirm", says)
                    .kind(Kind::Primary)
                    .disabled(self.progress.is_some() || count == 0)
                    .on_click(cx.listener(|dialog, _, _, cx| dialog.import(cx))),
            )
    }
}

impl Render for ImportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let truncated = self.truncated.then(|| {
            dialog_text(cx)
                .flex_none()
                .text_size(look.text_sm)
                .child("Showing the 5,000 most recent chats of each place.")
        });
        let (failures, errors) = (self.failures.clone(), self.errors.clone());
        dialog(NAME, "Import chats")
            .width(Width::Wide)
            .busy(self.progress.is_some())
            .on_close(|_, cx| close(NAME, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_col()
                    .gap(px(12.))
                    .min_h(px(0.))
                    .child(self.toolbar(window, cx))
                    .child(self.head(cx))
                    .child(self.list(cx))
                    .children(truncated)
                    .children(self.troubles("import/failures", &failures, cx))
                    .children(self.troubles("import/errors", &errors, cx))
                    .child(self.actions(cx)),
            )
    }
}
