//! What the chat made: its pull requests, the pages its agents made, the pictures and other files they
//! showed, and the visuals of its replies. Each opens inside the panel, a picture as large as the window.
use super::{Of, Pulls, pull};
use crate::{
    format::{self, Look, Millis},
    kit::{Child, El, el, icon},
    look::{HasLook, arranged::Corners},
    model::{Block, FileKind, HasModel, Message, Status},
    panels::{self, Beside, SidePanels, Viewer},
    pictures::picture,
    text::artifacts::of_message,
    viewers::{self, Listed},
};
use gpui_kit::{App, SharedString, Window, px};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// A page of the chat, an artifact here or on claude.ai.
pub struct Page {
    pub what: Beside,
    pub name: SharedString,
    pub at: Option<Millis>,
}

/// The pages a reply wrote as code, by their ids with their names.
type Written = Rc<[(SharedString, SharedString)]>;

/// What was found in the text of each reply, by how often that has changed. Reading it again with every
/// frame would take as long as the whole chat's text.
#[derive(Default)]
pub struct Shows(RefCell<HashMap<SharedString, Known>>);

/// How often a reply had changed and how many blocks it had, and what was found in it then.
type Known = ((u64, usize), Written);

impl Shows {
    fn written(&self, message: &Message) -> Written {
        // What a running reply writes is a page once it ended.
        let fenced =
            |block: &Block| matches!(block, Block::Markdown { text, .. } if text.contains("```"));
        if message.status == Status::Running || !message.blocks.iter().any(fenced) {
            return Rc::default();
        }
        let now = (message.changes, message.blocks.len());
        if let Some((_, known)) = self.0.borrow().get(&message.id).filter(|own| own.0 == now) {
            return known.clone();
        }
        let found = of_message(message)
            .into_iter()
            .map(|own| (own.id, own.title));
        let found: Written = found.collect();
        self.0
            .borrow_mut()
            .insert(message.id.clone(), (now, found.clone()));
        found
    }
}

/// The pages the chat has, each once, as it was made last: the newest first.
pub fn pages(of: &Of, cx: &App) -> Vec<Page> {
    let mut seen: HashSet<SharedString> = HashSet::new();
    let mut all = Vec::new();
    for message in of
        .chat
        .read(cx)
        .messages
        .iter()
        .rev()
        .filter(|own| own.is_reply())
    {
        let began = format::parse(&message.created_at);
        let at = began.map(|at| at + message.duration_ms.unwrap_or(0.) as Millis);
        let id = &message.id;
        for own in message.published_artifacts.iter().rev() {
            if seen.insert(format!("page/{}", own.id).into()) {
                all.push(Page {
                    what: Beside::Page {
                        message: id.clone(),
                        id: own.id.clone(),
                    },
                    name: own.title.clone(),
                    at,
                });
            }
        }
        for own in message.artifacts.iter().rev() {
            if seen.insert(format!("made/{}", own.id).into()) {
                all.push(Page {
                    what: Beside::Artifact {
                        message: id.clone(),
                        id: own.id.clone(),
                    },
                    name: own.title.clone(),
                    at,
                });
            }
        }
        // Those a reply wrote as code, which its text shows as cards.
        for (own, name) in of.side.read(cx).results.written(message).iter().cloned() {
            all.push(Page {
                what: Beside::Artifact {
                    message: id.clone(),
                    id: own,
                },
                name,
                at,
            });
        }
    }
    all
}

/// The visuals of its replies, the newest first.
fn visuals(of: &Of, cx: &App) -> Vec<(Beside, SharedString)> {
    let messages = of.chat.read(cx).messages.iter().rev();
    let all = messages.flat_map(|message| {
        message.visualizations.iter().rev().map(|own| {
            let what = Beside::Visual {
                message: message.id.clone(),
                id: own.id.clone(),
            };
            (what, own.title.clone())
        })
    });
    all.collect()
}

pub fn count(of: &Of, cx: &mut App) -> usize {
    let pulls = Pulls::of(cx).read(cx).of_chat(&of.id).len();
    let files: usize = {
        let messages = &of.chat.read(cx).messages;
        let groups = messages.iter().flat_map(|message| message.files());
        groups.map(|group| group.files.len()).sum()
    };
    pulls + pages(of, cx).len() + visuals(of, cx).len() + files
}

fn when(at: Option<Millis>, now: Millis) -> Option<String> {
    let at = at?;
    Some(
        match format::start_of_day(at) == format::start_of_day(now) {
            true => format::time(at, Look::Time),
            false => format::day(at, now),
        },
    )
}

/// How round a small picture is, as the sheets have their boxes.
fn round(cx: &App) -> gpui_kit::Pixels {
    let own = cx.own();
    px(match own.corners {
        _ if own.is_pixels() => 0.,
        Corners::Square => 0.,
        Corners::Subtle => 4.,
        Corners::Round => 8.,
        Corners::Soft => 13.6,
    })
}

fn page(of: &Of, own: Page, now: Millis, cx: &mut App) -> El {
    let (_, at) = own.what.at();
    // The page as it was seen last stands for it. One nobody opened yet has none.
    let known = SidePanels::get(cx).and_then(|sides| sides.read(cx).known(&of.id, &at).cloned());
    let still = known.and_then(|viewer| match viewer {
        Viewer::Artifact(own) => own.read(cx).page.read(cx).last_picture(),
        Viewer::Page(own) => own.read(cx).web.read(cx).last_picture(),
        _ => None,
    });
    let thumb = el("span.thumb.page").style("position:relative");
    let thumb = match still {
        Some(still) => {
            let shown = el("i").style("position:absolute;inset:0;display:block");
            thumb.child(shown.put(picture(&still, gpui_kit::Corners::all(round(cx)))))
        }
        None => thumb
            .style("display:grid;color:#8a8577")
            .child(icon("app-window", 22.)),
    };
    let (id, what) = (of.id.clone(), own.what);
    el("button")
        .key(SharedString::from(format!("made/{}", at.id)))
        .says(own.name.clone())
        .child(thumb)
        .child(
            el("span.name")
                .child(el("span").child(own.name))
                .children(when(own.at, now).map(|when| el("small").child(when))),
        )
        .press(move |_, _, cx| panels::open(&id, what.clone(), cx))
}

fn thumb(of: &Of, own: &Listed, cx: &mut App) -> El {
    let (id, file) = (of.id.clone(), own.clone());
    let shown = own.picture(round(cx), cx);
    let drawn = el("span.drawn").style("width:100%;height:100%").put(shown);
    el("button")
        .key(SharedString::from(format!(
            "made/{}/{}/{}",
            own.message, own.group, own.place
        )))
        .says(own.name.clone())
        .child(el("span.thumb").child(drawn))
        .child(el("span.name").child(el("span").child(own.name.clone())))
        .press(move |_, _, cx| {
            viewers::open_file(&id, &file.message, &file.group, file.place, cx);
        })
}

fn icon_of(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Table => "table",
        FileKind::Model => "box",
        FileKind::Audio => "volume-2",
        FileKind::Video => "film",
        FileKind::Image => "image",
        FileKind::Document | FileKind::Unknown => "file-text",
    }
}

fn line(of: &Of, own: &Listed) -> El {
    let (message, group, place) = (own.message.clone(), own.group.clone(), own.place);
    let id = of.id.clone();
    let key = format!("made/{message}/{group}/{place}");
    el("button.line")
        .key(SharedString::from(key))
        .child(icon(icon_of(own.kind), 16.))
        .child(
            el("span.name")
                .child(el("span").child(own.name.clone()))
                .child(el("small").child(own.size.clone())),
        )
        .press(move |_, _, cx| {
            let what = Beside::File {
                message: message.clone(),
                group: group.clone(),
                place,
            };
            panels::open(&id, what, cx);
        })
}

pub fn draw(of: &Of, _: &mut Window, cx: &mut App) -> Vec<Child> {
    let now = cx.now();
    let mut all: Vec<Child> = Vec::new();
    let pulls = Pulls::of(cx);
    let own = pulls.read(cx).of_chat(&of.id).to_vec();
    // Why GitHub was not asked matters where there is something to ask it.
    let trouble = pulls.read(cx).trouble(&of.id).cloned();
    let trouble = trouble.filter(|_| !own.is_empty() || super::pulls::names_one(of, cx));
    if !own.is_empty() || trouble.is_some() {
        all.push(el("h4").child("Pull requests").into());
        all.extend(own.iter().map(|own| Child::from(pull::row(of, own, now))));
        all.extend(trouble.map(|says| Child::from(el("p.none").child(says))));
    }
    let pages = pages(of, cx);
    if !pages.is_empty() {
        all.push(el("h4").child("Pages").into());
        let pages = pages.into_iter().map(|own| page(of, own, now, cx));
        all.push(
            el("div.made.pages")
                .children(pages.collect::<Vec<_>>())
                .into(),
        );
    }
    let files = viewers::listed(&of.chat, &of.id, cx);
    let (pictures, rest): (Vec<Listed>, Vec<Listed>) = files
        .into_iter()
        .partition(|own| own.kind == FileKind::Image);
    if !pictures.is_empty() {
        all.push(el("h4").child("Pictures").into());
        let own = pictures.iter().map(|own| thumb(of, own, cx));
        all.push(el("div.made").children(own.collect::<Vec<_>>()).into());
    }
    if !rest.is_empty() {
        all.push(el("h4").child("Files").into());
        all.extend(rest.iter().map(|own| Child::from(line(of, own))));
    }
    let visuals = visuals(of, cx);
    if !visuals.is_empty() {
        all.push(el("h4").child("Visuals").into());
        all.extend(visuals.into_iter().map(|(what, name)| {
            let id = of.id.clone();
            let own = el("button.line")
                .key(SharedString::from(format!("made/{}", what.at().1.id)))
                .child(icon("chart-column", 15.))
                .child(el("span.name").child(el("span").child(name)))
                .press(move |_, _, cx| panels::open(&id, what.clone(), cx));
            Child::from(own)
        }));
    }
    if all.is_empty() {
        all.push(el("p.none").child("Nothing made yet.").into());
    }
    all
}
