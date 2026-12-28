//! What an agent proposes to change, change by change: why, what it saves, and every line of it. Nothing of
//! that is done before its reader says so, and what was done can be taken back.
use super::{
    data::{Look, Proposal, Proposed, ProposedFile},
    state::Files,
    tidy::{Chat, came_to},
    words::{self, ago, size},
};
use crate::{
    kit::{El, danger, el, go, icon, many, nums, sure},
    model::{HasModel, Hunk},
    panel::diff,
    sidebar,
    ui::made_of,
};
use gpui_kit::{App, Entity, SharedString, Window};
use serde_json::json;

pub fn draw(
    files: &Entity<Files>,
    look: &Look,
    id: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Vec<El> {
    let key = (files.read(cx).at(cx).unwrap_or_default(), id.clone());
    let known = files.read(cx).proposal_of(&key).cloned();
    let begun = look.proposals.iter().find(|own| own.id == *id).cloned();
    let back = {
        let own = files.clone();
        el("button.link")
            .key("context/prop/back")
            .child("To tidy up")
            .press(move |_, _, cx| {
                own.update(cx, |files, cx| files.shows(None, cx));
            })
    };
    let read = known.as_ref().and_then(|own| own.as_ref().ok()).cloned();
    let chat = files.read(cx).chat_of(&key, cx);
    let works = !files.read(cx).is_settled(&key, cx);
    let now = cx.now() / 1000;
    let about = read.as_ref().map(|own| own.about.clone());
    let about = about.or_else(|| Some(begun.as_ref()?.about.clone()));
    let title = about.map(|about| el("span").child(format!("/ {}", words::capital(&about))));
    let goes = chat.as_ref().map(|Chat { id, .. }| {
        let id = id.clone();
        el("button.soft.small")
            .key("context/prop/chat")
            .child(icon("message-circle", 14.))
            .child("Its chat")
            .press(move |_, _, cx| sidebar::open(&id, cx))
    });
    let way = el("div.cx-legend")
        .child(back)
        .children(title)
        .child(el("span.gap"))
        .children(goes);
    let own = match known {
        // It shows as soon as its copies are read.
        None => return vec![way],
        Some(Err(error)) => {
            let away = begun.map(|own| puts_away(files, &own.id, (None, works), cx));
            return vec![way.children(away), danger(error)];
        }
        Some(Ok(own)) => own,
    };
    let way = way.child(puts_away(files, &own.id, (Some(&own), works), cx));
    let mark = match works {
        true => sidebar::working(),
        false => icon("sparkles", 18.),
    };
    let says = came_to(Some(&own), works);
    let at = begun.map_or(own.at, |own| own.at);
    let head = el("div.cx-came")
        .child(mark)
        .child(el("b").role("status").child(says))
        .child(el("time").child(ago(at, now)));
    let mut all = vec![head];
    if !own.summary.is_empty() {
        all.push(el("p.cx-says-it").child(own.summary.clone()));
    }
    if !own.strays.is_empty() {
        let names: Vec<&str> = own
            .strays
            .iter()
            .map(|path| path.rsplit('/').next().unwrap_or(path))
            .collect();
        let files = many(names.len(), "file", "files");
        all.push(danger(format!(
            "Its agent changed {files} itself, against what it was told: {}",
            names.join(", ")
        )));
    }
    if let Some(trouble) = &own.trouble {
        all.push(danger(trouble.clone()));
    }
    let can = |change: &&Proposed| !change.done && change.trouble.is_none();
    let left: Vec<&Proposed> = own.changes.iter().filter(can).collect();
    if left.len() > 1 && !works {
        let ids: Vec<SharedString> = left.iter().map(|change| change.id.clone()).collect();
        // Another set of them is another button: a press on one never means the other.
        let key = SharedString::from(format!("context/prop/all/{}", ids.join(",")));
        let button = go(format!("Do all {}", left.len())).key(key);
        let every = accepts(files, &own.id, ids, cx, button);
        all.push(
            el("div.acts")
                .child(every)
                .children(saves_says(own.less).map(|says| el("small").child(says))),
        );
    }
    for change in &own.changes {
        all.push(drawn(files, &own, change, works, window, cx));
    }
    vec![way, el("div.cx-prop").children(all)]
}

/// What a change makes of the tokens every chat it is for begins with.
fn saves_says(saves: i64) -> Option<String> {
    match saves {
        0 => None,
        1.. => Some(format!("{} less at every start", size(saves as u64))),
        _ => Some(format!(
            "{} more at every start",
            size(saves.unsigned_abs())
        )),
    }
}

/// `button` with the changes `ids` made as it is pressed.
fn accepts(
    files: &Entity<Files>,
    proposal: &SharedString,
    ids: Vec<SharedString>,
    cx: &App,
    button: El,
) -> El {
    let (own, proposal) = (files.clone(), proposal.clone());
    button
        .disabled(files.read(cx).rests(&proposal, cx))
        .press(move |_, _, cx| {
            let request = json!({ "op": "accept", "id": proposal, "changes": ids });
            let says = |count: usize| match count {
                1 => "Done.".to_owned(),
                count => format!("{} done.", many(count, "change", "changes")),
            };
            own.update(cx, |files, cx| files.changes(request, says, cx))
                .detach();
        })
}

fn drawn(
    files: &Entity<Files>,
    own: &Proposal,
    change: &Proposed,
    works: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let title = match change.title.is_empty() {
        true => "A change".into(),
        false => change.title.clone(),
    };
    let name = el("span.name")
        .child(el("span").child(title))
        .children((!change.why.is_empty()).then(|| el("small").child(change.why.clone())));
    let saves = saves_says(change.less).map(|says| el("strong").child(says));
    let act = match change.done {
        false if works || change.trouble.is_some() => None,
        false => {
            let button = el("button.soft")
                .key(SharedString::from(format!("context/do/{}", change.id)))
                .child("Do it");
            Some(accepts(files, &own.id, vec![change.id.clone()], cx, button))
        }
        true => change.undo.clone().map(|undo| {
            let (own, proposed) = (files.clone(), own.id.clone());
            let environment = files.read(cx).at(cx).unwrap_or_default();
            el("button.soft")
                .key(SharedString::from(format!("context/undo/{}", change.id)))
                .disabled(files.read(cx).rests(&proposed, cx))
                .child("Undo")
                .press(move |_, _, cx| {
                    own.update(cx, |files, cx| files.undoes(&environment, &undo, cx));
                })
        }),
    };
    let done = change
        .done
        .then(|| el("span.cx-done").child(icon("check", 14.)).child("Done"));
    let header = el("header")
        .child(name)
        .children(saves)
        .children(done)
        .children(act);
    let mut all = vec![header];
    let trouble = change.trouble.clone();
    all.extend(trouble.map(|why| el("p.cx-warned").child(why)));
    all.extend(change.skills.iter().map(|own| {
        let to = match own.to {
            Some(to) => words::off(to),
            None => "On",
        };
        el("div.cx-row")
            .child(icon("sparkles", 15.))
            .child(el("span.name").child(el("span").child(own.name.clone())))
            .child(el("span.cx-used.one").child(el("small").child(to)))
    }));
    // The lines of a small change show at once, those of a large one as their reader asks.
    let theirs = change.files.iter().filter(|file| !file.itself).count();
    for (at, file) in change.files.iter().enumerate() {
        let small = theirs <= 2 && file.added + file.removed <= 40;
        let of = (own, change, small);
        all.push(changed(files, of, (at, file), window, cx));
    }
    el("section.cx-change")
        .key(SharedString::from(format!("context/change/{}", change.id)))
        .class_if(change.done, "done")
        .children(all)
}

/// A file of a change, folded to its name or with its lines.
fn changed(
    files: &Entity<Files>,
    (own, change, small): (&Proposal, &Proposed, bool),
    (at, file): (usize, &ProposedFile),
    window: &mut Window,
    cx: &mut App,
) -> El {
    // What becomes of a list by itself stands beside what its agent made of it.
    let itself = if file.itself { "/itself" } else { "" };
    let named = format!("{}/{}{itself}", change.id, file.path);
    let toggled = SharedString::from(format!("change/{named}"));
    let open = small != files.read(cx).open.contains(&toggled);
    let word = match file.kind.as_ref() {
        _ if file.itself => Some("By itself"),
        "added" => Some("New"),
        "deleted" => Some("Deleted"),
        _ => None,
    };
    let newer = file.changed && !change.done;
    let others = file.others.filter(|_| !change.done);
    let others = others.map(|count| format!("with {}", many(count, "other file", "other files")));
    let small = word.map(str::to_owned).into_iter().chain(others);
    let small: Vec<El> = small.map(|word| el("small").child(word)).collect();
    let toggles = files.clone();
    let sum = el("button.file-sum")
        .key(SharedString::from(format!("context/file/{named}")))
        .title(file.path.clone())
        .expanded(open)
        .child(
            icon("chevron-right", 13.)
                .class("turn")
                .class_if(open, "down"),
        )
        .child(el("span").child(file.name.clone()))
        .children(file.project.as_ref().map(|project| {
            // What is for all of them goes by that name, and a project by its own.
            let every = project.as_ref() == "every project";
            let name = if every {
                "Every project".into()
            } else {
                project.clone()
            };
            el("small").child(name)
        }))
        .children(small)
        .children(newer.then(|| el("small.cx-warned").child("Changed since")))
        .child(nums(file.added, file.removed))
        .press(move |_, _, cx| super::toggle(&toggles, &toggled, cx));
    let lines = open.then(|| {
        let hunks: Vec<Hunk> = file
            .hunks
            .iter()
            .map(|own| Hunk {
                old_start: own.old_start,
                old_lines: own.old_lines,
                new_start: own.new_start,
                new_lines: own.new_lines,
                lines: own.lines.clone(),
            })
            .collect();
        let id = SharedString::from(format!("context/diff/{}/{}/{at}", own.id, change.id));
        // What stands around its lines may be another though they are the same.
        let lines = hunks
            .iter()
            .map(|own| (own.old_start, own.new_start, &own.lines));
        let made = made_of((&change.id, lines.collect::<Vec<_>>()));
        diff(id, &file.path, &hunks, made, window, cx)
    });
    el("div.file")
        .class_if(open, "open")
        .child(sum)
        .children(lines)
}

/// Lets go of the proposal, which its reader is asked about unless all of it is done: `own` is what was read of
/// it, by an agent that still `works` on it or came to its end. What they would let go of are the changes yet
/// to be made: one that is taken back meanwhile is another of these, and is asked about.
fn puts_away(
    files: &Entity<Files>,
    id: &SharedString,
    (own, works): (Option<&Proposal>, bool),
    cx: &App,
) -> El {
    let seen: Option<Vec<SharedString>> = own.map(|own| {
        let changes = own.changes.iter().filter(|change| !change.done);
        changes.map(|change| change.id.clone()).collect()
    });
    let left = seen.as_ref().map_or(0, Vec::len);
    let is_done = !works && left == 0 && own.is_some();
    let (own, id) = (files.clone(), id.clone());
    let puts = move |cx: &mut App| {
        own.update(cx, |files, cx| files.puts_away(&id, seen.clone(), cx));
    };
    let text = match (works, left) {
        (true, _) => "Its agent still looks into it. Its chat stays.".to_owned(),
        (false, 0) => "Its copies go. Its chat stays.".to_owned(),
        (false, left) => format!(
            "{} that you did not do go with it. Its chat stays.",
            many(left, "change", "changes")
        ),
    };
    el("button.soft.small")
        .key("context/prop/away")
        .disabled(files.read(cx).is_busy(cx))
        .child(icon("trash", 14.))
        .child("Put away")
        .press(move |_, window, cx| {
            if is_done {
                return puts(cx);
            }
            let (puts, text) = (puts.clone(), text.clone());
            let yes = move |_: &mut Window, cx: &mut App| puts(cx);
            sure("Put this proposal away?", "Put away")
                .text(text)
                .danger()
                .ask(yes, window, cx);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_tells_what_it_makes_of_every_start() {
        let says = |less| saves_says(less);
        assert_eq!(says(1700).as_deref(), Some("1.7K less at every start"));
        assert_eq!(says(-40).as_deref(), Some("40 more at every start"));
        assert_eq!(says(0), None);
    }
}
