//! One of what a chat used, opened as a page where the chat is, while the tab Context stays beside it (asked
//! for on 2026-12-28: "I think I like 3C if the page itself have the 3A body"): a card with what it says it is
//! about, what it is for and where it lies in full, then its size, when it loads and the replies that used it,
//! what the lit one of these wrote in it, and its text, which its reader may change or have forgotten. Beside
//! that stand what it leads to and what leads to it. Where the panel lies over the chat it opens in that.
use super::{
    Inside, Of, Side,
    changes::{self, Shown},
    context::{self, Project, icon_of},
    memory::{self, File, Home, Key, at_memory, at_skill, can_forget, is_kept},
};
use crate::{
    frame::{self, At, Fit},
    kit::{Child, El, copy, el, ib, ib_of, icon, scrolled_by, sliding_but_for, tokens},
    look::arranged::Tab,
    model::{Chat, HasModel, Place, Provider},
    panels,
    text::{markdown, selectable},
    ui::made_of,
    work::{
        changes::{ChangeKind, native_path, path_key},
        known::{self, Along, How, Kind, Skill, Thing},
    },
};
use agent_studio_core::memories;
use gpui_kit::{
    App, Entity, FocusHandle, InteractiveElement as _, IntoElement as _, KeyDownEvent,
    SharedString, Window, px,
};
use serde_json::json;
use std::{collections::BTreeMap, ops::Range, path::Path, rc::Rc};

/// Whether `at` is something that opens so.
pub fn is_opened(at: &At) -> bool {
    matches!(at.kind, "memory" | "skill")
}

/// Opens `thing` beside the reply `reply`, which stays lit.
pub fn open(of: &Of, reply: &SharedString, thing: &Thing, cx: &mut App) {
    let at = match (thing.kind, &thing.path) {
        (Kind::Skill, _) => at_skill(reply, thing.named()),
        (_, Some(path)) => at_memory(reply, path),
        _ => return,
    };
    panels::show(&of.id, Tab::Context, Some(at), cx);
}

/// What of its reply is opened at `at`, by what it is known by whichever reply is lit: a skill by its file, since another
/// reply may call another one so.
pub fn named(of: &Of, at: &At, cx: &mut App) -> SharedString {
    let rest = at.id.split_once('/').map_or("", |(_, rest)| rest);
    let own = (at.kind == "skill").then(|| found(of, at, cx)).flatten();
    let thing = own.and_then(|own| own.thing);
    let named = thing.as_ref().map_or(rest, |own| own.named());
    named.to_owned().into()
}

/// What is opened, and what has its file.
struct Found {
    at: At,
    /// The reply that is lit, by its id and its place.
    reply: SharedString,
    lit: Option<usize>,
    along: Rc<Along>,
    /// What the chat used of it. None for one only a link led to.
    thing: Option<Thing>,
    name: SharedString,
    path: Option<SharedString>,
    home: Home,
    key: Key,
    /// What it was read as.
    shown: SharedString,
}

fn folder_of(path: &str) -> &str {
    path.rfind(['/', '\\']).map_or("", |at| &path[..at])
}

/// What a file is called: a memory by its name alone, and what is no memory with its ending.
fn called(path: &str) -> SharedString {
    let file = changes::file_name(path);
    let plain = is_kept(path) && !memories::is_list(path);
    let name = file.strip_suffix(".md").filter(|_| plain);
    name.unwrap_or(file).to_owned().into()
}

fn found(of: &Of, at: &At, cx: &mut App) -> Option<Found> {
    let (reply, rest) = at.id.split_once('/')?;
    let (reply, rest) = (
        SharedString::from(reply.to_owned()),
        SharedString::from(rest.to_owned()),
    );
    of.chat.read(cx).message(&reply)?;
    let along = known::along(&of.chat, cx);
    let knew = known::of_reply(&of.message(&reply), cx);
    let is_skill = at.kind == "skill";
    let things = || along.things.iter();
    let lit = along.place(&reply);
    let skill = match is_skill {
        true => Some(along.skill(lit, &rest)?),
        false => None,
    };
    let thing = match skill {
        Some((thing, _)) => Some(thing),
        None => {
            let is_it = |own: &&Thing| own.path.as_ref() == Some(&rest);
            let same = path_key(&rest);
            let like = |own: &&Thing| own.path.as_deref().map(path_key).as_ref() == Some(&same);
            // Accounts that share their memories each name one by a path of its own.
            let wrote = knew.wrote.iter().chain(&knew.lists).map(|own| &own.memory);
            let mut knew = knew.read.iter().chain(wrote);
            let key = knew.find(|own| own.path == rest).map(|own| &own.key);
            // Which one the reply had by that path is told first: another account's may have the same.
            key.and_then(|key| things().find(|own| own.key == *key))
                .or_else(|| things().find(is_it))
                .or_else(|| things().find(like))
        }
    };
    // The file of a skill as the lit reply had it.
    let used = skill.and_then(|(_, file)| file.cloned());
    // One only a link led to lies with whoever has the others of its folder.
    let beside = || {
        let is_near = |own: &&Thing| own.path.as_deref().map(folder_of) == Some(folder_of(&rest));
        things().find(is_near)
    };
    let is_named = |own: &Thing| is_skill || own.path.as_ref() == Some(&rest);
    let account = thing.filter(|own| is_named(own)).or_else(beside);
    let account = account.and_then(|own| own.account.clone());
    let account = account.filter(|_| used.is_none());
    let home = match account {
        Some(account) => Home::of(of, Some(&account), cx),
        None => Home::of_reply(of, &reply, cx),
    };
    let path = match is_skill {
        true => used.or(thing.and_then(|own| own.path.clone())),
        false => Some(rest.clone()),
    };
    let key = match (&path, is_skill) {
        (Some(path), _) => home.key(path),
        (None, _) => {
            let skill = Skill {
                name: thing.map_or_else(|| rest.clone(), |own| own.name.clone()),
                ..Skill::default()
            };
            home.key_of_skill(&skill, changes::folder(of, cx).as_deref())
        }
    };
    let name = match thing {
        Some(thing) if matches!(thing.kind, Kind::Skill | Kind::Told) => thing.name.clone(),
        _ => called(&rest),
    };
    Some(Found {
        at: at.clone(),
        lit,
        thing: thing.cloned(),
        shown: format!("{}/opened/{}/{}", home.environment, of.id, key.1).into(),
        along,
        reply,
        name,
        path,
        home,
        key,
    })
}

/// Has it read, with all it says, and again as the chat goes on.
fn reads(of: &Of, own: &Found, cx: &mut App) {
    // The version a file is known to have whose text is another's.
    let known = of.side.read(cx).memory.known(&own.key);
    let lacks = known.filter(|own| own.text.is_none() || own.named.is_none() && is_kept(&own.path));
    let lacks = lacks.and_then(|own| own.version.clone());
    let version = made_of((Rc::as_ptr(&own.along).addr(), lacks.as_deref()));
    let Some(path) = &own.path else {
        let skill = Skill {
            name: own.name.clone(),
            ..Skill::default()
        };
        let shown = format!("opened/{}/{}", of.id, own.key.1);
        return memory::read_skills(of, &own.home, &shown, &[&skill], cx);
    };
    let request = json!({ "op": "read", "paths": [path], "whole": true });
    let asks = (own.shown.clone(), version);
    memory::read(of, &own.home, asks, vec![own.key.clone()], request, cx);
}

/// The parts of a path one looks for in it: the project it is of, and the file itself.
fn parts_of(path: &str) -> (Option<Range<usize>>, Range<usize>) {
    let mut parts: Vec<Range<usize>> = Vec::new();
    let mut from = 0;
    for (at, c) in path.char_indices().filter(|(_, c)| matches!(c, '/' | '\\')) {
        parts.push(from..at);
        from = at + c.len_utf8();
    }
    let file = from..path.len();
    let is = |own: &Range<usize>, name: &str| path[own.clone()].eq_ignore_ascii_case(name);
    let kept = parts.iter().position(|own| is(own, "projects"));
    let kept = kept.map(|at| at + 1).filter(|at| {
        let next = parts.get(at + 1);
        next.is_some_and(|own| is(own, "memory"))
    });
    // Beside what is an agent's in it, or the file itself.
    let agents = [".claude", ".agents", ".codex"];
    let inside = parts
        .iter()
        .position(|own| agents.iter().any(|name| is(own, name)));
    let folder = inside
        .or(Some(parts.len()))
        .and_then(|at| at.checked_sub(1));
    let own = kept.or(folder).and_then(|at| parts.get(at).cloned());
    (own.filter(|own| !own.is_empty()), file)
}

/// Where it lies in full, as the system that has it writes that.
fn path_line(id: SharedString, path: &str) -> El {
    use crate::text::Ink;
    let (project, file) = parts_of(path);
    let inks = project.map(|own| (own, Ink::Link)).into_iter();
    let inks = inks.chain([(file, Ink::Strong)]);
    let path = SharedString::from(path.to_owned());
    el("p.ct-path").put(selectable(id, path).inked(inks))
}

/// What it is, for one that says nothing of itself.
fn sort_of(own: &Found) -> &'static str {
    match own.thing.as_ref().map(|own| own.kind) {
        Some(Kind::Skill) => "Skill",
        Some(Kind::List) => "List of memories",
        Some(Kind::Told) if own.path.as_deref().is_some_and(is_rule) => "Rule",
        Some(Kind::Told) => "Instructions",
        _ => "Memory",
    }
}

fn is_rule(path: &str) -> bool {
    path.replace('\\', "/").contains("/rules/")
}

/// When it reaches its agent, in the words Usage has for that.
fn loads(own: &Found) -> &'static str {
    let on_the_way = |own: &Thing| own.had.iter().any(|own| own.at.is_some());
    match &own.thing {
        Some(thing) => match thing.kind {
            Kind::Memory => "When looked up",
            Kind::Skill => "When used",
            Kind::Told if thing.had.is_empty() => "When looked up",
            Kind::Told if on_the_way(thing) => "With certain files",
            Kind::Told | Kind::List => "At every start",
        },
        None => "When looked up",
    }
}

/// The class of its color, and its icon.
fn drawn_as(own: &Found) -> (&'static str, &'static str) {
    match &own.thing {
        Some(thing) => match thing.kind {
            Kind::Skill => ("c-skills", icon_of(thing)),
            Kind::Told => ("c-instructions", icon_of(thing)),
            _ => ("c-memory", icon_of(thing)),
        },
        None => ("c-memory", "brain"),
    }
}

/// What it says it is about, what it is for and where it lies.
fn card(of: &Of, own: &Found, file: &File, cx: &App) -> El {
    let (class, glyph) = drawn_as(own);
    let id = |part: &str| SharedString::from(format!("opened/{part}/{}", own.key.1));
    let about = file.about.clone();
    let about = match about {
        Some(about) => el("p").put(selectable(id("about"), about)),
        None => el("p").child(sort_of(own)),
    };
    let lies = file.lies.clone();
    let lies = lies.or(own.path.as_deref().map(|path| native_path(path).into()));
    let lies = lies.filter(|path: &SharedString| !path.is_empty());
    let place = {
        let account = own.thing.as_ref().and_then(|own| own.account.clone());
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        let account = account.and_then(|id| fleet.account_of(&id));
        let agent = match account.is_some_and(|own| own.provider == Provider::Codex) {
            true => "Codex",
            false => "Claude Code",
        };
        let path = lies
            .as_ref()
            .filter(|path| memories::folder_of(&path.replace('\\', "/")).is_some());
        let path = path.or(own.path.as_ref()).or(lies.as_ref());
        Project::of(of, cx).place(path.map(|path| path.as_ref()), agent, |slug| {
            of.side.read(cx).context.called(slug)
        })
    };
    let copies = lies.clone().map(|path| {
        ib_of("copy", 14., "Copy the path")
            .key("opened/copy")
            .press(move |_, _, cx| copy(path.to_string(), cx))
    });
    let shows = lies
        .clone()
        .filter(|_| own.home.is_here() && file.error.is_none());
    let shows = shows.map(|path| {
        ib_of("folder-open", 14., "Show in its folder")
            .key("opened/reveal")
            .press(move |_, _, cx| cx.reveal_path(Path::new(path.as_ref())))
    });
    el("div.ct-card")
        .class(class)
        .child(
            el("div.ct-card-top")
                .child(el("i").child(icon(glyph, 17.)))
                .child(about),
        )
        .child(
            el("div.ct-where")
                .child(icon(place.icon(), 15.))
                .child(el("b").child(place.name()))
                .child(el("span.gap"))
                .children(copies)
                .children(shows),
        )
        .children(lies.map(|path| path_line(id("path"), &path)))
}

/// The replies that used it, to be lit, and when the lit one did.
fn replies(of: &Of, own: &Found, cx: &App) -> El {
    let Some(thing) = &own.thing else {
        return el("span").child("None");
    };
    let mut used: BTreeMap<usize, bool> = BTreeMap::new();
    for mark in &thing.marks {
        *used.entry(mark.reply).or_default() |= mark.how == How::Wrote;
    }
    if used.is_empty() {
        let had: usize = thing.had.iter().map(|own| own.to + 1 - own.from).sum();
        let all = own.along.replies.len();
        return el("b").child(match had {
            had if had >= all => "All had it".to_owned(),
            had => format!("{had} of {all} had it"),
        });
    }
    let messages = &of.chat.read(cx).messages;
    let numbers = used.into_iter().map(|(at, wrote)| {
        let id = own.along.replies[at].clone();
        let is_lit = Some(at) == own.lit;
        let of = of.clone();
        el("button")
            .key(SharedString::from(format!("opened/reply/{at}")))
            .class_if(is_lit, "now")
            .pressed(is_lit)
            .title(context::asked(messages, &id))
            .says(format!(
                "Reply {}{}",
                at + 1,
                if wrote { ", written" } else { "" }
            ))
            .children(wrote.then(|| icon("pencil", 11.)))
            .child((at + 1).to_string())
            .press(move |_, _, cx| context::lights(&of, &id, cx))
    });
    let numbers: Vec<El> = numbers.collect();
    // Several are often looked up in one call, and one again and again: each second is told once.
    let mut last = None;
    let moments = thing
        .marks
        .iter()
        .filter(|mark| Some(mark.reply) == own.lit);
    let moments = moments.filter_map(|mark| {
        let at = mark.moment.at?;
        (last.replace(at / 1000) != Some(at / 1000)).then_some(at)
    });
    let moments: Vec<El> = moments
        .map(|at| {
            let (of, reply) = (of.clone(), own.reply.clone());
            el("button.when")
                .key(SharedString::from(format!("opened/when/{at}")))
                .title("Go to that moment")
                .child(memory::ago(at))
                .press(move |_, _, cx| context::goes_to(&of, &reply, Some(at), cx))
        })
        .collect();
    let whens = (!moments.is_empty()).then(|| el("span.ct-whens").children(moments));
    el("div.ct-used")
        .child(el("span.ct-by").children(numbers))
        .children(whens)
}

fn facts(of: &Of, own: &Found, file: &File, cx: &App) -> El {
    let size = file
        .tokens
        .or(own.thing.as_ref().and_then(|own| own.tokens));
    let size = size.map_or("–".into(), |size| tokens(size as f64));
    let fact = |name: &'static str, says: El| el("div").child(el("small").child(name)).child(says);
    let (class, _) = drawn_as(own);
    el("div.ct-facts")
        .class(class)
        .child(fact("Size", el("b.nums").title("Tokens").child(size)))
        .child(fact("Loaded", el("b").child(loads(own))))
        .child(fact("Replies", replies(of, own, cx)))
}

/// What the lit reply wrote in it, by its lines.
fn written(of: &Of, own: &Found, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let known = known::of_reply(&of.message(&own.reply), cx);
    let Some(thing) = &own.thing else {
        return Vec::new();
    };
    let mut wrote = known.wrote.iter().chain(&known.lists).enumerate();
    let Some((at, wrote)) = wrote.find(|(_, wrote)| wrote.memory.key == thing.key) else {
        return Vec::new();
    };
    let shown = Shown {
        file: &wrote.file,
        version: (Rc::as_ptr(&known).addr(), at),
        first: wrote.file.kind == ChangeKind::Deleted,
        whole: None,
        called: Some((own.name.clone(), "")),
    };
    vec![
        el("h4").child("Written by this reply").into(),
        changes::file(of, shown, window, cx).into(),
    ]
}

/// What it leads to or what leads to it, by their names.
fn links(of: &Of, own: &Found, name: &'static str, names: &[SharedString]) -> Vec<Child> {
    let Some(path) = own.path.as_ref().filter(|_| !names.is_empty()) else {
        return Vec::new();
    };
    let each = names.iter().map(|to| {
        let (of, from, path) = (of.clone(), own.at.clone(), memory::beside(path, to));
        el("button.link")
            .key(SharedString::from(format!("opened/{name}/{to}")))
            .title(to.clone())
            .child(to.clone())
            .press(move |_, _, cx| memory::to_beside(&of, &from, &path, cx))
    });
    let mut all: Vec<Child> = vec![el("h5").child(name).into()];
    all.extend(each.map(Child::from));
    all
}

/// What changes it and what deletes it, for one of a folder agents keep theirs in.
fn acts(of: &Of, own: &Found, file: &File) -> Option<El> {
    let path = own.path.clone().filter(|path| is_kept(path))?;
    let was = file.version.clone()?;
    let (edits, key) = (of.clone(), own.key.clone());
    let change = el("button.soft")
        .key("memory/edit")
        .child(icon("pencil", 14.))
        .child("Edit")
        .press(move |_, _, cx| memory::edit(&edits, key.clone(), cx));
    let forget = can_forget(&path).then(|| {
        let (of, home, name) = (of.clone(), own.home.clone(), own.name.clone());
        el("button.soft")
            .key("memory/forget")
            .child(icon("trash", 14.))
            .child("Forget")
            .press(move |_, window, cx| {
                memory::forget(&of, &home, (&name, &path, &was), window, cx);
            })
    });
    Some(el("div.acts").child(change).children(forget))
}

/// All of it: what it is and says, and what stands beside that.
struct Drawn {
    name: SharedString,
    article: Vec<Child>,
    aside: Vec<Child>,
}

fn drawn(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> Option<Drawn> {
    let own = found(of, at, cx)?;
    reads(of, &own, cx);
    let shows = &of.side.read(cx).memory;
    let known = shows.known(&own.key).cloned();
    let (wants, has) = (shows.waits_for(&own.key), shows.is_edited(&own.key));
    let trouble = shows.trouble(&own.shown);
    let trouble = trouble.or(known.as_ref().and_then(|own| own.error.clone()));
    let trouble = trouble.or_else(|| own.home.lacks());
    let asked = known.is_some();
    let file = known.unwrap_or_default();
    if wants && !has && file.text.is_some() {
        memory::begins(of, &own.key, window, cx);
    }
    let mut article: Vec<Child> = vec![
        card(of, &own, &file, cx).into(),
        facts(of, &own, &file, cx).into(),
    ];
    let mut aside: Vec<Child> = Vec::new();
    article.extend(written(of, &own, window, cx));
    if let Some(typed) = memory::editor(of, &own.home, &own.key, &own.name, cx) {
        article.push(el("div.ct-edits").children(typed).into());
    } else if let Some(text) = &file.text {
        let path = own.path.clone().unwrap_or(file.path.clone());
        article.push(match is_kept(&path) {
            true => {
                let at = &own.at;
                memory::text_of(of, &own.home, at, (&path, text), cx).into()
            }
            false => {
                let id = SharedString::from(format!("opened/text/{}", own.key.1));
                let text = memories::told(text).1.to_owned();
                el("div.knew-text").put(markdown(id, text).plain()).into()
            }
        });
        if is_kept(&path) {
            let leads = memory::led_to(of, &own.home, &path, text, cx);
            aside.extend(links(of, &own, "Leads to", &leads));
            let named = file.named.clone().unwrap_or_default();
            aside.extend(links(of, &own, "Named by", &named));
        }
        aside.extend(acts(of, &own, &file).map(Child::from));
    } else {
        let none = at.kind == "skill" && asked && own.path.is_none();
        let says = trouble.unwrap_or(match none {
            true => "No file of it was found.".into(),
            false => "Reading\u{2026}".into(),
        });
        article.push(el("p.none").child(says).into());
    }
    Some(Drawn {
        name: own.name,
        article,
        aside,
    })
}

/// It inside the panel, where that lies over the chat.
pub fn inside(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> Option<Inside> {
    let own = drawn(of, at, window, cx)?;
    let aside = (!own.aside.is_empty()).then(|| el("aside").children(own.aside));
    let whole = el("div.ct.ct-one")
        .child(el("article").children(own.article))
        .children(aside);
    Some(Inside {
        name: own.name,
        bare: false,
        children: vec![whole.into()],
    })
}

/// What has the keyboard of what is opened, which it takes as that opens.
struct Holds {
    focus: FocusHandle,
    of: Option<(&'static str, SharedString)>,
}

/// What is opened in the chat, for the place of that: it has room there unless the window is narrow.
pub fn at_large(chat: &str, window: &Window, cx: &App) -> Option<At> {
    if Fit::of(window).slim() {
        return None;
    }
    let at = cx.model().frame.read(cx).panel(chat, cx).at;
    let at = at.filter(is_opened)?;
    // Its reply may have been taken back.
    let held = cx.model().workspace.read(cx).held(chat)?;
    let (reply, _) = at.id.split_once('/')?;
    held.read(cx).message(reply).is_some().then_some(at)
}

/// What it is and says, with what stands beside that, as wide as the page is.
fn paper(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> El {
    let Some(own) = drawn(of, at, window, cx) else {
        return el("div.ct-paper");
    };
    let aside = (!own.aside.is_empty()).then(|| el("aside").children(own.aside));
    el("div.ct-paper")
        .child(el("article").children(own.article))
        .children(aside)
}

/// What is opened in the place of the chat that shows, and what leads back out of it.
pub fn within(window: &Window, cx: &App) -> Option<frame::Within> {
    let chat = cx.model().nav.read(cx).of_chat()?.clone();
    let at = at_large(&chat, window, cx)?;
    Some(frame::Within {
        says: leads_to(&chat, &at, cx).into(),
        leaves: Rc::new(move |cx| memory::goes_back(&Side::of(cx), &chat, &at, cx)),
    })
}

/// What one is led back to from what is opened at `at`.
fn leads_to(chat: &str, at: &At, cx: &App) -> &'static str {
    let side = cx.try_global::<super::Shared>();
    let is_led = side.is_some_and(|own| memory::is_led_to(own.0.read(cx), chat, at));
    match cx.model().nav.read(cx).place() {
        _ if is_led => "the page before",
        Place::Agent { .. } => "the sub-agent",
        _ => "the chat",
    }
}

/// It as a page in the place of the chat `chat`.
pub fn large(chat: &Entity<Chat>, window: &mut Window, cx: &mut App) -> Option<El> {
    let id = chat.read(cx).id.clone();
    let at = at_large(&id, window, cx)?;
    let side = Side::of(cx);
    let of = Of {
        side: side.clone(),
        id: id.clone(),
        chat: chat.clone(),
        wide: px(frame::page_wide(window, cx)),
    };
    let (name, glyph) = {
        let own = found(&of, &at, cx)?;
        (own.name.clone(), drawn_as(&own).1)
    };
    let rest = at
        .id
        .split_once('/')
        .map(|(_, rest)| SharedString::from(rest.to_owned()));
    let shown = (at.kind, rest.unwrap_or_default());
    let holds = window.use_keyed_state("opened/focus", cx, |_, cx| Holds {
        focus: cx.focus_handle(),
        of: None,
    });
    let focus = holds.read(cx).focus.clone();
    if holds.read(cx).of.as_ref() != Some(&shown) {
        holds.update(cx, |own, _| own.of = Some(shown.clone()));
        let focus = focus.clone();
        window.defer(cx, move |window, cx| {
            // Whoever writes in it since has it.
            if !focus.contains_focused(window, cx) {
                focus.focus(window, cx);
            }
        });
    }
    let steps = |closes: bool| {
        let (side, id, at) = (side.clone(), id.clone(), at.clone());
        move |cx: &mut App| match closes {
            true => memory::closes(&side, &id, &at, cx),
            false => memory::goes_back(&side, &id, &at, cx),
        }
    };
    let (back, close, escapes) = (steps(false), steps(true), steps(false));
    let says = format!("Back to {}", leads_to(&id, &at, cx));
    // Without tabs above what goes back in the window stands here, and what puts it away at the end.
    let back = frame::tabbed(window, cx).then(|| {
        ib("arrow-left", says)
            .key("opened/back")
            .occlude()
            .press(move |_, _, cx| back(cx))
    });
    let name_of = el("div.title")
        .child(icon(glyph, 16.))
        .child(el("b.named").role("heading").child(name.clone()));
    let title = back.into_iter().chain([name_of]).collect();
    let closes = ib("x", "Close")
        .key("opened/close")
        .press(move |_, _, cx| close(cx));
    let head = frame::head_of(title, vec![closes], true, window, cx);
    let key = SharedString::from(format!("opened/{id}/{}/{}", shown.0, shown.1));
    let handle = side.update(cx, |side, _| side.scroll(key.clone()));
    // It is moved as it was drawn, and drawn again for no words its chat's reply writes.
    let told = made_of((at.kind, &at.id, context::told_of(chat, cx)));
    let but_for = [chat.entity_id()];
    let wide = of.wide;
    let paper = sliding_but_for(
        "panel/opened",
        key.clone(),
        wide,
        (told, &but_for),
        move |window, cx| paper(&of, &at, window, cx).into_any_element(),
    );
    let paper = el("div.scroll").key("opened/in").child(paper);
    let paper = scrolled_by(key, &handle, paper, window, cx);
    let page = el("section.ct-large")
        .key("opened")
        .role("region")
        .says(name)
        .focused_by(&focus)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" && !crate::ui::typing(window) {
                escapes(cx);
                cx.stop_propagation();
            }
        })
        .child(head)
        .child(paper);
    Some(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_shows_which_project_it_is_of_and_its_file() {
        let told = |path: &'static str| {
            let (project, file) = parts_of(path);
            (project.map(|own| &path[own]), &path[file])
        };
        assert_eq!(
            told("C:\\Users\\me\\.claude\\projects\\C--work-app\\memory\\a.md"),
            (Some("C--work-app"), "a.md")
        );
        assert_eq!(told("C:\\work\\app\\CLAUDE.md"), (Some("app"), "CLAUDE.md"));
        assert_eq!(told("/w/app/.claude/rules/b.md"), (Some("app"), "b.md"));
        assert_eq!(told("/CLAUDE.md"), (None, "CLAUDE.md"));
        assert_eq!(told("notes.md"), (None, "notes.md"));
    }

    #[test]
    fn a_memory_is_called_by_its_name_alone() {
        let kept = "C:\\Users\\me\\.claude\\projects\\C--work-app\\memory";
        assert_eq!(called(&format!("{kept}\\wind.md")), "wind");
        assert_eq!(called(&format!("{kept}\\MEMORY.md")), "MEMORY.md");
        assert_eq!(called("C:\\work\\app\\CLAUDE.md"), "CLAUDE.md");
    }
}
