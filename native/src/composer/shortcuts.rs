//! What the app's own commands do once one is chosen or sent (`oncommand` in
//! src/routes/+page.svelte).
use super::{commands, drafts::saved::Key, send::tell, view::Composer};
use crate::{
    chat, context,
    frame::{self, At},
    history,
    look::arranged::Tab,
    model::{HasModel, Place, Start, next::PERSISTENT},
    reservations, sidebar,
};
use gpui_kit::{Context, Window};

impl Composer {
    /// Does the app's own command `name` (`oncommand`).
    pub(super) fn command(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let nav = cx.model().nav.clone();
        let go = |place: Place, cx: &mut Context<Self>| {
            nav.update(cx, |nav, cx| nav.go(place, cx));
        };
        let chat = self.standing.as_ref().and_then(|it| it.chat.clone());
        match name {
            "model" | "reasoning" => self.open_engine(window, cx),
            "plan" => {
                let plans = self.standing.as_ref().is_some_and(|it| it.settings.plans());
                self.plan(!plans, cx);
            }
            // A new chat has no panel beside it yet.
            "instructions" if chat.is_none() => chat::show_instructions(window, cx),
            "instructions" => frame::show_in_panel(Tab::Details, None, cx),
            "persistent" => self.command_persistent(cx),
            "context" if chat.is_none() => context::open(cx),
            "context" => frame::show_in_panel(Tab::Work, Some(At::new("context")), cx),
            "time" => frame::show_in_panel(Tab::Work, Some(At::new("time")), cx),
            "usage" => frame::go_usage("limits", cx),
            "costs" => frame::go_usage("costs", cx),
            "connections" => frame::go_setting("accounts", cx),
            "settings" => go(Place::Settings, cx),
            "screens" => sidebar::show_screens(cx),
            "rewind" => {
                if let Some(chat) = chat {
                    history::rewind(&chat, None, cx);
                }
            }
            "undo" => {
                if let Some(chat) = chat {
                    history::undo_files(&chat, None, cx);
                }
            }
            "import" => history::import(cx),
            "reservations" => reservations::open(cx),
            "new" => self.carry(window, cx),
            name => {
                if let Some(speed) = name.strip_prefix("fast") {
                    self.command_fast(speed.strip_prefix(':'), cx);
                }
            }
        }
        cx.notify();
    }

    /// `/fast` turns Fast mode on or off for the next reply, and `/fast on`, `/fast off` and
    /// `/fast default` set it; only a model that offers it turns it on.
    fn command_fast(&mut self, to: Option<&str>, cx: &mut Context<Self>) {
        let now = self.standing.as_ref().is_some_and(|it| it.settings.fast());
        let fast = match to {
            None => Some(!now),
            Some("default") => None,
            Some(to) => Some(to == "on"),
        };
        if fast == Some(true) && !self.offers_fast() {
            return tell("This model has no Fast mode.", cx);
        }
        self.change(|settings| settings.fast_mode = fast, cx);
        let model = self.model();
        let said = match fast {
            Some(true) => match model.and_then(commands::fast_block) {
                Some(why) => why.to_owned(),
                None => match model.and_then(|model| model.fast_mode_detail.as_ref()) {
                    Some(detail) => format!("Fast mode on for the next reply · {detail}"),
                    None => "Fast mode on for the next reply; it costs more usage.".into(),
                },
            },
            Some(false) => "Fast mode off for the next reply.".into(),
            None => "Fast mode follows the CLI default.".into(),
        };
        tell(said, cx);
    }

    /// `/persistent` chooses the Reasoning slider's last stop for the next reply.
    fn command_persistent(&mut self, cx: &mut Context<Self>) {
        if !self.offers_persistent() || self.orchestrates(cx) {
            return tell("This model has no Persistent reasoning.", cx);
        }
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.choose_reasoning(PERSISTENT, cx));
        tell("Persistent reasoning for the next reply.", cx);
    }

    /// `/new` moves the rest of the command into a new chat, which goes on from this one.
    fn carry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(standing) = self.standing.clone() else {
            return;
        };
        let model = cx.model().clone();
        let row = standing.chat.as_ref();
        let row = row.and_then(|chat| model.workspace.read(cx).row(chat));
        let folder = match row {
            Some(row) => row.project(),
            None => standing.location.clone(),
        };
        let start = Start {
            provider: Some(standing.settings.provider),
            connection: standing.settings.connection_id.clone(),
            location: folder,
            computer: Some(model.next.read(cx).computer(cx)),
            // The account came from this chat, not from its user.
            unnamed: true,
            ..Start::default()
        };
        let content = self.content.clone();
        super::new_chat(start, cx);
        let id = model.next.read(cx).scratch().map(|new| new.id.clone());
        let Some(id) = id else { return };
        self.drafts.update(cx, |drafts, cx| {
            drafts.forget(&standing.key, cx);
            if let Some(left) = &standing.scratch {
                drafts.drop_scratch(left, cx);
            }
            drafts.keep(&Key::scratch(&id), content, cx);
        });
        self.follow(window, cx);
    }
}
