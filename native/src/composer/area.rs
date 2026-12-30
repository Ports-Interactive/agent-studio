//! The message box drawn: the lines over it, the box with what it holds, the text, what completes that,
//! and its row of tools, then under it where a new chat starts and what is left of its account.
use super::{images::Source, standing::Standing, view::Composer};
use crate::{
    comparisons, customize,
    frame::{
        self,
        keys::{self, Does},
    },
    kit::{self, El, Press, el, item, typed_area},
    look::{
        self, HasLook,
        arranged::{self, Enter as Enters},
    },
    model::HasModel,
    ui::{counts_on_the_model, draws, drop_text},
    worktrees,
};
use gpui_kit::{
    App, Context, ExternalImages, ExternalText, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, Render, Window,
    base::input::{Enter, Escape, IndentInline, MoveDown, MoveUp, OutdentInline, Paste},
    px,
};
use std::path::PathBuf;

/// How high the text grows before it scrolls, within what its sheet gives it.
const MOST: f32 = 216.;

impl Composer {
    /// Has `act` done as an element is pressed.
    pub(super) fn presses(
        &self,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&Press, &mut Window, &mut App) + 'static {
        let own = cx.weak_entity();
        move |_, window, cx| {
            let _ = own.update(cx, |composer, cx| act(composer, window, cx));
        }
    }

    /// Takes the keyboard, ready to type.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.focus_handle(cx).focus(window, cx);
    }

    /// What it does with files dragged over the chat, in words.
    pub fn takes_files(&self, _: &App) -> &'static str {
        match self.reading {
            0 => "Drop images here",
            _ => "Reads the images…",
        }
    }

    /// Whether it takes what is dropped on the chat: not what would come after a message that is on its
    /// way.
    pub fn takes_drops(&self, cx: &App) -> bool {
        !self.is_leaving(cx)
    }

    /// Takes text dropped on the chat, and the keyboard.
    pub fn drop_text(&mut self, text: &ExternalText, window: &mut Window, cx: &mut Context<Self>) {
        drop_text(&self.field, text, None, window, cx);
    }

    /// Takes the pictures of a page dropped on the chat, and the keyboard.
    pub fn drop_images(
        &mut self,
        images: &ExternalImages,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus(window, cx);
        if images.0.is_empty() {
            self.trouble = Some("Could not read the image.".into());
            return cx.notify();
        }
        let images = images.0.iter();
        let images = images.map(|image| Source::Pasted(image.format, image.bytes.clone()));
        self.attach(images.collect(), cx);
    }

    /// Takes files dropped on the chat, and the keyboard.
    pub fn drop_files(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        self.attach(files.into_iter().map(Source::File).collect(), cx);
    }

    /// Has the next message plan first, or no longer.
    pub(super) fn plan(&mut self, plans: bool, cx: &mut Context<Self>) {
        let standing = self.standing.as_ref();
        // How a reply goes is settled as it begins, and that of a sub-agent by its chat's agent.
        let settled = |it: &Standing| it.running.is_some() || it.begins_flow() || it.talk.is_some();
        if standing.is_none_or(settled) {
            return;
        }
        self.change(|settings| settings.plan_mode = Some(plans), cx);
    }

    /// Enter sends, or begins another line where its user has it so; with Ctrl it does the other. In an
    /// open list it chooses.
    fn enter(&mut self, action: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        // It ends what a language's own input is writing.
        if action.shift || self.field.read(cx).is_composing() {
            return;
        }
        if !action.secondary && self.completes(window, cx) || self.answers_chosen(cx) {
            return cx.stop_propagation();
        }
        let sends = look::acts(cx).enter == Enters::Send;
        if !sends && !action.secondary {
            return;
        }
        cx.stop_propagation();
        let steers = cx.own().keys.get(Does::Steer.id()).cloned();
        let steers = steers.is_none_or(|key| key == Does::Steer.first());
        let other = sends && action.secondary && steers;
        self.submit(other, window, cx);
    }

    /// The key that steers, where its user gave that another one than Enter with Ctrl (`enter`), and the
    /// digits that answer.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers.modified();
        if !held && self.presses_option(&event.keystroke.key, window, cx) {
            return cx.stop_propagation();
        }
        if keys::is(Does::Steer, &event.keystroke, cx) {
            cx.stop_propagation();
            self.submit(true, window, cx);
        }
    }

    fn tab(&mut self, _: &IndentInline, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.completes(window, cx) {
            window.focus_next(cx);
        }
    }

    /// Shift+Tab plans first, or no longer, unless that has another key.
    fn back_tab(&mut self, _: &OutdentInline, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let own = cx.own().keys.get(Does::Plan.id()).cloned();
        if self.talk().is_some() || own.is_some_and(|own| own != Does::Plan.first()) {
            return window.focus_prev(cx);
        }
        let plans = self.standing.as_ref().is_some_and(|it| it.settings.plans());
        self.plan(!plans, cx);
    }

    /// Chooses the highlighted option of the open list. One that names something keeps the key
    /// while nothing is found; a command nobody offers goes on to be sent, which says so.
    fn completes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let assist = self.assist.read(cx);
        let Some(listed) = assist.listed() else {
            return false;
        };
        let at = assist.offered.highlighted(cx);
        let Some(option) = listed.options.get(at) else {
            return listed.names;
        };
        let id = option.id.clone();
        self.choose(&id, window, cx);
        true
    }

    fn step(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let assist = self.assist.read(cx);
        let offered = assist.offered.clone();
        if let Some(listed) = assist.listed() {
            cx.stop_propagation();
            offered.step(on, listed.options.len(), cx);
            return cx.notify();
        }
        // The message queued last comes back to be changed, as does what a sub-agent has yet to read.
        if let Some(talk) = self.talk() {
            let last = talk.known.unread.last().cloned();
            if let Some(last) = last.filter(|_| !on && self.content.is_empty()) {
                cx.stop_propagation();
                self.takes_back(last, window, cx);
            }
            return;
        }
        // One about a sub-agent is written on in that one's box.
        let mut queue = self.standing.iter().flat_map(|standing| &standing.queue);
        let last = queue.rfind(|queued| queued.about.is_none()).cloned();
        if !on
            && self.content.is_empty()
            && let Some(last) = last
        {
            cx.stop_propagation();
            self.takes_back = Some(last);
            cx.notify();
        }
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        if self.assist.read(cx).is_open() {
            cx.stop_propagation();
            self.assist.update(cx, |assist, cx| assist.close(cx));
        }
    }

    /// An image that was copied, or files, are attached; text goes in as it is.
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let copied = cx.read_from_clipboard().map(Source::copied);
        if let Some(images) = copied.filter(|images| !images.is_empty()) {
            cx.stop_propagation();
            self.attach(images, cx);
        }
    }

    /// Whether it is that of a new chat, with room for more to be written.
    fn is_big(&self) -> bool {
        self.standing
            .as_ref()
            .is_some_and(|standing| standing.scratch.is_some())
    }

    fn text(&self, cx: &mut Context<Self>) -> El {
        let rows = match self.is_big() || cx.own().composer == arranged::Composer::Tall {
            true => 3,
            false => 1,
        };
        let says = self.placeholder(cx);
        let focuses = self.field.clone();
        let written = self.lies.clone();
        let text = typed_area(&self.field, "Message")
            .rows(rows)
            .grows(px(MOST));
        el("textarea")
            .key("message")
            .lies(move |bounds, _, _| written.set(bounds))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focuses.focus_handle(cx).focus(window, cx);
                window.prevent_default();
            })
            .capture_any_mouse_up(cx.listener(|it, _, _, cx| it.look_again(cx)))
            .capture_action(cx.listener(Self::enter))
            .capture_action(cx.listener(Self::tab))
            .capture_action(cx.listener(Self::back_tab))
            .capture_action(cx.listener(|it, _: &MoveUp, window, cx| it.step(false, window, cx)))
            .capture_action(cx.listener(|it, _: &MoveDown, window, cx| it.step(true, window, cx)))
            .capture_action(cx.listener(Self::escape))
            .capture_action(cx.listener(Self::paste))
            .capture_key_down(cx.listener(Self::key))
            .child(text.spelled().hint(says))
    }

    /// What the empty box says.
    pub(super) fn placeholder(&self, cx: &App) -> &'static str {
        let Some(standing) = &self.standing else {
            return "Message";
        };
        if let Some(talk) = &standing.talk {
            return match (talk.hears, talk.known.works) {
                _ if !talk.read => "Message",
                (true, _) => "Message this sub-agent",
                (false, true) => "Message it through its chat",
                (false, false) => "Wake it up through its chat",
            };
        }
        let chat = standing.chat.as_ref();
        let row = chat.and_then(|chat| cx.model().workspace.read(cx).row(chat));
        let blocked = self.blocked(cx).map(|waiting| waiting.is_plan());
        match () {
            () if chat.is_none() => match &standing.flow {
                Some(flow) if flow.id.is_some() => "What should change?",
                Some(flow) if flow.mission => "What is the goal?",
                _ => "What should it do?",
            },
            () if blocked == Some(true) => "What should change?",
            () if blocked == Some(false) => "Answer, or write something else",
            () if standing
                .running
                .as_ref()
                .is_some_and(|running| !running.waits) =>
            {
                self.goes_where(cx)
            }
            () if row.is_some_and(|row| row.latest_reply().is_some_and(super::is_plan)) => {
                "What should change?"
            }
            () if row.is_some_and(|row| row.archived) => "Write to bring it back",
            () if row.is_some_and(|row| row.latest_reply().is_some_and(super::has_failed)) => {
                "Answer, or write something else"
            }
            () => "Message",
        }
    }

    /// Where a new chat starts, and who pays for it.
    fn starts(&self, cx: &mut Context<Self>) -> Option<El> {
        let standing = self.standing.as_ref().filter(|_| self.is_big())?;
        let compares = comparisons::comparing(cx);
        let starts = if compares {
            Vec::new()
        } else {
            worktrees::starts(cx)
        };
        let payer = super::engine::payer(&standing.settings, cx);
        let payer = payer.map(|(name, color)| {
            el("span.start-who")
                .key("start/account")
                .child(kit::dot(color, None))
                .child(name)
        });
        let computer = crate::chat::computer_choice(cx).filter(|_| !compares);
        Some(
            el("div.start-note")
                .children(computer)
                .children(starts)
                .child(el("span.gap"))
                .children(payer),
        )
    }

    fn form(&self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let own = cx.own();
        let lies = self.lies.clone();
        let whole = el("form.composer").key("composer");
        customize::part(whole, "composer", 0, true)
            .class(&format!("c-{}", own.composer.word()))
            .class_if(self.is_big(), "big")
            .role("form")
            .says("Message")
            // A press beside its text and its buttons goes on writing.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|composer, _, window, cx| {
                    if !window.default_prevented() {
                        composer.field.focus_handle(cx).focus(window, cx);
                        window.prevent_default();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                move |event: &MouseDownEvent, window, cx| {
                    // The text has a menu of its own.
                    if lies.get().contains(&event.position) {
                        return;
                    }
                    cx.stop_propagation();
                    let holds = |_: &mut Window, _: &mut App| {
                        let entry = item("Customize this").icon("paintbrush");
                        vec![entry.press(|_, cx| frame::customize("composer", cx)).into()]
                    };
                    kit::menu_here("part", event.position).open(holds, window, cx);
                },
            )
            .children(self.offers(window, cx))
            .children(self.goal(cx))
            .children(self.waiting(cx))
            .children(comparisons::chips(cx))
            .children(self.chips(cx))
            .children(self.thumbs(cx))
            .child(self.text(cx))
            .children(self.notices(window, cx))
            .child(self.row(window, cx))
    }
}

impl Focusable for Composer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("composer");
        counts_on_the_model(cx);
        if let Some(item) = self.takes_back.take() {
            cx.defer_in(window, move |composer, window, cx| {
                composer.take_back(vec![item], true, window, cx);
            });
        }
        let still = self.is_leaving(cx);
        self.field.update(cx, |field, cx| {
            if field.is_editable() == still {
                field.set_readonly(still, cx);
            }
        });
        el("div.box-in")
            .key("message-box")
            .children(self.strips())
            .child(self.form(window, cx))
            .children(self.starts(cx))
            .children(self.limits(cx))
    }
}
