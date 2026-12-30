//! A page an agent made (ArtifactViewer.svelte), as the window shows it: its page as it runs, or its
//! source in color, and the file it can be saved as. It lives with its chat, so the page, the source and
//! which of the two shows are as its reader left them. What draws it is `panel/page.rs`.
use super::found::Found;
use crate::{
    kit,
    model::{Chat, HasModel},
    text::{artifacts::Artifact, highlight},
    ui::Code,
    web::{Content, Looks, Source, WebPage},
};
use gpui_kit::{App, AppContext as _, Context, Entity, ScrollHandle, SharedString, Task};
use serde_json::{Value, json};
use std::{collections::HashSet, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Preview,
    Source,
}

pub struct ArtifactViewer {
    chat: SharedString,
    found: Found,
    pub shows: Shows,
    pub page: Entity<WebPage>,
    /// Its source by its lines, once the reader looked at it.
    pub code: Option<Rc<Code>>,
    /// How far that is scrolled beside the chat, and where it has more room: both can show at once, and with one between
    /// them each put it right for its own size without end.
    pub source: [ScrollHandle; 2],
    /// An earlier version its reader looks back at, by the message that has it.
    pub back: Option<SharedString>,
    /// The messages that have had a version of it.
    had: HashSet<SharedString>,
}

/// What names the picture of an artifact of `chat`, as the message `message` has it.
pub fn looks(chat: &str, message: &str, id: &str, revision: Option<u64>) -> Looks {
    let revision = revision.unwrap_or_default();
    Looks::of(format!("made/{chat}/{id}"), format!("{message}/{revision}"))
}

fn page_of(chat: &str, found: &Found, scroll: Vec<Value>, cx: &mut App) -> Entity<WebPage> {
    let content = Content::Artifact {
        source: found.artifact.source.to_string(),
        visual: found.visual,
        scroll,
    };
    let page = WebPage::new(Source::App(content), cx);
    if !found.visual {
        let own = &found.artifact;
        // One a tool made goes by the name its agent gave it, and any other by its own.
        let looks = match (found.name(), found.message()) {
            (Some(id), Some(message)) => looks(chat, message, id, own.revision),
            _ => looks(chat, "", &own.id, own.revision),
        };
        page.update(cx, |page, _| page.known_as(looks));
    }
    page
}

impl ArtifactViewer {
    /// `found` of the chat `chat`, which is `held` whole.
    pub fn new(
        chat: &SharedString,
        held: &Entity<Chat>,
        found: Found,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let mut own = Self {
                chat: chat.clone(),
                shows: Shows::Preview,
                page: page_of(chat, &found, Vec::new(), cx),
                found,
                code: None,
                source: Default::default(),
                back: None,
                had: HashSet::new(),
            };
            own.had = own.versions(held.read(cx)).into_iter().collect();
            own
        })
    }

    pub fn title(&self) -> &SharedString {
        &self.found.artifact.title
    }

    pub fn is_visual(&self) -> bool {
        self.found.visual
    }

    /// The messages of the chat that hold a version of it, the oldest first, with the name its agent
    /// gave it.
    pub fn versions(&self, chat: &Chat) -> Vec<SharedString> {
        let Some(id) = self.found.name() else {
            return Vec::new();
        };
        let holds = chat.messages.iter().filter(|message| {
            let visuals = message.visualizations.iter().map(|own| &own.id);
            let pages = message.artifacts.iter().map(|own| &own.id);
            match self.found.visual {
                true => visuals.into_iter().any(|own| own == id),
                false => pages.into_iter().any(|own| own == id),
            }
        });
        holds.map(|message| message.id.clone()).collect()
    }

    /// Which message's version it shows.
    pub fn version(&self) -> Option<&SharedString> {
        self.found.message()
    }

    /// Looks at the version the message `of` holds.
    pub fn look_at(&mut self, chat: &Entity<Chat>, of: &SharedString, cx: &mut Context<Self>) {
        let chat = chat.read(cx);
        let Some(id) = self.found.name().cloned() else {
            return;
        };
        let found = chat
            .message(of)
            .and_then(|message| match self.found.visual {
                true => Found::visual(message, &id),
                false => Found::shown(message, &id),
            });
        let last = self.versions(chat).last() == Some(of);
        if let Some(found) = found {
            self.found = found;
            self.back = (!last).then(|| of.clone());
            self.shows_anew(cx);
        }
    }

    /// Shows the last version again, where its reader looks back at an earlier one.
    pub fn look_ahead(&mut self, chat: &Entity<Chat>, cx: &mut Context<Self>) {
        let last = self.versions(chat.read(cx)).pop();
        if let Some(last) = last.filter(|_| self.back.is_some()) {
            self.look_at(chat, &last, cx);
        }
    }

    /// Goes on to what its chat has of it now, where that is newer: the last version, unless its
    /// reader looks at an earlier one. One the chat has had before is no news: a rewind, or its taking
    /// back, makes that the last again, and what shows stays.
    pub fn follow(&mut self, chat: &Entity<Chat>, cx: &mut Context<Self>) {
        let chat = chat.read(cx);
        let all = self.versions(chat);
        let last = all.last().cloned();
        if last.as_ref() == self.version() {
            // A rewind took back those after the one its reader looked back at.
            self.back = None;
        }
        let news = last.filter(|last| !self.had.contains(last));
        self.had.extend(all);
        if self.back.is_none()
            && let (Some(last), Some(id)) = (news, self.found.name())
        {
            let found = chat
                .message(&last)
                .and_then(|message| match self.found.visual {
                    true => Found::visual(message, id),
                    false => Found::shown(message, id),
                });
            if let Some(found) = found {
                self.found = found;
                return self.shows_anew(cx);
            }
        }
        if let Some(newer) = self.found.newer(chat) {
            self.take(newer, cx);
        }
    }

    fn take(&mut self, artifact: Artifact, cx: &mut Context<Self>) {
        self.found.artifact = artifact;
        self.shows_anew(cx);
    }

    fn shows_anew(&mut self, cx: &mut Context<Self>) {
        // It opens where the reader was in the page before.
        let scroll = match self.page.read(cx).source() {
            Source::App(Content::Artifact { scroll, .. }) => scroll.clone(),
            _ => Vec::new(),
        };
        self.page = page_of(&self.chat, &self.found, scroll, cx);
        self.code = None;
        if self.shows == Shows::Source {
            self.read_source(cx);
        }
        cx.notify();
    }

    pub fn show(&mut self, shows: Shows, cx: &mut Context<Self>) {
        self.shows = shows;
        if shows == Shows::Source && self.code.is_none() {
            self.read_source(cx);
        }
        cx.notify();
    }

    /// Takes the source apart into its lines, and colors them once that is done elsewhere: a page can
    /// be as long as its agent made it.
    fn read_source(&mut self, cx: &mut Context<Self>) {
        let source = self.found.artifact.source.clone();
        let code = |source: SharedString| Code::new(source).numbered(Some(1));
        self.code = Some(Rc::new(code(source.clone())));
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
                    own.code = Some(Rc::new(code(source).painted(paints)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn save(&self, cx: &mut App) -> Task<()> {
        let artifact = &self.found.artifact;
        let arguments = json!({
            "source": artifact.source, "filename": artifact.file_name(),
            "language": artifact.language.id(),
        });
        let client = cx.model().workspace.read(cx).client().clone();
        let saved = client.call::<String>("save_artifact", arguments);
        cx.spawn(async move |cx| {
            let saved = saved.await;
            cx.update(|cx| {
                let says = match saved {
                    Ok(_) => "Saved to Downloads.".into(),
                    Err(error) => format!("Download failed: {error}"),
                };
                kit::tell(says, cx);
            });
        })
    }
}
