//! The composer drawn: the lines over it, and its box with what it holds, the text, the lists over
//! that, and its last row (`.composer-area` and `.composer`).
use super::{images::Source, view::Composer};
use crate::{
    comparisons,
    look::HasLook,
    motion::{EASE, fading_over, moving},
    ui::{
        TextStyles, counts_on_the_model, draws, drop_text, glowing, growing_area, measured,
        suggestions,
    },
};
use gpui_kit::{
    AnyElement, App, Context, ElementId, ExternalImages, ExternalText, FocusHandle, Focusable,
    FontWeight, IntoElement, ParentElement, Render, Role, SharedString, Styled, Window,
    base::input::{Enter, Escape, IndentInline, MoveDown, MoveUp, OutdentInline, Paste},
    div,
    prelude::*,
    px,
};
use std::{path::PathBuf, rc::Rc};

impl Composer {
    /// Takes the keyboard, ready to type.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.focus_handle(cx).focus(window, cx);
    }

    /// What it does with files dragged over the chat, in words.
    pub fn takes_files(&self, _: &App) -> &'static str {
        match self.reading {
            0 => "Drop images to attach",
            _ => "Reading images…",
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

    /// Enter sends, Shift+Enter begins another line, and in an open list it chooses.
    fn enter(&mut self, action: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        // It ends what a language's own input is writing.
        if action.shift || self.field.read(cx).is_composing() {
            return;
        }
        cx.stop_propagation();
        if action.secondary || !self.completes(window, cx) {
            self.send(window, cx);
        }
    }

    fn tab(&mut self, _: &IndentInline, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.completes(window, cx) {
            window.focus_next(cx);
        }
    }

    fn back_tab(&mut self, _: &OutdentInline, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus_prev(cx);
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

    fn step(&mut self, on: bool, cx: &mut Context<Self>) {
        let assist = self.assist.read(cx);
        let offered = assist.offered.clone();
        if let Some(listed) = assist.listed() {
            cx.stop_propagation();
            offered.step(on, listed.options.len(), cx);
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

    /// The text, with the list of what completes it.
    fn text(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let listed = self.assist.read(cx).listed();
        // Longer drafts grow it up to half the window; the rest is its padding, border and row.
        let half = window.viewport_size().height / 2. - px(32.) - look.control_md;
        let font = look.chat.font(FontWeight(400.));
        let leading = look.leading_prose - 0.15;
        let text = growing_area(
            "message",
            "Message",
            &self.field,
            font,
            look.chat_size,
            leading,
        );
        let text = text.grows(3, half).expanded(listed.is_some());
        let list = listed.map(|listed| {
            let choose = cx.processor(|composer: &mut Self, id: SharedString, window, cx| {
                composer.choose(&id, window, cx);
            });
            let close = cx.processor(|composer: &mut Self, (), _, cx| {
                let assist = composer.assist.clone();
                assist.update(cx, |assist, cx| assist.close(cx));
            });
            let offered = self.assist.read(cx).offered.clone();
            let options = Rc::new(listed.options);
            suggestions("suggestions", listed.label, options, &offered)
                .heading(listed.heading)
                .empty(listed.empty)
                .on_choose(move |option, window, cx| choose(option.id.clone(), window, cx))
                .on_close(move |window, cx| close((), window, cx))
        });
        div()
            .relative()
            .flex_none()
            .w_full()
            .capture_any_mouse_up(cx.listener(|it, _, _, cx| it.look_again(cx)))
            .capture_action(cx.listener(Self::enter))
            .capture_action(cx.listener(Self::tab))
            .capture_action(cx.listener(Self::back_tab))
            .capture_action(cx.listener(|it, _: &MoveUp, _, cx| it.step(false, cx)))
            .capture_action(cx.listener(|it, _: &MoveDown, _, cx| it.step(true, cx)))
            .capture_action(cx.listener(Self::escape))
            .capture_action(cx.listener(Self::paste))
            .child(measured("message", text))
            .children(list)
            .into_any_element()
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
        let look = cx.look();
        let comparing = comparisons::comparing(cx);
        let standing = self.standing.as_ref();
        let says = standing.map(|standing| standing.placeholder(comparing));
        let says = says.unwrap_or_else(|| "Message…".into());
        let still = self.is_leaving(cx);
        self.field.update(cx, |field, cx| {
            if *field.presentation().placeholder() != *says {
                field.set_placeholder(says, window, cx);
            }
            if field.is_editable() == still {
                field.set_readonly(still, cx);
            }
        });
        let id = ElementId::from("composer");
        let used = self.uses.contains_focused(window, cx) && !self.slides;
        let border = match used {
            true => look.accent_border,
            false => look.border_strong,
        };
        let border = fading_over(&id, "border", border, look.duration, window, cx);
        let share = if used { 1. } else { 0. };
        let share = moving(&id, "glow", share, look.duration, EASE, window, cx);
        let radius = look.radius_2xl;
        let form = div()
            .id(id.clone())
            .role(Role::Form)
            .aria_label("Message composer")
            .track_focus(&self.uses)
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .min_w(px(0.))
            .border_1()
            .border_color(border)
            .rounded(radius)
            .pt(px(12.))
            .pr(px(10.))
            .pb(px(10.))
            .pl(px(16.))
            .bg(look.surface_1)
            .shadow(look.shadow_md.clone())
            .interface_text(&look)
            .children(self.goal(cx))
            .children(self.waiting(window, cx))
            .children(comparisons::chips(window, cx))
            .children(self.attached(window, cx))
            .child(self.text(window, cx))
            .children(self.notices(window, cx))
            .child(self.row(window, cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .min_w(px(0.))
            .children(self.hints(window, cx))
            .child(glowing(&id, form, share, radius))
    }
}
