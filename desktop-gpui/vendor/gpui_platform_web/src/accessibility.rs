//! A thin browser adapter for the AccessKit tree already built by GPUI.
//!
//! The canvas remains the only pointer target. Each semantic node occupies
//! its clipped canvas rectangle so touch exploration and browser zoom work.
//! Keep elements stable as the app paints, and reconcile only visible nodes.
//! Never copy editable values, editor text runs or implementation IDs into
//! element text. The only editor in the DOM is GPUI's existing IME receiver.

use crate::{events::EventListenerHandle, window::WebWindowInner};
use gpui::{
    A11yCallbacks,
    accesskit::{
        Action, ActionRequest, AriaCurrent, HasPopup, Live, Node, NodeId, Orientation, Rect, Role,
        Toggled, TreeId, TreeUpdate,
    },
};
use gpui_util::collections::FxHashMap;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Element, Event, HtmlElement, KeyboardEvent};

#[path = "accessibility_values.rs"]
mod values;

const ID: &str = "data-gpui-node";

fn aria_role(role: Role) -> Option<&'static str> {
    use Role::*;
    Some(match role {
        Alert => "alert",
        AlertDialog => "alertdialog",
        Application => "application",
        Article => "article",
        Button | DefaultButton | DisclosureTriangle => "button",
        CheckBox => "checkbox",
        ColumnHeader => "columnheader",
        ComboBox | EditableComboBox => "combobox",
        Dialog => "dialog",
        Document => "document",
        Form => "form",
        Grid => "grid",
        GridCell | Cell => "gridcell",
        Heading => "heading",
        Image => "img",
        Link => "link",
        List => "list",
        ListBox => "listbox",
        ListBoxOption | MenuListOption => "option",
        ListItem => "listitem",
        Log => "log",
        Main => "main",
        Menu => "menu",
        MenuItem => "menuitem",
        MenuItemRadio => "menuitemradio",
        MenuItemCheckBox => "menuitemcheckbox",
        Meter => "meter",
        Navigation => "navigation",
        ProgressIndicator => "progressbar",
        RadioButton => "radio",
        RadioGroup => "radiogroup",
        Region => "region",
        Row => "row",
        RowHeader => "rowheader",
        SearchInput => "searchbox",
        Slider => "slider",
        SpinButton | NumberInput => "spinbutton",
        Splitter => "separator",
        Status => "status",
        Switch => "switch",
        Tab => "tab",
        TabList => "tablist",
        TabPanel => "tabpanel",
        Table => "table",
        Timer => "timer",
        Toolbar => "toolbar",
        Tooltip => "tooltip",
        Tree => "tree",
        TreeItem => "treeitem",
        Label | TextRun | Paragraph => return None,
        role if editor(role) => "textbox",
        _ => "group",
    })
}

fn editor(role: Role) -> bool {
    use Role::*;
    matches!(
        role,
        TextInput
            | MultilineTextInput
            | PasswordInput
            | EditableComboBox
            | NumberInput
            | SearchInput
            | EmailInput
            | PhoneNumberInput
            | UrlInput
            | DateInput
            | MonthInput
            | DateTimeInput
            | TimeInput
            | WeekInput
    )
}

fn modal(role: Role) -> bool {
    matches!(role, Role::Dialog | Role::AlertDialog)
}

fn interactive(node: &Node) -> bool {
    node.supports_action(Action::Click) || node.supports_action(Action::Focus)
}

fn boolean(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}

fn attribute(el: &Element, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        el.set_attribute(key, value).ok();
    } else {
        el.remove_attribute(key).ok();
    }
}

fn write_semantics(el: &Element, node: &Node) {
    let role = node.role();
    let aria = aria_role(role);
    attribute(el, "aria-live", values::live(node));
    attribute(el, "aria-atomic", node.is_live_atomic().then_some("true"));
    attribute(el, "role", aria);
    attribute(el, "tabindex", interactive(node).then_some("-1"));
    attribute(el, "aria-label", node.label());
    attribute(el, "aria-description", values::description(node).as_deref());
    attribute(el, "aria-keyshortcuts", node.keyboard_shortcut());
    attribute(el, "aria-haspopup", values::popup(node));
    attribute(el, "aria-placeholder", node.placeholder());
    attribute(el, "aria-expanded", node.is_expanded().map(boolean));
    attribute(el, "aria-selected", node.is_selected().map(boolean));
    attribute(
        el,
        "aria-current",
        node.aria_current().map(|v| match v {
            AriaCurrent::False => "false",
            AriaCurrent::True => "true",
            AriaCurrent::Page => "page",
            AriaCurrent::Step => "step",
            AriaCurrent::Location => "location",
            AriaCurrent::Date => "date",
            AriaCurrent::Time => "time",
        }),
    );
    attribute(
        el,
        "aria-multiline",
        (role == Role::MultilineTextInput).then_some("true"),
    );
    attribute(el, "aria-readonly", node.is_read_only().then_some("true"));
    let disabled =
        node.is_disabled() || (role == Role::Button && !node.supports_action(Action::Click));
    attribute(el, "aria-disabled", disabled.then_some("true"));
    let checked = node.toggled().map(|v| match v {
        Toggled::True => "true",
        Toggled::False => "false",
        Toggled::Mixed => "mixed",
    });
    attribute(el, "aria-checked", checked.filter(|_| role != Role::Button));
    attribute(el, "aria-pressed", checked.filter(|_| role == Role::Button));
    attribute(
        el,
        "aria-orientation",
        node.orientation().map(|axis| match axis {
            Orientation::Vertical => "vertical",
            Orientation::Horizontal => "horizontal",
        }),
    );
    for (key, value) in [
        ("aria-level", node.level()),
        ("aria-posinset", node.position_in_set()),
        ("aria-setsize", node.size_of_set()),
        ("aria-rowcount", node.row_count()),
        ("aria-colcount", node.column_count()),
        ("aria-rowindex", node.row_index().map(|index| index + 1)),
        ("aria-colindex", node.column_index().map(|index| index + 1)),
    ] {
        attribute(el, key, value.map(|v| v.to_string()).as_deref());
    }
    for (key, value) in [
        ("aria-valuemin", node.min_numeric_value()),
        ("aria-valuemax", node.max_numeric_value()),
        ("aria-valuenow", node.numeric_value()),
    ] {
        attribute(el, key, value.map(|v| v.to_string()).as_deref());
    }
    attribute(
        el,
        "aria-valuetext",
        node.value().filter(|_| node.numeric_value().is_some()),
    );
    if aria.is_none() {
        // Only actual label and document children, never editor values.
        el.set_text_content(node.value().or_else(|| node.label()));
    }
}

fn visible(node: &Node, viewport: Rect, scale: f64) -> Option<Rect> {
    if node.is_hidden() {
        return None;
    }
    let b = node.bounds()?;
    let rect = Rect::new(
        (b.x0 / scale).max(viewport.x0),
        (b.y0 / scale).max(viewport.y0),
        (b.x1 / scale).min(viewport.x1),
        (b.y1 / scale).min(viewport.y1),
    );
    (rect.x1 > rect.x0 && rect.y1 > rect.y0).then_some(rect)
}

fn place(el: &Element, b: Rect) {
    el.set_attribute(
        "style",
        &format!(
            "position:fixed;left:{}px;top:{}px;width:{}px;height:{}px;white-space:pre;overflow:hidden",
            b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0
        ),
    )
    .ok();
}

struct Item {
    element: HtmlElement,
    node: Node,
    bounds: Rect,
}

#[derive(Default)]
struct Cache {
    elements: FxHashMap<NodeId, Item>,
    order: Vec<(Option<NodeId>, NodeId)>,
    // Track the receiver separately so re-paints never restart a composing IME.
    editing: Option<NodeId>,
    modal: Option<(NodeId, bool)>,
}

// GPUI sends a full tree on every active frame. Walk it in reading order,
// pruning hidden subtrees, clipping to the sampled visual viewport, and
// dropping everything behind the topmost modal. Deferred popovers emitted
// after a modal remain reachable.
type Visible = (Option<NodeId>, NodeId, Node, Rect);

fn collect(update: TreeUpdate, viewport: Rect, scale: f64) -> Vec<Visible> {
    let mut rows = Vec::new();
    let Some(tree) = update.tree else { return rows };
    let mut nodes: FxHashMap<_, _> = update.nodes.into_iter().collect();
    let mut todo = vec![(None, tree.root)];
    while let Some((parent, id)) = todo.pop() {
        let Some(mut node) = nodes.remove(&id) else {
            continue;
        };
        if id == tree.root {
            todo.extend(node.children().iter().rev().map(|&child| (None, child)));
            continue;
        }
        let Some(bounds) = visible(&node, viewport, scale) else {
            continue;
        };
        let role = node.role();
        if modal(role) {
            rows.clear();
        }
        if editor(role) {
            // This also protects a password field in its temporary reveal state.
            node.clear_value();
            node.clear_text_selection();
        } else {
            todo.extend(node.children().iter().rev().map(|&child| (Some(id), child)));
        }
        node.clear_children();
        node.clear_bounds();
        if role == Role::TextRun {
            // DOM text carries its own reading order and character geometry.
            // Don't retain AccessKit's per-character geometry in the cache.
            let mut run = Node::new(role);
            run.set_value(node.value().unwrap_or_default());
            node = run;
        }
        rows.push((if modal(role) { None } else { parent }, id, node, bounds));
    }
    rows
}

impl Cache {
    fn reconcile(
        &mut self,
        document: &web_sys::Document,
        root: &Element,
        rows: Vec<Visible>,
    ) -> Result<(), JsValue> {
        let mut old = std::mem::take(&mut self.elements);
        let mut order = Vec::with_capacity(rows.len());
        for (parent, id, node, bounds) in rows {
            let parent = parent.filter(|id| self.elements.contains_key(id));
            order.push((parent, id));
            let item = match old.remove(&id) {
                Some(mut item) if item.node.role() == node.role() => {
                    if item.bounds != bounds {
                        place(&item.element, bounds);
                        item.bounds = bounds;
                    }
                    if item.node != node {
                        write_semantics(&item.element, &node);
                        item.node = node;
                    }
                    item
                }
                other => {
                    if let Some(old) = other {
                        old.element.remove();
                        self.order.clear();
                    }
                    let element: HtmlElement = document.create_element("div")?.dyn_into()?;
                    element.set_attribute(ID, &id.0.to_string())?;
                    place(&element, bounds);
                    write_semantics(&element, &node);
                    Item {
                        element,
                        node,
                        bounds,
                    }
                }
            };
            self.elements.insert(id, item);
        }
        for item in old.into_values() {
            item.element.remove();
        }
        if self.order != order {
            let mut previous: FxHashMap<Option<NodeId>, &HtmlElement> = FxHashMap::default();
            for &(parent_id, id) in &order {
                let parent: &Element = match parent_id {
                    Some(id) => &self.elements[&id].element,
                    None => root,
                };
                let element = &self.elements[&id].element;
                let next = match previous.insert(parent_id, element) {
                    Some(left) => left.next_sibling(),
                    None => parent.first_child(),
                };
                if !element.is_same_node(next.as_ref()) {
                    parent.insert_before(element, next.as_ref())?;
                }
            }
            self.order = order;
        }
        // A document viewer may host an independently titled, sandboxed
        // sibling frame. Keep it in the browser's accessibility tree. Covered
        // canvas content was already removed by collect(). Never enter frames.
        let modal = self.order.first().and_then(|&(_, id)| {
            let item = &self.elements[&id];
            (modal(item.node.role()) || item.node.is_modal()).then(|| {
                let alone = matches!(document.query_selector("iframe"), Ok(None));
                (id, alone)
            })
        });
        if modal != self.modal {
            if let Some((id, alone)) = modal {
                attribute(
                    &self.elements[&id].element,
                    "aria-modal",
                    alone.then_some("true"),
                );
            }
            self.modal = modal;
        }
        Ok(())
    }
}

struct Bridge {
    root: HtmlElement,
    document: web_sys::Document,
    callbacks: A11yCallbacks,
    cache: RefCell<Cache>,
    // Mouse/touch editing keeps GPUI's normal keyboard receiver. A user who
    // visits a semantic control or uses Tab follows the real GPUI focus.
    tracking: Cell<bool>,
    pending_focus: Cell<Option<NodeId>>,
    updating: Cell<bool>,
}

impl Bridge {
    fn clear(&self, window: &WebWindowInner) {
        self.root.set_text_content(None);
        self.cache.replace(Cache::default());
        self.tracking.set(false);
        self.pending_focus.set(None);
        let ime: &Element = window.ime_mirror.event_target().unchecked_ref();
        attribute(ime, "aria-label", Some("Agent Studio keyboard"));
        attribute(ime, "aria-multiline", None);
    }

    fn handle(&self, event: Event) {
        if self.updating.get() {
            return;
        }
        let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
            return;
        };
        let Some(id) = target
            .get_attribute(ID)
            .and_then(|v| v.parse().ok())
            .map(NodeId)
        else {
            return;
        };
        let cache = self.cache.borrow();
        let Some(item) = cache.elements.get(&id) else {
            return;
        };
        if !item.element.is_same_node(Some(&target)) || item.node.is_disabled() {
            return;
        }
        let editable = editor(item.node.role());
        // The GPUI focus request goes through the asynchronous AccessKit
        // queue. An older frame can arrive between DOM focus and the next
        // keydown. Do not steal that key for the previously focused button.
        self.pending_focus
            .set((event.type_() == "focusin" && interactive(&item.node)).then_some(id));
        let action = match event.type_().as_str() {
            "focusin" => Action::Focus,
            "click" if editable => Action::Focus,
            "click" => Action::Click,
            "keydown" if !editable => {
                let key: &KeyboardEvent = event.unchecked_ref();
                if key.is_composing()
                    || key.alt_key()
                    || key.ctrl_key()
                    || key.meta_key()
                    || !matches!(key.key().as_str(), " " | "Enter")
                {
                    return;
                }
                Action::Click
            }
            _ => return,
        };
        if !item.node.supports_action(action) {
            return;
        }
        if action == Action::Click || event.type_() == "click" {
            event.prevent_default();
            event.stop_immediate_propagation();
        }
        self.tracking.set(true);
        (self.callbacks.action)(ActionRequest {
            target_node: id,
            action,
            target_tree: TreeId::ROOT,
            data: None,
        });
    }

    fn update(&self, update: TreeUpdate, window: &WebWindowInner) -> Result<(), JsValue> {
        let viewport = window.viewport.borrow().visible_bounds;
        let viewport = Rect::new(
            f32::from(viewport.left()) as f64,
            f32::from(viewport.top()) as f64,
            f32::from(viewport.right()) as f64,
            f32::from(viewport.bottom()) as f64,
        );
        let scale = window.state.borrow().scale_factor as f64;
        let focus = update.focus;
        let rows = collect(update, viewport, scale);
        let mut cache = self.cache.borrow_mut();
        cache.reconcile(&self.document, &self.root, rows)?;

        let active = cache.elements.get(&focus);
        let editor = active.filter(|item| editor(item.node.role()));
        let ime: &Element = window.ime_mirror.event_target().unchecked_ref();
        if self.tracking.get() && window.state.borrow().is_active {
            let focused = self.document.active_element();
            if focused.as_ref().is_some_and(|el| el.tag_name() == "IFRAME") {
                self.tracking.set(false);
            } else if self.pending_focus.get().is_some_and(|id| {
                id != focus
                    && cache.elements.get(&id).is_some_and(|node| {
                        !node.node.is_disabled() && focused.as_ref() == Some(node.element.as_ref())
                    })
            }) {
                // Still on the requested semantic node. Reconcile labels and
                // the keyboard receiver below even while its focus is pending.
            } else if editor.is_some() || active.is_none() {
                if !window.ime_mirror.is_focused() {
                    window.ime_mirror.focus();
                }
            } else if let Some(item) = active
                && interactive(&item.node)
                && focused.as_ref() != Some(item.element.as_ref())
            {
                let options = web_sys::FocusOptions::new();
                options.set_prevent_scroll(true);
                item.element.focus_with_options(&options).ok();
            }
        }
        if self
            .pending_focus
            .get()
            .is_some_and(|id| id == focus || !cache.elements.contains_key(&id))
        {
            self.pending_focus.set(None);
        }
        let editing = editor
            .filter(|_| window.ime_mirror.is_focused())
            .map(|_| focus);
        if editing != cache.editing {
            if let Some(old) = cache.editing.and_then(|id| cache.elements.get(&id)) {
                attribute(&old.element, "aria-hidden", None);
            }
            let item = editing.and_then(|id| cache.elements.get(&id));
            if let Some(item) = item {
                attribute(&item.element, "aria-hidden", Some("true"));
            }
            let label = item.and_then(|item| item.node.label().or_else(|| item.node.placeholder()));
            attribute(
                ime,
                "aria-label",
                Some(label.unwrap_or("Agent Studio keyboard")),
            );
            attribute(
                ime,
                "aria-multiline",
                item.map(|item| boolean(item.node.role() == Role::MultilineTextInput)),
            );
            cache.editing = editing;
        }
        Ok(())
    }
}

/// Mounted only for the lifetime of this platform window.
pub(crate) struct BrowserTree {
    bridge: Rc<Bridge>,
    _listeners: Vec<EventListenerHandle>,
}

impl BrowserTree {
    pub(crate) fn attach(
        window: &Rc<WebWindowInner>,
        callbacks: A11yCallbacks,
    ) -> Result<Self, JsValue> {
        let document = window.browser_window.document().ok_or(JsValue::NULL)?;
        let root: HtmlElement = document.create_element("div")?.dyn_into()?;
        root.set_id("gpui-accessibility");
        // Opacity preserves the accessibility tree. No layout participation,
        // hit testing, input interception or second rendering of the app.
        root.set_attribute(
            "style",
            "position:fixed;inset:0;overflow:hidden;opacity:0;pointer-events:none;user-select:none",
        )?;
        document.body().ok_or(JsValue::NULL)?.append_child(&root)?;
        (callbacks.activation)();
        let bridge = Rc::new(Bridge {
            root,
            document,
            callbacks,
            cache: RefCell::new(Cache::default()),
            tracking: Cell::new(false),
            pending_focus: Cell::new(None),
            updating: Cell::new(false),
        });
        let target = bridge.root.as_ref();
        let mut listeners = Vec::new();
        for ty in ["focusin", "click", "keydown"] {
            let bridge = bridge.clone();
            listeners.push(EventListenerHandle::add(target, ty, move |event| {
                bridge.handle(event.unchecked_into())
            }));
        }
        listeners.push(EventListenerHandle::add(
            window.ime_mirror.event_target(),
            "keydown",
            {
                let bridge = bridge.clone();
                move |event| {
                    if event.unchecked_ref::<KeyboardEvent>().key() == "Tab" {
                        bridge.tracking.set(true);
                    }
                }
            },
        ));
        listeners.push(EventListenerHandle::add(
            window.canvas.as_ref(),
            "pointerdown",
            {
                let bridge = bridge.clone();
                let weak = Rc::downgrade(window);
                move |event| {
                    // A keyboard user can switch to a finger and remove the
                    // very semantic control that was receiving hardware keys.
                    // Recover the IME receiver before that happens, without
                    // asking for a software keyboard on a pan or moving GPUI
                    // focus. A tap on an input still summons it on pointerup.
                    bridge.pending_focus.set(None);
                    if bridge.tracking.replace(false)
                        && event
                            .unchecked_ref::<web_sys::PointerEvent>()
                            .pointer_type()
                            == "touch"
                        && let Some(window) = weak.upgrade()
                        && !window.is_composing.get()
                        && bridge
                            .document
                            .active_element()
                            .is_some_and(|el| bridge.root.contains(Some(&el)))
                    {
                        if window.touch_input && window.ime_mirror.virtual_keyboard_enabled() {
                            window.set_virtual_keyboard_enabled(false);
                        }
                        window.focus_ime_mirror();
                    }
                }
            },
        ));
        // A suspended tab may lose its verified binding before it paints the
        // next frame. Retire its document tree as soon as it goes offscreen.
        listeners.push(EventListenerHandle::add(
            bridge.document.as_ref(),
            "visibilitychange",
            {
                let window = Rc::downgrade(window);
                let bridge = bridge.clone();
                move |_| {
                    if let Some(window) = window.upgrade() {
                        if window.state.borrow().visibility.is_visible() {
                            (bridge.callbacks.activation)();
                            crate::ime_mirror::ImeMirror::schedule_sync(&window);
                        } else {
                            bridge.clear(&window);
                            if !window.is_composing.get() {
                                window.ime_mirror.retire();
                            }
                        }
                    }
                }
            },
        ));
        // Arrow keys, Tab, Escape and shortcuts take the exact same GPUI path
        // as when the keyboard receiver has focus.
        listeners.push(window.register_key_down(target));
        listeners.push(window.register_key_up(target));
        Ok(Self {
            bridge,
            _listeners: listeners,
        })
    }

    pub(crate) fn update(&self, update: TreeUpdate, window: &WebWindowInner) {
        if !window.state.borrow().visibility.is_visible() {
            return;
        }
        self.bridge.updating.set(true);
        if self.bridge.update(update, window).is_err() {
            // Fail closed on DOM errors. Never leave a stale workspace tree.
            self.bridge.clear(window);
            log::error!("Cannot update the browser accessibility tree");
        }
        self.bridge.updating.set(false);
    }
}

impl Drop for BrowserTree {
    fn drop(&mut self) {
        self.bridge.root.remove();
        (self.bridge.callbacks.deactivation)();
    }
}
