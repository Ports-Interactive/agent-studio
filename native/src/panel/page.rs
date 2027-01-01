//! A page an agent made, alive beside its chat: as it runs or as it is written, its versions, and the ways
//! to a larger place. An artifact on claude.ai shows in the session of the account that published it. And
//! what else a reply showed, a visual or a file, inside the panel.
use super::{Inside, Of};
use crate::{
    frame::{self, At},
    kit::{self, Child, Choice, El, el, ib_of, icon, item, menu, tabs},
    look::HasLook,
    model::{Chat, HasModel, Place},
    panels::{
        self, Beside, SidePanels, Viewer,
        artifact::{ArtifactViewer, Shows},
        page::PageViewer,
    },
    ui::{Set, code_leading, code_lines, scroll_box, spoken},
    viewers,
    web::{WebView, web_view},
};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Window, px,
};

/// How a page fills what it stands in: with ways to larger places beside the chat, and none there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Beside,
    /// As large as the window, or in a tab of its own.
    Large,
}

/// The ways from the panel to a tab and to the whole window.
fn larger(chat: &SharedString, at: &At) -> [El; 2] {
    let (id, place) = (chat.clone(), at.id.clone());
    let (large, own) = (chat.clone(), at.clone());
    [
        ib_of("app-window", 14., "Open in a tab")
            .key("page/tab")
            .press(move |_, _, cx| {
                let place = Place::Result {
                    chat: id.clone(),
                    id: place.clone(),
                };
                frame::go(place, true, cx);
            }),
        ib_of("maximize-2", 14., "As large as the window")
            .key("page/large")
            .press(move |_, _, cx| viewers::open_page(&large, &own, cx)),
    ]
}

/// The room of a page, which that leaves as it opens as large as the window: a view shows in one place at a time, and
/// would stay in this one, beneath the other.
fn room(page: WebView, chat: &SharedString, at: &At, stands: Where, cx: &App) -> gpui_kit::Div {
    let left = stands == Where::Beside && viewers::is_open_large(chat, at, cx);
    let room = gpui_kit::div().flex_1().min_h(px(0.));
    room.children((!left).then_some(page))
}

/// The source of a page, line by line.
fn source(viewer: &Entity<ArtifactViewer>, stands: Where, cx: &App) -> El {
    let (look, own) = (cx.look(), cx.own());
    let read = viewer.read(cx);
    let size = px(own.text - 1.);
    let set = Set {
        font: look.code.font(FontWeight(400.)),
        size,
        leading: code_leading(size, 1.55, look.scale),
        color: look.code_text,
        faint: look.text_faint,
        selection: look.selection,
        along: px(14.),
        left: px(8.),
        right: px(12.),
        numbers: vec![crate::ui::Numbers {
            width: px(38.),
            after: px(0.),
        }],
        stays: None,
        head: [px(0.), px(0.)],
        tabs: 2,
    };
    let whole = el("div.source")
        .key("page/source")
        .role("region")
        .says(format!("Source of {}", read.title()))
        .style("flex:1;min-height:0;padding:0;display:flex");
    let Some(code) = read.code.clone() else {
        return whole;
    };
    let id = SharedString::from(format!("page/source/{}", viewer.entity_id()));
    let text = code.text().clone();
    let lines = scroll_box(id)
        .both_ways()
        .track(&read.source[usize::from(stands == Where::Large)])
        .size_full()
        .child(code_lines("lines", code, set));
    whole.put(spoken("text", text).size_full().child(lines))
}

/// Which version of a page shows, where its chat has several.
fn versions(chat: &SharedString, viewer: &Entity<ArtifactViewer>, cx: &mut App) -> Option<El> {
    let held = panels::whole(chat, cx)?;
    let read = viewer.read(cx);
    let all = read.versions(held.read(cx));
    if all.len() < 2 {
        return None;
    }
    let now = read
        .version()
        .and_then(|own| all.iter().position(|id| id == own))?;
    let viewer = viewer.clone();
    let button = el("button.soft.small")
        .key("page/version")
        .child(format!("Version {}", now + 1))
        .child(icon("chevron-down", 12.))
        .press(move |press, window, cx| {
            let list: Vec<Choice<usize>> = (0..all.len())
                .rev()
                .map(|at| {
                    let choice = Choice::new(at, format!("Version {}", at + 1));
                    if at + 1 == all.len() {
                        choice.note("Newest")
                    } else {
                        choice
                    }
                })
                .collect();
            let (all, viewer, held) = (all.clone(), viewer.clone(), held.clone());
            menu("pick", press).ends().label("Version").open(
                move |_, _| {
                    let entries = list.iter().map(|own| {
                        let (viewer, held, of) =
                            (viewer.clone(), held.clone(), all[own.own].clone());
                        let entry = item(own.name.clone()).on(own.own == now);
                        let entry = match own.note.clone() {
                            Some(note) => entry.note(note),
                            None => entry,
                        };
                        Child::from(entry.press(move |_, cx| {
                            viewer.update(cx, |viewer, cx| viewer.look_at(&held, &of, cx));
                        }))
                    });
                    entries.collect()
                },
                window,
                cx,
            );
        });
    Some(button)
}

fn made(
    chat: &SharedString,
    at: &At,
    viewer: &Entity<ArtifactViewer>,
    stands: Where,
    cx: &mut App,
) -> El {
    let read = viewer.read(cx);
    let (shows, page, name) = (read.shows, read.page.clone(), read.title().clone());
    let visual = read.is_visual();
    let version = read.version().cloned().unwrap_or_default();
    let own = viewer.clone();
    let list = vec![
        (Shows::Preview, "Preview".into(), None),
        (Shows::Source, "Source".into(), None),
    ];
    let shown = tabs("Show", &shows, list, move |shows, _, cx| {
        own.update(cx, |viewer, cx| viewer.show(shows, cx));
    });
    let again = viewer.clone();
    let saves = viewer.clone();
    let bar = el("div.pv-bar")
        .child(shown)
        .child(el("span.gap"))
        .children(versions(chat, viewer, cx))
        .child(
            ib_of("refresh-cw", 14., "Load again")
                .key("page/again")
                .press(move |_, window, cx| {
                    let page = again.read(cx).page.clone();
                    page.update(cx, |page, cx| page.reload(window, cx));
                }),
        )
        .child(kit::asks(
            ib_of("download", 14., "Save").key("page/save"),
            format!("save/{}/{version}", viewer.entity_id()),
            cx,
            move |_, cx| saves.update(cx, |viewer, cx| viewer.save(cx)),
        ));
    let bar = match stands {
        Where::Beside => bar.children(larger(chat, at)),
        Where::Large => bar,
    };
    let look = cx.look();
    let ground = if visual {
        look.bg
    } else {
        look.artifact_canvas
    };
    let body = el("div.pv-in")
        .key("page/in")
        .may_come_later("The computer's browser draws it, and says when it is there")
        .style("flex:1;min-height:0;display:flex;flex-direction:column");
    let body = match shows {
        Shows::Preview => {
            let shown = web_view(&page).named(format!("{name} preview")).on(ground);
            body.put(room(shown, chat, at, stands, cx))
        }
        Shows::Source => body
            .style("background:var(--code-bg)")
            .child(source(viewer, stands, cx)),
    };
    el("div.pageview").child(bar).child(body)
}

fn published(
    chat: &SharedString,
    at: &At,
    viewer: &Entity<PageViewer>,
    stands: Where,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let stale = viewer.update(cx, |viewer, _| std::mem::take(&mut viewer.stale));
    let read = viewer.read(cx);
    let (web, url, title) = (
        read.web.clone(),
        read.page.url.clone(),
        read.page.title.clone(),
    );
    let account = read.account.clone();
    if stale {
        web.update(cx, |web, cx| web.reload(window, cx));
        viewer.clone().update(cx, |viewer, cx| viewer.is_loaded(cx));
    }
    let look = cx.look();
    let settings = cx.model().workspace.read(cx).settings();
    let name = settings.fleet.account(&account).map(|own| own.name.clone());
    let color = crate::ui::account_color(settings.account_color(&account), &look);
    // Whose session it shows in: it is private to that account.
    let who = el("span.name").style("display:flex;align-items:center;gap:8px;padding-left:9px");
    let who = who
        .child(crate::kit::dot(color, None))
        .child(el("small").child(name.unwrap_or("claude.ai".into())));
    let again = web.clone();
    let bar = el("div.pv-bar")
        .child(who)
        .child(el("span.gap"))
        .child(
            ib_of("refresh-cw", 14., "Load again")
                .key("page/again")
                .press(move |_, window, cx| {
                    again.update(cx, |web, cx| web.reload(window, cx));
                }),
        )
        .child(
            ib_of("external-link", 14., "Open in the browser")
                .key("page/browser")
                .press(move |_, _, cx| cx.open_url(&url)),
        );
    let bar = match stands {
        Where::Beside => bar.children(larger(chat, at)),
        Where::Large => bar,
    };
    let shown = web_view(&web).named(title).on(look.bg);
    let body = el("div.pv-in")
        .key("page/in")
        .may_come_later("The computer's browser draws it, and says when it is there")
        .style("flex:1;min-height:0;display:flex;flex-direction:column;background:var(--bg)")
        .put(room(shown, chat, at, stands, cx));
    el("div.pageview").child(bar).child(body)
}

/// What draws `at`, one of the pages of the chat, wherever it stands.
pub fn view(
    chat: &SharedString,
    at: &At,
    stands: Where,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    let sides = SidePanels::of(cx);
    let viewer = sides.update(cx, |sides, cx| sides.viewer(chat, at, cx))?;
    Some(match viewer {
        Viewer::Artifact(own) => made(chat, at, &own, stands, cx),
        Viewer::Page(own) => published(chat, at, &own, stands, window, cx),
        Viewer::File(own) => {
            let (own, small) = (own.read(cx).view.clone(), own.read(cx).small);
            if small {
                return Some(el("div.shown").put(own));
            }
            let whole = gpui_kit::div().flex_1().min_h(px(0.)).child(own);
            el("div.pageview").put(whole)
        }
    })
}

pub fn inside(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> Option<Inside> {
    let sides = SidePanels::of(cx);
    let viewer = sides.update(cx, |sides, cx| sides.viewer(&of.id, at, cx))?;
    let name = viewer.title(cx);
    let small = matches!(&viewer, Viewer::File(own) if own.read(cx).small);
    let own = view(&of.id, at, Where::Beside, window, cx)?;
    let mut children: Vec<Child> = vec![own.into()];
    if let (
        Viewer::File(_),
        Some(Beside::File {
            message,
            group,
            place,
        }),
    ) = (&viewer, Beside::of(at))
        // Both find it by its reply, which a rewind can have taken back.
        && of.chat.read(cx).message(&message).is_some()
    {
        let id = of.id.clone();
        let saves = {
            let (id, message, group) = (id.clone(), message.clone(), group.clone());
            let own = el("button.soft")
                .key("page/save")
                .child(icon("download", 14.))
                .child("Save");
            kit::asks(
                own,
                format!("save/{message}/{group}/{place}"),
                cx,
                move |_, cx| viewers::save_file(&id, &message, &group, place, cx),
            )
        };
        let large = el("button.soft")
            .key("page/large")
            .child(icon("maximize-2", 14.))
            .child("Open large")
            .press(move |_, _, cx| viewers::open_file(&id, &message, &group, place, cx));
        let mut acts = el("div.acts");
        if !small {
            acts = acts.style("padding:10px 14px 14px;margin:0");
        }
        children.push(acts.child(large).child(saves).into());
    }
    Some(Inside {
        name,
        bare: !small,
        children,
    })
}

/// What a page in a tab of its own is called.
pub fn result_name(chat: &SharedString, id: &SharedString, cx: &App) -> SharedString {
    let at = At::of("result", id.clone());
    let known = SidePanels::get(cx);
    let known = known.and_then(|sides| Some(sides.read(cx).known(chat, &at)?.title(cx)));
    known.unwrap_or("Page".into())
}

/// A page in a tab of its own.
struct ResultPage {
    chat: SharedString,
    at: At,
    /// Its chat, whole for as long as the page is there. One that nobody holds is read anew each time something of it is
    /// asked for, and its coming has the page drawn, which asks again.
    held: Option<Entity<Chat>>,
}

pub fn result_page(chat: &SharedString, id: &SharedString, cx: &mut App) -> AnyView {
    let own = ResultPage {
        chat: chat.clone(),
        at: At::of("result", id.clone()),
        held: None,
    };
    let sides = SidePanels::of(cx);
    // It is known by its name before it is drawn.
    sides.update(cx, |sides, cx| sides.viewer(&own.chat, &own.at, cx));
    let view = cx.new(|cx| {
        cx.observe(&sides, |_, _, cx| cx.notify()).detach();
        own
    });
    view.into()
}

impl Render for ResultPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.held.is_none() {
            self.held = panels::whole(&self.chat, cx);
        }
        let name = result_name(&self.chat, &self.at.id, cx);
        let title = el("div.title")
            .key("head/title")
            .child(icon("app-window", 16.))
            .child(el("b.named").role("heading").child(name));
        let head = frame::head_of(vec![title], Vec::new(), true, window, cx);
        let own = view(&self.chat, &self.at, Where::Large, window, cx);
        let own = own.unwrap_or_else(|| el("p.none").style("padding:20px").child("It is gone."));
        el("div.view").key("result").child(head).child(own)
    }
}
