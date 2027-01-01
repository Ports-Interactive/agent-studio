//! Which tables of a chat are in sight as it comes to show, before anything of it is laid out: those its reader comes back
//! to, or those up from its end, by how high all that stands between takes at least. Only they are read first. The others are
//! as their reader comes near them, and keep no chat from showing.
use super::{Of, recall::Recalls};
use crate::{
    frame,
    look::HasLook,
    model::Chat,
    viewers::{self, Stretch},
};
use gpui_kit::{App, Entity, SharedString, Window};

/// How much of a chat shows at once.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub high: f64,
    /// How many letters a line of it holds at most, and how high that is.
    letters: usize,
    line: f64,
}

impl View {
    /// The one the chat that is gone to has in this window.
    pub fn of(window: &Window, cx: &App) -> Self {
        let text = cx.own().text;
        let wide = frame::column_wide(frame::page_wide(window, cx), window, cx);
        Self {
            high: f64::from(window.viewport_size().height.as_f32()),
            // Hardly a letter is less than half as wide as it is high.
            letters: (wide / text * 2.).max(1.) as usize,
            line: f64::from(text) * 1.4,
        }
    }

    /// How high `text` stands at least: no further than `most`, past which it is the same to whoever asks.
    pub fn text(&self, text: &str, most: f64) -> f64 {
        let mut high = 0.;
        // One line can be as long as all of a file.
        let letters = self.letters * ((most.max(0.) / self.line) as usize + 1);
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            high += (line.chars().take(letters).count() / self.letters + 1) as f64 * self.line;
            if high >= most {
                return most;
            }
        }
        high
    }
}

/// Whether a table in sight is yet to be read. Asks for it.
pub fn awaits(chat: &Entity<Chat>, view: View, cx: &mut App) -> bool {
    let (id, owner) = {
        let own = chat.read(cx);
        (own.id.clone(), own.owner().clone())
    };
    let place = Recalls::of(cx).read(cx).place(&id);
    let place = place.filter(|place| !place.follows);
    let messages = |cx: &App| -> Vec<SharedString> {
        let all = chat.read(cx).messages.iter();
        all.map(|message| message.id.clone()).collect()
    };
    let of = |message: &SharedString| Of {
        chat: chat.clone(),
        chat_id: owner.clone(),
        message: message.clone(),
        last: false,
        read_only: false,
    };
    let mut near: Vec<Stretch> = Vec::new();
    let mut at = 0.;
    match place {
        // Down from where its reader was. A table a little above that is read as well: it is only known about where it is.
        Some(place) => {
            at = place.above();
            let all = messages(cx);
            let from = all.iter().position(|message| *message == place.message);
            for message in all.iter().skip(from.unwrap_or(0)) {
                if at >= view.high {
                    break;
                }
                for stretch in viewers::stretches(&of(message), view, view.high - at, cx) {
                    let (from, to) = (at, at + stretch.high);
                    at = to;
                    if from < view.high && to > -view.high {
                        near.push(stretch);
                    }
                }
            }
        }
        None => {
            for message in messages(cx).iter().rev() {
                if at >= view.high {
                    break;
                }
                for stretch in viewers::stretches(&of(message), view, view.high, cx)
                    .into_iter()
                    .rev()
                {
                    let from = at;
                    at += stretch.high;
                    if from < view.high {
                        near.push(stretch);
                    }
                }
            }
        }
    }
    // Each is asked for, whichever is waited for.
    let waits = near.iter().filter(|stretch| stretch.awaits(cx)).count();
    waits > 0
}
