//! The composer's last row: its tools, a running reply's Steer, and the model, the reasoning and the
//! button that sends or stops, which stay together at its end and wrap with it (`.composer-bottom`).
use super::{commands, images::Source, view::Composer};
use crate::{
    comparisons,
    look::HasLook,
    model::{
        HasModel, Provider,
        accounts::{ModelInfo, model_choices},
        names::{PERSISTENT_NAME, reasoning_name, selected_model_name},
        next::PERSISTENT,
    },
    motion::{EASE, entering, fading, moving},
    ui::{
        Choice, DISABLED, Held, Hinted, MarkShape, ModelMark, TextStyles, Touchable, faded, icon,
        measured, model_mark, picker, ringed, scaled, shine, tool,
    },
    workflows, worktrees,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FontWeight, IntoElement, ParentElement,
    PathPromptOptions, Pixels, Role, SharedString, Styled, TextRun, Window, canvas, div,
    prelude::*, px,
};
use std::rc::Rc;

/// The levels of reasoning, from the least to the most.
const LEVELS: [&str; 8] = [
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

/// A model's levels as the slider's stops: Default, then each from the least to the most, a level
/// the model no longer lists among them in its place (`reasoningScale`).
fn scale(model: Option<&ModelInfo>, chosen: &str) -> Vec<&'static str> {
    let listed = |level: &str| {
        let mut levels = model.iter().flat_map(|model| &model.reasoning_levels);
        level == chosen || levels.any(|listed| *listed == *level)
    };
    let levels = LEVELS.into_iter().filter(|level| listed(level));
    std::iter::once("").chain(levels).collect()
}

/// The models an account offers, the chat's own among them where it no longer lists it.
fn choices(models: &[ModelInfo], provider: Provider, chosen: &str) -> Vec<Choice> {
    let offered = model_choices(models, chosen).into_iter();
    let choices = offered.map(|model| {
        // CLI default wears the mark of the model it stands for.
        let own = model.name.strip_prefix("CLI default").map(str::trim_start);
        let own = own.and_then(|rest| rest.strip_prefix('·'));
        let mark = ModelMark::of(provider, own.map_or(&*model.name, str::trim_start));
        Choice::new(model.id, model.name).model(mark)
    });
    choices.collect()
}

impl Composer {
    pub(super) fn offers_fast(&self) -> bool {
        let provider = self.standing.as_ref().map(|it| it.settings.provider);
        matches!(provider, Some(Provider::Claude | Provider::Codex))
            && self.model().is_some_and(|model| model.fast_mode)
    }

    pub(super) fn row(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tools = self.tools(window, cx);
        let last = tools.len().saturating_sub(1);
        // Two pixels apart, where what follows them is eight.
        let tools = tools.into_iter().enumerate().map(|(at, tool)| {
            let near = div().flex().flex_none();
            near.when(at < last, |it| it.mr(px(-6.))).child(tool)
        });
        let tools: Vec<_> = tools.collect();
        let row = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .mt(px(8.))
            .ml(px(-6.))
            .gap_x(px(8.))
            .gap_y(px(4.))
            .children(tools)
            .children(self.steer_button(window, cx))
            .child(self.sends(window, cx));
        measured("composer-row", row).into_any_element()
    }

    fn tools(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut tools = Vec::new();
        let ready = self.standing.is_some();
        let preparing = Self::is_preparing(cx);
        let standing = self.standing.as_ref();
        match standing.is_some_and(|standing| standing.begins_flow()) {
            true => tools.extend(workflows::driver(window, cx)),
            false => tools.push(self.mode(ready, cx)),
        }
        if self.offers_fast() {
            let model = self.model().cloned().unwrap_or_default();
            let on = standing.is_some_and(|standing| standing.settings.fast());
            let fast = tool("fast", icon("zap", 16.), "Fast mode")
                .on(on)
                .warns(commands::fast_block(&model).is_some())
                .hint(commands::fast_hint(&model))
                .on_click(cx.listener(move |composer, _, _, cx| {
                    composer.change(|settings| settings.fast_mode = Some(!on), cx);
                }));
            tools.push(measured("fast", fast).into_any_element());
        }
        if standing.is_none_or(|it| it.chat.is_none() && it.flow.is_none()) {
            let compare = tool("compare", icon("columns-3", 16.), "Compare")
                .on(comparisons::comparing(cx))
                .disabled(!ready || preparing)
                .on_click(cx.listener(|_, _, _, cx| {
                    comparisons::toggle(cx);
                    cx.notify();
                }));
            tools.push(measured("compare", compare).into_any_element());
        }
        let attach = tool("attach", icon("paperclip", 17.), "Attach images")
            .gives()
            .disabled(preparing)
            .on_click(cx.listener(|composer, _, window, cx| composer.pick_images(window, cx)));
        tools.push(measured("attach", attach).into_any_element());
        let templates = tool("templates", icon("file-text", 16.), "Templates")
            .disabled(!ready || preparing)
            .on_click(|_, window, cx| super::templates::open(window, cx));
        tools.push(measured("templates", templates).into_any_element());
        tools.extend(worktrees::tool(window, cx));
        tools
    }

    /// Build or Plan (PlanModePicker.svelte).
    fn mode(&self, ready: bool, cx: &mut Context<Self>) -> AnyElement {
        let standing = self.standing.as_ref();
        let plans = standing.is_some_and(|it| it.settings.plans());
        let running = standing.is_some_and(|it| it.running.is_some());
        let options = [("build", "Build"), ("plan", "Plan")];
        let options = options.map(|(id, name)| Choice::new(id, name)).to_vec();
        let value = if plans { "plan" } else { "build" };
        let choose = cx.processor(|composer: &mut Self, id: SharedString, _, cx| {
            composer.change(|settings| settings.plan_mode = Some(id == "plan"), cx);
        });
        let mode = picker("mode", "Mode", Rc::new(options), value)
            .icon(icon("book-open", 16.))
            .hint("Mode")
            .disabled(!ready || running)
            .on_change(move |id, window, cx| choose(id.clone(), window, cx));
        measured("mode", mode).into_any_element()
    }

    /// Asks for image files.
    fn pick_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    }

    /// A running reply's Steer, at the end of the line it is on: its icon, with its word where the
    /// line has room for both. What is sent to a reply in Persistent mode reaches it without.
    fn steer_button(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let running = self.standing.as_ref()?.running.as_ref()?;
        if running.persistent {
            return None;
        }
        let look = cx.look();
        let (steering, held) = (self.is_steering(), self.is_held());
        let usable = self.can_reach() && !held && self.has_content();
        let hint = match () {
            () if steering => "Sending…",
            () if !held => "Send to the running reply",
            () if running.carries() => "Commands wait for the next reply",
            () => "Images, mentions and commands wait for the next reply",
        };
        let room = window.use_keyed_state("steer/room", cx, |_, _| px(0.));
        let run = TextRun {
            len: "Steer".len(),
            font: look.interface.font(FontWeight(500.)),
            color: look.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = window.text_system();
        let word = text.shape_line("Steer".into(), look.text_sm, &[run], None);
        let with_word = px(31.) + look.control_px(16.) + word.width.ceil();
        let shows_word = *room.read(cx) >= with_word;
        let button = Held::new("steer", None, usable, window, cx);
        let (ground, border) = match button.hovered() {
            true => (look.surface_3, look.border_hover),
            false => (look.surface_2, look.border_strong),
        };
        let ground = fading(&button.id, "background", ground, window, cx);
        let border = fading(&button.id, "border", border, window, cx);
        let opacity = if usable { 1. } else { DISABLED };
        let fast = look.duration_fast;
        let opacity = moving(&button.id, "opacity", opacity, fast, EASE, window, cx);
        let mark = match steering {
            true => Self::busy(16., cx),
            false => icon("ship-wheel", 16.).color(look.text).into_any_element(),
        };
        let wide = match shows_word {
            true => with_word,
            false => look.control_md,
        };
        let face = div()
            .id(button.id.clone())
            .role(Role::Button)
            .aria_label(if steering { "Sending…" } else { "Steer" })
            .touches(&button.touch)
            .track_focus(&button.focus.clone().tab_stop(usable))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .h(look.control_md)
            .w(wide)
            .border_1()
            .border_color(border)
            .rounded(look.radius_md)
            .bg(ground)
            .text_color(look.text)
            .sized(look.text_sm, &look)
            .weight(500.)
            .hint(hint)
            .map(|it| match usable {
                true => it.cursor_pointer(),
                false => it.cursor_not_allowed(),
            })
            .when(usable, |it| {
                it.on_click(cx.listener(|composer, _, window, cx| composer.steer(window, cx)))
            })
            .child(mark)
            .children(shows_word.then_some("Steer"));
        let (id, pressed) = (button.id.clone(), button.pressed());
        let face = faded(ringed(face, &button, look.radius_md), opacity);
        let face = scaled(&id, if pressed { 0.97 } else { 1. }, face, window, cx);
        // How much of the line is left tells whether the word fits.
        let measures = canvas(
            move |bounds, _, cx| {
                let left: Pixels = bounds.size.width;
                if (*room.read(cx) - left).abs() > px(0.5) {
                    room.update(cx, |room, cx| {
                        *room = left;
                        cx.notify();
                    });
                }
            },
            |_, _, _, _| {},
        );
        let rest = div()
            .relative()
            .flex()
            .flex_grow_1()
            .flex_shrink_0()
            .flex_basis(look.control_md)
            .justify_end()
            .min_w(px(0.))
            .child(measures.absolute().inset_0())
            .child(measured("steer", face));
        Some(rest.into_any_element())
    }

    fn sends(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let button = self.send_button(window, cx);
        // Short of room, the longer name gives way first.
        let group = div()
            .grid()
            .grid_cols_max_content(3)
            .items_center()
            .gap(px(2.))
            .min_w(px(0.))
            .ml_auto()
            .child(self.model_choice(cx))
            .child(self.reasoning_choice(cx))
            .child(div().flex_none().ml(px(6.)).child(button));
        measured("composer-send", group).into_any_element()
    }

    /// Whether nothing can be chosen for the next message yet.
    fn is_fixed(&self) -> bool {
        let standing = self.standing.as_ref();
        standing.is_none_or(|it| it.read_only || it.location.is_none() && it.chat.is_none())
    }

    fn model_choice(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = self.standing.as_ref().map(|it| it.settings.clone());
        let settings = settings.unwrap_or_default();
        let options = choices(&self.models, settings.provider, &settings.model);
        let name = selected_model_name(&settings.model, &self.models);
        let mark = ModelMark::of(settings.provider, &name);
        let choose = cx.processor(|_: &mut Self, id: SharedString, _, cx| {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| next.choose_model(&id, cx));
        });
        let model = picker("model", "Model", Rc::new(options), settings.model)
            .hint("Model")
            .disabled(self.is_fixed())
            .opens_as_asked(&self.opens.model)
            .on_change(move |id, window, cx| choose(id.clone(), window, cx));
        let model = match mark.line {
            Some(_) => model.mark(model_mark(mark, MarkShape::Chip)),
            None => model.icon(icon("cpu", 16.)),
        };
        measured("model", model).into_any_element()
    }

    fn reasoning_choice(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = self.standing.as_ref().map(|it| it.settings.clone());
        let settings = settings.unwrap_or_default();
        // An orchestrator's turns end, for its workflow to wake it with what happened.
        let drives = self.orchestrates(cx);
        let persists = settings.persists() && !drives;
        let levels = scale(self.model(), &settings.reasoning).into_iter();
        let levels = levels.map(|level| Choice::new(level, reasoning_name(level)));
        let mut options: Vec<Choice> = levels.collect();
        if self.offers_persistent() && !drives {
            let detail = self
                .model()
                .and_then(|model| model.persistent_detail.clone());
            options.push(Choice {
                hint: detail,
                ..Choice::new(PERSISTENT, PERSISTENT_NAME).apart()
            });
        }
        let (value, mark) = match persists {
            true => (PERSISTENT.into(), "infinity"),
            false => (settings.reasoning, "brain"),
        };
        let choose = cx.processor(|_: &mut Self, id: SharedString, _, cx| {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| next.choose_reasoning(&id, cx));
        });
        let slides = cx.processor(|composer: &mut Self, open: bool, _, cx| {
            composer.slides = open;
            cx.notify();
        });
        let alone = options.len() < 2;
        let reasoning = picker("reasoning", "Reasoning", Rc::new(options), value)
            .icon(icon(mark, 16.))
            .hint("Reasoning")
            .slider()
            // It stays under the pointer while the level's name beside it grows and shrinks.
            .from_end(true)
            .disabled(self.is_fixed() || alone)
            .opens_as_asked(&self.opens.reasoning)
            .on_toggle(move |open, window, cx| slides(open, window, cx))
            .on_change(move |id, window, cx| choose(id.clone(), window, cx));
        measured("reasoning", reasoning).into_any_element()
    }

    /// What the button that sends says and whether it answers: it stops the reply while there is
    /// nothing to send.
    pub(super) fn sending(&self, cx: &App) -> (&'static str, Option<&'static str>, bool) {
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        let Some(running) = running else {
            let waits = self.submitting || self.is_starting();
            let usable = self.can_send(cx) && self.has_content() && !waits;
            return ("Send message", None, usable);
        };
        if self.stops_reply() {
            return match running.stopping {
                true => ("Stopping…", Some("Stopping…"), false),
                false => ("Stop response", Some("Stop response"), self.stops.answers),
            };
        }
        let usable = self.can_queue() && self.has_content();
        match running {
            running if running.waits => ("Send message", Some("Send now"), usable),
            running if running.persistent && self.can_reach() => {
                ("Send message", Some("Send to the running reply"), usable)
            }
            _ => ("Queue message", Some("Send after this reply"), usable),
        }
    }

    fn send_button(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let running = self.standing.as_ref().and_then(|it| it.running.as_ref());
        let stopping = running.is_some_and(|running| running.stopping);
        let stops = self.stops_reply();
        let (name, hint, usable) = self.sending(cx);
        let button = Held::new("send", None, usable, window, cx);
        let hovered = button.hovered();
        let clear = look.accent.opacity(0.);
        let (ground, border, ink) = match (stops, usable) {
            (true, true) if hovered => (look.surface_3, look.border_hover, look.text),
            (true, _) => (look.surface_2, look.border_strong, look.text),
            (false, true) if hovered => (look.accent_hover, clear, look.accent_fg),
            (false, true) => (look.accent, clear, look.accent_fg),
            (false, false) => (look.active, clear, look.text_faint),
        };
        let ground = fading(&button.id, "background", ground, window, cx);
        let border = fading(&button.id, "border", border, window, cx);
        let ink = fading(&button.id, "color", ink, window, cx);
        // Stop looks the same in the moment before it answers, and dims while the reply stops.
        let opacity = if stopping { DISABLED } else { 1. };
        let fast = look.duration_fast;
        let opacity = moving(&button.id, "opacity", opacity, fast, EASE, window, cx);
        let glyph = match (stops, stopping) {
            (true, true) => Self::busy(17., cx),
            (true, false) => icon("circle-stop", 19.).color(ink).into_any_element(),
            _ => icon("arrow-up", 19.).color(ink).into_any_element(),
        };
        // The glyph fades in as the button turns into Stop and back.
        let kind = if stops { "send/stop" } else { "send/arrow" };
        let shown = entering(&kind.into(), look.duration, window, cx);
        let radius = look.radius_lg;
        let shines = !stops && usable;
        let shines = shines.then(|| shine(&look.shine, radius)).flatten();
        let click = move |composer: &mut Self,
                          event: &ClickEvent,
                          window: &mut Window,
                          cx: &mut Context<Self>| {
            // A stopped reply hands a queued message back, which turns Stop into the arrow: the
            // second half of a double click on Stop does not send it.
            if stops {
                composer.stop(cx);
            } else if event.click_count() < 2 {
                composer.send(window, cx);
            }
        };
        let square = div()
            .id(button.id.clone())
            .role(Role::Button)
            .aria_label(name)
            .touches(&button.touch)
            .track_focus(&button.focus.clone().tab_stop(usable))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(look.control_md)
            .when(stops, |it| it.border_1().border_color(border))
            .rounded(radius)
            .bg(ground)
            .map(|it| match usable {
                true => it.cursor_pointer(),
                false if stops => it.cursor_default(),
                false => it.cursor_not_allowed(),
            })
            .when_some(hint, |it, hint| it.hint(hint))
            .when(usable, |it| it.on_click(cx.listener(click)))
            .children(shines)
            .child(faded(glyph, shown));
        let pressed = button.pressed() && usable;
        let id = button.id.clone();
        let square = faded(ringed(square, &button, radius), opacity);
        let square = scaled(&id, if pressed { 0.93 } else { 1. }, square, window, cx);
        measured("send", square).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, name: &str, levels: &[&'static str]) -> ModelInfo {
        ModelInfo {
            id: id.to_owned().into(),
            name: name.to_owned().into(),
            reasoning_levels: levels.iter().map(|level| (*level).into()).collect(),
            ..ModelInfo::default()
        }
    }

    #[test]
    fn levels_go_from_the_least_to_the_most() {
        let astra = model("a", "A", &["high", "low", "xhigh"]);
        assert_eq!(scale(Some(&astra), ""), ["", "low", "high", "xhigh"]);
        // A chat's own level stays where the model no longer lists it.
        let own = scale(Some(&astra), "medium");
        assert_eq!(own, ["", "low", "medium", "high", "xhigh"]);
        assert_eq!(scale(None, ""), [""]);
    }

    #[test]
    fn a_model_its_account_no_longer_lists_can_still_be_seen() {
        let listed = [
            model("", "CLI default · Opus 5.6", &[]),
            model("opus", "Opus 5.6", &[]),
        ];
        let all = choices(&listed, Provider::Claude, "claude-3-7");
        let names: Vec<_> = all.iter().map(|choice| choice.name.to_string()).collect();
        assert_eq!(names, ["CLI default · Opus 5.6", "Opus 5.6", "claude-3-7"]);
        assert_eq!(
            all[0].model, all[1].model,
            "the mark of the model it stands for"
        );
        assert_eq!(choices(&listed, Provider::Claude, "opus").len(), 2);
        assert_eq!(choices(&[], Provider::Codex, "")[0].name, "CLI default");
    }
}
