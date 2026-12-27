//! What is written in the composer and what changes it: its user's typing, what a list, a template
//! or a screen puts there, and the images attached.
use super::{
    assist::Chosen,
    drafts::saved::Content,
    images::{self, Attached, Images, Source},
    view::Composer,
};
use crate::{
    model::{Mention, Provider},
    sidebar,
};
use gpui_kit::{AppContext as _, Context, SharedString, Window};

impl Composer {
    /// Keeps what is written as the draft of its chat.
    pub(super) fn keep(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.key.clone() {
            let content = self.content.clone();
            self.drafts
                .update(cx, |drafts, cx| drafts.keep(&key, content, cx));
        }
    }

    pub(super) fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.field.read(cx).value();
        if text == self.content.text {
            return;
        }
        let content = std::mem::take(&mut self.content);
        self.content = Content { text, ..content }.kept();
        let new = self.key.as_ref().and_then(|key| key.scratch_id());
        if let Some(id) = new.filter(|_| self.content.is_empty()) {
            // Its row among the chats leaves with the last letter.
            sidebar::acts_on(&[id.to_owned().into()], cx);
        }
        self.keep(cx);
        self.look(true, cx);
        self.weigh(cx);
        self.watch_stop(cx);
        cx.notify();
    }

    /// Puts `text` in the field, as something else than its user typing.
    pub(super) fn set_text(
        &mut self,
        text: impl Into<SharedString>,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.field.update(cx, |field, cx| {
            field.set_value(text, window, cx);
            field.set_selected_range(caret..caret, cx);
        });
    }

    /// Writes what `change` makes of the text, one step to undo, with the caret and the keyboard
    /// behind it.
    pub(super) fn rewrite(
        &mut self,
        change: impl FnOnce(&str) -> String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = change(&self.content.text);
        self.writes(&text, text.len(), window, cx);
    }

    /// Writes what a choice makes of the field, one step to undo.
    pub(super) fn writes(
        &mut self,
        text: &str,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.field.read(cx).value();
        // Only what differs, so that the rest keeps its own steps.
        let same = |a: &str, b: &str| {
            let pairs = a.char_indices().zip(b.chars());
            let differs = pairs.clone().find(|((_, a), b)| a != b);
            differs.map_or(a.len().min(b.len()), |((at, _), _)| at)
        };
        let start = same(&before, text);
        let backwards = |text: &str| text.chars().rev().collect::<String>();
        let tail = same(&backwards(&before[start..]), &backwards(&text[start..]));
        let (old, new) = (start..before.len() - tail, start..text.len() - tail);
        let written = text[new].to_owned();
        self.field.update(cx, |field, cx| {
            field.set_selected_range(old, cx);
            field.replace(written, window, cx);
            field.set_selected_range(caret..caret, cx);
            field.focus(window, cx);
        });
        self.typed(cx);
    }

    /// Does what was chosen in the open list.
    pub(super) fn choose(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_leaving(cx) {
            return;
        }
        let chosen = self.assist.update(cx, |assist, cx| assist.choose(id, cx));
        if let Some(chosen) = chosen {
            self.does(chosen, window, cx);
        }
    }

    pub(super) fn does(&mut self, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        match chosen {
            Chosen::Writes(written) => {
                let reopens = written.text.starts_with('/') && written.caret == 1;
                self.writes(&written.text, written.caret, window, cx);
                if !reopens {
                    self.assist.update(cx, |assist, cx| assist.close(cx));
                }
            }
            Chosen::Names(written, mention) => {
                self.name(mention);
                self.writes(&written.text, written.caret, window, cx);
                self.assist.update(cx, |assist, cx| assist.close(cx));
            }
            Chosen::Does(command, rest) => {
                self.writes(&rest, rest.len(), window, cx);
                self.command(&command, window, cx);
            }
            Chosen::Fills(template, rest) => {
                self.writes(&rest, rest.len(), window, cx);
                super::templates::fill(&template, window, cx);
            }
        }
    }

    /// The text is about to name `mention`. Only Codex takes it as what it is; Claude reads its
    /// path.
    fn name(&mut self, mention: Mention) {
        let codex = self
            .standing
            .as_ref()
            .is_some_and(|standing| standing.settings.provider == Provider::Codex);
        let content = &mut self.content;
        content.stale.retain(|token| *token != mention.token);
        if codex {
            content
                .mentions
                .retain(|known| known.token != mention.token);
            content.mentions.push(mention);
        }
    }

    /// Attaches images, those read after those before them, in order. One that cannot be read says
    /// why, and the others are attached all the same.
    pub fn attach(&mut self, sources: Vec<Source>, cx: &mut Context<Self>) {
        if sources.is_empty() || self.is_leaving(cx) {
            return;
        }
        self.trouble = None;
        self.reading += 1;
        self.watch_stop(cx);
        cx.notify();
        let round = self.round;
        let read = cx.background_spawn(async move {
            let read = sources.into_iter().map(images::open);
            read.collect::<Vec<_>>()
        });
        cx.spawn(async move |composer, cx| {
            let read = read.await;
            let store = cx.update(Images::of);
            let _ = composer.update(cx, |composer, cx| {
                if composer.round != round {
                    return;
                }
                composer.reading = composer.reading.saturating_sub(1);
                for opened in read {
                    match opened {
                        Ok(opened) => {
                            let image = store.update(cx, |store, cx| store.take(opened, cx));
                            composer.content.images.push(image);
                        }
                        Err(error) => {
                            composer.trouble.get_or_insert(error.into());
                        }
                    }
                }
                composer.keep(cx);
                composer.weigh(cx);
                composer.watch_stop(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Attaches images this computer holds already.
    pub(super) fn attach_again(&mut self, images: Vec<Attached>, cx: &mut Context<Self>) {
        if images.is_empty() || self.is_leaving(cx) {
            return;
        }
        self.trouble = None;
        self.content.images.extend(images);
        self.keep(cx);
        self.weigh(cx);
        self.watch_stop(cx);
        cx.notify();
    }

    /// Takes an attached image off.
    pub(super) fn detach(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        self.content.images.retain(|image| image.id != *id);
        self.trouble = None;
        self.keep(cx);
        self.weigh(cx);
        self.watch_stop(cx);
        cx.notify();
    }

    /// Empties it, as its message went.
    pub(super) fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.content = Content {
            scope: self.content.scope.clone(),
            ..Content::default()
        };
        self.round += 1;
        (self.reading, self.trouble) = (0, None);
        self.set_text("", 0, window, cx);
        self.keep(cx);
        self.look(false, cx);
        self.watch_stop(cx);
        cx.notify();
    }
}
