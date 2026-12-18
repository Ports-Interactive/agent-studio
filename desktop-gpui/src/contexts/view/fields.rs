use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Field {
    Find,
    Install,
    Budget,
    Directories,
    Urls,
    Roots,
    Name,
    Endpoint,
    Args,
    Definitions,
    Callback,
}
impl Field {
    fn rows(self) -> Option<usize> {
        match self {
            Self::Directories | Self::Urls | Self::Roots => Some(3),
            Self::Args => Some(2),
            Self::Definitions => Some(5),
            _ => None,
        }
    }
    fn placeholder(self, stdio: bool) -> &'static str {
        match self {
            Self::Find => "Filter by name, path, or scope…",
            Self::Install => "plugin@configured-source",
            Self::Endpoint if stdio => "npx",
            Self::Endpoint => "https://example.com/mcp",
            Self::Args => r#"["-y", "my-mcp-server"]"#,
            Self::Urls => "https://example.com/plugin.zip",
            _ => "",
        }
    }
    pub fn label(self, stdio: bool) -> &'static str {
        match self {
            Self::Find => "Filter context sources",
            Self::Install => "Plugin identifier",
            Self::Budget => "Evaluation budget (USD)",
            Self::Directories => "Plugin directories or zip files",
            Self::Urls => "Plugin zip URLs",
            Self::Roots => "Additional skill directories",
            Self::Name => "Server name",
            Self::Endpoint if stdio => "Command",
            Self::Endpoint => "Server URL",
            Self::Args => "Arguments (JSON array)",
            Self::Definitions => "Server definitions (JSON)",
            Self::Callback => "Paste the full redirect URL",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Find => "find",
            Self::Install => "plugin-id",
            Self::Budget => "budget",
            Self::Directories => "directories",
            Self::Urls => "urls",
            Self::Roots => "roots",
            Self::Name => "name",
            Self::Endpoint => "endpoint",
            Self::Args => "args",
            Self::Definitions => "definitions",
            Self::Callback => "callback",
        }
    }
}

enum Editor {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}
#[derive(Default)]
pub(super) struct Editors {
    items: HashMap<Field, Editor>,
    pub picker: Option<Entity<Picker>>,
    pub transport: String,
}
impl Editors {
    pub fn for_tab(
        tab: Option<Tab>,
        provider: Provider,
        w: &mut Window,
        cx: &mut Context<Contexts>,
    ) -> Self {
        let mut editors = Self::default();
        let Some(tab) = tab else { return editors };
        if tab != Tab::Native {
            editors.replace(Field::Find, String::new(), w, cx)
        }
        if provider == Provider::Gemini {
            return editors;
        }
        if tab == Tab::Plugins {
            editors.replace(Field::Install, String::new(), w, cx);
            editors.replace(Field::Budget, "1".into(), w, cx);
            for field in [Field::Directories, Field::Urls, Field::Roots] {
                editors.replace(field, String::new(), w, cx);
            }
        } else if tab == Tab::Mcps {
            editors.transport = "http".into();
            for field in [Field::Name, Field::Endpoint, Field::Args, Field::Callback] {
                editors.replace(field, String::new(), w, cx);
            }
            editors.replace(Field::Definitions, "{}".into(), w, cx);
            let picker = cx.new(|cx| {
                let mut p = Picker::new("Server transport", w, cx)
                    .field(true)
                    .searchable(false);
                let mut items = vec![Choice::new("http", "HTTP")];
                if provider == Provider::Claude {
                    items.push(Choice::new("sse", "SSE"));
                }
                items.push(Choice::new("stdio", "Local command (stdio)"));
                p.set_options(items, "http", cx);
                p
            });
            cx.subscribe_in(&picker, w, |s, p, ev: &Picked, w, cx| {
                if s.editors.picker.as_ref() == Some(p) && s.editors.transport != ev.id.as_ref() {
                    s.editors.transport = ev.id.to_string();
                    let value = s.editors.value(Field::Endpoint, cx).into();
                    s.editors.replace(Field::Endpoint, value, w, cx);
                    cx.notify()
                }
            })
            .detach();
            editors.picker = Some(picker);
        }
        editors
    }
    pub fn stdio(&self) -> bool {
        self.transport == "stdio"
    }
    pub fn value(&self, field: Field, cx: &App) -> SharedString {
        match self.items.get(&field) {
            Some(Editor::Line(input)) => input.read(cx).value(),
            Some(Editor::Area(input)) => input.read(cx).value(),
            None => SharedString::default(),
        }
    }
    /// Replacing the entity also drops its undo history. Never clear a
    /// callback by setting its text to "" on a reusable field.
    pub fn replace(
        &mut self,
        field: Field,
        value: String,
        w: &mut Window,
        cx: &mut Context<Contexts>,
    ) {
        let placeholder = field.placeholder(self.stdio());
        let state = if let Some(rows) = field.rows() {
            let editor = cx.new(|cx| {
                TextareaState::new(w, cx)
                    .rows(rows)
                    .submit_on_enter(false)
                    .placeholder(placeholder)
                    .default_value(value)
            });
            Editor::Area(editor)
        } else {
            let input = cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder(placeholder)
                    .masked(field == Field::Callback)
                    .default_value(value)
            });
            cx.subscribe_in(&input,w,move|s,editor,event:&InputEvent,w,cx|{
                if !matches!(s.editors.items.get(&field),Some(Editor::Line(current)) if current==editor){return}
                match event{
                    InputEvent::Change=>{
                        if field==Field::Find {
                            s.query=editor.read(cx).value().to_lowercase();
                            if !s.single_scroll(w){s.scroll.set_offset(Point::default());}
                        }
                        cx.notify()
                    }
                    InputEvent::PressEnter{..} if !editor.read(cx).is_composing()=>{
                        match field{
                            Field::Install=>s.install(w,cx),
                            Field::Callback=>s.submit_callback(w,cx),
                            Field::Name|Field::Endpoint if s.state.servers.adding=>s.add_server(w,cx),
                            _=>{}
                        }
                    }
                    _=>{}
                }
            }).detach();
            Editor::Line(input)
        };
        self.items.insert(field, state);
    }
}
impl Contexts {
    pub(super) fn field(&self, key: Field, locked: bool, _cx: &Context<Self>) -> Div {
        let p = palette();
        let name = key.label(self.editors.stdio());
        let size = ControlSize::Size(ui_px(if touch_controls() { 16. } else { 13. }));
        let mut holder = col()
            .relative()
            .min_w_0()
            .w_full()
            .border_1()
            .rounded(radius(7.))
            .border_color(rgba(token_rgba("border-strong")))
            .bg(rgba(token_rgba("input-bg")))
            .px(zoom_px(10.))
            .py(zoom_px(5.))
            .justify_center()
            .min_h(control_px(if touch_controls() { 41. } else { 37. }))
            .children(self.at(key.id()));
        if let Some(edit) = self.editors.items.get(&key) {
            let element = match edit {
                Editor::Line(input) => Input::new(input)
                    .appearance(false)
                    .bordered(false)
                    .with_size(size)
                    .disabled(locked)
                    .aria_label(name)
                    .into_any_element(),
                Editor::Area(input) => Textarea::new(input)
                    .appearance(false)
                    .bordered(false)
                    .with_size(size)
                    .disabled(locked)
                    .aria_label(name)
                    .into_any_element(),
            };
            holder = holder
                .in_focus(|s| s.border_color(rgb(p.accent)))
                .child(element);
        }
        if key == Field::Find {
            return holder.flex_1();
        }
        col()
            .flex_none()
            .min_w_0()
            .w_full()
            .gap(zoom_px(6.))
            .my(zoom_px(5.))
            .child(label(name, 12., p.sub).font_weight(FontWeight::MEDIUM))
            .child(holder)
    }
}
