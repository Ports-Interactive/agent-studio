//! A workflow's graph as it is edited: its name and what can be done with it, the canvas with its tools
//! and menus, and at the right the settings of a step or of the workflow (`WorkflowView.svelte`).
use super::{
    Lies,
    dialogs::{Deletes, Doomed},
    editor::{Editor, From},
    header::{Room, chat_tool, header, line, mark, page, title, tool},
    menu::{Item, MenuAt, Opened, menu},
    runs::run_picker,
    settings::Settings,
    side::{beside, side_width, stays},
    start::Start,
    trouble::trouble,
};
use crate::{
    look::HasLook,
    model::HasModel,
    ui::{
        Button, Held, Hinted, Kind, PanelWidth, TextStyles, Touchable, editing_cut, glowing, icon,
        measured, ringed, touch, within,
    },
    workflows::{
        canvas::{Canvas, On, Shows, Told},
        changes::StartRun,
        form::follow_line,
        going,
        inspector::Inspector,
        pickers,
        steps::KINDS,
    },
};
use agent_studio_core::workflows::model::{DriverChoice, Position, StartConfig, config};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, Focusable, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, Render, Role, SharedString, Size,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};
use std::collections::BTreeMap;

/// What a menu of the graph is about.
#[derive(Clone)]
enum About {
    /// The steps to add, from the button over the graph.
    Adds,
    /// The steps a connection dropped on empty space may lead to.
    Drops { from: From, at: Position },
    /// What was pressed on the graph, and where.
    Pressed { on: On, at: Position },
}

struct OpenMenu {
    about: About,
    /// Where it opens in the window, or under its button.
    screen: Option<Point<Pixels>>,
    opened: Entity<Opened>,
}

pub struct EditorView {
    editor: Entity<Editor>,
    lies: Lies,
    canvas: Option<Entity<Canvas>>,
    side: Entity<PanelWidth>,
    inspector: Option<Entity<Inspector>>,
    settings: Option<Entity<Settings>>,
    menu: Option<OpenMenu>,
    starting: Option<Entity<Start>>,
    deleting: Option<Entity<Deletes>>,
    hears: Vec<Subscription>,
}

impl EditorView {
    pub fn new(id: &SharedString, cx: &mut Context<Self>) -> Self {
        let editor = Editor::new(id, cx);
        let hears = vec![cx.observe(&editor, |_, _, cx| cx.notify())];
        Self {
            side: side_width(cx),
            editor,
            lies: Lies::default(),
            canvas: None,
            inspector: None,
            settings: None,
            menu: None,
            starting: None,
            deleting: None,
            hears,
        }
    }

    /// Whether it holds the workflow, once that was read.
    pub fn edits(&self, cx: &App) -> bool {
        self.editor.read(cx).draft().is_some()
    }

    pub fn lie(&mut self, lies: Lies, cx: &mut Context<Self>) {
        if self.lies != lies {
            self.lies = lies;
            cx.notify();
        }
    }

    // ---- Menus ---------------------------------------------------------------------------------

    fn items(&self, about: &About, cx: &App) -> Vec<Item> {
        let editor = &self.editor;
        let adds = |starts: bool, at: Option<Position>, from: Option<From>, alone: bool| {
            let kinds = KINDS
                .iter()
                .filter(move |kind| starts || kind.id != "start");
            let kinds = kinds.map(|kind| {
                let (editor, from) = (editor.clone(), from.clone());
                Item::new(kind.label, kind.icon, move |_, cx| {
                    editor.update(cx, |editor, cx| {
                        if alone {
                            editor.select(None, cx);
                        }
                        editor.add_step(kind, at, from.clone(), cx);
                    });
                })
            });
            kinds.collect::<Vec<Item>>()
        };
        let act = |name,
                   icon,
                   does: fn(&mut Editor, &SharedString, &mut Context<Editor>),
                   id: &SharedString| {
            let (editor, id) = (editor.clone(), id.clone());
            Item::new(name, icon, move |_: &mut Window, cx: &mut App| {
                editor.update(cx, |editor, cx| does(editor, &id, cx));
            })
        };
        let none = SharedString::default();
        match about {
            About::Adds => adds(true, None, None, false),
            About::Drops { from, at } => adds(false, Some(*at), Some(from.clone()), false),
            About::Pressed { on: On::Ground, at } => {
                let mut items = adds(true, Some(*at), None, true);
                items.push(
                    act(
                        "Arrange",
                        "wand-sparkles",
                        |it, _, cx| it.arrange(cx),
                        &none,
                    )
                    .apart(),
                );
                items.push(act(
                    "Fit to view",
                    "maximize-2",
                    |it, _, cx| it.fit_again(cx),
                    &none,
                ));
                items
            }
            About::Pressed {
                on: On::Card(id), ..
            } => {
                let kept = !editor.read(cx).can_remove(id);
                vec![
                    act(
                        "Settings",
                        "settings-2",
                        |it, id, cx| it.select(Some(id.clone()), cx),
                        id,
                    ),
                    act("Duplicate", "copy", |it, id, cx| it.duplicate(id, cx), id),
                    act(
                        "Delete",
                        "trash",
                        |it, id, cx| it.remove(std::slice::from_ref(id), &[], cx),
                        id,
                    )
                    .danger()
                    .disabled(kept),
                ]
            }
            About::Pressed {
                on: On::Link(id), ..
            } => vec![
                act(
                    "Delete connection",
                    "trash",
                    |it, id, cx| it.remove(&[], std::slice::from_ref(id), cx),
                    id,
                )
                .danger(),
            ],
        }
    }

    fn open_menu(
        &mut self,
        about: About,
        screen: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.items(&about, cx);
        self.menu = Some(OpenMenu {
            about,
            screen,
            opened: cx.new(|cx| Opened::new(&items, window, cx)),
        });
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    fn menu(&self, open: &OpenMenu, cx: &mut Context<Self>) -> AnyElement {
        let items = self.items(&open.about, cx);
        let (label, columns) = match &open.about {
            About::Adds => ("Add step", 2),
            About::Drops { .. } => ("Add a step here", 2),
            About::Pressed { on: On::Ground, .. } => ("Graph", 2),
            About::Pressed {
                on: On::Card(_), ..
            } => ("Step", 1),
            About::Pressed {
                on: On::Link(_), ..
            } => ("Connection", 1),
        };
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |view, cx| view.close_menu(cx));
        };
        menu(
            "graph-menu",
            label,
            &open.opened,
            items,
            columns,
            open.screen.map_or(MenuAt::Under, MenuAt::Place),
            close,
        )
        .into_any_element()
    }

    // ---- The graph -----------------------------------------------------------------------------

    fn hear(&mut self, told: &Told, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.clone();
        match told {
            Told::Select(step) => editor.update(cx, |editor, cx| editor.select(step.clone(), cx)),
            Told::Connect {
                source,
                port,
                target,
            } => editor.update(cx, |editor, cx| editor.connect(source, port, target, cx)),
            Told::Dropped {
                source,
                port,
                at,
                screen,
            } => {
                let about = About::Drops {
                    from: (source.clone(), port.clone()),
                    at: *at,
                };
                self.open_menu(about, Some(*screen), window, cx);
            }
            Told::Moved(places) => editor.update(cx, |editor, cx| editor.move_steps(places, cx)),
            Told::Remove { cards, links } => {
                editor.update(cx, |editor, cx| editor.remove(cards, links, cx));
            }
            Told::Open(_) => {}
            Told::Menu { on, at, screen } => {
                let about = About::Pressed {
                    on: on.clone(),
                    at: *at,
                };
                self.open_menu(about, Some(*screen), window, cx);
            }
        }
    }

    fn canvas(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<Canvas>> {
        let (graph, selected, fit) = self.editor.update(cx, |editor, cx| {
            let graph = editor.cards(cx)?;
            Some((graph, editor.selected().cloned(), editor.fit()))
        })?;
        let shows = Shows {
            graph,
            editable: true,
            selected,
            fit,
        };
        if let Some(canvas) = &self.canvas {
            canvas.update(cx, |canvas, _| canvas.show(shows));
            return Some(canvas.clone());
        }
        let canvas = Canvas::new("Workflow steps", shows, window, cx);
        self.hears.push(
            cx.subscribe_in(&canvas, window, |view, _, told: &Told, window, cx| {
                view.hear(told, window, cx)
            }),
        );
        self.canvas = Some(canvas.clone());
        Some(canvas)
    }

    /// What floats over the graph's top left: the steps to add, and what lays them out neatly.
    fn tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let adding = self
            .menu
            .as_ref()
            .filter(|menu| matches!(menu.about, About::Adds));
        let open = adding.is_some();
        let add = Button::new("add-step", "Add step")
            .leading(icon("plus", 15.))
            .floats()
            .on_click(cx.listener(move |view, _, window, cx| match open {
                true => view.close_menu(cx),
                false => view.open_menu(About::Adds, None, window, cx),
            }));
        let editor = self.editor.clone();
        let arrange = Button::new("arrange", "Arrange")
            .leading(icon("wand-sparkles", 15.))
            .hint("Arrange the steps neatly")
            .floats()
            .on_click(move |_, _, cx| editor.update(cx, |editor, cx| editor.arrange(cx)));
        let steps = adding.map(|menu| self.menu(menu, cx));
        // The graph beneath them hears nothing of what is pressed here.
        div()
            .absolute()
            .occlude()
            .top(px(10.))
            .left(px(10.))
            .flex()
            .gap(px(6.))
            .child(div().relative().child(add).children(steps))
            .child(arrange)
            .into_any_element()
    }

    // ---- Runs ----------------------------------------------------------------------------------

    /// Starts a run of what is saved: at once where there is nothing to choose, one trigger without
    /// inputs and one computer to run on, or as a dialog asks.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = self.editor.update(cx, |editor, cx| editor.save(cx));
        cx.spawn_in(window, async move |view, cx| {
            saved.await;
            let _ = view.update_in(cx, |view, window, cx| view.start_saved(window, cx));
        })
        .detach();
    }

    fn start_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.editor.read(cx).draft().cloned() else {
            return;
        };
        let mut starts = draft.graph.nodes.iter().filter(|node| node.kind == "start");
        let only = starts.next().filter(|_| starts.next().is_none());
        let only = only.filter(|node| config::<StartConfig>(node, "start").inputs.is_empty());
        let id = self.editor.read(cx).id().clone();
        let driver = DriverChoice {
            preferred: pickers::here(cx).to_string(),
            elsewhere: draft.elsewhere,
            continue_on: draft.continue_on.clone(),
        };
        let Some(only) = only.filter(|_| pickers::drivers(cx).len() <= 1) else {
            let this = cx.weak_entity();
            let done = move |cx: &mut App| {
                let _ = this.update(cx, |view: &mut Self, cx| {
                    view.starting = None;
                    cx.notify();
                });
            };
            self.starting = Some(cx.new(|cx| Start::new(&id, draft, driver, done, window, cx)));
            return cx.notify();
        };
        let start = StartRun {
            workflow: id.clone(),
            inputs: BTreeMap::new(),
            driver: Some(driver),
            trigger: Some(only.id.clone()),
        };
        self.editor.update(cx, |editor, cx| editor.tell(None, cx));
        let flows = cx.model().flows.clone();
        let started = flows.update(cx, |flows, cx| flows.start_run(start, cx));
        cx.spawn(async move |view, cx| {
            let started = started.await;
            let _ = view.update(cx, |view, cx| match started {
                Ok(run) => going::show_run(&id, Some(run), cx),
                Err(error) => {
                    let editor = view.editor.clone();
                    editor.update(cx, |editor, cx| editor.tell(Some(error.into()), cx));
                }
            });
        })
        .detach();
    }

    // ---- The page ------------------------------------------------------------------------------

    fn header(&self, room: &Room, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let editor = self.editor.read(cx);
        let id = editor.id().clone();
        let name = editor
            .draft()
            .map(|draft| draft.name.clone())
            .unwrap_or_default();
        let steps = editor.draft().map_or(0, |draft| draft.graph.nodes.len());
        let blocking: Vec<String> = editor
            .blocking()
            .map(|issue| issue.message.clone())
            .collect();
        let (paused, saving) = (editor.is_paused(), editor.is_saving());
        let settings_open = editor.shows_settings();
        let mut words = format!("{steps} {}", if steps == 1 { "step" } else { "steps" });
        if paused {
            words.push_str(" · Automatic runs off");
        }
        if saving {
            words.push_str(" · Saving…");
        }
        let mut said = line(words.clone(), &look).child(words);
        if !blocking.is_empty() {
            said = said.child(" · ").child(self.issues(&blocking, window, cx));
        }
        let run = tool("run", "Run", "play", Kind::Primary, room).disabled(!blocking.is_empty());
        let run = match blocking.is_empty() {
            true => run,
            false => run.hint("Fix what the steps show first"),
        };
        let run = run.on_click(cx.listener(|view, _, window, cx| view.start(window, cx)));
        let mut tools = vec![run.into_any_element()];
        tools.extend(run_picker(&id, None, window, cx));
        let editor = self.editor.clone();
        let opens = Button::icon("settings", icon("settings-2", 16.), "Workflow settings")
            .pressed(settings_open)
            .accent()
            .on_click(move |_, _, cx| {
                editor.update(cx, |editor, cx| editor.show_settings(!settings_open, cx));
            });
        tools.push(opens.into_any_element());
        tools.extend(chat_tool(&id, self.lies, room));
        let name = self.name(name.into(), window, cx);
        header(
            mark("workflow", &look),
            name,
            Some(said.into_any_element()),
            tools,
            &look,
        )
        .into_any_element()
    }

    /// What keeps the workflow from running, which its settings list.
    fn issues(
        &self,
        blocking: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let held = Held::new("issues", None, true, window, cx);
        let editor = self.editor.clone();
        let words = format!("{} to fix", blocking.len());
        let said = format!("{words}: {}", blocking.join(", "));
        let words = div().child(words);
        let button = div()
            .id(held.id.clone())
            .touches(&held.touch)
            .track_focus(&held.focus)
            .role(Role::Button)
            .aria_label(said)
            .flex()
            .items_center()
            .gap(px(4.))
            .text_color(look.danger)
            .cursor_pointer()
            .hint(blocking.join("\n"))
            .on_click(move |_, _, cx| {
                editor.update(cx, |editor, cx| editor.show_settings(true, cx))
            })
            .child(icon("circle-alert", 13.).color(look.danger))
            .child(if held.hovered() {
                words.underline()
            } else {
                words
            });
        ringed(button, &held, px(0.)).into_any_element()
    }

    /// The workflow's name, a field without a box until it is used (`.title-input`).
    fn name(&self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let id: ElementId = "workflow-name".into();
        let editor = self.editor.clone();
        let text = follow_line(
            &id,
            "Workflow name",
            &name,
            move |typed, _, cx| {
                let named = if typed.is_empty() { "Workflow" } else { typed };
                let named = named.to_owned();
                editor.update(cx, |editor, cx| editor.edit(|draft| draft.name = named, cx));
            },
            window,
            cx,
        );
        let touched = touch(&id, window, cx);
        let focus = text.focus_handle(cx);
        let focused = focus.is_focused(window);
        let border = match (focused, touched.read(cx).hovered) {
            (true, _) => look.accent_border,
            (false, true) => look.border,
            (false, false) => look.border.opacity(0.),
        };
        let typed = editing_cut(&text, look.text_lg, look.text, window, cx)
            .weight(600.)
            .font_features(look.interface.spaced(look.tracking_tight));
        let field = div()
            .id(id.clone())
            .touches(&touched)
            .flex()
            .w_full()
            .max_w(look.text_px(480.))
            .ml(px(-7.))
            .px(px(6.))
            .py(px(2.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_md)
            .lined(look.text_lg, 1.45, &look)
            .cursor_text()
            .on_click(move |_, window, cx| focus.focus(window, cx))
            .child(typed);
        let glow = if focused { 1. } else { 0. };
        glowing(&id, field, glow, look.radius_md).into_any_element()
    }

    /// What lies at the right of the graph `canvas` shows: the settings of the step chosen, or of the
    /// workflow.
    fn side(&mut self, canvas: &Entity<Canvas>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.editor.clone();
        let (step, shown) = {
            let editor = editor.read(cx);
            (editor.step().is_some(), editor.shows_settings())
        };
        if step {
            self.settings = None;
            let inspector = self
                .inspector
                .get_or_insert_with(|| cx.new(|cx| Inspector::new(&editor, cx)));
            return Some(stays(inspector, canvas, cx).into_any_element());
        }
        self.inspector = None;
        if !shown {
            self.settings = None;
            return None;
        }
        let this = cx.weak_entity();
        let settings = self.settings.get_or_insert_with(|| {
            let deletes = move |cx: &mut App| {
                let _ = this.update(cx, |view, cx| view.ask_to_delete(cx));
            };
            cx.new(|cx| Settings::new(&editor, deletes, cx))
        });
        Some(stays(settings, canvas, cx).into_any_element())
    }

    fn ask_to_delete(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let Some(draft) = editor.draft() else { return };
        let assistant = draft.assistant.as_ref();
        let doomed = Doomed::Workflow {
            chat: assistant.map(|chat| chat.conversation_id.clone().into()),
        };
        let (id, title) = (editor.id().clone(), draft.name.clone().into());
        let this = cx.weak_entity();
        let close = move |cx: &mut App| {
            let _ = this.update(cx, |view: &mut Self, cx| {
                view.deleting = None;
                cx.notify();
            });
        };
        self.deleting = Some(cx.new(|_| Deletes::new(id, title, doomed, None, close)));
        cx.notify();
    }

    fn lay(
        &mut self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let room = Room::of(size.width, self.lies.open, &look);
        let header = self.header(&room, window, cx);
        let said = self.editor.read(cx).error().cloned();
        let said = said.or_else(|| cx.model().flows.read(cx).trouble().cloned());
        let mut body = div().relative().flex().flex_1().min_h(px(0.));
        let Some(canvas) = self.canvas(window, cx) else {
            return page("Workflow", self.lies.open)
                .child(title("Workflow", &look))
                .into_any_element();
        };
        let graph = div()
            .relative()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .child(canvas.clone())
            .child(self.tools(cx));
        body = body.child(graph);
        if let Some(side) = self.side(&canvas, cx) {
            body = beside(body, side, &self.side.clone(), &room, true, cx);
        }
        let pressed = self
            .menu
            .as_ref()
            .filter(|menu| !matches!(menu.about, About::Adds));
        let pressed = pressed.map(|menu| self.menu(menu, cx));
        let draft = self.editor.read(cx).draft();
        let name = draft.map(|draft| draft.name.clone()).unwrap_or_default();
        let page = page(name, self.lies.open)
            .child(header)
            .children(said.map(|said| trouble(said, cx)))
            .child(body)
            .children(pressed)
            .children(self.starting.clone())
            .children(self.deleting.clone());
        measured("workflow", page).into_any_element()
    }
}

impl Render for EditorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        within(move |size, window, cx| this.update(cx, |view, cx| view.lay(size, window, cx)))
    }
}
