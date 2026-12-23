//! Model context (ModelContext.svelte): everything the agent of the chat the window shows is given, a tab
//! for each kind, and above them what of its instructions is large or cut. What was read last shows at
//! once while it is read again, and stays when that fails.
mod head;

use super::{
    entries,
    parts::{self, Piece, quiet},
    plugins::{self, Plugins},
    prompt::Prompt,
    servers::{Done, Servers},
};
use crate::{
    composer,
    format::{self, Look},
    look::{HasLook, Tokens},
    model::{
        HasModel, Place,
        sources::{Changed, Inventory, Kind, Selection, Source, Standing},
    },
    ui::{Button, Modal, Rows, TextStyles, aloud, dialog, rows, selectable},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, IntoElement, ParentElement,
    Pixels, Render, SharedString, Styled, Task, Window, base::input::InputState, div, px,
};
use std::{rc::Rc, sync::Arc};

/// The dialog's name among what lies over the window.
const NAME: &str = "model-context";
/// A window no higher scrolls the whole dialog's body, not its list alone.
const SHORT: Pixels = px(700.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Of(Kind),
    Prompt,
    Plugins,
}

const TABS: [(Tab, &str, &str); 7] = [
    (Tab::Of(Kind::Instructions), "Instructions", "file-text"),
    (Tab::Prompt, "Native prompt", "file-text"),
    (Tab::Of(Kind::Skills), "Skills", "sparkles"),
    (Tab::Plugins, "Plugins", "plug"),
    (Tab::Of(Kind::Memories), "Memories", "brain"),
    (Tab::Of(Kind::Mcps), "MCPs", "plug"),
    (Tab::Of(Kind::Hooks), "Hooks", "webhook"),
];

/// What a tab that is more than a list of what was found keeps while it shows.
enum Page {
    List,
    Prompt(Entity<Prompt>),
    Plugins(Entity<Plugins>),
    Servers(Entity<Servers>),
}

pub struct Inspector {
    /// Where the window was as it opened: it goes as the window goes elsewhere.
    place: Place,
    pub(super) selection: Selection,
    pub(super) inventory: Option<Arc<Inventory>>,
    pub(super) loading: bool,
    error: Option<SharedString>,
    tab: Tab,
    page: Page,
    search: Option<Entity<InputState>>,
    /// The chat's own instructions are opened.
    own_open: bool,
    /// The path that was copied last.
    pub(super) copied: Option<SharedString>,
    /// The skill being turned on or off.
    pub(super) changing: Option<SharedString>,
    rows: Rows,
    _reading: Option<Task<()>>,
}

/// Opens it over the chat the window shows, once what was changed in it is saved: its computer reads
/// the chat from there.
pub fn open(cx: &mut App) {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    if Selection::next(workspace, model.next.read(cx), cx).is_none() {
        return;
    }
    let saved = workspace.saved();
    cx.spawn(async move |cx| {
        saved.await;
        cx.update(|cx| {
            let model = cx.model().clone();
            let workspace = model.workspace.read(cx);
            let Some(selection) = Selection::next(workspace, model.next.read(cx), cx) else {
                return;
            };
            let view = cx.new(|cx| Inspector::new(selection, cx));
            model.nav.update(cx, |nav, cx| nav.open(NAME, view, cx));
        });
    })
    .detach();
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(NAME, cx));
}

impl Inspector {
    fn new(selection: Selection, cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        let place = model.nav.read(cx).place().clone();
        cx.observe(&model.nav, |inspector, nav, cx| {
            if *nav.read(cx).place() != inspector.place {
                // Not while the window is changing what lies over it.
                cx.defer(close);
            }
        })
        .detach();
        cx.observe(&model.next, |inspector, _, cx| inspector.follow(cx))
            .detach();
        cx.observe(&model.workspace, |inspector, _, cx| inspector.follow(cx))
            .detach();
        cx.subscribe(&model.sources, |inspector, _, _: &Changed, cx| {
            inspector.read(cx);
        })
        .detach();
        let mut inspector = Self {
            place,
            selection,
            inventory: None,
            loading: false,
            error: None,
            tab: Tab::Of(Kind::Instructions),
            page: Page::List,
            search: None,
            own_open: false,
            copied: None,
            changing: None,
            rows: Rows::new(74.),
            _reading: None,
        };
        inspector.read(cx);
        inspector
    }

    /// Goes on with what the next message goes with now, once that is something else.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let now = Selection::next(workspace, model.next.read(cx), cx);
        match now {
            Some(now) if now != self.selection => {
                self.selection = now;
                self.changing = None;
                self.show(self.tab, cx);
                self.read(cx);
            }
            _ => cx.notify(),
        }
    }

    /// Reads the inventory again, with what is known of it shown meanwhile.
    pub(super) fn read(&mut self, cx: &mut Context<Self>) {
        let sources = cx.model().sources.clone();
        self.inventory = sources.read(cx).known(&self.selection);
        self.error = None;
        self.loading = true;
        let reading = sources.update(cx, |sources, cx| sources.read(&self.selection, cx));
        self._reading = Some(cx.spawn(async move |inspector, cx| {
            let read = reading.await;
            let _ = inspector.update(cx, |inspector, cx| {
                inspector.loading = false;
                match read {
                    Ok(inventory) => inspector.inventory = Some(inventory),
                    Err(error) => inspector.error = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Whether a reply of the chat runs, which its plugins and servers wait for.
    fn running(&self, cx: &App) -> bool {
        is_running(self.selection.chat.as_deref(), cx)
    }

    /// Shows `tab` from its beginning.
    fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let selection = self.selection.clone();
        self.tab = tab;
        self.page = match tab {
            Tab::Prompt => Page::Prompt(cx.new(|cx| Prompt::new(selection, cx))),
            Tab::Plugins => Page::Plugins(cx.new(|cx| Plugins::new(selection, cx))),
            Tab::Of(Kind::Mcps) => {
                let servers = cx.new(|cx| Servers::new(selection, cx));
                cx.subscribe(&servers, |inspector, _, _: &Done, cx| inspector.read(cx))
                    .detach();
                Page::Servers(servers)
            }
            Tab::Of(_) => Page::List,
        };
        let page = match &self.page {
            Page::List => None,
            Page::Prompt(page) => Some(cx.observe(page, |_, _, cx| cx.notify())),
            Page::Plugins(page) => Some(cx.observe(page, |_, _, cx| cx.notify())),
            Page::Servers(page) => Some(cx.observe(page, |_, _, cx| cx.notify())),
        };
        if let Some(page) = page {
            page.detach();
        }
        cx.notify();
    }

    fn choose(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.show(tab, cx);
        if let Some(search) = self.search.clone() {
            search.update(cx, |search, cx| search.set_value("", window, cx));
        }
    }

    /// What the list is filtered by, in lower case.
    fn filter(&self, cx: &App) -> String {
        let search = self.search.as_ref();
        search
            .map(|search| search.read(cx).value().to_lowercase())
            .unwrap_or_default()
    }

    /// What was found of the kind that shows and has what is searched for.
    fn found(&self, filter: &str) -> Vec<Source> {
        let (Some(inventory), Tab::Of(kind)) = (&self.inventory, self.tab) else {
            return Vec::new();
        };
        let has = |entry: &&Source| {
            let of = [
                &entry.name,
                &entry.path,
                &entry.scope,
                &entry.status.name().into(),
                &entry.detail,
            ];
            let of = of.map(|part| part.as_ref()).join(" ");
            filter.is_empty() || of.to_lowercase().contains(filter)
        };
        inventory.of(kind).filter(has).cloned().collect()
    }

    /// Says why something could not be done.
    pub(super) fn fail(&mut self, error: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.error = Some(error.into());
        cx.notify();
    }

    pub(super) fn copy_path(&mut self, path: SharedString, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(path.to_string()));
        self.copied = Some(path);
        cx.notify();
    }

    /// Turns a skill of Codex's on or off in the selected profile.
    pub(super) fn turn_skill(&mut self, path: SharedString, on: bool, cx: &mut Context<Self>) {
        self.changing = Some(path.clone());
        self.error = None;
        let action = plugins::Action::Skill { path, enabled: on };
        let changed = plugins::manage(&self.selection, action, cx);
        let of = self.selection.clone();
        cx.spawn(async move |inspector, cx| {
            let changed = changed.await;
            let _ = inspector.update(cx, |inspector, cx| {
                if inspector.selection == of {
                    inspector.changing = None;
                    if let Err(error) = changed {
                        inspector.fail(error, cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Has the next message use a skill, and goes back to writing it.
    pub(super) fn use_skill(&mut self, entry: &Source, cx: &mut Context<Self>) {
        let quoted = |text: &str| serde_json::to_string(text).unwrap_or_default();
        let (name, path) = (quoted(&entry.name), quoted(&entry.path));
        let text = format!("Use the skill {name} at {path} for this request.\n\n");
        cx.defer(move |cx| {
            close(cx);
            composer::prepend(&text, cx);
        });
    }

    /// What was left out, and what the computer says of its reading.
    fn notes(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let inventory = self.inventory.as_ref()?;
        if self.tab == Tab::Prompt {
            return None;
        }
        let look = cx.look();
        let truncated = inventory.truncated;
        let truncated = truncated.then(|| "List truncated; more sources may exist.".into());
        let notes = truncated.into_iter().chain(inventory.notes.iter().cloned());
        let notes = notes.enumerate().map(|(at, note)| {
            let note = selectable(SharedString::from(format!("context/note/{at}")), note);
            quiet(note, look.text_xs, cx).my(px(4.))
        });
        let notes: Vec<_> = notes.collect();
        Some(div().flex_none().mt(px(12.)).children(notes))
    }

    /// What the shown tab holds, piece by piece.
    fn pieces(&mut self, cx: &mut Context<Self>) -> Vec<Piece> {
        let filter = self.filter(cx);
        let running = self.running(cx);
        match &self.page {
            Page::List => {
                let found = self.found(&filter);
                self.list(found, !filter.is_empty(), running, cx)
            }
            Page::Prompt(page) => page.update(cx, |page, cx| page.pieces(cx)),
            Page::Plugins(page) => page.update(cx, |page, cx| page.pieces(&filter, running, cx)),
            Page::Servers(page) => {
                let found = self.inventory.as_ref();
                let found = found.map(|found| found.of(Kind::Mcps).cloned().collect());
                let found = found.unwrap_or_default();
                page.update(cx, |page, cx| page.pieces(found, &filter, running, cx))
            }
        }
    }

    fn list(
        &self,
        found: Vec<Source>,
        filtered: bool,
        running: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Piece> {
        let Tab::Of(kind) = self.tab else {
            return Vec::new();
        };
        if found.is_empty() {
            let reads = self.loading && self.inventory.is_none();
            let says: SharedString = match () {
                () if reads => "Inspecting the selected CLI profile…".into(),
                () if self.inventory.is_none() => return Vec::new(),
                () if filtered => "No sources match this filter.".into(),
                () if kind == Kind::Hooks
                    && self.selection.provider == crate::model::Provider::Gemini =>
                {
                    "Unavailable for this agent.".into()
                }
                () => format!("No {} found.", kind_name(kind)).into(),
            };
            return vec![Piece::new("empty", move |_, cx| {
                let look = cx.look();
                let says = match reads {
                    true => parts::state("context/reads", says.clone()).into_any_element(),
                    false => aloud(says.clone()).into_any_element(),
                };
                quiet(says, look.text_base, cx).px(px(4.)).py(px(28.))
            })];
        }
        let inspector = cx.entity();
        let pieces = found.into_iter().enumerate().map(|(at, entry)| {
            let key = format!("{:?}{}{}", entry.kind, entry.path, entry.name);
            let (inspector, entry) = (inspector.clone(), Rc::new(entry));
            Piece::new(key, move |_, cx| {
                inspector.update(cx, |inspector, cx| {
                    entries::entry(inspector, &entry, at, running, cx)
                })
            })
        });
        pieces.collect()
    }

    fn foot(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let look = cx.look();
        let inventory = self.inventory.as_ref();
        let inventory = inventory.filter(|_| self.tab != Tab::Prompt);
        if inventory.is_none() && self.tab != Tab::Prompt {
            return None;
        }
        let checked = inventory.map(|inventory| {
            let checked = format::time(inventory.checked_at, Look::Time2);
            let state = match () {
                () if self.loading => " · Updating…",
                () if self.error.is_some() => " · Showing last saved result",
                () => "",
            };
            div()
                .mr_auto()
                .sized(look.text_xs, &look)
                .text_color(look.text_muted)
                .whitespace_nowrap()
                .child(parts::state(
                    "context/checked",
                    format!("Checked {checked}{state}"),
                ))
        });
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_end()
                .gap(px(8.))
                .pt(px(14.))
                .mt(px(14.))
                .border_t_1()
                .border_color(look.border)
                .children(checked)
                .child(Button::new("context/done", "Done").on_click(|_, _, cx| close(cx))),
        )
    }
}

/// What a kind is called in the words that say none were found.
fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Instructions => "instructions",
        Kind::Skills => "skills",
        Kind::Memories => "memories",
        Kind::Mcps => "mcps",
        Kind::Hooks => "hooks",
    }
}

/// Whether a reply of the chat runs.
pub(super) fn is_running(chat: Option<&str>, cx: &App) -> bool {
    let row = chat.and_then(|chat| cx.model().workspace.read(cx).row(chat));
    row.is_some_and(|row| row.running().is_some())
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.search_state(window, cx);
        let short = window.viewport_size().height <= SHORT;
        let eyebrow = format!(
            "{} · {}",
            self.selection.provider.name(),
            self.model_name(cx)
        );
        let head = (!short).then(|| self.head(window, cx));
        let mut pieces = self.pieces(cx);
        if short {
            let (top, end) = (cx.entity(), cx.entity());
            let head = Piece::new("head", move |window, cx| {
                top.update(cx, |inspector, cx| inspector.head(window, cx))
            });
            let notes = Piece::new("notes", move |_, cx| {
                div().children(end.read(cx).notes(cx)).into_any_element()
            });
            pieces.insert(0, head);
            pieces.push(notes);
        }
        self.rows.list(pieces.iter().map(|piece| piece.key.clone()));
        let list = rows("context/entries", &self.rows, move |at, window, cx| {
            (pieces[at].draw)(window, cx)
        });
        let body = div()
            .flex()
            .flex_1()
            .flex_col()
            .min_h(px(0.))
            .children(head)
            .child(list.gutter().flex_1().min_h(px(0.)))
            .children(self.notes(cx).filter(|_| !short));
        dialog(NAME, "Model context")
            .modal(Modal {
                wide: 840.,
                tall: Some(800.),
                around: [22., 24., 20.],
                under_title: 12.,
                ..Modal::default()
            })
            .eyebrow(eyebrow)
            .on_close(|_, cx| close(cx))
            .child(body)
            .children(self.foot(cx))
    }
}

/// What a skill of Codex's CLI can be turned on or off from.
pub(super) fn can_turn(status: Standing) -> bool {
    matches!(status, Standing::Reported | Standing::Disabled)
}

/// The buttons of an entry one after another, a space of the text they stand in between each two.
pub(super) fn in_line(look: &Tokens, buttons: Vec<AnyElement>) -> impl IntoElement + use<> {
    let space = look.text_md * 0.25;
    let line = div().flex().flex_wrap().gap_x(space);
    line.whitespace_nowrap().children(buttons)
}
