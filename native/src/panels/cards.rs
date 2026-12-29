//! The cards a reply opens its pages and screens by (docs/REVAMP.md, Chat): what it made by its name, and
//! what that is.
use super::{Beside, SidePanels, found::Found, open, whole as held};
use crate::{
    chat::{Of, Piece},
    format,
    kit::{El, Press, el, icon},
    model::{Block, HasModel, Message, Place, PublishedArtifact, ScreenCard},
    panel::{Pulls, pulls},
    text::{
        artifacts::{Artifact, Fence, Language, of_message},
        marked::{Kind, lex},
    },
    ui::made_of,
};
use gpui_kit::{AnyElement, App, ElementId, IntoElement, SharedString, Window};

/// What a card opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// A page, on claude.ai or of the reply's own text.
    Page,
    Screen,
    /// A pull request.
    Pull,
}

/// The card of something called `title`, which is a `kind`.
fn card_of(
    key: impl Into<ElementId>,
    sign: &str,
    title: &SharedString,
    kind: &'static str,
    press: impl Fn(&Press, &mut Window, &mut App) + 'static,
) -> El {
    el("button.card")
        .key(key)
        .child(icon(sign, 16.))
        .child(el("b").child(title.clone()))
        .child(el("small").child(kind))
        .press(press)
}

fn written(key: impl Into<ElementId>, found: Found) -> El {
    let (sign, kind) = match found.artifact.language {
        Language::Svg => ("image", "Drawing"),
        _ => ("app-window", "Page"),
    };
    let (title, id) = (found.artifact.title.clone(), found.artifact.id.clone());
    card_of(key, sign, &title, kind, move |_, _, cx| open_page(&id, cx))
}

/// Opens the page `id` of a reply beside the chat the window shows.
fn open_page(id: &SharedString, cx: &mut App) {
    let Some(chat) = cx.model().nav.read(cx).chat().cloned() else {
        return;
    };
    let Some(messages) = held(&chat, cx) else {
        return;
    };
    let mut messages = messages.read(cx).messages.iter().rev();
    let holds = messages.find(|message| message.is_reply() && Found::of(message, id).is_some());
    if let Some(message) = holds.map(|message| message.id.clone()) {
        let id = id.clone();
        open(&chat, Beside::Artifact { message, id }, cx);
    }
}

/// The card of an artifact, as an answer shows one in place of its code: it opens it beside the chat the
/// window shows.
pub fn artifact_card(id: impl Into<ElementId>, artifact: &Artifact, _: &App) -> AnyElement {
    written(id, Found::written(artifact.clone())).into_any_element()
}

/// The card an artifact becomes that its reply is still writing, with how far it got.
pub fn writing_card(title: &SharedString, source: &str, _: &App) -> AnyElement {
    let lines = match source {
        "" => 0,
        source => source.split('\n').count(),
    };
    let count = format::english(lines as f64, 0);
    let lines = if lines == 1 { "line" } else { "lines" };
    el("div.card.busy")
        .child(el("i.light.work"))
        .child(el("b").child(title.clone()))
        .child(el("small").child(format!("Writing, {count} {lines}")))
        .into_any_element()
}

/// The card of a page the reply showed with its tool, at its marker in the answer.
pub fn card(of: &Of, id: &str, cx: &mut App) -> Option<Piece> {
    let message = of.read(cx)?;
    let revision = Found::shown(message, id)?.artifact.revision;
    let (of, id) = (of.clone(), SharedString::from(id.to_owned()));
    let key = of.key(format!("artifact/{id}"));
    let card = Piece::new(key.clone(), revision.unwrap_or_default(), move |_, cx| {
        let found = of.read(cx).and_then(|message| Found::shown(message, &id));
        let card = found.map(|found| written(key.clone(), found));
        card.unwrap_or_else(|| el("div")).into_any_element()
    });
    Some(card.slides())
}

/// The claude.ai artifact a reply published or opened: it opens beside the chat, in the window's own
/// claude.ai session, or in the browser where the window shows no such pages.
fn page_card(key: SharedString, of: &Of, page: &PublishedArtifact, in_window: bool) -> El {
    let (chat, message, opened) = (of.chat_id.clone(), of.message.clone(), page.clone());
    card_of(
        key,
        "app-window",
        &page.title,
        "Page",
        move |_, _, cx| match in_window {
            true => {
                let (message, id) = (message.clone(), opened.id.clone());
                open(&chat, Beside::Page { message, id }, cx);
            }
            false => cx.open_url(&opened.url),
        },
    )
}

fn screen_card(key: SharedString, screen: &ScreenCard) -> El {
    let place = Place::Screen {
        environment: screen.environment_id.clone(),
        id: screen.id.clone(),
    };
    card_of(
        key,
        "layout-dashboard",
        &screen.title,
        "Screen",
        move |_, _, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(place.clone(), cx));
        },
    )
}

/// The artifacts that follow a reply's answer: those it shows as code, and those of its earlier
/// comments, which a short closing status can follow. What the answer, or a message the agent sent
/// on the way, shows as a card is not told twice.
fn following(message: &Message) -> Vec<Artifact> {
    let mut all = of_message(message);
    if all.is_empty() {
        return all;
    }
    let sent = message.blocks.iter().filter_map(|block| match block {
        Block::Activity(own) => {
            let progress = own.progress.as_ref()?;
            let told = message.interim.iter().any(|told| told.id == progress.id);
            told.then(|| own.text.to_string())
        }
        _ => None,
    });
    for text in std::iter::once(message.text()).chain(sent) {
        for token in lex(&text) {
            let Kind::Code {
                info: Some(info),
                text,
                closed: true,
            } = token.kind
            else {
                continue;
            };
            if let Some(fence) = Fence::read(&info)
                && fence.is_shown(&text)
            {
                all.retain(|artifact| !artifact.is(fence.language, &text));
            }
        }
    }
    all
}

/// The cards of the pages, screens and pull requests a reply made that its answer does not place itself.
pub fn cards(of: &Of, cx: &mut App) -> Vec<(Made, Piece)> {
    let in_window = SidePanels::of(cx).read(cx).shows_sites;
    let makes = |message: &Message| message.tools().any(pulls::makes_one);
    let pulls = of.read(cx).is_some_and(makes).then(|| Pulls::of(cx));
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    // While it runs its work shows what it says on the way, with the pages in it.
    let artifacts = match message.is_running() {
        true => Vec::new(),
        false => following(message),
    };
    let (pages, screens) = (message.published_artifacts.clone(), message.screens.clone());
    // Read where it is: a reply can hold thousands of calls, and is made again with whatever arrives for one.
    let pulls = pulls.map(|own| pulls::made_by(&of.chat_id, message, own.read(cx)));
    let pulls = pulls.unwrap_or_default();
    let mut cards = Vec::new();
    for page in pages {
        let key = of.key(format_args!("page/{}", page.id));
        let version = made_of((page.revision, &page.title, in_window));
        let (name, of) = (key.clone(), of.clone());
        cards.push((
            Made::Page,
            Piece::new(key, version, move |_, _| {
                page_card(name.clone(), &of, &page, in_window).into_any_element()
            })
            .slides(),
        ));
    }
    for screen in screens {
        let key = of.key(format_args!("screen/{}", screen.id));
        let version = made_of((screen.revision, &screen.title));
        let name = key.clone();
        cards.push((
            Made::Screen,
            Piece::new(key, version, move |_, _| {
                screen_card(name.clone(), &screen).into_any_element()
            })
            .slides(),
        ));
    }
    for pull in pulls {
        let key = of.key(format_args!("pull/{}", pull.number));
        let stands = (pull.stands(), pull.added, pull.removed);
        let version = made_of((&pull.title, pull.number, stands));
        let (name, chat) = (key.clone(), of.chat_id.clone());
        cards.push((
            Made::Pull,
            Piece::new(key, version, move |_, _| {
                pulls::card(name.clone(), &chat, &pull).into_any_element()
            })
            .slides(),
        ));
    }
    for artifact in artifacts {
        let key = of.key(format_args!("written/{}", artifact.id));
        let version = made_of((artifact.source.len(), &artifact.title));
        let name = key.clone();
        cards.push((
            Made::Page,
            Piece::new(key, version, move |_, _| {
                written(name.clone(), Found::written(artifact.clone())).into_any_element()
            })
            .slides(),
        ));
    }
    cards
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn titles(message: serde_json::Value) -> Vec<String> {
        let message: Message = serde_json::from_value(message).unwrap();
        let found = following(&message);
        found.iter().map(|own| own.title.to_string()).collect()
    }

    fn said(id: &str, text: &str) -> serde_json::Value {
        json!({ "type": "activity", "text": text, "progress": { "id": id, "revision": 1 } })
    }

    #[test]
    fn what_an_answer_shows_as_a_card_is_not_told_twice() {
        let named = "```html Report\n<p>1</p>\n```";
        let code = "```svg\n<svg/>\n```";
        let answer = |text: String| json!({ "type": "markdown", "text": text });
        let both = json!({ "id": "m", "role": "assistant",
            "blocks": [answer(format!("{named}\n\n{code}"))] });
        assert_eq!(titles(both), ["SVG artifact 2"]);
        // One of an earlier comment follows a short closing status.
        let earlier = json!({ "id": "m", "role": "assistant",
            "blocks": [said("c", named), answer("Done.".into())] });
        assert_eq!(titles(earlier.clone()), ["Report"]);
        // The agent sent that comment to the user, who has the card there.
        let mut sent = earlier;
        sent["interim"] = json!([{ "id": "c" }]);
        assert!(titles(sent).is_empty());
    }
}
