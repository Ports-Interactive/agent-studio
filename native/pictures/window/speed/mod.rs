//! What the window costs over the user's own chats: the real shell in a real window over a copy of
//! the app's data, which `REAL_CHATS` names, with what a user does sent as the system sends it. Each
//! part tells how often the window's thread kept the pace of the display, what the frames it drew
//! took, and how much of a core it all was. scripts/native-speed.mjs runs it and keeps what it says.
//!
//! The app behind it reads and saves the copy and does nothing else: a stand-in answers every other
//! call, and plays the replies.
mod busy;
mod flows;
pub mod heap;
mod pages;
mod says;
mod watching;

use crate::window::Stage;
use agent_studio_core::{App as Core, device_settings, manage_states};
use agent_studio_native::{
    assets::Assets,
    chat::{self, Of, forget_place, open_agent},
    client::Client,
    frame::{self, At},
    look::{self, arranged::Tab},
    model::{HasModel, Model, Place, Reading, staged::Staged},
    panels,
    shell::Shell,
    sidebar, ui,
    web::{self, Browser, Live, Opening},
    window::{bind_keys, draws_news_in_turns},
    work,
};
use anyhow::{Context as _, Result, anyhow, ensure};
use gpui_kit::{App, AppContext as _, AsyncApp, QuitMode, SharedString, Window, set_trace_enabled};
use says::{calls, runs_tests, sub_agents, words};
use serde_json::{Value, json};
use std::{cell::Cell, fs::OpenOptions, io::Write, path::PathBuf, rc::Rc, time::Instant};
use watching::{Watching, gpu, holds, in_use, milliseconds, told};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::Input::KeyboardAndMouse::SetActiveWindow,
    UI::Shell::{DefSubclassProc, SetWindowSubclass},
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_TOP, SW_HIDE, SW_MINIMIZE, SW_SHOWNOACTIVATE,
        SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        ShowWindowAsync, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    },
};

/// The room of a window that fills a 4K display at 150%.
const WINDOW: [f32; 2] = [2560., 1392.];
/// What reaches the app: the chats alone. Nothing looks at an account, whose profile the app would
/// make here with links into the user's own, runs a CLI, or reaches the relay.
const CALLS: &[&str] = &[
    "adopt_chats",
    "change_workspace",
    "get_installation",
    "open_workspace",
    "read_chat_image",
    "read_saved_chats",
    "read_workspace_chats",
];

/// Everything it can do, in this order.
const PARTS: &[&str] = &[
    "start",
    "wheel",
    "wheel-largest",
    "wheel-work",
    "wheel-busy",
    "busy",
    "news",
    "text",
    "calls",
    "tests",
    "sub-chats",
    "type",
    "point-sidebar",
    "point-chat",
    "open",
    "open-large",
    "open-largest",
    "lists",
    "places",
    "customize",
    "flow",
    "flow-zoom",
    "menu",
    "panel",
    "agent",
    "select",
    "dialog",
    "drag-sidebar",
    "drag-window",
    "marks",
    "covered",
    "minimized",
    "hidden",
    "idle",
    "refresh",
    "long-reply",
    "many-chats",
    // Last: something listens from then on.
    "wheel-heard",
];

/// How far the chat that shows is short of its end, in pixels.
fn left(cx: &mut AsyncApp) -> f64 {
    let stands = cx.update(|cx| chat::stands(cx));
    stands.map_or(f64::NAN, |(left, _)| left)
}

/// What was `told` of a wheel that moved the chat, by `went` pixels at most: a box in it that scrolls by itself takes
/// all the turns where the first one found that beneath the pointer.
fn moved(told: Value, went: f64) -> Result<Value> {
    ensure!(went > 300., "the wheel moved the chat by {went} pixels");
    Ok(told)
}

/// Pages show nothing here.
struct NoPages;

impl Browser for NoPages {
    fn open(&self, _: Opening, _: &mut Window, _: &mut App) -> Result<Rc<dyn Live>> {
        anyhow::bail!("no pages in this check")
    }
}

pub fn run(does: &[String], folder: PathBuf, scale: f32) -> Result<()> {
    let log = folder.join("window.log");
    let say = move |line: &str| {
        let file = OpenOptions::new().create(true).append(true).open(&log);
        let _ = file.and_then(|mut file| writeln!(file, "{line}"));
    };
    if let Some(workspace) = std::env::var_os("PAGES") {
        return pages::run(does, scale, workspace.into(), say);
    }
    let chats = std::env::var("REAL_CHATS").context("REAL_CHATS names a copy of the app's data")?;
    let does: Vec<String> = match does {
        [] => PARTS.iter().map(ToString::to_string).collect(),
        some => some.to_vec(),
    };
    // Who holds the memory after each part is written beside the log, for the sampler to name.
    let heap = std::env::var_os("NATIVE_HEAP").is_some();
    if heap {
        heap::begin();
    }
    let core = Core::headless(&PathBuf::from(chats));
    manage_states(&core);
    let kept = device_settings::kept(&core).unwrap_or_default();
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        cx.set_quit_mode(QuitMode::Explicit);
        look::init(&kept, None, cx);
        ui::init(cx);
        bind_keys(cx);
        cx.set_global(ui::Measures::default());
        web::init_with(Rc::new(NoPages), cx);
        let staged = Staged::new(json!({}));
        let others = staged.client(cx);
        let client = Client::connect(&core, cx).only(CALLS).others(&others);
        let model = Model::new(client, kept, cx);
        cx.set_global(model.clone());
        drop(sidebar::begin(cx));
        draws_news_in_turns(cx);
        set_trace_enabled(true);
        cx.spawn(async move |cx| {
            let done = async {
                let real = Real::open(model, staged, scale, cx).await?;
                for part in &does {
                    say(&format!("begins {part}"));
                    match real.does(part, cx).await {
                        Ok(told) => told.iter().for_each(|told| say(&told.to_string())),
                        Err(error) => {
                            say(&json!({ "part": part, "error": format!("{error:#}") }).to_string())
                        }
                    }
                    if heap {
                        heap::write(&folder.join(format!("{part}.held")))?;
                        say(&format!("held {part}"));
                        // Its names are read from this process.
                        let named = folder.join(format!("{part}.heap"));
                        while !named.exists() {
                            real.stage.rest(100, cx).await;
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

/// Keeps from the window that the pointer left it. The system tells it that after each move of a
/// pointer that is not its own, and the window draws all of itself anew as the pointer comes or goes.
unsafe extern "system" fn stays(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    const WM_MOUSELEAVE: u32 = 0x02a3;
    if message == WM_MOUSELEAVE {
        return 0;
    }
    // SAFETY: hands on what the system gave.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// A window over all of the screen, with nothing to see through.
fn covers() -> Result<HWND> {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let none = std::ptr::null_mut();
    let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
    // SAFETY: a plain window of a class of the system's own.
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            style,
            // No larger than the system lets one be, which is a little more than the screen.
            -8,
            -8,
            3858,
            2178,
            none,
            none,
            none,
            std::ptr::null(),
        )
    };
    ensure!(!window.is_null(), "no window covers it");
    // SAFETY: that window.
    unsafe { SetWindowPos(window, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE) };
    Ok(window)
}

/// The window over the chats, and which of them it goes to.
struct Real {
    stage: Stage,
    staged: Staged,
    model: Model,
    /// How long the chats took to be there, in milliseconds.
    read: f64,
    /// One of many messages, one of much work, and the largest.
    long: SharedString,
    large: SharedString,
    largest: SharedString,
    /// Some that lie next to each other among them by size.
    usual: Vec<SharedString>,
}

impl Real {
    async fn open(model: Model, staged: Staged, scale: f32, cx: &mut AsyncApp) -> Result<Self> {
        // What tells what the graphics card does takes a while to begin.
        gpu();
        let began = Instant::now();
        let shell = |window: &mut Window, cx: &mut App| cx.new(|cx| Shell::new(window, cx)).into();
        let stage = Stage::over(shell, WINDOW, scale, cx).await?;
        // As the window its user is in, with the pointer over it: one behind others may be drawn less.
        // SAFETY: gives this thread's own window the keyboard, and has it hear no message of one kind.
        cx.update(|_| unsafe {
            SetActiveWindow(stage.native() as _);
            SetWindowSubclass(stage.native() as _, Some(stays), 1, 0);
        });
        let workspace = model.workspace.clone();
        cx.update(|cx| workspace.update(cx, |workspace, cx| workspace.open(cx)));
        let ready = |_: &mut Window, cx: &mut App| cx.model().workspace.read(cx).is_ready();
        stage.until("the chats", cx, ready).await?;
        let read = milliseconds(began.elapsed());
        let sizes = sizes()?;
        let by_size = |at: usize| sizes[at.min(sizes.len() - 1)].0.clone();
        let long = cx.update(|cx| {
            let workspace = cx.model().workspace.read(cx);
            let among = sizes.iter().skip(3).take(300);
            let rows = among.filter_map(|(id, _)| workspace.row(id));
            let most = rows.max_by_key(|row| row.messages);
            most.map(|row| row.id.clone())
        });
        Ok(Self {
            staged,
            read,
            long: long.context("there is no chat")?,
            large: by_size(4),
            largest: by_size(0),
            usual: (0..72).map(|at| by_size(300 + at * 10)).collect(),
            model,
            stage,
        })
    }

    async fn does(&self, part: &str, cx: &mut AsyncApp) -> Result<Vec<Value>> {
        let one = |told: Value| Ok(vec![told]);
        match part {
            "start" => one(json!({
                "part": part, "chats read in ms": self.read.round(), "MB": holds().round(),
                "heap in use and taken": in_use(),
            })),
            "wheel" => one(self.wheel(part, &self.long, cx).await?),
            "wheel-largest" => one(self.wheel(part, &self.largest, cx).await?),
            "wheel-work" => one(self.wheels_over_work(part, cx).await?),
            "wheel-busy" => one(self.beside_others(part, true, cx).await?),
            "busy" => one(self.beside_others(part, false, cx).await?),
            "news" => self.hears_of_each(part, cx).await,
            "wheel-heard" => one(self.wheels_heard(part, cx).await?),
            "lists" => one(self.lists(part, cx).await?),
            "places" => one(self.places(part, cx).await?),
            "customize" => one(self.customizes(part, cx).await?),
            "flow" => one(self.flow(part, cx).await?),
            "flow-zoom" => one(self.flow_zoom(part, cx).await?),
            "text" => one(self.reply(part, words, cx).await?),
            "calls" => one(self.reply(part, calls, cx).await?),
            "tests" => self.tests(part, cx).await,
            "sub-chats" => one(self.reply(part, sub_agents, cx).await?),
            "type" => one(self.types(part, cx).await?),
            "point-sidebar" => one(self.points(part, [130., 260.], [130., 1200.], cx).await?),
            "point-chat" => one(self.points(part, [1100., 160.], [1300., 1150.], cx).await?),
            "open" => one(self.opens(part, &self.usual[..24], cx).await?),
            "open-many" => one(self.opens(part, &self.usual, cx).await?),
            "open-large" => one(self
                .opens(part, std::slice::from_ref(&self.large), cx)
                .await?),
            "open-largest" => one(self
                .opens(part, std::slice::from_ref(&self.largest), cx)
                .await?),
            "menu" => one(self.menu(part, cx).await?),
            "panel" => one(self.panel(part, cx).await?),
            "agent" => one(self.agent(part, cx).await?),
            "select" => one(self.selects(part, cx).await?),
            "kept" => one(self.keeps(part, cx).await?),
            "long-reply" => one(self.long_reply(part, cx).await?),
            "many-chats" => one(self.many_chats(part, cx).await?),
            "dialog" => one(self.dialog(part, cx).await?),
            "drag-sidebar" => one(self.drags_sidebar(part, cx).await?),
            "drag-window" => one(self.drags_window(part, cx).await?),
            "marks" | "covered" | "minimized" | "hidden" => self.rests(part, true, cx).await,
            "idle" => self.rests(part, false, cx).await,
            "refresh" => one(self.refreshes(part, cx).await?),
            _ => match part.split_once('=') {
                Some(("wheel", chat)) => one(self.wheels_over(part, chat, cx).await?),
                _ => Err(anyhow!("it cannot do {part}")),
            },
        }
    }

    /// Shows a chat and waits until it is there whole.
    async fn shows(&self, chat: &SharedString, cx: &mut AsyncApp) -> Result<()> {
        let nav = self.model.nav.clone();
        let place = Place::Chat(chat.clone());
        cx.update(|cx| nav.update(cx, |nav, cx| nav.go(place, cx)));
        let id = chat.clone();
        let whole = move |_: &mut Window, cx: &mut App| {
            let held = cx.model().workspace.read(cx).held(&id);
            held.is_some_and(|chat| chat.read(cx).reading != Reading::Reading)
        };
        self.stage.until("the chat", cx, whole).await?;
        Ok(())
    }

    /// Shows a chat at its end, wherever it was left before.
    async fn shows_end(&self, chat: &SharedString, cx: &mut AsyncApp) -> Result<()> {
        let nav = self.model.nav.clone();
        cx.update(|cx| nav.update(cx, |nav, cx| nav.go(Place::NewChat, cx)));
        self.stage.rest(100, cx).await;
        cx.update(|cx| forget_place(chat, cx));
        self.shows(chat, cx).await
    }

    async fn settles(&self, cx: &AsyncApp) {
        self.stage.rest(700, cx).await;
    }

    async fn wheel(&self, part: &str, chat: &SharedString, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(chat, cx).await?;
        self.settles(cx).await;
        let at = [1200., 600.];
        self.stage.point_at(at, cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        let (from, mut went) = (left(cx), 0_f64);
        for way in [-1, 1] {
            for _ in 0..50 {
                self.stage.wheel(at, way);
                self.stage.rest(40, cx).await;
            }
            went = went.max((left(cx) - from).abs());
        }
        moved(watching.end(part), went)
    }

    /// The wheel over a chat of much work, all of which its reader opened in its last replies.
    async fn wheels_over_work(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows_end(&self.large, cx).await?;
        self.settles(cx).await;
        let opened = cx.update(|cx| {
            let chat = cx.model().workspace.read(cx).held(&self.large)?;
            let messages = chat.read(cx).messages.iter().rev();
            let worked = messages.filter(|message| message.tools().next().is_some());
            let worked: Vec<_> = worked.take(12).map(|message| message.id.clone()).collect();
            for message in &worked {
                let of = Of {
                    chat: chat.clone(),
                    chat_id: self.large.clone(),
                    message: message.clone(),
                    last: false,
                    read_only: false,
                };
                work::open_everything(&of, cx);
            }
            Some(worked.len())
        });
        ensure!(opened > Some(0), "the chat has no work");
        self.settles(cx).await;
        self.wheel(part, &self.large, cx).await
    }

    /// From one list of the sidebar to the next.
    async fn lists(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let mut lists = Vec::new();
        for list in ["history", "screens", "flows", "chats"] {
            lists.push(self.stage.middle(&format!("list/{list}"), cx).await?);
        }
        let watching = Watching::begin(&self.stage, true, cx)?;
        for at in lists.iter().cycle().take(12) {
            self.stage.click_at(*at, cx).await;
            self.stage.rest(300, cx).await;
        }
        Ok(watching.end(part))
    }

    /// From a chat to each page and back.
    async fn places(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let nav = self.model.nav.clone();
        let long = Place::Chat(self.long.clone());
        let ways = [
            Place::Settings,
            long.clone(),
            Place::Usage,
            long.clone(),
            Place::Now,
            long,
        ];
        let watching = Watching::begin(&self.stage, true, cx)?;
        let mut took = Vec::new();
        for place in ways.iter().cycle().take(18) {
            let (began, to) = (Instant::now(), place.clone());
            cx.update(|cx| nav.update(cx, |nav, cx| nav.go(to, cx)));
            let name = SharedString::from(format!("shown {place:?}"));
            let shows = |_: &mut Window, cx: &mut App| {
                let places = cx.global_mut::<ui::Measures>();
                places.0.remove(&name).is_some()
            };
            self.stage.until("the place", cx, shows).await?;
            took.push(milliseconds(began.elapsed()));
            self.stage.rest(300, cx).await;
        }
        let mut told_of = watching.end(part);
        told_of["shows after"] = told(took);
        Ok(told_of)
    }

    /// Customize comes in the place of a chat and goes again.
    async fn customizes(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        for on in ["row", ""].into_iter().cycle().take(8) {
            cx.update(|cx| frame::customize(on, cx));
            self.stage.rest(400, cx).await;
        }
        Ok(watching.end(part))
    }

    /// Has a reply run in `chat`, which it answers as its run's id.
    async fn begins_reply(&self, chat: &SharedString, cx: &mut AsyncApp) -> Result<String> {
        let run = uuid::Uuid::new_v4().to_string();
        let added = run.clone();
        let edited = cx.update(|cx| {
            self.model.workspace.update(cx, |workspace, _| {
                workspace.edit_chat(chat, move |conversation| {
                    let settings = conversation["settings"].clone();
                    // As a message sent there does, which brings a chat of History back.
                    conversation["archived"] = false.into();
                    let at = "2026-12-23T12:00:00.000Z";
                    let messages = conversation["messages"].as_array_mut();
                    messages.ok_or("no messages")?.extend([
                        json!({ "id": uuid::Uuid::new_v4().to_string(), "role": "user",
                            "status": "complete", "createdAt": at,
                            "blocks": [{ "type": "markdown", "text": "Go on, please." }] }),
                        json!({ "id": uuid::Uuid::new_v4().to_string(), "role": "assistant",
                            "status": "running", "createdAt": at, "blocks": [], "runId": added,
                            "modelName": "Opus 5.6", "settings": settings }),
                    ]);
                    Ok(())
                })
            })
        });
        edited.await.map_err(|error| anyhow!(error))?;
        let began = json!({ "conversationId": chat, "runId": run });
        cx.update(|cx| {
            let client = self.model.client.clone();
            client.tell("studio-reply", &began, cx);
        });
        let (staged, runs) = (self.staged.clone(), run.clone());
        let follows = move |_: &mut Window, _: &mut App| {
            let asked = staged.asked("follow_run");
            asked.iter().any(|asked| asked["runId"] == *runs)
        };
        if let Err(error) = self.stage.until("the reply", cx, follows).await {
            // It is not to go on beside what is measured next, though nobody follows it.
            let _ = self.is_over(chat, run, cx).await;
            return Err(error);
        }
        Ok(run)
    }

    /// Ends a reply this began, in its chat as it is saved too.
    async fn ends_reply(&self, chat: &SharedString, run: String, cx: &mut AsyncApp) -> Result<()> {
        self.staged.ends(&run, "complete");
        self.is_over(chat, run, cx).await
    }

    /// Has the chat say that it ended.
    async fn is_over(&self, chat: &SharedString, run: String, cx: &mut AsyncApp) -> Result<()> {
        let ended = cx.update(|cx| {
            self.model.workspace.update(cx, |workspace, _| {
                workspace.edit_chat(chat, move |conversation| {
                    let messages = conversation["messages"].as_array_mut();
                    for message in messages.ok_or("no messages")? {
                        if message["runId"] == *run {
                            message["status"] = "complete".into();
                        }
                    }
                    Ok(())
                })
            })
        });
        ended.await.map_err(|error| anyhow!(error))
    }

    /// A reply that reports what `says` has it report, forty times a second, in a long chat.
    async fn reply(
        &self,
        part: &str,
        says: fn(usize) -> Vec<Value>,
        cx: &mut AsyncApp,
    ) -> Result<Value> {
        self.shows_end(&self.long, cx).await?;
        let run = self.begins_reply(&self.long, cx).await?;
        self.settles(cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        for at in 0..160 {
            self.staged.says(&run, says(at));
            self.stage.rest(25, cx).await;
        }
        let told = watching.end(part);
        self.staged.ends(&run, "complete");
        self.settles(cx).await;
        Ok(told)
    }

    /// A reply that runs as many tests as there are squares for at most, a few with each look at what they print. Then
    /// its result, with which all of them go over into the color of what is done.
    async fn tests(&self, part: &str, cx: &mut AsyncApp) -> Result<Vec<Value>> {
        const ALL: usize = 400;
        const ONE: &str = "test tide::reads_the_level ... ok\n";
        const AT_ONCE: usize = 5 * ONE.len();
        self.shows_end(&self.long, cx).await?;
        let run = self.begins_reply(&self.long, cx).await?;
        let begins = format!("running {ALL} tests\n");
        let printed = begins.clone() + &ONE.repeat(ALL);
        let result = format!("{printed}\ntest result: ok. {ALL} passed; 0 failed; 0 ignored\n");
        self.staged.answers("read_live_output", move |asked| {
            let from = asked["after"]["from"].as_u64().unwrap_or(0) as usize;
            let to = match from {
                0 => begins.len(),
                from => (from + AT_ONCE).min(printed.len()),
            };
            Ok(json!({ "lines": &printed[from..to], "line": "", "from": to, "seen": to, "known": true,
                "over": false }))
        });
        self.staged.answers("read_tool_output", move |_| {
            let holds = |text: &str| json!({ "text": text, "bytes": text.len(), "complete": true });
            Ok(
                json!({ "truncated": false, "images": [], "imagesOmitted": 0,
                "stdout": holds(&result), "stderr": holds("") }),
            )
        });
        self.staged.says(&run, runs_tests(false));
        self.settles(cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        self.stage.rest(6000, cx).await;
        let comes_in = watching.end(part);
        let watching = Watching::begin(&self.stage, true, cx)?;
        self.staged.says(&run, runs_tests(true));
        self.stage.rest(1000, cx).await;
        let is_over = watching.end("tests, as they are over");
        self.ends_reply(&self.long, run, cx).await?;
        self.settles(cx).await;
        Ok(vec![comes_in, is_over])
    }

    async fn types(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        self.stage.click("message", cx).await?;
        self.settles(cx).await;
        let text = "The window draws again what changed and nothing else, whatever is typed. ";
        let watching = Watching::begin(&self.stage, true, cx)?;
        for letter in text.chars().cycle().take(120) {
            self.stage.types(letter);
            self.stage.rest(33, cx).await;
        }
        Ok(watching.end(part))
    }

    /// Moves the pointer from one place to another and back, as a mouse that reports 250 times a
    /// second does.
    async fn points(
        &self,
        part: &str,
        from: [f32; 2],
        to: [f32; 2],
        cx: &mut AsyncApp,
    ) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        self.moves(from, to, false, cx).await;
        self.moves(to, from, false, cx).await;
        Ok(watching.end(part))
    }

    async fn moves(&self, from: [f32; 2], to: [f32; 2], held: bool, cx: &AsyncApp) {
        const STEPS: usize = 400;
        for step in 0..STEPS {
            let share = step as f32 / STEPS as f32;
            let at = [0, 1].map(|axis| from[axis] + (to[axis] - from[axis]) * share);
            self.stage.moves(at, held);
            self.stage.rest(4, cx).await;
        }
    }

    async fn opens(&self, part: &str, chats: &[SharedString], cx: &mut AsyncApp) -> Result<Value> {
        let nav = self.model.nav.clone();
        cx.update(|cx| nav.update(cx, |nav, cx| nav.go(Place::NewChat, cx)));
        self.settles(cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        let mut whole = Vec::new();
        for chat in chats {
            let began = Instant::now();
            self.shows(chat, cx).await?;
            whole.push(milliseconds(began.elapsed()));
            self.stage.rest(250, cx).await;
        }
        let mut told_of = watching.end(part);
        told_of["whole"] = told(whole);
        Ok(told_of)
    }

    async fn menu(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let at = self.stage.middle("engine", cx).await?;
        let watching = Watching::begin(&self.stage, true, cx)?;
        for _ in 0..6 {
            self.stage.click_at(at, cx).await;
            self.stage.rest(300, cx).await;
        }
        Ok(watching.end(part))
    }

    /// Opens where the time of a chat's last reply went beside it and closes that again.
    async fn panel(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        for _ in 0..4 {
            let time = Some(At::new("time"));
            cx.update(|cx| panels::show(&self.long, Tab::Work, time, cx));
            self.stage.rest(400, cx).await;
            cx.update(|cx| panels::close(&self.long, cx));
            self.stage.rest(400, cx).await;
        }
        Ok(watching.end(part))
    }

    /// Goes to the page of a sub-agent and back to its chat.
    async fn agent(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        for chat in [&self.long, &self.large, &self.largest]
            .into_iter()
            .chain(&self.usual)
        {
            self.shows(chat, cx).await?;
            let found = cx.update(|cx| {
                let held = cx.model().workspace.read(cx).held(chat)?;
                let messages = held.read(cx).messages.iter().rev();
                let mut agents = messages.filter_map(|message| {
                    let agent = message.tools().find_map(|tool| tool.agents.first())?;
                    Some(agent.id.clone())
                });
                agents.next()
            });
            let Some(agent) = found else {
                continue;
            };
            self.settles(cx).await;
            let watching = Watching::begin(&self.stage, true, cx)?;
            for _ in 0..4 {
                cx.update(|cx| open_agent(chat, &agent, false, cx));
                self.stage.rest(400, cx).await;
                self.shows(chat, cx).await?;
                self.stage.rest(400, cx).await;
            }
            return Ok(watching.end(part));
        }
        Err(anyhow!("no chat has a sub-agent"))
    }

    /// Chooses text of the chat with the pointer, from one place in it to another and back.
    async fn selects(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let (from, to) = ([1000., 300.], [1500., 1000.]);
        self.stage.point_at(from, cx).await;
        self.stage.button(from, true);
        let watching = Watching::begin(&self.stage, true, cx)?;
        self.moves(from, to, true, cx).await;
        self.moves(to, from, true, cx).await;
        let told = watching.end(part);
        self.stage.button(from, false);
        // A press lets go of it.
        self.stage.click_at(from, cx).await;
        Ok(told)
    }

    /// Waits until what each chat was lightened to is kept, for the next start to read.
    async fn keeps(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        let folder = PathBuf::from(std::env::var("REAL_CHATS")?).join("light-chats");
        let count = || std::fs::read_dir(&folder).map_or(0, Iterator::count);
        let (began, mut before) = (Instant::now(), 0);
        loop {
            self.stage.rest(1500, cx).await;
            let now = count();
            if now == before {
                let took = milliseconds(began.elapsed()).round();
                return Ok(json!({ "part": part, "kept": now, "ms": took }));
            }
            before = now;
        }
    }

    /// What a reply of an hour leaves: a thousand calls and the text of a long answer, each reported as
    /// the CLIs do, though faster.
    async fn long_reply(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows_end(&self.long, cx).await?;
        let run = self.begins_reply(&self.long, cx).await?;
        self.settles(cx).await;
        let before = holds();
        let watching = Watching::begin(&self.stage, true, cx)?;
        for at in 0..1000 {
            self.staged.says(&run, calls(at));
            self.stage.rest(5, cx).await;
        }
        for at in 0..1000 {
            self.staged.says(&run, words(at * 5));
            self.stage.rest(5, cx).await;
        }
        let mut told = watching.end(part);
        self.staged.ends(&run, "complete");
        self.stage.rest(4000, cx).await;
        told["MB before"] = before.round().into();
        told["MB"] = holds().round().into();
        Ok(told)
    }

    /// What two hundred chats leave that are opened one after another and left.
    async fn many_chats(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        let nav = self.model.nav.clone();
        let leaves = |cx: &mut AsyncApp| {
            cx.update(|cx| nav.update(cx, |nav, cx| nav.go(Place::NewChat, cx)));
        };
        leaves(cx);
        self.stage.rest(3000, cx).await;
        let (before, [_, card_before]) = (holds(), gpu());
        let sizes = sizes()?;
        let mut most: f64 = 0.;
        for (chat, _) in sizes.iter().skip(20).step_by(5).take(200) {
            self.shows(chat, cx).await?;
            self.stage.rest(60, cx).await;
            most = most.max(holds());
        }
        leaves(cx);
        self.stage.rest(5000, cx).await;
        let soon = holds();
        // What it keeps for a while, as pictures are.
        self.stage.rest(70_000, cx).await;
        let [_, card] = gpu();
        let held = cx.update(|cx| cx.model().workspace.read(cx).held_count());
        Ok(json!({
            "part": part, "chats held": held, "heap in use and taken": in_use(),
            "MB before": before.round(), "MB at most": most.round(),
            "MB after 5 s": soon.round(), "MB after 75 s": holds().round(),
            "gpu MB before": card_before.round(), "gpu MB": card.round(),
        }))
    }

    async fn dialog(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        for _ in 0..4 {
            cx.update(|cx| sidebar::ask_to_delete(&self.usual[0], cx));
            self.stage.rest(400, cx).await;
            let shown = cx.update(|cx| cx.model().nav.read(cx).over().next().is_some());
            ensure!(shown, "no dialog opened");
            let nav = self.model.nav.clone();
            cx.update(|cx| {
                nav.update(cx, |nav, cx| {
                    let over: Vec<_> = nav.over().map(|(name, _)| name.clone()).collect();
                    over.iter().for_each(|name| nav.close(name, cx));
                });
            });
            self.stage.rest(400, cx).await;
        }
        Ok(watching.end(part))
    }

    async fn drags_sidebar(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let from = self.stage.middle("grip/sidebar", cx).await?;
        let to = [from[0] + 120., from[1]];
        self.stage.point_at(from, cx).await;
        let watching = Watching::begin(&self.stage, true, cx)?;
        self.stage.button(from, true);
        self.moves(from, to, true, cx).await;
        self.moves(to, from, true, cx).await;
        self.stage.button(from, false);
        Ok(watching.end(part))
    }

    async fn drags_window(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        resizes(&self.stage, part, cx).await
    }

    /// The window as nobody touches it, with the replies of five chats running where `runs`.
    async fn rests(&self, part: &str, runs: bool, cx: &mut AsyncApp) -> Result<Vec<Value>> {
        self.shows_end(&self.long, cx).await?;
        let mut running = Vec::new();
        if runs {
            for chat in [&self.long].into_iter().chain(&self.usual[..4]) {
                let run = self.begins_reply(chat, cx).await?;
                self.staged.says(&run, words(3));
                running.push((chat.clone(), run));
            }
            // The list that has them, whose marks move.
            cx.update(|cx| sidebar::show(&self.long, cx));
        }
        self.settles(cx).await;
        let window = self.stage.native() as _;
        // SAFETY: asks the window, which is this thread's own, to show itself so later.
        let shows = |how| unsafe {
            ShowWindowAsync(window, how);
        };
        let mut over = std::ptr::null_mut();
        match part {
            "minimized" => shows(SW_MINIMIZE),
            "hidden" => shows(SW_HIDE),
            "covered" => over = covers()?,
            _ => {}
        }
        self.settles(cx).await;
        let presents = |cx: &mut AsyncApp| {
            let of = |window: &mut Window, _: &mut App| window.present_count();
            self.stage.update(cx, of)
        };
        let before = presents(cx)?;
        let watching = Watching::begin(&self.stage, false, cx)?;
        self.stage.rest(4000, cx).await;
        let mut told = watching.end(part);
        // Marks move in what is on screen, of which nothing is drawn for them.
        told["presented"] = (presents(cx)? - before).into();
        let moves = |window: &mut Window, _: &mut App| window.scene_animation_count();
        told["marks that move"] = self.stage.update(cx, moves)?.into();
        if !over.is_null() {
            // SAFETY: windows this thread made.
            unsafe {
                DestroyWindow(over);
                SetActiveWindow(window);
            }
        }
        shows(SW_SHOWNOACTIVATE);
        for (chat, run) in running {
            self.ends_reply(&chat, run, cx).await?;
        }
        self.settles(cx).await;
        Ok(vec![told])
    }

    /// Draws all of it anew with every frame.
    async fn refreshes(&self, part: &str, cx: &mut AsyncApp) -> Result<Value> {
        self.shows(&self.long, cx).await?;
        self.settles(cx).await;
        let on = Rc::new(Cell::new(true));
        fn again(on: Rc<Cell<bool>>, window: &mut Window) {
            if on.get() {
                window.refresh();
                window.on_next_frame(move |window, _| again(on, window));
            }
        }
        let goes = on.clone();
        self.stage.update(cx, |window, _| again(goes, window))?;
        let watching = Watching::begin(&self.stage, true, cx)?;
        self.stage.rest(3000, cx).await;
        on.set(false);
        Ok(watching.end(part))
    }
}

/// Makes the window narrower and wider again, a little at a time.
async fn resizes(stage: &Stage, part: &str, cx: &mut AsyncApp) -> Result<Value> {
    let sized = |width: i32| {
        let flags = SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER;
        let none = std::ptr::null_mut();
        // SAFETY: asks the window, which is this thread's own, to size itself later.
        unsafe { SetWindowPos(stage.native() as _, none, 0, 0, width, 1900, flags) };
    };
    let watching = Watching::begin(stage, true, cx)?;
    for step in 0..300 {
        let share = if step < 150 { step } else { 300 - step };
        sized(3600 - share * 6);
        stage.rest(8, cx).await;
    }
    let told = watching.end(part);
    sized(3840);
    stage.rest(700, cx).await;
    Ok(told)
}

/// The chats and how many bytes each is, the largest first.
fn sizes() -> Result<Vec<(SharedString, u64)>> {
    let folder = PathBuf::from(std::env::var("REAL_CHATS")?);
    let saved: Value = serde_json::from_slice(&std::fs::read(folder.join("workspace.json"))?)?;
    let chats = saved["chats"].as_array().context("no list of chats")?;
    let mut sizes: Vec<(SharedString, u64)> = chats
        .iter()
        .filter_map(|chat| {
            let id = chat["id"].as_str()?.to_owned();
            Some((id.into(), chat["bytes"].as_u64()?))
        })
        .collect();
    sizes.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    ensure!(sizes.len() > 100, "there are few chats");
    Ok(sizes)
}
