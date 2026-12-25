//! Pictures for the message: those of the user's chats, to send again, and any file of this computer.
use super::{
    images::{Attached, Images, Small, Source},
    with_shown,
};
use crate::{
    kit::{El, cancel, dialog, el, go, icon, open_dialog, shut_dialog},
    model::{HasModel, Message, Reading},
};
use gpui_kit::{
    App, AppContext as _, Context, IntoElement, ObjectFit, PathPromptOptions, Render, SharedString,
    Styled as _, StyledImage as _, Window, img,
};
use std::collections::HashSet;

const NAME: &str = "images";

/// The pictures of the user's messages, the last first, each once: all of a chat the window holds whole,
/// and those of what was asked last in any other, which are not read for this.
fn sent(cx: &App) -> Vec<Attached> {
    let workspace = cx.model().workspace.read(cx);
    let mut rows: Vec<_> = workspace.rows().collect();
    rows.sort_by(|one, other| other.updated_at.cmp(&one.updated_at));
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut takes = |message: &Message| {
        for image in message.images.iter().rev().filter_map(Attached::again) {
            if seen.insert(image.hash.clone()) {
                found.push(image);
            }
        }
    };
    for row in rows {
        match workspace.held(&row.id) {
            Some(held) if held.read(cx).reading == Reading::Whole => {
                held.read(cx).messages.iter().rev().for_each(&mut takes);
            }
            _ => {
                row.tail().rev().for_each(&mut takes);
                row.asked_before(None).into_iter().for_each(&mut takes);
            }
        }
    }
    found
}

/// Opens the pictures there are, or where there are none yet the files of this computer.
pub fn open(window: &mut Window, cx: &mut App) {
    let images = sent(cx);
    if images.is_empty() {
        return choose_files(cx);
    }
    let pictures = cx.new(|_| Pictures {
        images,
        chosen: Vec::new(),
    });
    open_dialog(NAME, pictures, window, cx);
}

fn close(cx: &mut App) {
    shut_dialog(NAME, cx);
    super::focus(cx);
}

/// Asks for image files and attaches them.
fn choose_files(cx: &mut App) {
    with_shown(
        |_, window, cx| {
            let picked = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: Some("Attach images".into()),
            });
            cx.spawn_in(window, async move |composer, cx| {
                let Ok(Ok(Some(paths))) = picked.await else {
                    return;
                };
                let _ = composer.update_in(cx, |composer, window, cx| {
                    composer.attach(paths.into_iter().map(Source::File).collect(), cx);
                    composer.focus(window, cx);
                });
            })
            .detach();
        },
        cx,
    );
}

struct Pictures {
    images: Vec<Attached>,
    /// The chosen ones, by their places, in the order they were chosen.
    chosen: Vec<usize>,
}

impl Pictures {
    fn add(&mut self, cx: &mut Context<Self>) {
        let chosen = self
            .chosen
            .iter()
            .filter_map(|at| self.images.get(*at))
            .cloned();
        let chosen: Vec<Attached> = chosen.collect();
        with_shown(move |composer, _, cx| composer.attach_again(chosen, cx), cx);
        close(cx);
    }

    fn tile(&self, at: usize, image: &Attached, cx: &mut Context<Self>) -> El {
        let store = Images::of(cx);
        let small = store.update(cx, |store, cx| store.small(image, cx));
        let shown = match small {
            Small::Ready(picture) => {
                let picture = img(picture).size_full().object_fit(ObjectFit::Cover);
                el("span.drawn").put(picture)
            }
            Small::Reading => el("span.drawn"),
            Small::Missing => icon("image", 20.),
        };
        let own = cx.weak_entity();
        el("button")
            .key(SharedString::from(format!("images/{}", image.id)))
            .says(image.name.clone())
            .pressed(self.chosen.contains(&at))
            .child(el("span.thumb").child(shown))
            .child(el("span.name").child(el("span").child(image.name.clone())))
            .press(move |_, _, cx| {
                let _ = own.update(cx, |own, cx| {
                    match own.chosen.iter().position(|chosen| *chosen == at) {
                        Some(place) => _ = own.chosen.remove(place),
                        None => own.chosen.push(at),
                    }
                    cx.notify();
                });
            })
    }
}

impl Render for Pictures {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let images = self.images.clone();
        let tiles: Vec<El> = images
            .iter()
            .enumerate()
            .map(|(at, image)| self.tile(at, image, cx))
            .collect();
        let files = el("button.soft")
            .key("images/files")
            .child(icon("folder", 14.))
            .child("From this computer")
            .press(|_, _, cx| {
                shut_dialog(NAME, cx);
                choose_files(cx);
            });
        let count = self.chosen.len();
        let adds = match count {
            0 => "Add".to_owned(),
            count => format!("Add {count}"),
        };
        let own = cx.weak_entity();
        let adds = go(adds)
            .key("images/add")
            .disabled(count == 0)
            .press(move |_, _, cx| {
                let _ = own.update(cx, |own, cx| own.add(cx));
            });
        dialog(NAME, "Images")
            .on_close(|_, cx| close(cx))
            .child(el("h4").child("In your chats"))
            .child(el("div.made.pick").children(tiles))
            .foot(files)
            .foot(el("span.gap"))
            .foot(cancel("Cancel", |_, cx| close(cx)))
            .foot(adds)
            .draw(window, cx)
    }
}
