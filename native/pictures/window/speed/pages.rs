//! What the pages and the windows over them cost as they scroll, and going from one place to the
//! next: over the workspace `PAGES` names, whose app is played, since what they show comes from the
//! accounts of a computer more than from its chats.
use super::{
    NoPages, resizes, stays,
    watching::{Watching, told},
};
use crate::window::Stage;
use agent_studio_native::{
    assets::Assets,
    chat::{FolderAsk, ask_for_folder},
    context, format, frame, look,
    model::{HasModel, How, Model, Place, staged::Staged},
    panels,
    settings::Played,
    shell::Shell,
    ui, usage, web,
    window::bind_keys,
};
use anyhow::{Context as _, Result, anyhow, ensure};
use gpui_kit::{App, AppContext as _, AsyncApp, QuitMode, SharedString, Window, set_trace_enabled};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, rc::Rc, time::Instant};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::SetActiveWindow, Shell::SetWindowSubclass};

/// Everything it can do, in this order.
const PARTS: &[&str] = &[
    "now",
    "rows",
    "rows-wheel",
    "accounts",
    "looks",
    "about",
    "limits",
    "costs",
    "hours",
    "computer",
    "long-chat",
    "time",
    "context",
    "folders",
    "tabs",
    "swaps",
    "swap-chats",
    "resize-chat",
    "resize-page",
    "customize",
    "customize-flies",
    "customize-zoom",
    "customize-drag",
    "customize-hover",
    "customize-scroll",
    "customize-rests",
];

pub fn run(
    does: &[String],
    scale: f32,
    workspace: PathBuf,
    say: impl Fn(&str) + 'static,
) -> Result<()> {
    let workspace: Value = serde_json::from_slice(&std::fs::read(workspace)?)?;
    let kept: BTreeMap<String, String> =
        serde_json::from_value(workspace["device"].clone()).unwrap_or_default();
    let does: Vec<String> = match does {
        [] => PARTS.iter().map(ToString::to_string).collect(),
        some => some.to_vec(),
    };
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        cx.set_quit_mode(QuitMode::Explicit);
        look::init(&kept, None, cx);
        ui::init(cx);
        bind_keys(cx);
        cx.set_global(ui::Measures::default());
        web::init_with(Rc::new(NoPages), cx);
        let chats = workspace["conversations"].as_array().cloned();
        let chats: Vec<SharedString> = chats
            .unwrap_or_default()
            .iter()
            .filter_map(|chat| Some(chat["id"].as_str()?.to_owned().into()))
            .collect();
        Played::stand_in(&workspace["answers"], cx);
        let staged = Model::stage(workspace, format::now(), cx);
        fill(&staged);
        set_trace_enabled(true);
        cx.spawn(async move |cx| {
            let done = async {
                let pages = Pages::open(chats, scale, cx).await?;
                for part in &does {
                    say(&format!("begins {part}"));
                    match pages.does(part, cx).await {
                        Ok(told) => say(&told.to_string()),
                        Err(error) => {
                            say(&json!({ "part": part, "error": format!("{error:#}") }).to_string())
                        }
                    }
                }
                anyhow::Ok(())
            };
            match done.await {
                Ok(()) => say("all went well"),
                Err(error) => say(&format!("{error:#}")),
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    Ok(())
}

/// Has what the pages list be as long as it gets: hundreds of reservations, programs and folders.
fn fill(staged: &Staged) {
    const TIMES: usize = 40;
    let sample = |name: &str| -> Value {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/pictures/workspaces/");
        let text = std::fs::read(format!("{file}{name}.json")).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    };
    let world = &sample("world")["answers"];
    let past = world["pc_history"].as_array().cloned().unwrap_or_default();
    let history = (0..TIMES).flat_map(|turn| {
        past.iter().map(move |record| {
            let mut record = record.clone();
            record["id"] = format!("{}-{turn}", record["id"].as_str().unwrap_or("pc")).into();
            record
        })
    });
    let history: Vec<Value> = history.collect();
    staged.answers("pc_history", move |_| Ok(history.clone().into()));
    let state = world["pc_state"].clone();
    staged.answers("pc_state", move |_| Ok(state.clone()));
    let mut used = world["resource_usage"].clone();
    if let Some(owners) = used["details"]["owners"].as_array_mut() {
        for owner in owners {
            let programs = owner["programs"].as_array().cloned().unwrap_or_default();
            let many = (0..TIMES / 2).flat_map(|_| programs.clone());
            owner["programs"] = many.collect::<Vec<_>>().into();
        }
    }
    staged.answers("resource_usage", move |_| Ok(used.clone()));
    let mut folders = sample("chat")["answers"]["list_folders"].clone();
    let entries = (0..400).map(|at| {
        let name = format!("folder-{at}");
        json!({ "name": name, "path": format!("C:\\Projects\\atlas\\{name}"), "hidden": false,
            "repository": at % 5 == 0 })
    });
    folders["entries"] = entries.collect::<Vec<_>>().into();
    staged.answers("list_folders", move |_| Ok(folders.clone()));
}

struct Pages {
    stage: Stage,
    chats: Vec<SharedString>,
}

impl Pages {
    async fn open(chats: Vec<SharedString>, scale: f32, cx: &mut AsyncApp) -> Result<Self> {
        let shell = |window: &mut Window, cx: &mut App| cx.new(|cx| Shell::new(window, cx)).into();
        let stage = Stage::over(shell, super::WINDOW, scale, cx).await?;
        // SAFETY: as for the window over the chats.
        cx.update(|_| unsafe {
            SetActiveWindow(stage.native() as _);
            SetWindowSubclass(stage.native() as _, Some(stays), 1, 0);
        });
        let ready = |_: &mut Window, cx: &mut App| cx.model().workspace.read(cx).is_ready();
        stage.until("the workspace", cx, ready).await?;
        Ok(Self { stage, chats })
    }

    fn goes(&self, place: Place, cx: &mut AsyncApp) {
        cx.update(|cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(place, cx));
        });
    }

    fn long(&self) -> Result<SharedString> {
        self.chats.last().cloned().context("there is no chat")
    }

    async fn does(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        match part {
            "now" => self.scrolls(part, Place::Now, cx).await,
            "accounts" | "looks" | "about" => {
                let page = if part == "looks" { "look" } else { part }.to_owned();
                cx.update(|cx| frame::go_setting(page, cx));
                self.wheel(part, cx).await
            }
            "limits" | "costs" | "hours" | "computer" => {
                let page = if part == "hours" { "time" } else { part }.to_owned();
                cx.update(|cx| frame::go_usage(page, cx));
                self.wheel(part, cx).await
            }
            // The list beside a chat, whose rows are those of what works, waits, ended and asks.
            "rows" | "rows-wheel" => {
                self.goes(Place::Chat(self.long()?), cx);
                self.stage.rest(1800, cx).await;
                if part == "rows-wheel" {
                    return self.wheel_at([130., 700.], part, cx).await;
                }
                let watching = Watching::begin(&self.stage, false, cx)?;
                self.stage.rest(6000, cx).await;
                Ok(watching.end(part))
            }
            "long-chat" => self.scrolls(part, Place::Chat(self.long()?), cx).await,
            "time" => {
                let chat = self.long()?;
                self.beside(part, move |_, cx| usage::time_report(&chat, None, cx), cx)
                    .await
            }
            "context" => self.beside(part, |_, cx| context::open(cx), cx).await,
            "folders" => self.over(part, folders, cx).await,
            "tabs" => self.tabs(part, cx).await,
            "swaps" => {
                let pages = [Place::Now, Place::Settings, Place::Usage];
                self.swaps(part, pages.to_vec(), cx).await
            }
            "swap-chats" => {
                let chats = self.chats.iter().take(12).cloned().map(Place::Chat);
                self.swaps(part, chats.collect(), cx).await
            }
            "resize-chat" | "resize-page" => {
                let place = match part {
                    "resize-chat" => Place::Chat(self.long()?),
                    _ => Place::Settings,
                };
                self.goes(place, cx);
                self.stage.rest(900, cx).await;
                resizes(&self.stage, part, cx).await
            }
            part if part.starts_with("customize") => self.customizes(part, cx).await,
            _ => Err(anyhow!("it cannot do {part}")),
        }
    }

    /// Customize in the place of a chat: gone to and left, going from part to part, its window looked at from nearer and
    /// from elsewhere, and its templates.
    async fn customizes(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        let turns = |on: &'static str, cx: &mut AsyncApp| cx.update(|cx| frame::customize(on, cx));
        self.goes(Place::Chat(self.long()?), cx);
        self.stage.rest(900, cx).await;
        if part == "customize" {
            let watching = Watching::begin(&self.stage, true, cx)?;
            for on in ["row", ""].into_iter().cycle().take(8) {
                turns(on, cx);
                self.stage.rest(600, cx).await;
            }
            return Ok(watching.end(part));
        }
        let of_window = matches!(part, "customize-hover" | "customize-scroll");
        turns(if of_window { "window" } else { "row" }, cx);
        self.stage.rest(1800, cx).await;
        let floor = self.stage.middle("customize/window", cx).await?;
        let told = match part {
            "customize-scroll" => {
                let body = self.stage.middle("customize/body", cx).await?;
                self.wheel_at(body, part, cx).await?
            }
            _ => {
                let watching = Watching::begin(&self.stage, true, cx)?;
                self.looks_on(part, floor, cx).await?;
                watching.end(part)
            }
        };
        turns("", cx);
        self.stage.rest(500, cx).await;
        Ok(told)
    }

    async fn looks_on(&self, part: &str, floor: [f32; 2], cx: &mut AsyncApp) -> Result<()> {
        const PARTS: [&str; 9] = [
            "sidebar", "messages", "composer", "panel", "header", "footer", "tabs", "window", "row",
        ];
        match part {
            "customize-flies" => {
                for own in PARTS {
                    cx.update(|cx| frame::customize(own, cx));
                    self.stage.rest(700, cx).await;
                }
            }
            "customize-zoom" => {
                self.stage.point_at(floor, cx).await;
                for way in [-1, 1, -1] {
                    for _ in 0..7 {
                        self.stage.wheel(floor, way);
                        self.stage.rest(50, cx).await;
                    }
                    self.stage.rest(300, cx).await;
                }
            }
            "customize-drag" => {
                self.stage.point_at(floor, cx).await;
                self.stage.button(floor, true);
                for step in 0..700 {
                    let turn = step as f32 / 110.;
                    let at = [
                        floor[0] + turn.sin() * 260.,
                        floor[1] + turn.cos() * 160. - 160.,
                    ];
                    self.stage.moves(at, true);
                    self.stage.rest(4, cx).await;
                }
                self.stage.button(floor, false);
            }
            "customize-hover" => {
                for _ in 0..3 {
                    for own in ["studio", "light"] {
                        let at = self
                            .stage
                            .middle(&format!("template/window/{own}"), cx)
                            .await?;
                        self.stage.point_at(at, cx).await;
                        self.stage.rest(500, cx).await;
                    }
                }
            }
            "customize-rests" => self.stage.rest(4000, cx).await,
            _ => return Err(anyhow!("it cannot do {part}")),
        }
        Ok(())
    }

    /// Turns the wheel over the middle of the window, down all of it and up again.
    async fn wheel(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.wheel_at([1300., 700.], part, cx).await
    }

    /// Turns it at a place of the window.
    async fn wheel_at(&self, at: [f32; 2], part: &str, cx: &mut AsyncApp) -> Result<Value> {
        const NOTCHES: usize = 50;
        self.stage.rest(900, cx).await;
        self.stage.point_at(at, cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        for way in [1, -1] {
            for _ in 0..NOTCHES {
                self.stage.wheel(at, way);
                self.stage.rest(40, cx).await;
            }
        }
        Ok(watching.end(part))
    }

    /// Turns it over the tabs above, of which there are many more than have room, and closes those again.
    async fn tabs(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        const MANY: usize = 40;
        let first = cx.update(|cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| {
                let first = nav.tab();
                for chat in self.chats.iter().take(MANY) {
                    nav.go_as(Place::Chat(chat.clone()), How::Apart, cx);
                }
                let place = nav.tabs()[0].place.clone();
                nav.go(place, cx);
                first
            })
        });
        self.stage.rest(900, cx).await;
        let at = self.stage.middle("tabs-strip", cx).await?;
        let own = format!("tab-{first}");
        let before = self.stage.places(cx).await?[&own][0];
        self.stage.wheel(at, 1);
        self.stage.rest(500, cx).await;
        let after = self.stage.places(cx).await?[&own][0];
        ensure!(after < before, "the wheel does not move the tabs");
        let told = self.wheel_at(at, part, cx).await;
        cx.update(|cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.close_others(first, cx));
        });
        self.stage.rest(400, cx).await;
        told
    }

    async fn scrolls(&self, part: &str, place: Place, cx: &mut AsyncApp) -> Result<Value> {
        self.goes(place, cx);
        self.wheel(part, cx).await
    }

    /// Scrolls the window that `opens` lays over the chat, and closes it again.
    async fn over(
        &self,
        part: &str,
        opens: impl FnOnce(&mut Window, &mut App) + 'static,
        cx: &mut AsyncApp,
    ) -> Result<Value> {
        self.goes(Place::Chat(self.long()?), cx);
        self.stage.rest(500, cx).await;
        self.stage.update(cx, opens)?;
        let told = self.wheel(part, cx).await;
        let open = cx.update(|cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| {
                let over: Vec<_> = nav.over().map(|(name, _)| name.clone()).collect();
                over.iter().for_each(|name| nav.close(name, cx));
                !over.is_empty()
            })
        });
        ensure!(open, "nothing opened");
        self.stage.rest(400, cx).await;
        told
    }

    /// Scrolls what `opens` shows in the side panel of the long chat, and closes it again.
    async fn beside(
        &self,
        part: &str,
        opens: impl FnOnce(&mut Window, &mut App) + 'static,
        cx: &mut AsyncApp,
    ) -> Result<Value> {
        let chat = self.long()?;
        self.goes(Place::Chat(chat.clone()), cx);
        self.stage.rest(500, cx).await;
        self.stage.update(cx, opens)?;
        self.stage.rest(300, cx).await;
        let place = cx.update(|cx| cx.global::<ui::Measures>().0.get("panel/in").copied());
        let place = place.context("nothing opened")?.center();
        let told = self
            .wheel_at([place.x.as_f32(), place.y.as_f32()], part, cx)
            .await;
        cx.update(|cx| panels::close(&chat, cx));
        self.stage.rest(400, cx).await;
        told
    }

    /// Goes to each of `places` and on to the next, as one who looks for something does.
    async fn swaps(&self, part: &str, places: Vec<Place>, cx: &mut AsyncApp) -> Result<Value> {
        self.goes(Place::NewChat, cx);
        self.stage.rest(700, cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        let mut took = Vec::new();
        for _ in 0..3 {
            for place in &places {
                let began = Instant::now();
                self.goes(place.clone(), cx);
                let name = SharedString::from(format!("shown {place:?}"));
                let shows = |_: &mut Window, cx: &mut App| {
                    let places = cx.global_mut::<ui::Measures>();
                    places.0.remove(&name).is_some()
                };
                self.stage.until("the place", cx, shows).await?;
                took.push(began.elapsed().as_secs_f64() * 1000.);
                self.stage.rest(300, cx).await;
            }
        }
        let mut of = watching.end(part);
        of["shows after"] = told(took);
        Ok(of)
    }
}

/// Opens Choose a folder on this computer.
fn folders(window: &mut Window, cx: &mut App) {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let environments = fleet.environments.iter().take(1).cloned().collect();
    let ask = FolderAsk {
        environments,
        from: None,
        choose: Rc::new(|_, _| gpui_kit::Task::ready(Ok(()))),
    };
    ask_for_folder(ask, window, cx);
}
