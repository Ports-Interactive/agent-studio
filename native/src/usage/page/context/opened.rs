//! One file opened at the side of the page: which it is for and when it loads, what it says, how it came to
//! be, by which chats and for which words of their user, who read it since, and what it leads to. There it
//! is changed, switched, moved and deleted.
use super::{
    data::{self, Event, Item, Kind, Loads, Look, Off, Opened},
    rows::{Shows, list},
    state::{Beside, Files, Key},
    toggle,
    words::{self, ago, day, icon_of, loaded, spark, tokens},
};
use crate::{
    chat::open_at,
    frame::{Fit, clear_over, tabbed, window_keys},
    kit::{Child, El, area, el, go, ib, icon, item, many, menu, nums, scrolled_by, sure},
    model::HasModel,
    panel::each_link,
    sidebar,
    text::{markdown, selectable},
};
use agent_studio_core::memories;
use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, ScrollHandle, SharedString, Window,
    base::input::TextareaState,
};
use serde_json::json;

/// How many of those that read it show, and of what became of it.
const READERS: usize = 8;
const EVENTS: usize = 6;
/// From how many characters on only the beginning of a text shows at first, and how many of them are in sight
/// then for sure.
const LONG: usize = 900;
const SEEN: usize = 420;

/// What stands at the side, where something does.
pub fn draw(
    files: &Entity<Files>,
    scroll: &ScrollHandle,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    let look = files.read(cx).look(cx)?;
    let environment = files.read(cx).at(cx)?;
    let beside = files.read(cx).beside.clone()?;
    let (name, glyph, body) = match &beside {
        Beside::File(path) => {
            let item = look.item(path);
            let glyph = item.map(|item| icon_of(item.kind));
            let key = (environment, path.clone());
            // What its reader wrote stays theirs, whatever became of the file.
            let writes = files.read(cx).edits.contains_key(&key);
            let name = match item {
                Some(item) => item.name.clone(),
                None if writes => path.rsplit('/').next().unwrap_or(path).to_owned().into(),
                None => "Gone".into(),
            };
            let body = match item {
                Some(item) => one(files, &look, item, &key, window, cx),
                None if writes => editor(files, &name, &key, cx),
                None => vec![
                    el("p.none")
                        .child("This file is not there any more.")
                        .into(),
                ],
            };
            (name, glyph, body)
        }
        Beside::Some { name, paths } => {
            let items: Vec<&Item> = paths.iter().filter_map(|path| look.item(path)).collect();
            let shows = Shows {
                slim: true,
                ..Shows::default()
            };
            let rows = list(files, &look, "some", (&items, 40), shows, cx);
            (
                name.clone(),
                None,
                rows.into_iter().map(Child::from).collect(),
            )
        }
    };
    let back = files.read(cx).can_go_back().then(|| {
        let own = files.clone();
        ib("arrow-left", "Back")
            .key("context/back")
            .press(move |_, _, cx| own.update(cx, |files, cx| files.goes_back(cx)))
    });
    let own = files.clone();
    let keys = (!tabbed(window, cx)).then(|| window_keys(window)).flatten();
    let title = el("div.title")
        .children(
            glyph
                .filter(|_| back.is_none())
                .map(|glyph| icon(glyph, 15.)),
        )
        .child(
            el("b.named")
                .role("heading")
                .title(name.clone())
                .child(name),
        );
    let head = el("header.head").key("context/side/head");
    // As wide as `.cx-box`, and as the page on a phone.
    let fit = Fit::of(window);
    let wide = if fit.phone() { fit.wide } else { 420. };
    let head = clear_over(head, wide, window, cx)
        .children(back)
        .child(title)
        .child(el("span.gap"))
        .child(
            ib("x", "Close")
                .key("context/close")
                .press(move |_, _, cx| own.update(cx, |files, cx| files.closes(cx))),
        )
        .children(keys);
    let scrolls = match &beside {
        Beside::File(path) => format!("context/side/{path}"),
        Beside::Some { name, .. } => format!("context/side/{name}"),
    };
    let inner = el("div.scroll.panel-in").key("context/in").children(body);
    Some(
        el("aside.panel.over.cx-side")
            .key("context/file")
            .role("complementary")
            .says("File")
            .style("width:100%;height:100%")
            .child(head)
            .child(scrolled_by(
                SharedString::from(scrolls),
                scroll,
                inner,
                window,
                cx,
            )),
    )
}

fn heading(name: &'static str) -> Child {
    el("h4").child(name).into()
}

fn fact(name: &'static str, says: impl Into<Child>) -> El {
    el("div")
        .child(el("dt").child(name))
        .child(el("dd").child(says))
}

/// Which it is for, when it loads and what it takes, with what is the matter.
fn facts(look: &Look, item: &Item, cx: &App) -> El {
    // One that is off takes nothing before it is on again.
    let when = match item.off {
        Some(Off::Off) => "at every start when on",
        _ => "at every start",
    };
    let size = match item.named.or(item.listed) {
        Some(listed) if item.tokens > 0 => {
            let (listed, all) = (words::size(listed), words::size(item.tokens));
            format!("{listed} {when}, {all} when used")
        }
        Some(listed) => format!("{} {when}", tokens(listed)),
        None => tokens(item.tokens),
    };
    let mut loads = loaded(item.loads).to_owned();
    if let Some(off) = item.off {
        loads = match off {
            Off::Off => "Off".into(),
            Off::Name => format!("{loads}, listed by its name alone"),
        };
    }
    let files = (!item.paths.is_empty()).then(|| {
        let first: Vec<&str> = item.paths.iter().take(3).map(|own| own.as_ref()).collect();
        let more = item.paths.len() - first.len();
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        let all: Vec<&str> = item.paths.iter().map(|own| own.as_ref()).collect();
        fact("Files", format!("{}{more}", first.join(", "))).title(all.join("\n"))
    });
    let within = item
        .within
        .as_ref()
        .filter(|_| item.project.is_some() && item.loads != Loads::Start);
    let within = within.map(|within| fact("Files", format!("{within}/**")));
    let account = item.account.as_ref().and_then(|id| {
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        Some(fact("Account", fleet.account_of(id)?.name.clone()))
    });
    let flags: Vec<&str> = item
        .flags
        .iter()
        .map(|own| words::flag(*own, item.kind))
        .collect();
    let flags =
        (!flags.is_empty()).then(|| fact("Mind", el("span.cx-warned").child(flags.join(", "))));
    // Many are called the same, and a skill that comes with its agent lies nowhere.
    let lies = (!item.path.starts_with("skill:")).then(|| {
        let id = SharedString::from(format!("context/path/{}", item.path));
        let path = el("dd").put(selectable(id, words::native(&item.path)));
        el("div").child(el("dt").child("File")).child(path)
    });
    el("dl.cx-facts")
        .child(fact("For", words::of(item, look)))
        .child(fact("Loaded", loads))
        .child(fact("Size", size))
        .children(files.or(within))
        .children(account)
        .children(lies)
        .children(flags)
}

fn one(
    files: &Entity<Files>,
    look: &Look,
    item: &Item,
    key: &Key,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let mut all: Vec<Child> = vec![facts(look, item, cx).into()];
    if files.read(cx).edits.contains_key(key) {
        all.extend(editor(files, &item.name, key, cx));
        return all;
    }
    let opened = match files.read(cx).opened(key) {
        Some(Ok(opened)) => opened.clone(),
        Some(Err(error)) => {
            all.push(crate::kit::danger(error.clone()).into());
            return all;
        }
        None => return all,
    };
    all.extend(says(files, item, &opened, cx));
    let folded = !files.read(cx).open.contains("text");
    if let Some(why) = opened
        .why
        .as_ref()
        .filter(|_| folded && !shows_why(&opened))
    {
        let why = el("p.cx-why")
            .child(el("b").child("Why"))
            .children(crate::kit::rich(why));
        all.push(why.into());
    }
    all.push(story(files, look, item, &opened, cx).into());
    if !opened.leads.is_empty() {
        all.push(heading("Leads to"));
        let own = opened.leads.iter().map(|lead| {
            let (own, path) = (files.clone(), lead.path.clone());
            el("button.soft.small")
                .key(SharedString::from(format!("context/lead/{}", lead.path)))
                .child(el("span").child(lead.name.clone()))
                .press(move |_, _, cx| {
                    own.update(cx, |files, cx| {
                        let from = files.beside.clone();
                        files.opens(&path, from, cx);
                    });
                })
        });
        all.push(el("div.cx-links").children(own.collect::<Vec<_>>()).into());
    }
    all.push(acts(files, look, item, &opened, key, window, cx).into());
    all
}

/// Whether why it was written is in sight in the text itself.
fn shows_why(opened: &Opened) -> bool {
    let Some(text) = &opened.text else {
        return false;
    };
    let (_, body) = memories::told(text);
    let body = body.trim();
    let at = ["**Why", "Why:"]
        .iter()
        .filter_map(|word| body.find(word))
        .min();
    is_long(body)
        .then_some(())
        .map_or(at.is_some(), |()| at.is_some_and(|at| at < SEEN))
}

fn is_long(body: &str) -> bool {
    body.chars().count() > LONG || body.lines().count() > 14
}

/// What it says, from its beginning, and all of it once that is asked for.
fn says(files: &Entity<Files>, item: &Item, opened: &Opened, cx: &mut App) -> Vec<Child> {
    let about = item.about.clone().map(|about| {
        let id = SharedString::from(format!("context/about/{}", item.path));
        el("p.none").put(selectable(id, about))
    });
    let Some(text) = &opened.text else {
        let none = match item.of {
            super::data::Of::Yours => "It has no text.",
            _ => "It comes with its agent, which keeps its text.",
        };
        return about
            .into_iter()
            .chain([el("p.none").child(none)])
            .map(Child::from)
            .collect();
    };
    let (_, body) = memories::told(text);
    let body = body.trim();
    let whole = files.read(cx).open.contains("text");
    let long = is_long(body);
    // Links to files that are there lead to them.
    let linked = each_link(body, |name, words| {
        let plain = |own: &str| own.trim_end_matches(".md").to_lowercase();
        let lead = opened.leads.iter().find(|lead| {
            let own = lead.path.rsplit('/').next().unwrap_or(&lead.path);
            plain(own) == plain(name)
        })?;
        Some(format!(
            "[{}](memory:{})",
            words.unwrap_or(name),
            encoded(&lead.path)
        ))
    });
    let own = files.clone();
    let goes = move |path: SharedString, _: &mut Window, cx: &mut App| {
        own.update(cx, |files, cx| {
            let from = files.beside.clone();
            files.opens(&decoded(&path), from, cx);
        });
    };
    let id = SharedString::from(format!("context/text/{}", item.path));
    let text = el("div.cx-says")
        .class_if(long && !whole, "short")
        .put(markdown(id, linked).plain().leads(goes))
        .children((long && !whole).then(|| el("i.cx-fade")));
    let all = files.clone();
    let more = long.then(|| {
        el("button.cx-more")
            .key("context/text")
            .style("margin-left:0")
            .child(if whole { "Show less" } else { "Show all of it" })
            .press(move |_, _, cx| toggle(&all, "text", cx))
    });
    let text = (!body.is_empty()).then_some(text);
    about
        .into_iter()
        .chain(text)
        .chain(more)
        .map(Child::from)
        .collect()
}

/// A path as a link of the text may hold it.
fn encoded(path: &str) -> String {
    path.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' => char::from(byte).to_string(),
            _ => format!(".{byte:02x}"),
        })
        .collect()
}

fn decoded(name: &str) -> SharedString {
    let mut bytes = Vec::with_capacity(name.len());
    let mut rest = name.as_bytes();
    while let Some((first, more)) = rest.split_first() {
        let own = more.get(..2).filter(|_| *first == b'.');
        let own = own.and_then(|own| u8::from_str_radix(std::str::from_utf8(own).ok()?, 16).ok());
        match own {
            Some(byte) => {
                bytes.push(byte);
                rest = &more[2..];
            }
            None => {
                bytes.push(*first);
                rest = more;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned().into()
}

fn event(glyph: &'static str, children: Vec<El>) -> El {
    el("div.cx-event")
        .child(el("i").child(icon(glyph, 14.)))
        .child(el("div").children(children))
}

/// The chat a change was made in, which opens at that reply.
fn chat_link(chat: &super::data::Writer, reply: Option<&SharedString>) -> El {
    let (id, reply) = (chat.id.clone(), reply.cloned());
    let key = format!("context/chat/{id}/{}", reply.as_deref().unwrap_or_default());
    el("button.link")
        .key(SharedString::from(key))
        .child(chat.title.clone())
        .press(move |_, _, cx| {
            open_at(&id, reply.as_ref(), cx);
        })
}

/// How it came to be, from who read it last back to who wrote it.
fn story(files: &Entity<Files>, look: &Look, item: &Item, opened: &Opened, cx: &mut App) -> El {
    let now = cx.now() / 1000;
    let mut events: Vec<El> = Vec::new();
    let did = |says: Vec<Child>, at: Option<String>| {
        el("div.cx-did")
            .child(el("span.cx-who").children(says))
            .children(at.map(|at| el("time").child(at)))
    };
    let done = match item.kind {
        Kind::Skill => "Used by",
        Kind::Memory => "Read by",
        _ => "Loaded by",
    };
    if item.used.chats > 0 {
        let open = files.read(cx).open.contains("readers");
        let chats = many(item.used.chats, "chat", "chats");
        let who = did(
            vec![format!("{done} {chats}").into()],
            item.used.last.map(|last| ago(last, now)),
        );
        let toggles = files.clone();
        let who = match opened.readers.is_empty() {
            true => who,
            false => el("button")
                .key("context/readers")
                .expanded(open)
                .says(format!("{done} {chats}"))
                .child(who)
                .press(move |_, _, cx| toggle(&toggles, "readers", cx)),
        };
        let mut own = vec![who];
        if !item.used.weeks.is_empty() {
            own.push(spark(&item.used.weeks));
        }
        if open {
            let shown = super::rows::shown(files.read(cx), "readers", READERS);
            let rows = opened.readers.iter().take(shown).map(|reader| {
                let id = reader.id.clone();
                el("button")
                    .key(SharedString::from(format!("context/reader/{id}")))
                    .child(el("span").child(reader.title.clone()))
                    .child(el("time").child(ago(reader.last, now)))
                    .press(move |_, _, cx| sidebar::open(&id, cx))
            });
            own.push(el("div.cx-readers").children(rows.collect::<Vec<_>>()));
            let all = opened.readers.len();
            own.extend(super::rows::more(
                files,
                "readers",
                (shown.min(all), all),
                30,
                "",
            ));
        }
        events.push(event("eye", own));
    } else {
        let says = words::capital(&words::used_says(item, look.counted, now));
        events.push(event("eye", vec![did(vec![says.into()], None)]));
    }
    let shown = super::rows::shown(files.read(cx), "story", EVENTS);
    for own in opened.story.iter().take(shown) {
        events.push(change(own, now, &did));
    }
    let known = opened.story.iter().any(|own| own.fresh);
    if opened.story.len() <= shown && !known {
        let says = match &item.of {
            super::data::Of::Yours => {
                format!("Written before {}, or by hand", day(look.since, now))
            }
            super::data::Of::Plugin(name) => format!("Comes with the plugin {name}"),
            super::data::Of::Synced => "Comes from claude.ai".into(),
            super::data::Of::Agent => "Comes with its agent".into(),
        };
        events.push(event("plus", vec![el("small").child(says)]));
    }
    let all = opened.story.len();
    let more = super::rows::more(files, "story", (shown.min(all), all), 20, " changes");
    el("div.cx-story")
        .child(el("i.cx-thread"))
        .children(events)
        .children(more)
}

/// Something that was made of it, by whom and for which words.
fn change(own: &Event, now: i64, did: &dyn Fn(Vec<Child>, Option<String>) -> El) -> El {
    let (glyph, word) = match (own.deleted, own.fresh) {
        (true, _) => ("trash", "Deleted"),
        (_, true) => ("plus", "Written"),
        _ => ("pencil", "Changed"),
    };
    let who: Vec<Child> = match (&own.chat, &own.commit) {
        (Some(chat), _) => vec![
            format!("{word} by ").into(),
            chat_link(chat, own.reply.as_ref()).into(),
        ],
        (None, Some(commit)) => vec![format!("{word}: {commit}").into()],
        (None, None) => vec![format!("{word} by a chat that is gone").into()],
    };
    let lines = (own.added + own.removed > 0).then(|| nums(own.added, own.removed));
    let commit = own.commit.as_ref().filter(|_| own.chat.is_some());
    let asked = own
        .asked
        .as_ref()
        .map(|asked| el("blockquote").child(asked.clone()));
    let children = [
        Some(did(who, Some(day(own.at, now)))),
        lines,
        commit.map(|own| el("small").child(own.clone())),
        asked,
    ];
    event(glyph, children.into_iter().flatten().collect())
}

/// The file as it was read here, a skill with all its folder held.
fn seen(item: &Item, opened: &Opened) -> serde_json::Value {
    let was = opened
        .version
        .clone()
        .unwrap_or_else(|| item.version.clone());
    let mut seen = json!({ "path": item.path, "was": was });
    if let Some(holds) = &opened.holds {
        seen["holds"] = json!(holds);
    }
    seen
}

/// What can be done with it.
fn acts(
    files: &Entity<Files>,
    look: &Look,
    item: &Item,
    opened: &Opened,
    key: &Key,
    _: &mut Window,
    cx: &mut App,
) -> El {
    let busy = files.read(cx).rests(&item.path, cx);
    let act = |id: &str, glyph: &str, name: &'static str| {
        el("button.soft")
            .key(SharedString::from(format!("context/{id}")))
            .disabled(busy)
            .child(icon(glyph, 14.))
            .child(name)
    };
    let mut all: Vec<El> = Vec::new();
    if item.is_yours() && opened.text.is_some() {
        let (own, key) = (files.clone(), key.clone());
        let text = opened.text.clone().unwrap_or_default();
        all.push(act("edit", "pencil", "Edit").press(move |_, window, cx| {
            let area = cx.new(|cx| {
                let mut state = TextareaState::new(window, cx);
                state.set_value(text.replace("\r\n", "\n"), window, cx);
                state
            });
            area.focus_handle(cx).focus(window, cx);
            own.update(cx, |files, cx| files.edits(key.clone(), area, cx));
        }));
    }
    if item.can_switch() {
        let switch = |to: Option<Off>| {
            let (own, shown) = (files.clone(), data::shown(&[item]));
            move |cx: &mut App| {
                let mut request = json!({ "op": "switch", "files": shown });
                let says = match to {
                    Some(Off::Off) => "Off from the next chat on.",
                    Some(Off::Name) => "Listed by its name alone.",
                    None => "On again.",
                };
                if let Some(to) = to {
                    request["to"] = json!(if to == Off::Off { "off" } else { "name" });
                }
                own.update(cx, |files, cx| {
                    files.changes(request, move |_| says.into(), cx)
                })
                .detach();
            }
        };
        // Each is a button of its own, for this file as it is called: a press on one never means another, whoever
        // switches it or calls it otherwise meanwhile.
        let own = |id: &str| format!("{id}/{}/{}", item.path, item.name);
        if item.kind == Kind::Skill
            && item.agent == super::data::Agent::Claude
            && item.off.is_none()
        {
            let to = switch(Some(Off::Name));
            all.push(act(&own("name"), "list", "Name only").press(move |_, _, cx| to(cx)));
        }
        let (id, name, to) = match item.off {
            Some(_) => ("turn-on", "Turn on", switch(None)),
            None => ("turn-off", "Turn off", switch(Some(Off::Off))),
        };
        all.push(act(&own(id), "power", name).press(move |_, _, cx| to(cx)));
    }
    if item.can_move() {
        let others: Vec<(SharedString, SharedString)> = look
            .named(true)
            .into_iter()
            .filter(|(at, _)| Some(*at) != item.project)
            .map(|(_, own)| (own.path.clone(), own.name.clone()))
            .collect();
        if !others.is_empty() {
            let (own, seen) = (files.clone(), seen(item, opened));
            all.push(act("move", "folder", "Move").attr("aria-haspopup", "menu").press(move |press, window, cx| {
                let (own, seen, others) = (own.clone(), seen.clone(), others.clone());
                menu("pick", press).label("Move to").above().open(move |_, _| {
                    others.iter().map(|(path, name)| {
                        let (own, seen, path, to) = (own.clone(), seen.clone(), path.clone(), name.clone());
                        item_of(name).press(move |_, cx| {
                            let request = json!({ "op": "move", "files": [seen], "to": path });
                            let to = to.clone();
                            own.update(cx, |files, cx| files.changes(request, move |_| format!("Moved to {to}."), cx)).detach();
                            own.update(cx, |files, cx| files.closes(cx));
                        }).into()
                    }).collect()
                }, window, cx);
            }));
        }
    }
    if item.can_delete() {
        let memory = item.kind == Kind::Memory;
        let name = if memory { "Forget" } else { "Delete" };
        let (own, seen, kind) = (files.clone(), seen(item, opened), item.kind);
        let path = words::native(&item.path);
        let folder = path
            .rsplit_once(['/', '\\'])
            .map(|(folder, _)| folder.to_owned());
        let what = match (folder.filter(|_| item.kind == Kind::Skill), opened.others) {
            (Some(folder), Some(others)) => {
                let others = many(others, "other file", "other files");
                format!("{folder} goes, with {others}.")
            }
            (Some(folder), None) => format!("{folder} goes."),
            (None, _) => format!("{path} goes."),
        };
        all.push(act("delete", "trash", name).press(move |_, window, cx| {
            let (own, seen, what) = (own.clone(), seen.clone(), what.clone());
            let deletes = move |_: &mut Window, cx: &mut App| {
                let request = json!({ "op": "delete", "files": [seen] });
                own.update(cx, |files, cx| {
                    files.changes(request, |_| "Deleted.".into(), cx)
                })
                .detach();
                own.update(cx, |files, cx| files.closes(cx));
            };
            let title = match kind {
                Kind::Memory => "Forget this memory?",
                Kind::Skill => "Delete this skill?",
                _ => "Delete this file?",
            };
            sure(title, name)
                .text(format!("{what} It can be taken back for a month."))
                .danger()
                .ask(deletes, window, cx);
        }));
    }
    el("div.acts").children(all)
}

fn item_of(name: &SharedString) -> crate::kit::Item {
    item(name.clone()).icon("folder")
}

fn editor(files: &Entity<Files>, name: &SharedString, key: &Key, cx: &App) -> Vec<Child> {
    let Some(edit) = files.read(cx).edits.get(key) else {
        return Vec::new();
    };
    let typed = area(&edit.area, format!("Text of {name}"), 20).key("context/area");
    let trouble = edit.trouble.clone().map(crate::kit::danger);
    let (own, saved) = (files.clone(), key.clone());
    let save = go(if edit.saving {
        "Saving\u{2026}"
    } else {
        "Save"
    })
    .key("context/save")
    .disabled(edit.saving)
    .press(move |_, _, cx| own.update(cx, |files, cx| files.saves(&saved, cx)));
    let (own, left) = (files.clone(), key.clone());
    let cancel = el("button.soft")
        .key("context/cancel")
        .disabled(edit.saving)
        .child("Cancel")
        .press(move |_, _, cx| {
            own.update(cx, |files, cx| {
                files.edits.remove(&left);
                cx.notify();
            });
        });
    let acts = el("div.acts").child(save).child(cancel);
    [
        Some(Child::from(typed)),
        trouble.map(Child::from),
        Some(acts.into()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_goes_through_a_link_and_back() {
        for path in [
            "C:/Users/me/a b (c).md",
            "/home/caf\u{e9}/x.md",
            "skill:docx",
        ] {
            let link = encoded(path);
            assert!(
                link.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)),
                "{link}"
            );
            assert_eq!(decoded(&link), path);
        }
    }
}
