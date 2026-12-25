//! A chat or a workflow as Now has it: its name, what it does, and what can be answered there.
use super::Now;
use crate::{
    chat::{Of, Piece},
    composer, format, frame,
    kit::{El, dot, el, icon, item, menu, print, rich, soft},
    look::HasLook,
    model::{HasModel, Location, Place, Provider, Row, StepStatus, folder_name, limits},
    questions, reservations, sidebar,
    sidebar::{Light, LightState},
    ui::account_color,
    usage, workflows,
};
use gpui_kit::{App, Context, SharedString, Window};

/// The project of a chat, with its computer where that is not this one.
fn place_of(location: Option<&Location>, cx: &App) -> String {
    let Some(location) = location.filter(|own| own.has_folder()) else {
        return "No folder".into();
    };
    let workspace = cx.model().workspace.read(cx);
    let fleet = &workspace.settings().fleet;
    let folder = folder_name(&location.path);
    let on = fleet.computer_of(location);
    let here = workspace.installation().map(|own| own.computer_id.clone());
    if Some(&on) == here.as_ref() {
        return folder.to_owned();
    }
    let view = fleet
        .computer_views()
        .into_iter()
        .find(|view| view.id == on);
    match view {
        Some(view) => format!("{folder}, {}", view.name),
        None => folder.to_owned(),
    }
}

fn head(row: &Row, cx: &App) -> El {
    let used = sidebar::used(row, row, cx);
    let mark = match sidebar::is_comparison(&row.id, cx) {
        true => icon("columns-3", 20.),
        false => print(&used.mark, 20., used.account),
    };
    let id = row.id.clone();
    el("button.tile-head")
        .key(SharedString::from(format!("now/open/{id}")))
        .child(mark)
        .child(
            el("span.name")
                .child(el("span").child(row.title.clone()))
                .child(el("small").child(place_of(row.location.as_ref(), cx))),
        )
        .press(move |_, _, cx| sidebar::open(&id, cx))
}

/// The steps of the plan of a chat that works, which lead to its Work tab.
fn steps(row: &Row) -> Option<El> {
    let running = row.tail().rev().filter(|message| message.is_running());
    let plan = running
        .filter_map(|reply| reply.plan.as_ref())
        .find(|plan| !plan.steps.is_empty())?;
    let now = plan
        .steps
        .iter()
        .find(|step| step.status == StepStatus::Running);
    let segments = plan.steps.iter().map(|step| match step.status {
        StepStatus::Complete => el("i.done"),
        StepStatus::Running => el("i.now"),
        _ => el("i"),
    });
    let id = row.id.clone();
    let segments = el("button.segs")
        .key(SharedString::from(format!("now/plan/{id}")))
        .children(segments)
        .press(move |_, _, cx| {
            sidebar::open(&id, cx);
            frame::show_in_panel(crate::look::arranged::Tab::Work, None, cx);
        });
    Some(match now {
        Some(step) => segments.title(step.title.clone()),
        None => segments.says("Plan"),
    })
}

/// The accounts a chat stopped at a limit can go on with.
fn other_accounts(row: &Row, cx: &App) -> Vec<(SharedString, SharedString)> {
    let settings = cx.model().workspace.read(cx).settings();
    let provider: Provider = row.settings.provider;
    let Some(location) = &row.location else {
        return Vec::new();
    };
    let accounts = cx.model().accounts.read(cx);
    let own = settings.fleet.connections_at(location, Some(provider));
    own.iter()
        .filter(|own| row.settings.connection_id.as_ref() != Some(&own.id))
        .filter(|own| accounts.can_choose(&own.id, cx))
        .filter_map(|own| {
            let account = settings.fleet.account(&own.account_id)?;
            Some((own.id.clone(), account.name.clone()))
        })
        .collect()
}

/// Has the chat go on with the account of `connection`, from where its limit stopped it.
fn go_on_with(chat: &SharedString, connection: &SharedString, cx: &mut App) {
    let connection = connection.to_string();
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        let change = |raw: &mut serde_json::Map<String, serde_json::Value>| {
            if let Some(settings) = raw.get_mut("settings").and_then(|own| own.as_object_mut()) {
                settings.insert("connectionId".into(), connection.into());
            }
        };
        workspace.change_chat(chat, change, cx);
    });
    composer::continue_after_limit(chat, cx);
}

impl Now {
    /// What the chat `row` asks, as its reply has it, answered in place.
    fn asked(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) -> Vec<El> {
        let id = &row.id;
        let opens = || {
            let id = id.clone();
            soft("Open")
                .key(SharedString::from(format!("now/answer/{id}")))
                .press(move |_, _, cx| sidebar::open(&id, cx))
        };
        let reply = row
            .running()
            .filter(|reply| reply.awaits_answer())
            .map(|own| own.id.clone());
        let chat = self.hold(id, cx).map(|held| held.chat.clone());
        let Some((chat, message)) = chat.zip(reply) else {
            // A run of a comparison asks, which its own column answers.
            return vec![el("div.acts").child(opens())];
        };
        let of = Of {
            chat,
            chat_id: id.clone(),
            message,
            last: true,
            read_only: workflows::read_only(id, cx),
        };
        let asked = questions::asked(&of, cx).into_iter();
        let asked = asked.filter(|own| own.waits).map(|own| own.card);
        let mut pieces: Vec<Piece> = asked.collect();
        pieces.extend(questions::others(&of, cx));
        if pieces.is_empty() {
            return vec![el("p.does").child(el("span").child("Reads what it asks…"))];
        }
        let drawn = pieces.iter().map(|piece| {
            let key = SharedString::from(format!("now/{}", piece.key));
            el("div.asked-here").key(key).put((piece.draw)(window, cx))
        });
        drawn.collect()
    }

    /// What went wrong, with going over it again.
    fn failed(row: &Row) -> El {
        let last = row.last().and_then(|last| last.error.clone());
        let says = last
            .filter(|says| !says.is_empty())
            .unwrap_or_else(|| "The reply failed.".into());
        let (again, opened) = (row.id.clone(), row.id.clone());
        el("div.ask.bad")
            .child(el("p").children(rich(&says)))
            .child(
                el("div.acts")
                    .child(
                        el("button.go")
                            .key(SharedString::from(format!("now/again/{again}")))
                            .child("Try again")
                            .press(move |_, _, cx| composer::retry(&again, cx)),
                    )
                    .child(
                        soft("Open")
                            .key(SharedString::from(format!("now/answer/{opened}")))
                            .press(move |_, _, cx| sidebar::open(&opened, cx)),
                    ),
            )
    }

    fn works(&mut self, row: &Row, light: &Light, cx: &mut Context<Self>) -> Vec<El> {
        let does = self.hold(&row.id, cx).and_then(|held| held.does.clone());
        let does = does.unwrap_or_else(|| light.why.clone());
        let began = row
            .running()
            .and_then(|reply| format::parse(&reply.created_at));
        let line = el("p.does")
            .child(el("i.light.work"))
            .child(el("span").child(does))
            .children(super::runs(began, cx));
        [line].into_iter().chain(steps(row)).collect()
    }

    fn waits(row: &Row, light: &Light, cx: &mut App) -> Vec<El> {
        let now = cx.now();
        let until = limits::limited_until(row).filter(|until| *until > now);
        let line = el("p.does")
            .title(light.why.clone())
            .children(light.draw())
            .child(el("span").child(light.brief.clone()));
        if until.is_none() {
            let runs = reservations::run_it_now(&row.id, format!("now/run/{}", row.id), cx);
            let runs = runs.map(|runs| el("div.acts").child(runs));
            return [line].into_iter().chain(runs).collect();
        }
        let id = row.id.clone();
        let others = !other_accounts(row, cx).is_empty();
        let another = el("button.soft")
            .key(SharedString::from(format!("now/account/{id}")))
            .disabled(!others)
            .child("Use another account")
            .child(icon("chevron-down", 13.))
            .press(move |press, window, cx| {
                let id = id.clone();
                menu("accounts", press).label("Use another account").open(
                    move |_, cx| {
                        let Some(row) = cx.model().workspace.read(cx).row(&id).cloned() else {
                            return Vec::new();
                        };
                        let look = cx.look();
                        let entries = other_accounts(&row, cx).into_iter().map(|(own, name)| {
                            let settings = cx.model().workspace.read(cx).settings();
                            let account = settings.fleet.connection(&own);
                            let account = account
                                .map(|own| own.account_id.clone())
                                .unwrap_or_default();
                            let color = account_color(settings.account_color(&account), &look);
                            let left = usage::stands(row.settings.provider, &own, cx);
                            let (chat, to) = (id.clone(), own);
                            let entry = item(name)
                                .before(dot(color, Some(10.)))
                                .press(move |_, cx| go_on_with(&chat, &to, cx));
                            match left {
                                Some(left) => entry.note(left).into(),
                                None => entry.into(),
                            }
                        });
                        entries.collect()
                    },
                    window,
                    cx,
                );
            });
        vec![line, el("div.acts").child(another)]
    }

    fn done(row: &Row) -> Vec<El> {
        let said = row.first_words();
        let said = said.unwrap_or_else(|| "Its answer is ready.".into());
        let (read, away) = (row.id.clone(), row.id.clone());
        let key = |what: &str| SharedString::from(format!("now/{what}/{}", row.id));
        vec![
            el("p.does.says-short").children(rich(&said)),
            el("div.acts")
                .child(
                    soft("Read")
                        .key(key("read"))
                        .press(move |_, _, cx| sidebar::open(&read, cx)),
                )
                .child(soft("To history").key(key("away")).press(move |_, _, cx| {
                    sidebar::archive(&away, cx);
                })),
        ]
    }

    /// The chat `id`, whose light is `light`.
    pub(super) fn tile(
        &mut self,
        id: &SharedString,
        light: &Light,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<El> {
        let row = cx.model().workspace.read(cx).row(id)?.clone();
        let tile = el("article.tile")
            .key(SharedString::from(format!("now/tile/{id}")))
            .child(head(&row, cx));
        Some(match light.state? {
            LightState::Asks => {
                let asked = self.asked(&row, window, cx);
                tile.class("is-needs").children(asked)
            }
            LightState::Failed => tile
                .class("is-needs")
                .class("is-bad")
                .child(Self::failed(&row)),
            LightState::Works => tile.class("is-work").children(self.works(&row, light, cx)),
            LightState::Waits(_) => tile.class("is-wait").children(Self::waits(&row, light, cx)),
            LightState::Done => tile.class("is-done").children(Self::done(&row)),
        })
    }

    /// The run of a workflow: what it asks, or what it does now and what holds or stops it.
    pub(super) fn flow(run: &workflows::Listed, cx: &mut App) -> El {
        let own = run.id.clone();
        let glyph = if run.dynamic { "target" } else { "workflow" };
        let now = cx.now();
        let began = run
            .began
            .map(|at| format!("Workflow, started {}", usage::at(at, now)));
        let head = el("button.tile-head")
            .key(SharedString::from(format!("now/open/{own}")))
            .child(el("span.tile-icon").child(icon(glyph, 16.)))
            .child(
                el("span.name")
                    .child(el("span").child(run.title.clone()))
                    .child(el("small").child(began.unwrap_or_else(|| "Workflow".into()))),
            )
            .press({
                let own = own.clone();
                move |_, _, cx| frame::go(Place::Workflow(own.clone()), false, cx)
            });
        let tile = el("article.tile")
            .key(SharedString::from(format!("now/tile/{own}")))
            .child(head);
        if run.asks {
            let answers = el("button.go")
                .key(SharedString::from(format!("now/answer/{own}")))
                .child("Answer")
                .press(move |_, _, cx| frame::go(Place::Workflow(own.clone()), false, cx));
            return tile
                .class("is-needs")
                .child(el("p").children(rich(&run.detail)))
                .child(el("div.acts").child(answers));
        }
        let paused = run.status.as_ref() == "paused";
        let line = el("p.does")
            .children(sidebar::flow_light_of(&own, cx).draw())
            .child(el("span").child(run.says()))
            .children(super::runs(run.began.filter(|_| !paused), cx));
        let resumes = paused.then(|| {
            let own = own.clone();
            soft("Resume")
                .key(SharedString::from(format!("now/resume/{own}")))
                .press(move |_, _, cx| workflows::resume(&own, cx))
        });
        let title = run.title.clone();
        let stops = soft("Stop")
            .key(SharedString::from(format!("now/stop/{own}")))
            .press(move |_, window, cx| workflows::ask_to_stop(&own, &title, window, cx));
        tile.class(if paused { "is-wait" } else { "is-work" })
            .child(line)
            .child(el("div.acts").children(resumes).child(stops))
    }
}
