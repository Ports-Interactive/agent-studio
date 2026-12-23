//! An artifact's viewer (ArtifactViewer.svelte): its page as it runs, which can be restarted, or its
//! source in color, and the file it can be saved as. It lives with what its chat shows, so the page,
//! the source and the tab are as the reader left them whenever the chat returns.
use super::{
    SidePanels,
    found::Found,
    frame::{Room, header, turn},
};
use crate::{
    look::HasLook,
    model::{Chat, HasModel},
    motion::fading,
    text::{artifacts::Artifact, highlight},
    ui::{
        Button, Code, Held, Icon, Set, TextStyles, Touchable, aloud, code_lines, icon, measured,
        opaque, part, ringed, scroll_box, within_lines,
    },
    web::{Content, Source, WebPage, web_view},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use serde_json::{Value, json};
use std::rc::Rc;

/// The names of its parts, and of itself.
pub const ID: &str = "artifact-viewer";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Preview,
    Source,
}

pub struct ArtifactViewer {
    chat: SharedString,
    found: Found,
    tab: Tab,
    pub page: Entity<WebPage>,
    /// Its source by its lines, once the reader looked at it.
    code: Option<Rc<Code>>,
    source: ScrollHandle,
    /// What became of saving it.
    saved: SharedString,
    /// What closes it, which has the keyboard as it opens.
    pub close: FocusHandle,
}

fn page_of(found: &Found, scroll: Vec<Value>, cx: &mut App) -> Entity<WebPage> {
    let content = Content::Artifact {
        source: found.artifact.source.to_string(),
        visual: found.visual,
        scroll,
    };
    WebPage::new(Source::App(content), cx)
}

impl ArtifactViewer {
    pub fn new(chat: &SharedString, found: Found, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| Self {
            chat: chat.clone(),
            tab: Tab::Preview,
            page: page_of(&found, Vec::new(), cx),
            found,
            code: None,
            source: ScrollHandle::new(),
            saved: SharedString::default(),
            close: cx.focus_handle(),
        })
    }

    pub fn title(&self) -> &SharedString {
        &self.found.artifact.title
    }

    /// Goes on to what its chat has of it now, where that is newer.
    pub fn follow(&mut self, chat: &Entity<Chat>, cx: &mut Context<Self>) {
        let Some(newer) = self.found.newer(chat.read(cx)) else {
            return;
        };
        self.take(newer, cx);
    }

    fn take(&mut self, artifact: Artifact, cx: &mut Context<Self>) {
        // It opens where the reader was in the page before.
        let scroll = match self.page.read(cx).source() {
            Source::App(Content::Artifact { scroll, .. }) => scroll.clone(),
            _ => Vec::new(),
        };
        self.found.artifact = artifact;
        self.page = page_of(&self.found, scroll, cx);
        self.code = None;
        if self.tab == Tab::Source {
            self.read_source(cx);
        }
        cx.notify();
    }

    fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        if tab == Tab::Source && self.code.is_none() {
            self.read_source(cx);
        }
        cx.notify();
    }

    /// Takes the source apart into its lines, and colors them once that is done elsewhere: a page can
    /// be as long as its agent made it.
    fn read_source(&mut self, cx: &mut Context<Self>) {
        let source = self.found.artifact.source.clone();
        self.code = Some(Rc::new(Code::new(source.clone())));
        // The highlighter reads a drawing as the markup it is.
        let language = highlight::language(self.found.artifact.language.id());
        let Some(language) = language else { return };
        cx.spawn(async move |own, cx| {
            let text = source.clone();
            let paints = cx
                .background_spawn(async move { highlight::runs(language, &text) })
                .await;
            let _ = own.update(cx, |own, cx| {
                if own.found.artifact.source == source {
                    own.code = Some(Rc::new(Code::new(source).painted(paints)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let artifact = &self.found.artifact;
        let arguments = json!({
            "source": artifact.source, "filename": artifact.file_name(),
            "language": artifact.language.id(),
        });
        let client = cx.model().workspace.read(cx).client().clone();
        let saved = client.call::<String>("save_artifact", arguments);
        cx.spawn(async move |own, cx| {
            let saved = saved.await;
            let _ = own.update(cx, |own, cx| {
                own.saved = match saved {
                    Ok(_) => "Saved to Downloads.".into(),
                    Err(error) => format!("Download failed: {error}").into(),
                };
                cx.notify();
            });
        })
        .detach();
    }
}

/// Closes the artifact the chat `chat` shows.
pub fn close(chat: &SharedString, cx: &mut App) {
    SidePanels::of(cx).update(cx, |sides, cx| sides.close_artifact(chat, cx));
}

pub fn draw(
    viewer: &Entity<ArtifactViewer>,
    room: Room,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let own = viewer.read(cx);
    let (chat, title, saved) = (own.chat.clone(), own.title().clone(), own.saved.clone());
    let closing = chat.clone();
    let closes = Button::icon(
        SharedString::from(format!("{ID}/close")),
        icon("x", 19.),
        "Close artifact",
    )
    .track_focus(&own.close)
    .on_click(move |_, _, cx| close(&closing, cx));
    let kind = within_lines(look.text_xs, look.text_md, &look)
        .weight(500.)
        .text_color(look.text_muted)
        .child(aloud("Artifact"));
    let head = header(kind, &title, [turn(ID, &chat, room.mode), closes], cx);
    let ends = room.ends(!saved.is_empty());
    let content = content(viewer, ends, cx);
    let bar = toolbar(viewer, room, window, cx);
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(head)
        .child(bar)
        .child(measured(
            SharedString::from(format!("{ID}/content")),
            div().w_full().flex_1().min_h(px(0.)).child(content),
        ))
        .when(!saved.is_empty(), |this| {
            this.child(
                div()
                    .id("saved")
                    .role(Role::Status)
                    .flex_none()
                    .px(px(16.))
                    .py(px(9.))
                    .sized(look.text_xs, &look)
                    .text_color(look.text_muted)
                    .child(aloud(saved)),
            )
        })
        .into_any_element()
}

/// The page or its source, which is what the reader chose of the two.
fn content(
    viewer: &Entity<ArtifactViewer>,
    ends: gpui_kit::Corners<gpui_kit::Pixels>,
    cx: &App,
) -> AnyElement {
    let look = cx.look();
    let own = viewer.read(cx);
    if own.tab == Tab::Preview {
        let ground = match own.found.visual {
            true => look.bg,
            false => look.artifact_canvas,
        };
        let page = web_view(&own.page)
            .named(format!("{} preview", own.title()))
            .rounded(ends)
            .on(ground);
        return div()
            .id("preview")
            .role(Role::TabPanel)
            .aria_label("Artifact preview")
            .size_full()
            .child(page)
            .into_any_element();
    }
    let set = Set {
        font: look.code.font(gpui_kit::FontWeight(400.)),
        size: look.code_size,
        leading: look.code_size * 1.65,
        color: look.code_text,
        faint: look.text_faint,
        selection: look.selection,
        along: px(20.),
        left: px(20.),
        // What ends a line has no room after it, as a browser scrolls it.
        right: px(0.),
        numbers: Vec::new(),
        stays: None,
        head: [px(0.), px(0.)],
        tabs: 2,
    };
    let lines = own.code.clone();
    div()
        .id("source")
        .role(Role::TabPanel)
        .aria_label("Artifact source")
        .size_full()
        .flex()
        .flex_col()
        .rounded_bl(ends.bottom_left)
        .rounded_br(ends.bottom_right)
        .bg(look.code_bg)
        .children(lines.map(|lines| {
            let scrolls = scroll_box(SharedString::from(format!("{ID}/source")))
                .both_ways()
                .track(&own.source)
                .flex_1()
                .min_h(px(0.))
                .child(code_lines("lines", lines, set));
            // It has a ground of its own, wherever the viewer lies.
            opaque(scrolls)
        }))
        .into_any_element()
}

/// Preview and Source, and what can be done with the artifact.
fn toolbar(
    viewer: &Entity<ArtifactViewer>,
    room: Room,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let now = viewer.read(cx).tab;
    let id = ElementId::from(SharedString::from(format!("{ID}/view")));
    let kinds = [
        (Tab::Preview, "Preview", icon("eye", 14.)),
        (Tab::Source, "Source", icon("code", 14.)),
    ];
    let helds: Vec<Held> = kinds
        .iter()
        .map(|(_, name, _)| Held::new(part(&id, name.to_lowercase()), None, true, window, cx))
        .collect();
    let focuses: Rc<Vec<FocusHandle>> =
        Rc::new(helds.iter().map(|held| held.focus.clone()).collect());
    let tabs: Vec<_> = kinds
        .into_iter()
        .zip(helds)
        .enumerate()
        .map(|(at, ((kind, name, mark), held))| {
            let place = Place {
                at,
                chosen: kind == now,
            };
            tab(viewer, kind, name, mark, held, place, &focuses, window, cx)
        })
        .collect();
    let restarts = viewer.clone();
    let restart = Button::icon(
        SharedString::from(format!("{ID}/restart")),
        icon("rotate-ccw", 14.),
        "Restart preview",
    )
    .on_click(move |_, window, cx| {
        let page = restarts.read(cx).page.clone();
        page.update(cx, |page, cx| page.reload(window, cx));
    });
    let saves = viewer.clone();
    let id_of = SharedString::from(format!("{ID}/download"));
    // Larger text in a narrow panel leaves it its icon.
    let download = match room.width - px(28.) <= look.text_md * 23. {
        true => {
            Button::icon(id_of, icon("download", 14.), "Download").kind(crate::ui::Kind::Secondary)
        }
        false => Button::new(id_of, "Download").leading(icon("download", 14.)),
    };
    let download =
        download.on_click(move |_, _, cx| saves.update(cx, |viewer, cx| viewer.save(cx)));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(14.))
        .py(px(8.))
        .border_t_1()
        .border_b_1()
        .border_color(look.border)
        .child(
            div()
                .id(id)
                .role(Role::TabList)
                .aria_label("Artifact view")
                .flex()
                .flex_1()
                .gap(px(2.))
                .children(tabs),
        )
        .child(restart)
        .child(download)
        .into_any_element()
}

/// Which of the two tabs one is, and whether it is the one shown.
#[derive(Clone, Copy)]
struct Place {
    at: usize,
    chosen: bool,
}

#[allow(clippy::too_many_arguments, reason = "each says one thing of the tab")]
fn tab(
    viewer: &Entity<ArtifactViewer>,
    kind: Tab,
    name: &'static str,
    mark: Icon,
    held: Held,
    Place { at, chosen }: Place,
    focuses: &Rc<Vec<FocusHandle>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let ground = match () {
        () if chosen => look.active,
        () if held.hovered() => look.hover,
        () => gpui_kit::transparent_black(),
    };
    let ground = fading(&held.id, "background", ground, window, cx);
    let color = match chosen || held.hovered() {
        true => look.text,
        false => look.text_muted,
    };
    let color = fading(&held.id, "color", color, window, cx);
    let (pressed, keyed, focuses) = (viewer.clone(), viewer.clone(), focuses.clone());
    let tab = div()
        .id(held.id.clone())
        .touches(&held.touch)
        // The one shown is a stop of the keyboard's, and the arrows go along to the other.
        .track_focus(&held.focus.clone().tab_stop(chosen))
        .role(Role::Tab)
        .aria_label(name)
        .aria_selected(chosen)
        .aria_position_in_set(at + 1)
        .aria_size_of_set(2)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .rounded(look.radius_md)
        .bg(ground)
        .sized(look.text_sm, &look)
        .weight(500.)
        .text_color(color)
        .cursor_pointer()
        .on_click(move |_, _, cx| pressed.update(cx, |viewer, cx| viewer.show(kind, cx)))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let to = match event.keystroke.key.as_str() {
                "left" | "right" => 1 - at,
                "home" => 0,
                "end" => 1,
                _ => return,
            };
            let kind = [Tab::Preview, Tab::Source][to];
            keyed.update(cx, |viewer, cx| viewer.show(kind, cx));
            focuses[to].focus(window, cx);
            cx.stop_propagation();
        })
        .child(mark.color(color))
        .child(name);
    ringed(tab, &held, look.radius_md).into_any_element()
}
