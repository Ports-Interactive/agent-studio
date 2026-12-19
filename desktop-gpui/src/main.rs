#![windows_subsystem = "windows"]
use gpui_kit::{
    component::{
        Sizable as _, Size as ControlSize,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        tooltip::Tooltip,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::time::Duration;
#[cfg(not(target_family = "wasm"))]
use std::time::Instant;
#[cfg(target_family = "wasm")]
use web_time::Instant;
pub(crate) mod administration;
mod appearance;
mod backdrop;
#[cfg(target_family = "wasm")]
mod browser;
pub mod capacity;
mod chat;
mod clipboard;
pub mod contexts;
pub mod controls;
pub mod device_prefs;
mod engine;
pub mod history;
pub mod interview;
pub mod library;
pub mod portability;
mod preview;
pub mod prose;
mod reasoning;
pub mod reports;
pub mod repositories;
#[cfg(windows)]
mod resources;
pub mod revisions;
mod scroll;
mod shell;
mod state;
mod transcript;
mod workflow;
pub mod workflows;
mod workspace;
use appearance::*;
use engine::Catalog;
use state::Chat;
const MODELS: [&str; 3] = ["GPT-6", "Opus 4.8", "Gemini 4"];
const QUERIES: [&str; 5] = [
    "Show a language chart",
    "List the 5 largest Rust files",
    "Find composer",
    "Show Rust code",
    "Plan the native migration",
];
#[derive(Clone, Copy, PartialEq, Debug)]
enum Popup {
    Model,
    Effort,
    Mode,
    Templates,
    Settings,
    Usage,
    Resources,
    About,
    Folder,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    OpenFile,
    New,
    Pick(usize),
    Side,
    Pin,
    Archive,
    History(bool),
    Folder,
    Workflow,
    Flow(workflow::Action),
    Popup(Popup),
    SetModel(usize),
    Plan(bool),
    Fast,
    Template(usize),
    Send,
    Stop,
    Queue(usize),
    Expand(usize, u8),
    Fork(usize),
    Copy(usize),
    Replay(usize),
    Jump,
    Start,
    ShowPage(usize),
    Tab(bool),
    Reload,
    ClosePage,
    Wide,
    Resize(i8),
    Dismiss,
    Close,
    Min,
    Max,
}
struct Menu {
    which: Popup,
    pos: Point<Pixels>,
    focus: usize,
}
struct Studio {
    workspace: Option<Box<workspace::Workspace>>,
    data: Catalog,
    chats: Vec<Chat>,
    selected: usize,
    compose: Entity<TextareaState>,
    search: Entity<InputState>,
    history: bool,
    collapsed: bool,
    drawer: bool,
    side: f32,
    drag: u8,
    menu: Option<Menu>,
    look: Appearance,
    motion: bool,
    accent: u32,
    chat_size: f32,
    folder_closed: bool,
    workflow: bool,
    flow: workflow::Flow,
    toast: Option<String>,
    toast_at: usize,
    ticking: bool,
    hovered: Option<&'static str>,
    page_width: f32,
    wide: bool,
    pane: preview::Pane,
    glide: scroll::Glide,
    panes: [scroll::PaneScroll; 3],
    slider: reasoning::Slider,
    backdrop: backdrop::Backdrop,
    #[cfg(windows)]
    resources: resources::Resources,
    overlay_focus: FocusHandle,
    session: usize,
}
impl Studio {
    fn compact(w: &Window) -> bool {
        cfg!(target_family = "wasm") && f32::from(w.fully_visible_bounds().size.width) <= 650.
    }
    fn chat(&self) -> &Chat {
        &self.chats[self.selected]
    }
    fn current(&mut self) -> &mut Chat {
        &mut self.chats[self.selected]
    }
    fn editors(
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<TextareaState>, Entity<InputState>) {
        let compose = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder("Message Codex…")
                .auto_grow(2, 8)
                .submit_on_enter(true)
        });
        let search = cx.new(|cx| InputState::new(w, cx).placeholder("Search conversations"));
        cx.subscribe_in(&compose, w, |s, _, event: &InputEvent, w, cx| {
            if s.workspace.is_some() {
                s.draft_event(event, w, cx);
                return;
            }
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) && s.menu.is_none() {
                s.submit(w, cx);
            }
            if matches!(
                event,
                InputEvent::Change | InputEvent::Focus | InputEvent::Blur
            ) {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&search, w, |s, _, event: &InputEvent, w, cx| {
            if s.workspace.is_some() {
                s.search_workspace(event, w, cx);
                return;
            }
            if matches!(event, InputEvent::PressEnter { .. }) {
                let q = s.search.read(cx).value().to_lowercase();
                if let Some(id) = s.visible_chats(&q).first().map(|(i, _)| *i) {
                    s.switch(id, w, cx);
                }
            }
            cx.notify();
        })
        .detach();
        (compose, search)
    }
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let demo = workspace::demo();
        let data = if demo {
            Catalog::bundled()
        } else {
            Catalog::default()
        };
        let (compose, search) = Self::editors(w, cx);
        // The composer consumes Home/End and menu navigation as editing actions
        // before capture_key_down. Only intercept the window's own shortcuts.
        let view = cx.weak_entity();
        let id = w.window_handle().window_id();
        let apple = matches!(
            cx.platform_info().os,
            OperatingSystem::Mac | OperatingSystem::Ios
        );
        cx.intercept_keystrokes(move |event, w, app| {
            let k = &event.keystroke;
            // The browser reports Command on a physical iPhone, iPad or Mac
            // keyboard as Meta. Only translate shortcuts the window owns.
            // Text selection, Option composition and paste belong to the field.
            let command;
            let k = if apple
                && k.modifiers.platform
                && !k.modifiers.control
                && matches!(
                    k.key.as_str(),
                    "n" | "c" | "0" | "=" | "+" | "-" | "," | "k" | "b" | "o" | "r"
                ) {
                command = Keystroke {
                    modifiers: Modifiers {
                        control: true,
                        platform: false,
                        ..k.modifiers
                    },
                    ..k.clone()
                };
                &command
            } else {
                k
            };
            if id != w.window_handle().window_id()
                || k.modifiers.alt
                || k.modifiers.platform
                || (k.modifiers.shift && !matches!(k.key.as_str(), "+" | "=" | "tab"))
            {
                return;
            }
            if k.modifiers.control
                || matches!(
                    k.key.as_str(),
                    "up" | "down"
                        | "left"
                        | "right"
                        | "enter"
                        | "escape"
                        | "tab"
                        | "home"
                        | "end"
                        | "pageup"
                        | "pagedown"
                )
            {
                let _ = view.update(app, |s, cx| s.key(k, w, cx));
            }
        })
        .detach();
        let chats = if demo {
            state::examples(&data)
        } else {
            vec![Chat::new("", 0, vec![])]
        };
        let mut s = Self {
            workspace: (!demo).then(|| Box::new(workspace::Workspace::new(w, cx))),
            data,
            look: Appearance::new(w, cx),
            chats,
            selected: 0,
            compose,
            search,
            history: false,
            collapsed: false,
            drawer: false,
            side: 244.,
            drag: 0,
            menu: None,
            motion: true,
            accent: palette().accent,
            chat_size: 14.,
            folder_closed: false,
            workflow: false,
            flow: workflow::Flow::default(),
            toast: None,
            toast_at: 0,
            ticking: false,
            hovered: None,
            page_width: 470.,
            wide: false,
            pane: preview::Pane::default(),
            glide: scroll::Glide::default(),
            panes: Default::default(),
            slider: reasoning::Slider::default(),
            backdrop: backdrop::Backdrop::default(),
            #[cfg(windows)]
            resources: resources::Resources::default(),
            overlay_focus: cx.focus_handle(),
            session: 0,
        };
        s.refresh_appearance(cx);
        for i in 0..s.chats.len() {
            s.watch(i, cx);
        }
        #[cfg(windows)]
        if demo {
            Self::start_meters(w, cx);
        }
        if !demo {
            s.begin_workspace(w, cx);
            return s;
        }
        if !Self::compact(w) {
            s.focus(w, cx);
        }
        #[cfg(not(target_family = "wasm"))]
        if let Some(path) = std::env::args_os().nth(1).filter(|v| v != "--demo") {
            s.open_file(Some(path.into()), cx);
        }
        s
    }
    fn watch(&self, i: usize, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        self.chats[i].scroll.set_scroll_handler(move |_, _, cx| {
            let _ = view.update(cx, |_, cx| cx.notify());
        });
    }
    fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        if Self::compact(w) || (self.workspace.is_some() && Self::composer_phone(w)) {
            self.overlay_focus.focus(w, cx);
        } else {
            self.compose.update(cx, |d, cx| d.focus(w, cx));
        }
    }
    fn write(&self, text: String, w: &mut Window, cx: &mut Context<Self>) {
        self.compose.update(cx, |d, cx| {
            d.set_value(text, w, cx);
            d.focus(w, cx);
        });
    }
    fn hint(&self, w: &mut Window, cx: &mut Context<Self>) {
        let who = ["Codex", "Claude", "Gemini"][self.chat().model];
        let hint = if self.chat().run.is_some() {
            format!("Message {who} after this reply…")
        } else {
            format!("Message {who}…")
        };
        self.compose
            .update(cx, |d, cx| d.set_placeholder(hint, w, cx));
    }
    fn switch(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.current().draft = self.compose.read(cx).value().to_string();
        self.slider.reset();
        self.selected = i;
        self.drawer = false;
        self.workflow = false;
        self.folder_closed = false;
        self.history = self.chat().archived;
        self.menu = None;
        self.session += 1;
        self.hovered = None;
        self.write(self.chat().draft.clone(), w, cx);
        if Self::compact(w) {
            self.overlay_focus.focus(w, cx);
        }
        self.hint(w, cx);
        self.stop_scroll();
        cx.notify();
    }
    fn add(&mut self, chat: Chat, w: &mut Window, cx: &mut Context<Self>) {
        let id = self.chats.len();
        self.chats.push(chat);
        self.watch(id, cx);
        self.search.update(cx, |d, cx| d.set_value("", w, cx));
        self.switch(id, w, cx);
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let value = self.compose.read(cx).value();
        let prompt = value.trim();
        if prompt == "/reasoning" {
            self.write(String::new(), w, cx);
            self.act(Act::Popup(Popup::Effort), point(px(0.), px(0.)), w, cx);
            return;
        }
        if prompt.is_empty() {
            return;
        }
        self.stop_scroll();
        self.chats[self.selected].begin(prompt.to_owned(), &self.data);
        self.history = false;
        self.workflow = false;
        self.write(String::new(), w, cx);
        self.hint(w, cx);
        self.run(w, cx);
        cx.notify();
    }
    fn run(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn_in(w, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let active = weak.update_in(cx, |s, w, cx| {
                    let mut keep = false;
                    for (i, c) in s.chats.iter_mut().enumerate() {
                        if c.run.is_none() {
                            continue;
                        }
                        c.tick(&s.data);
                        keep |= c.run.is_some();
                        if i == s.selected && c.run.is_none() {
                            let who = ["Codex", "Claude", "Gemini"][c.model];
                            s.compose.update(cx, |d, cx| {
                                d.set_placeholder(format!("Message {who}…"), w, cx)
                            });
                        }
                    }
                    s.ticking = keep;
                    cx.notify();
                    keep
                });
                if !active.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }
    fn flash(&mut self, text: &str, cx: &mut Context<Self>) {
        self.toast = Some(text.into());
        self.toast_at += 1;
        let at = self.toast_at;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1800))
                .await;
            let _ = weak.update(cx, |s, cx| {
                if s.toast_at == at {
                    s.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn act(&mut self, a: Act, p: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        self.stop_scroll();
        self.slider.reset();
        let old = self.menu.take().map(|m| m.which);
        if old == Some(Popup::Settings) {
            self.leave_appearance(cx);
        }
        if !matches!(a, Act::Side | Act::History(_) | Act::Folder) {
            self.drawer = false;
        }
        match a {
            Act::Dismiss => {
                if !self.workflow {
                    self.focus(w, cx)
                }
            }
            Act::Close => w.remove_window(),
            Act::Min => w.minimize_window(),
            Act::Max => toggle_zoom(w),
            Act::OpenFile => self.open_file(None, cx),
            Act::New => self.add(
                Chat::new("New conversation", self.chat().model, vec![]),
                w,
                cx,
            ),
            Act::Pick(i) => self.switch(i, w, cx),
            Act::Side if Self::compact(w) => {
                self.drawer = !self.drawer;
                self.overlay_focus.focus(w, cx);
            }
            Act::Side => self.collapsed = !self.collapsed,
            Act::Pin => self.current().pinned = !self.chat().pinned,
            Act::Archive => {
                if self.chat().run.is_none() {
                    self.current().archived = !self.chat().archived;
                    if let Some(i) = self.chats.iter().position(|c| c.archived == self.history) {
                        self.switch(i, w, cx);
                    } else {
                        self.history = self.chat().archived;
                    }
                } else {
                    self.flash("Stop the reply first", cx);
                }
            }
            Act::History(h) => {
                if self.workflow {
                    self.focus(w, cx);
                }
                self.history = h;
                self.workflow = false;
                self.folder_closed = false;
                self.search.update(cx, |d, cx| d.set_value("", w, cx));
            }
            Act::Folder => self.folder_closed = !self.folder_closed,
            Act::Workflow => {
                self.workflow = !self.workflow;
                if self.workflow {
                    self.flow.enter();
                    self.overlay_focus.focus(w, cx);
                } else {
                    self.focus(w, cx);
                }
            }
            Act::Flow(op) => self.flow_action(op),
            Act::Popup(which) => {
                if old != Some(which) {
                    self.overlay_focus.focus(w, cx);
                    if which == Popup::Settings {
                        self.enter_appearance(w, cx);
                    }
                    self.menu = Some(Menu {
                        which,
                        pos: p,
                        focus: match which {
                            Popup::Model => self.chat().model,
                            Popup::Mode => self.chat().plan as usize,
                            Popup::Effort => self.chat().effort,
                            _ => 0,
                        },
                    });
                }
            }
            Act::SetModel(i) => {
                let old_effort = self.chat().effort;
                self.current().effort = if old_effort == 5 && i != 0 {
                    3
                } else {
                    old_effort.min(reasoning::levels(i).len() - 1)
                };
                self.current().model = i;
                self.hint(w, cx);
                self.focus(w, cx);
            }
            Act::Plan(v) => {
                self.current().plan = v;
                self.focus(w, cx);
            }
            Act::Fast => {
                self.current().fast = !self.chat().fast;
                self.flash(
                    if self.chat().fast {
                        "Fast playback on"
                    } else {
                        "Fast playback off"
                    },
                    cx,
                );
            }
            Act::Template(i) => {
                self.write(QUERIES[i].to_string(), w, cx);
            }
            Act::Send => self.submit(w, cx),
            Act::Stop => {
                self.chats[self.selected].stop(&self.data);
                self.hint(w, cx);
            }
            Act::Queue(i) => {
                if let Some(q) = self.current().queue.remove(i) {
                    let old = self.compose.read(cx).value();
                    self.write(
                        if old.is_empty() {
                            q
                        } else {
                            format!("{old}\n{q}")
                        },
                        w,
                        cx,
                    );
                }
            }
            Act::Expand(i, b) => {
                let turn = &mut self.current().turns[i];
                turn.opened ^= b;
                self.chat().scroll.remeasure_items(i..i + 1);
                #[cfg(target_family = "wasm")]
                self.chat().bar.invalidate();
            }
            Act::Fork(i) => {
                let turns = self.chat().turns[..=i].to_vec();
                self.add(
                    Chat::new(
                        format!("Fork · {}", self.chat().title),
                        self.chat().model,
                        turns,
                    ),
                    w,
                    cx,
                );
            }
            Act::Copy(i) => {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    self.chat().turns[i].reply.to_string(),
                ));
                self.flash("Copied", cx);
            }
            Act::Replay(i) => {
                if self.chat().turns[i].recorded.is_some() {
                    let clone = Chat::replay_recording(&self.chat().turns[i]);
                    self.add(clone, w, cx);
                    self.hint(w, cx);
                    self.run(w, cx);
                    return;
                }
                let q = self.chat().turns[i].prompt.to_string();
                self.chats[self.selected].begin(q, &self.data);
                self.hint(w, cx);
                self.run(w, cx);
            }
            Act::Jump => self.chat().scroll.set_follow_mode(FollowMode::Tail),
            Act::Start => {
                self.chat().scroll.pause_following_tail();
                self.chat().scroll.scroll_to(ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                });
            }
            Act::ShowPage(i) => {
                self.workflow = false;
                self.focus(w, cx);
                self.current().page = Some(i);
                self.current().source = false;
            }
            Act::ClosePage => {
                self.current().page = None;
                self.wide = false;
                self.focus(w, cx);
            }
            Act::Reload => self.pane.reload(&self.data),
            Act::Tab(b) => self.current().source = b,
            Act::Wide => self.wide = !self.wide,
            Act::Resize(delta) => self.zoom_step(delta, cx),
        }
        cx.notify();
    }

    fn key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        if self.appearance_key(k, w, cx) {
            return;
        }
        if self.workspace.is_some() {
            self.workspace_key(k, w, cx);
            return;
        }
        let key = k.key.as_str();
        let p = point(w.viewport_size().width / 2., w.viewport_size().height / 2.);
        if !k.modifiers.control && self.slider_key(key, w, cx) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        let action = if k.modifiers.control {
            match key {
                "o" => Act::OpenFile,
                "n" => Act::New,
                "b" => Act::Side,
                "," => Act::Popup(Popup::Settings),
                "f" | "k" => {
                    self.collapsed = false;
                    self.drawer = Self::compact(w);
                    self.workflow = false;
                    self.menu = None;
                    self.folder_closed = false;
                    self.search.update(cx, |s, cx| s.focus(w, cx));
                    cx.stop_propagation();
                    w.prevent_default();
                    cx.notify();
                    return;
                }
                "home" => Act::Start,
                "end" => Act::Jump,
                _ => return,
            }
        } else if key == "escape" {
            if self.menu.is_some() || self.drawer {
                Act::Dismiss
            } else if self.workflow {
                Act::Workflow
            } else if self.chat().page.is_some() {
                Act::ClosePage
            } else {
                Act::Dismiss
            }
        } else if let Some(menu) = &mut self.menu {
            let n = match menu.which {
                Popup::Model => 3,
                Popup::Mode => 2,
                Popup::Templates => 5,
                _ => return,
            };
            match key {
                "up" | "left" | "down" | "right" => {
                    menu.focus = (menu.focus
                        + if key == "up" || key == "left" {
                            n - 1
                        } else {
                            1
                        })
                        % n;
                    cx.stop_propagation();
                    w.prevent_default();
                    cx.notify();
                    return;
                }
                "enter" => match menu.which {
                    Popup::Model => Act::SetModel(menu.focus),
                    Popup::Mode => Act::Plan(menu.focus == 1),
                    _ => Act::Template(menu.focus),
                },
                _ => return,
            }
        } else {
            return;
        };
        cx.stop_propagation();
        w.prevent_default();
        self.act(action, p, w, cx);
    }
    fn tool(
        &self,
        id: &'static str,
        glyph: &'static str,
        tooltip: &'static str,
        op: Act,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = match op {
            Act::Popup(Popup::Mode) => self.chat().plan,
            Act::Pin => self.chat().pinned,
            Act::Fast => self.chat().fast,
            _ => false,
        };
        let hot = self.hovered == Some(id);
        let v = if hot { 1.0_f32 } else { 0.0 };
        let t = if self.motion {
            base::transition(
                ("over", id),
                v,
                base::Transition::new(Duration::from_millis(115)),
                w,
                cx,
            )
        } else {
            v
        };
        center()
            .id(id)
            .size(control_px(31.))
            .flex_none()
            .rounded(radius(7.))
            .cursor_pointer()
            .bg(rgba(
                (palette().active & 0xffffff00) | (t * (palette().active & 255) as f32) as u32,
            ))
            .active(|s| s.bg(rgba(palette().active)))
            .child(
                icon(glyph, 16., if on { self.accent } else { palette().muted }).text_color(
                    if on {
                        rgb(self.accent)
                    } else {
                        tint(palette().muted, palette().txt, t)
                    },
                ),
            )
            .on_hover(cx.listener(move |s, b: &bool, _, cx| {
                if *b {
                    s.hovered = Some(id);
                } else if s.hovered == Some(id) {
                    s.hovered = None;
                }
                cx.notify();
            }))
            .when(self.menu.is_none(), |d| {
                d.tooltip(move |w, cx| Tooltip::new(tooltip).build(w, cx))
            })
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| s.act(op, e.position(), w, cx)))
    }
    fn hit(&self, id: impl Into<ElementId>, action: Act, cx: &Context<Self>) -> Stateful<Div> {
        self.hit_base(id, action, cx)
            .hover(|s| s.bg(rgba(palette().hover)))
    }
    fn hit_base(&self, id: impl Into<ElementId>, action: Act, cx: &Context<Self>) -> Stateful<Div> {
        row()
            .id(id)
            .rounded(radius(6.))
            .cursor_pointer()
            .active(|s| s.bg(rgba(palette().active)))
            .on_click(
                cx.listener(move |s, e: &ClickEvent, w, cx| s.act(action, e.position(), w, cx)),
            )
    }
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        w.set_rem_size(ui_px(16.));
        advance_theme(w);
        if self.workspace.is_some() {
            return self.render_workspace(w, cx);
        }
        let visible = w.fully_visible_bounds();
        let compact = Self::compact(w);
        let width = f32::from(visible.size.width);
        let height = f32::from(visible.size.height);
        if !compact {
            self.drawer = false;
        }
        let sidebar = if compact || self.collapsed {
            0.
        } else {
            (self.side * zoom()).min(width * 0.34)
        };
        let panel = if self.workflow || self.chat().page.is_none() {
            0.
        } else if compact {
            (width - 24.).max(0.)
        } else if self.wide || width - sidebar < 875. {
            width - sidebar - 18.
        } else {
            self.page_width
                .clamp(328., (width - sidebar - 498.).max(328.))
        };
        let main = (width - sidebar - 18. - panel).max(0.);
        self.advance_scroll(w);
        self.advance_panes(w);
        self.sync_backdrop(false, w, cx);
        let modal = self.menu.as_ref().is_some_and(|m| m.which.modal());
        let cover =
            !self.backdrop.pending && (modal || self.drawer || self.menu.is_some() && main < 350.);
        // Present one frame of the sharp chart before hiding the child HWND.
        let hold = modal && !self.backdrop.primed && self.backdrop.chart.is_some();
        if hold {
            self.backdrop.primed = true;
            w.request_animation_frame();
        }
        self.pane.place(
            panel,
            width,
            height,
            self.chat().source || (cover && !hold),
            #[cfg(target_family = "wasm")]
            visible.origin,
            &self.data,
            #[cfg(not(target_family = "wasm"))]
            cx,
        );
        let mut content = row()
            .flex_1()
            .w_full()
            .min_h_0()
            .pb(zoom_px(12.))
            .pr(zoom_px(12.))
            .pl(px(if sidebar == 0. { 12. } else { 4. }));
        if self.workflow {
            content = content.child(self.flow_view(
                width - sidebar - if sidebar == 0. { 26. } else { 22. },
                height - 58.,
                w,
                cx,
            ));
        } else if main > 30. {
            let mid = col()
                .flex_1()
                .min_w_0()
                .h_full()
                .relative()
                .bg(rgb(palette().bg))
                .border_1()
                .border_color(rgb(palette().line))
                .rounded(radius(12.))
                .overflow_hidden()
                .when(!compact, |d| {
                    d.child(self.toolbar(main, w, cx)).child(rule())
                })
                .child(self.messages(compact, cx))
                .child(self.composer(main, w, cx));
            content = content.child(mid);
        }
        if panel > 0. {
            content = content
                .when(!compact, |d| d.child(self.grip(2, cx)))
                .child(self.panel(panel, w, cx));
        }
        let mut root = row()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(palette().nav))
            .track_focus(&self.overlay_focus)
            .text_color(rgb(palette().txt))
            .font_family(interface_font())
            .text_size(ui_px(13.))
            .line_height(ui_px(19.))
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if s.drag != 0 {
                    if e.pressed_button.is_none() {
                        s.drag = 0;
                        return;
                    }
                    if s.drag == 1 {
                        s.side = (f32::from(e.position.x) / zoom()).clamp(206., 400.);
                    } else {
                        s.page_width = (width - f32::from(e.position.x) - 15.).max(328.);
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    if s.drag != 0 {
                        s.drag = 0;
                        cx.notify();
                    }
                }),
            );
        if sidebar > 0. {
            root = root
                .child(self.sidebar(sidebar, w, cx))
                .child(self.grip(1, cx));
        }
        root = root.child(
            col()
                .h_full()
                .flex_1()
                .min_w_0()
                .child(if compact {
                    self.phone_header(w, cx)
                } else {
                    self.topbar(sidebar == 0., w, cx)
                })
                .child(content),
        );
        if self.drawer {
            root = root
                .child(self.shade(cx).bg(rgba(token_rgba("backdrop"))))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .occlude()
                        .child(self.sidebar((width - 44.).min(314.), w, cx)),
                );
        }
        if self.menu.is_none() {
            root = root.child(self.pane_wheel(cx));
        }
        if let Some(menu) = &self.menu {
            let available = if cover { width } else { width - panel };
            root = if self.backdrop.pending {
                root.child(self.shade(cx))
            } else if modal {
                let alpha = self.modal_fade(w);
                let mut overlay = div().absolute().inset_0();
                if alpha < 1. {
                    if let Some(((x, y, wide, high), chart)) = &self.backdrop.chart {
                        overlay = overlay.child(
                            img(chart.clone())
                                .absolute()
                                .left(px(*x as f32))
                                .top(px(*y as f32))
                                .w(px(*wide as f32))
                                .h(px(*high as f32))
                                .object_fit(ObjectFit::Fill),
                        );
                    }
                } else if let Some((_, image)) = self.backdrop.chart.take() {
                    let _ = w.drop_image(image);
                }
                if let Some(frame) = &self.backdrop.frame {
                    overlay = overlay.child(
                        img(frame.clone())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Fill)
                            .opacity(alpha),
                    );
                }
                root.child(overlay.child(div().absolute().inset_0().bg(rgba(
                    (token_rgba("backdrop") & 0xffffff00)
                        | (alpha * (token_rgba("backdrop") & 255) as f32) as u32,
                ))))
                .child(self.popup(menu, width, height, cx).opacity(alpha))
            } else if menu.which == Popup::Effort {
                root.child(self.reasoning(available, w, cx))
            } else {
                root.child(self.popup(menu, available, height, cx))
            };
        }
        if let Some(note) = &self.toast {
            root = root.child(
                div()
                    .absolute()
                    .top(px(102.))
                    .left(px(sidebar + main / 2. - 75.))
                    .child(
                        center()
                            .max_w(px(350.))
                            .px(zoom_px(13.))
                            .min_h(control_px(33.))
                            .rounded(radius(10.))
                            .border_1()
                            .border_color(rgb(palette().strong))
                            .bg(rgb(palette().fill))
                            .shadow_lg()
                            .child(label(note.clone(), 12., palette().txt)),
                    ),
            );
        }
        #[cfg(target_family = "wasm")]
        {
            root = root.child(self.web_frame(cx));
            div().size_full().bg(rgb(palette().nav)).child(
                root.absolute()
                    .left(visible.origin.x)
                    .top(visible.origin.y)
                    .w(visible.size.width)
                    .h(visible.size.height),
            )
        }
        #[cfg(not(target_family = "wasm"))]
        root
    }
}

/// GPUI's Windows zoom() always maximizes a visible window. Pointer
/// events handled by Windows already toggle the caption area, but direct
/// GPUI button activation (including keyboard input) needs a restore path.
fn toggle_zoom(w: &Window) {
    #[cfg(not(target_family = "wasm"))]
    if w.is_fullscreen() {
        w.toggle_fullscreen();
        return;
    }
    #[cfg(windows)]
    if w.is_maximized() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_NORMAL, ShowWindowAsync};
        use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = HasWindowHandle::window_handle(w)
            && let RawWindowHandle::Win32(frame) = handle.as_raw()
        {
            // SAFETY: this is our own live GPUI window. No pointers are
            // retained or passed to another thread.
            unsafe {
                ShowWindowAsync(frame.hwnd.get() as _, SW_NORMAL);
            }
            return;
        }
    }
    w.zoom_window();
}

#[cfg(not(target_family = "wasm"))]
fn profile_dir() -> Option<&'static std::path::Path> {
    use std::{path::PathBuf, sync::OnceLock};
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(|| {
        if workspace::demo() {
            return None;
        }
        studio_host::desktop_profile()
    })
    .as_deref()
}

// Reuse 1.x's system allocator and its Windows commit-pressure retry.
#[cfg(windows)]
#[global_allocator]
static DESKTOP_ALLOCATOR: studio_host::memory::Patient = studio_host::memory::Patient;

#[cfg(not(target_family = "wasm"))]
fn main() {
    if studio_host::run_helper() {
        return;
    }
    // SAFETY: no threads exist on this path until the service or GPUI starts.
    if unsafe { studio_service::run_if_requested() } || studio_platform::run_helper() {
        return;
    }
    if profile_dir().is_some_and(studio_platform::activate_existing) {
        return;
    }
    let _prefs = device_prefs::prepare(profile_dir());
    let _appearance = appearance::prepare_device(profile_dir());
    if let Some(path) = std::env::var_os("STUDIO_PREVIEW_LOG") {
        std::panic::set_hook(Box::new(move |panic| {
            let _ = std::fs::write(
                &path,
                format!("{panic}\n{}", std::backtrace::Backtrace::force_capture()),
            );
        }));
    }
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            init_fonts(cx);
            chat::install_highlighter(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let mut dims = if workspace::demo() {
                size(px(1440.), px(910.))
            } else {
                size(px(1380.), px(900.))
            };
            if let Some(display) = cx.primary_display() {
                let area = display.bounds().size;
                dims.width = dims.width.min(area.width * 0.93);
                dims.height = dims.height.min(area.height * 0.88);
            }
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(
                        if workspace::demo() {
                            "Agent Studio 2.0 · GPUI Preview"
                        } else {
                            "Agent Studio"
                        }
                        .into(),
                    ),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, dims, cx))),
                window_min_size: Some(size(px(690.), px(530.))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |w, cx| cx.new(|cx| Studio::new(w, cx)))
                .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[cfg(target_family = "wasm")]
fn main() {
    browser::start();
}
