//! The cards a reply opens its pages and screens by (MessageView.svelte, `.artifact-card` in
//! styles.css): each fills what room there is, with a second part at its end that opens the same
//! elsewhere.
use super::{Beside, SidePanels, found::Found, open, open_large, whole as held};
use crate::{
    chat::{Of, Piece},
    look::{HasLook, Tokens},
    model::{Block, HasModel, Message, Place, PublishedArtifact, ScreenCard},
    motion::fading,
    text::{
        artifacts::{Artifact, Fence, of_message},
        marked::{Kind, lex},
    },
    ui::{Held, Hinted, Icon, TextStyles, Touchable, icon, part, ringed, spinner},
};
use gpui_kit::{
    AnyElement, App, Corners, Div, ElementId, IntoElement, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, Window, base, div, prelude::*, px,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// A button of a card: what it opens and how, or its end, an icon that opens it elsewhere.
#[derive(IntoElement)]
struct Opener {
    id: ElementId,
    icon: Icon,
    /// What it opens, and how, in small letters at the end. The end of a card has neither.
    title: Option<[SharedString; 2]>,
    name: SharedString,
    hint: Option<SharedString>,
    /// Which of its sides end the card, the left one and the right one.
    ends: [bool; 2],
    on_click: OnClick,
}

impl Opener {
    fn opens(
        id: ElementId,
        icon: Icon,
        title: &SharedString,
        how: impl Into<SharedString>,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let how = how.into();
        Self {
            id,
            icon,
            name: format!("{title} {how}").into(),
            title: Some([title.clone(), how]),
            hint: None,
            ends: [true, true],
            on_click: Rc::new(on_click),
        }
    }

    /// The end of a card, which `name` tells and `hint` says once the pointer rests there.
    fn end(
        id: ElementId,
        icon: Icon,
        name: String,
        hint: &'static str,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id,
            icon,
            name: name.into(),
            title: None,
            hint: Some(hint.into()),
            ends: [false, true],
            on_click: Rc::new(on_click),
        }
    }

    /// Something else of the card follows it.
    fn followed(mut self) -> Self {
        self.ends[1] = false;
        self
    }
}

/// `.secondary`'s own text and room.
fn face<E: Styled>(element: E, look: &Tokens) -> E {
    element
        .flex()
        .items_center()
        .gap(px(7.))
        .min_h(look.control_md)
        .px(px(13.))
        .py(px(6.))
        .border_1()
        .text_size(look.text_base)
        .weight(500.)
        .leading(1.3)
}

/// What a card opens and how, side by side.
fn named([title, how]: [SharedString; 2], look: &Tokens) -> [Div; 2] {
    [
        div().min_w(px(0.)).child(title),
        div()
            .flex_none()
            .ml_auto()
            .pl(px(8.))
            .text_size(look.text_2xs)
            .leading(1.3)
            .whitespace_nowrap()
            .text_color(look.text_muted)
            .child(how),
    ]
}

impl RenderOnce for Opener {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, true, window, cx);
        let hovered = held.hovered();
        let (ground, border) = match hovered {
            true => (look.surface_3, look.border_hover),
            false => (look.surface_2, look.border_strong),
        };
        let is_end = self.title.is_none();
        let color = match is_end && !hovered {
            true => look.text_muted,
            false => look.text,
        };
        let ground = fading(&held.id, "background", ground, window, cx);
        let border = fading(&held.id, "border", border, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let radius = |ends: bool| if ends { look.radius_lg } else { px(0.) };
        let [left, right] = self.ends.map(radius);
        let corners = Corners {
            top_left: left,
            top_right: right,
            bottom_right: right,
            bottom_left: left,
        };
        let on_click = self.on_click;
        let mark = self.icon.color(match is_end {
            true => color,
            false => look.accent_strong,
        });
        let button = face(base::Button::new(held.id.clone()), &look)
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(self.name)
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_br(corners.bottom_right)
            .rounded_bl(corners.bottom_left)
            .bg(ground)
            .border_color(border)
            .text_color(color)
            .cursor_pointer()
            .map(|this| match is_end {
                true => this.flex_none().justify_center().ml(px(-1.)).px(px(10.)),
                false => this.flex_1().min_w(px(0.)).justify_start().text_left(),
            })
            .when_some(self.hint, |this, hint| this.hint(hint))
            .on_click(move |_, window, cx| on_click(window, cx))
            .child(mark)
            .children(
                self.title
                    .map(|title| named(title, &look))
                    .into_iter()
                    .flatten(),
            );
        ringed(button, &held, look.radius_lg).corners(corners)
    }
}

/// The parts of one card, side by side.
fn whole(parts: impl IntoIterator<Item = Opener>) -> Div {
    div()
        .flex()
        .min_w(px(0.))
        .max_w_full()
        .children(parts.into_iter().collect::<Vec<_>>())
}

/// Opens a page of a reply in the chat the window shows, beside it or as large as the window.
fn opens(found: &Rc<Found>, large: bool) -> impl Fn(&mut Window, &mut App) + 'static {
    let id = found.artifact.id.clone();
    move |_, cx| {
        let Some(chat) = cx.model().nav.read(cx).chat().cloned() else {
            return;
        };
        let Some(messages) = held(&chat, cx) else { return };
        let messages = messages.read(cx).messages.iter().rev();
        let mut messages = messages.filter(|message| message.is_reply());
        let holds = messages.find(|message| Found::of(message, &id).is_some());
        let Some(message) = holds.map(|message| message.id.clone()) else {
            return;
        };
        let id = id.clone();
        let what = Beside::Artifact { message, id };
        match large {
            true => open_large(&chat, what, cx),
            false => open(&chat, what, cx),
        }
    }
}

fn card_of(id: ElementId, found: Found) -> Div {
    let title = found.artifact.title.clone();
    let how = format!("Open {}", found.artifact.language.name());
    let found = Rc::new(found);
    let main = Opener::opens(
        part(&id, "open"),
        icon("panels-top-left", 16.),
        &title,
        how,
        opens(&found, false),
    );
    let large = Opener::end(
        part(&id, "large"),
        icon("maximize-2", 16.),
        format!("Open {title} as large as the window"),
        "As large as the window",
        opens(&found, true),
    );
    whole([main.followed(), large])
}

/// The card of an artifact, as an answer shows one in place of its code: it opens it beside the chat the
/// window shows, and from its end as large as the window.
pub fn artifact_card(id: impl Into<ElementId>, artifact: &Artifact, _: &App) -> AnyElement {
    card_of(id.into(), Found::written(artifact.clone())).into_any_element()
}

/// The card an artifact becomes that its reply is still writing, with how far it got.
pub fn writing_card(title: &SharedString, source: &str, cx: &App) -> AnyElement {
    let look = cx.look();
    let lines = match source {
        "" => 0,
        source => source.split('\n').count(),
    };
    let count = crate::format::english(lines as f64, 0);
    let lines = if lines == 1 { "line" } else { "lines" };
    let row = face(div(), &look)
        .flex_1()
        .min_w(px(0.))
        .border_color(look.border)
        .rounded(look.radius_lg)
        .text_color(look.text_muted)
        .child(spinner(16., look.text_muted, cx));
    let how = SharedString::from(format!("Writing · {count} {lines}"));
    let [title, how] = named([title.clone(), how], &look);
    let row = row.child(title).child(how);
    whole([]).child(row).into_any_element()
}

/// The card of a page the reply showed with its tool, at its marker in the answer.
pub fn card(of: &Of, id: &str, cx: &mut App) -> Option<Piece> {
    let message = of.read(cx)?;
    let revision = Found::shown(message, id)?.artifact.revision;
    let (of, id) = (of.clone(), SharedString::from(id.to_owned()));
    let key = of.key(format!("artifact/{id}"));
    let card = Piece::new(key.clone(), revision.unwrap_or_default(), move |_, cx| {
        let found = of.read(cx).and_then(|message| Found::shown(message, &id));
        let card = found.map(|found| card_of(key.clone().into(), found));
        div().children(card).into_any_element()
    });
    // Between paragraphs, as the card of a block of the answer's own is.
    Some(card.margins(14., 14.))
}

/// The claude.ai artifact a reply published or opened: it opens beside the chat, in the window's own
/// claude.ai session, and from its end in the browser. Where the window shows no such pages, it
/// opens in the browser alone.
fn page_card(id: ElementId, of: &Of, page: &PublishedArtifact, in_window: bool) -> Div {
    let mark = icon("app-window", 16.);
    let url = page.url.clone();
    let browses = move |_: &mut Window, cx: &mut App| cx.open_url(&url);
    if !in_window {
        return whole([Opener::opens(
            id,
            mark,
            &page.title,
            "Open on claude.ai",
            browses,
        )]);
    }
    let (chat, message, opened) = (of.chat_id.clone(), of.message.clone(), page.clone());
    let main = Opener::opens(
        part(&id, "open"),
        mark,
        &page.title,
        "claude.ai",
        move |_, cx| {
            let (message, id) = (message.clone(), opened.id.clone());
            open(&chat, Beside::Page { message, id }, cx);
        },
    );
    let browser = Opener::end(
        part(&id, "browser"),
        icon("external-link", 15.),
        format!("Open {} in browser", page.title),
        "Open in browser",
        browses,
    );
    whole([main.followed(), browser])
}

fn screen_card(id: ElementId, screen: &ScreenCard) -> Div {
    let place = Place::Screen {
        environment: screen.environment_id.clone(),
        id: screen.id.clone(),
    };
    let mut opener = Opener::opens(
        part(&id, "open"),
        icon("layout-dashboard", 16.),
        &screen.title,
        "Open screen",
        move |_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(place.clone(), cx));
        },
    );
    opener.hint = Some(format!("Open {}", screen.title).into());
    whole([opener])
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

/// The cards of the pages and screens a reply made that its answer does not place itself, one after
/// another in lines: the piece stands in the chat's own room above and below.
pub fn pieces(of: &Of, cx: &mut App) -> Vec<Piece> {
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    let artifacts = following(message);
    let (pages, screens) = (message.published_artifacts.clone(), message.screens.clone());
    if artifacts.is_empty() && pages.is_empty() && screens.is_empty() {
        return Vec::new();
    }
    let mut made = DefaultHasher::new();
    for page in &pages {
        (&page.id, page.revision, &page.title).hash(&mut made);
    }
    for screen in &screens {
        (&screen.id, screen.revision, &screen.title).hash(&mut made);
    }
    for artifact in &artifacts {
        (&artifact.id, artifact.source.len(), &artifact.title).hash(&mut made);
    }
    let (of, artifacts) = (of.clone(), Rc::new(artifacts));
    let key = of.key("pages");
    let own = key.clone();
    vec![Piece::new(key, made.finish(), move |_, cx| {
        let in_window = SidePanels::of(cx).read(cx).shows_sites;
        let group = |cards: Vec<Div>| {
            let cards = cards.into_iter().map(|card| card.flex_auto());
            let row = div().flex().flex_wrap().flex_auto().gap(GAP);
            (cards.len() > 0).then(|| row.children(cards))
        };
        let named = |id: &SharedString| part(&own.clone().into(), id.clone());
        let pages = pages.iter();
        let pages = pages.map(|page| page_card(named(&page.id), &of, page, in_window));
        let screens = screens.iter();
        let screens = screens.map(|screen| screen_card(named(&screen.id), screen));
        let artifacts = artifacts.iter();
        let artifacts = artifacts
            .map(|artifact| card_of(named(&artifact.id), Found::written(artifact.clone())));
        let groups = [pages.collect(), screens.collect(), artifacts.collect()];
        div()
            .flex()
            .flex_wrap()
            .items_stretch()
            .gap(GAP)
            .children(groups.map(group).into_iter().flatten())
            .into_any_element()
    })]
}

/// Between two cards.
const GAP: Pixels = px(8.);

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
