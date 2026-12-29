//! A chat or a workflow as Now has it: its name, what it does, and what can be answered there.
use super::Now;
use crate::{
    chat::{Of, Piece},
    comparisons, composer, format, frame,
    kit::{El, el, ib_of, icon, menu, print, rich, soft},
    model::{HasModel, Location, Place, Row, StepStatus, folder_name, limits},
    questions, reservations, sidebar,
    sidebar::{Light, LightState},
    stops, usage,
    work::plan,
    workflows,
};
use gpui_kit::{
    App, ClickEvent, Context, InteractiveElement as _, MouseButton, SharedString, Window,
};

/// The project of a chat as the list calls it, also of one in a worktree, with its computer where that is not
/// this one.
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
    let (id, middle) = (row.id.clone(), row.id.clone());
    el("button.tile-head")
        .key(SharedString::from(format!("now/open/{id}")))
        .child(mark)
        .child(
            el("span.name")
                .child(el("span").child(row.title.clone()))
                .child(el("small").child(place_of(row.project().as_ref(), cx))),
        )
        .press(move |press, _, cx| opens(&id, press.event.modifiers().secondary(cx), cx))
        .on_mouse_down(MouseButton::Middle, |_, window, _| window.prevent_default())
        .on_mouse_up(MouseButton::Middle, move |_, _, cx| {
            opens(&middle, true, cx)
        })
}

/// Opens a chat, in a tab of its own with Ctrl or the middle button, as the list does.
fn opens(id: &SharedString, apart: bool, cx: &mut App) {
    match apart {
        true => frame::go(Place::Chat(id.clone()), true, cx),
        false => sidebar::open(id, cx),
    }
}

/// The steps its agent goes through, at work or waiting for something, which lead to its Work tab.
fn steps(row: &Row, light: &Light) -> Option<El> {
    light.plan?;
    let steps = plan::steps(row.planned()?)?;
    let now = steps.iter().find(|step| step.status == StepStatus::Running);
    let segments = steps.iter().map(|step| match step.status {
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
            // The runs of a comparison side by side have all of the page.
            if comparisons::on_screen_with(&id, cx).len() == 1 {
                frame::show_in_panel(crate::look::arranged::Tab::Work, None, cx);
            }
        });
    Some(match now {
        Some(step) => segments.title(step.title.clone()),
        None => segments.says("Plan"),
    })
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
        // One that was cut off goes on with the answer.
        let cut = row.cut_off().filter(|last| last.still_asks().is_some());
        let reply = row.running().filter(|reply| reply.awaits_answer());
        let reply = reply.or(cut).map(|own| own.id.clone());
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

    /// What went wrong in the chat `voice`, which tells of `row`, with going over it again: it is read by when that
    /// is pressed.
    fn failed(&mut self, row: &Row, voice: &Row, cx: &mut Context<Self>) -> El {
        self.hold(&voice.id, cx);
        let last = voice.latest_reply().and_then(|last| last.error.clone());
        let says = last
            .filter(|says| !says.is_empty())
            .unwrap_or_else(|| "The reply failed.".into());
        let (again, opened) = (voice.id.clone(), row.id.clone());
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

    /// What the chat `voice` was at as a stop cut it off, and what has it go on from there: it is read by when
    /// that is pressed.
    fn cut_off(&mut self, row: &Row, voice: &Row, cx: &mut Context<Self>) -> Vec<El> {
        let chat = self.hold(&voice.id, cx).map(|held| held.chat.clone());
        let last = chat.and_then(|chat| {
            let last = chat.read(cx).messages.last()?;
            let cut = last.cut_off()?;
            Some(match cut.saved {
                true => "Saved where it stood".into(),
                false => stops::was_doing(last),
            })
        });
        let own = row.id.clone();
        let line = el("p.does")
            .child(icon("unplug", 13.))
            .child(el("span").child(last.unwrap_or_default()));
        let goes = el("button.go")
            .key(SharedString::from(format!("now/go-on/{own}")))
            .child("Continue")
            .press(move |_, _, cx| stops::go_on_from_row(&own, cx));
        vec![line, el("div.acts").child(goes)]
    }

    /// A chat whose command waits for PowerShell, which does not start.
    fn hangs(voice: &Row, cx: &mut App) -> Vec<El> {
        let says = match cx.model().computer.read(cx).hangs_for(&voice.id) {
            true => stops::HANGS,
            false => stops::STARTS,
        };
        let key = format!("now/powershell/{}", voice.id);
        let line = el("p.does").child(el("span").child(says));
        vec![line, stops::acts_of(&key, &voice.id, cx)]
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
        [line].into_iter().chain(steps(row, light)).collect()
    }

    fn waits(row: &Row, light: &Light, cx: &mut App) -> Vec<El> {
        let now = cx.now();
        let until = limits::limited_until(row).filter(|until| *until > now);
        // Its steps lie in a line of their own here, as those of a chat that works.
        let mut dot = light.clone();
        dot.plan = None;
        let line = el("p.does")
            .title(light.why.clone())
            .children(dot.draw())
            .child(el("span").child(light.brief.clone()));
        let mut all: Vec<El> = [line].into_iter().chain(steps(row, light)).collect();
        if until.is_none() {
            let runs = reservations::run_it_now(&row.id, format!("now/run/{}", row.id), cx);
            all.extend(runs.map(|runs| el("div.acts").child(runs)));
            return all;
        }
        let id = row.id.clone();
        let others = composer::has_other_account(row, cx);
        let another = el("button.soft")
            .key(SharedString::from(format!("now/account/{id}")))
            .disabled(!others)
            .child("Use another account")
            .child(icon("chevron-down", 13.))
            .press(move |press, window, cx| {
                let chat = id.clone();
                let choose = move |to: &SharedString, cx: &mut App| go_on_with(&chat, to, cx);
                composer::use_account(&id, menu("accounts", press), choose, window, cx);
            });
        all.push(el("div.acts").child(another));
        all
    }

    /// Has `button` put the chat `id` away, where that can go now.
    fn puts_away(&self, id: &SharedString, button: El, cx: &mut Context<Self>) -> Option<El> {
        let place = self.places.get(id)?;
        let (now, own) = (cx.weak_entity(), id.clone());
        let button = button
            .key(SharedString::from(format!("now/away/{id}")))
            .focused_by(place)
            .press(move |press, window, cx| {
                let pointed = matches!(press.event, ClickEvent::Mouse(_));
                let _ = now.update(cx, |now, cx| now.put_away(&own, pointed, window, cx));
            });
        Some(button)
    }

    fn done(&self, row: &Row, voice: &Row, cx: &mut Context<Self>) -> Vec<El> {
        let said = voice.first_words();
        let said = said.unwrap_or_else(|| "Its answer is ready.".into());
        let read = row.id.clone();
        vec![
            el("p.does.says-short").children(rich(&said)),
            el("div.acts")
                .child(
                    soft("Read")
                        .key(SharedString::from(format!("now/read/{read}")))
                        .press(move |_, _, cx| sidebar::open(&read, cx)),
                )
                .children(self.puts_away(&row.id, soft("To history"), cx)),
        ]
    }

    /// The chat `id`, which has nothing new: what it is, and what puts it away.
    pub(super) fn read(&self, id: &SharedString, cx: &mut Context<Self>) -> Option<El> {
        let row = cx.model().workspace.read(cx).row(id)?.clone();
        let away = ib_of("archive", 15., "Move to history");
        let away = away.says(format!("Move {} to history", row.title));
        let tile = el("article.tile.is-read")
            .key(SharedString::from(format!("now/tile/{id}")))
            .child(head(&row, cx))
            .children(self.puts_away(id, away, cx));
        Some(tile)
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
        // Of a comparison, the run its light is about.
        let by = light.by.as_ref();
        let by = by.and_then(|by| cx.model().workspace.read(cx).row(by));
        let by = by.cloned().unwrap_or_else(|| row.clone());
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
                .child(self.failed(&row, &by, cx)),
            LightState::CutOff => {
                let cut = self.cut_off(&row, &by, cx);
                tile.class("is-needs").children(cut)
            }
            LightState::Hangs => tile.class("is-needs").children(Self::hangs(&by, cx)),
            LightState::Works => tile.class("is-work").children(self.works(&by, light, cx)),
            LightState::Waits(_) => tile.class("is-wait").children(Self::waits(&by, light, cx)),
            LightState::Done => tile.class("is-done").children(self.done(&row, &by, cx)),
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
