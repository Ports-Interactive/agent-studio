//! How the import looks: what narrows the list, the chats of it, and what came of reading and importing
//! them.
use super::{ImportDialog, NAME, account_name, cause, counted, open_chat, when};
use crate::{
    history::{close, imports::Listed},
    kit::{
        self, Child, Choice, El, cancel, dialog, el, field, go, ib, many, pick, print, soft,
        switch, tabs,
    },
    look::HasLook,
    model::{HasModel, Provider, folder_name},
    ui::{ModelMark, account_color, rows},
};
use agent_studio_core::sends::places;
use gpui_kit::{
    Context, Focusable as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, px,
};

/// How far the chats lie from one another, as whatever else a dialog holds does.
const BETWEEN: f32 = 11.;

impl ImportDialog {
    /// The agent, the account, and which chats are listed.
    fn toolbar(&mut self, cx: &mut Context<Self>) -> El {
        let agents = vec![
            (None, SharedString::from("All"), None),
            (Some(Provider::Claude), "Claude Code".into(), None),
            (Some(Provider::Codex), "Codex".into(), None),
        ];
        let agent = cx.processor(|dialog: &mut Self, agent, _, cx| {
            dialog.agent = agent;
            dialog.arrange(cx);
        });
        let account = cx.processor(|dialog: &mut Self, account, _, cx| {
            dialog.account = account;
            dialog.arrange(cx);
        });
        let accounts = self.accounts.iter().map(|own| {
            let choice = Choice::new(own.id.clone(), own.name.clone());
            match own.detail.clone() {
                Some(detail) => choice.note(detail),
                None => choice,
            }
        });
        let accounts = pick("Account", self.account.clone(), accounts.collect(), account)
            .off(self.chats().is_empty())
            .draw();
        el("div.f-top")
            .child(tabs("Agent", &self.agent, agents, agent))
            .child(accounts.key("import/account"))
    }

    /// The search, and reading everything again.
    fn finds(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<El> {
        let query = self.query(window, cx);
        let studio = cx.processor(|dialog: &mut Self, shows, _, cx| {
            dialog.shows_studio = shows;
            dialog.arrange(cx);
        });
        let own = cx.weak_entity();
        let again = ib("refresh-cw", "Read them again")
            .key("import/again")
            .disabled(self.progress.is_some() || self.loading)
            .press(move |_, _, cx| {
                let _ = own.update(cx, |dialog, cx| dialog.load(cx));
            });
        let says = match (self.loading, self.reading) {
            (true, 0 | 1) => "Reads the chats of this computer…".into(),
            (true, left) => format!("Reads the chats of this computer, {left} places left…"),
            (false, _) => counted(self.shown.len()),
        };
        let shows = switch("Those started here", None, self.shows_studio, true, studio);
        vec![
            field(&query, "Find a chat").key("import/search"),
            el("div.f-top").child(el("small").child(says)).child(
                el("span.acts")
                    .child(shows.key("import/studio"))
                    .child(again),
            ),
        ]
    }

    /// The listed chat `chat`, the `at`th that shows.
    fn row(&self, chat: &Listed, at: usize, cx: &mut Context<Self>) -> El {
        let busy = self.progress.is_some();
        let holds = self.conversation_of(chat);
        let usable = !busy && self.can_choose(chat);
        let chosen = self.selected.contains(&chat.key) || holds.is_some();
        let id = |part: &str| SharedString::from(format!("import/{}/{part}", chat.key));
        let toggles = {
            let (own, key) = (cx.weak_entity(), chat.key.clone());
            move |cx: &mut gpui_kit::App| {
                let _ = own.update(cx, |dialog, cx| dialog.choose(&key, !chosen, cx));
            }
        };
        let look = cx.look();
        let settings = cx.model().workspace.read(cx).settings();
        let account = chat.connection_id.as_deref();
        let account = account.and_then(|id| settings.fleet.connection(id));
        let account =
            account.map(|own| account_color(settings.account_color(&own.account_id), &look));
        let model = chat.model.as_deref().unwrap_or_default();
        // A print goes by the name a model is called by.
        let model = places::model_name(model);
        let mark = print(&ModelMark::of(chat.provider, &model), 17., account);
        let folder = match folder_name(&chat.path) {
            "" => "No folder".into(),
            folder => folder.to_owned(),
        };
        let from = Some(chat.origin.name(chat.provider).to_owned());
        let whose =
            (self.account == super::ALL).then(|| account_name(chat, &settings.fleet).to_string());
        let model = chat.model.as_deref().map(places::model_name);
        let archived = chat.archived.then(|| "Archived".to_owned());
        let warns = chat.unavailable.as_ref().filter(|_| holds.is_none());
        let warns = warns.map(|why| match chat.location {
            Some(_) => format!("{why} It can still be brought in to read."),
            None => why.to_string(),
        });
        let hint = [
            Some(chat.path.to_string()),
            from,
            whose,
            model,
            archived,
            chat.preview.as_ref().map(ToString::to_string),
        ];
        let hint = hint.into_iter().flatten().filter(|part| !part.is_empty());
        let hint = hint.collect::<Vec<_>>().join("\n");
        let under = warns.unwrap_or(folder);
        let end = match &holds {
            Some(_) if chat.imported || self.imported.contains_key(&chat.key) => {
                "In History".into()
            }
            Some(_) => "Started here".into(),
            None => when(chat, cx.now()),
        };
        let by_box = toggles.clone();
        let input = el("input")
            .attr("type", "checkbox")
            .key(id("chosen"))
            .role("checkbox")
            .checked(chosen)
            .aria(chosen)
            .says(format!("Bring in {}", chat.title))
            .disabled(!usable)
            .press(move |_, _, cx| {
                cx.stop_propagation();
                by_box(cx);
            });
        let open = holds.map(|holds| {
            soft("Open")
                .class("small")
                .key(id("open"))
                .disabled(busy)
                .press(move |_, _, cx| open_chat(holds.clone(), cx))
        });
        el("label.check-line")
            .key(SharedString::from(format!("chat at {}", at + 1)))
            .title(hint)
            .child(input)
            .child(mark)
            .child(
                el("span.name")
                    .child(el("span").child(chat.title.clone()))
                    .child(el("small").child(under)),
            )
            .child(el("small").child(end))
            .children(open)
            .pointed(usable.then_some(
                move |_: &kit::Press, _: &mut Window, cx: &mut gpui_kit::App| toggles(cx),
            ))
    }

    fn list(&self, cx: &mut Context<Self>) -> El {
        if self.shown.is_empty() {
            let says = match (self.loading, self.chats().is_empty()) {
                (true, _) => "",
                (false, true) => "No chats on this computer.",
                (false, false) => "Nothing found.",
            };
            return el("div.f-list").child(el("p.none").child(says));
        }
        let (dialog, shown) = (cx.entity(), self.shown.clone());
        let list = rows("import/list", &self.rows, move |at, _, cx| {
            dialog.update(cx, |dialog, cx| {
                // One that has gone since is there no more with the next frame.
                let chat = shown.get(at).and_then(|at| dialog.chats().get(*at));
                let row = chat.cloned().map(|chat| dialog.row(&chat, at, cx));
                div().pb(px(BETWEEN)).children(row).into_any_element()
            })
        });
        el("div.f-list.long")
            .role("list")
            .says("Chats")
            .put(list.flex_1().min_h(px(0.)))
    }

    /// What could not be read or imported, a line for each.
    fn troubles(name: &'static str, lines: &[SharedString]) -> Option<El> {
        let lines: Vec<El> = lines
            .iter()
            .map(|line| el("p.error").child(cause(line).to_owned()))
            .collect();
        (!lines.is_empty()).then(|| el("div").key(name).children(lines))
    }

    fn foot(&self, cx: &mut Context<Self>) -> Vec<Child> {
        if let Some(progress) = self.progress {
            let left = progress.of - progress.done;
            let own = cx.weak_entity();
            let stop = soft(if self.stopping {
                "Stops…"
            } else {
                "Stop after this one"
            })
            .key("import/stop")
            .disabled(self.stopping)
            .press(move |_, _, cx| {
                let _ = own.update(cx, |dialog, cx| {
                    dialog.stopping = true;
                    cx.notify();
                });
            });
            let says = el("span").child(format!("{} left", many(left, "chat", "chats")));
            return vec![
                el("p.does").child(el("i.light.work")).child(says).into(),
                el("span.gap").into(),
                stop.into(),
            ];
        }
        let choosable = self.choosable();
        let all = !choosable.is_empty() && choosable.iter().all(|key| self.selected.contains(key));
        let own = cx.weak_entity();
        let every = soft(if all { "None" } else { "All" })
            .key("import/all")
            .disabled(choosable.is_empty())
            .press(move |_, _, cx| {
                let _ = own.update(cx, |dialog, cx| dialog.choose_all(!all, cx));
            });
        let own = cx.weak_entity();
        let count = self.selected.len();
        let label = if count > 0 {
            format!("Bring in {count}")
        } else {
            "Bring in".into()
        };
        let run = go(label)
            .key("import/confirm")
            .disabled(count == 0 || self.anew.is_some())
            .press(move |_, _, cx| {
                let _ = own.update(cx, |dialog, cx| dialog.import(cx));
            });
        let summary = self.summary.clone().map(|says| el("small").child(says));
        let close_it = cancel("Close", |_, cx| close(NAME, cx)).key("import/close");
        let mut foot: Vec<Child> = vec![every.into()];
        foot.extend(summary.map(Child::from));
        foot.extend([el("span.gap").into(), close_it.into(), run.into()]);
        foot
    }
}

impl Render for ImportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let truncated = self
            .listed
            .shown()
            .is_some_and(|list| list.truncated)
            .then(|| el("p.d-note").child("The 5,000 most recent chats of each place are listed."));
        let toolbar = self.toolbar(cx);
        let finds = self.finds(window, cx);
        let search = self.query(window, cx).focus_handle(cx);
        let shell = dialog(NAME, "Bring chats in")
            .opens(&self.opens)
            .first(&search)
            .busy(self.progress.is_some())
            .on_close(|_, cx| close(NAME, cx))
            .child(toolbar)
            .children(finds)
            .child(self.list(cx))
            .children(truncated)
            .children(Self::troubles("import/failures", &self.failures))
            .children(Self::troubles("import/errors", &self.errors));
        let foot = self.foot(cx);
        foot.into_iter()
            .fold(shell, |shell, part| shell.foot(part))
            .draw(window, cx)
    }
}
