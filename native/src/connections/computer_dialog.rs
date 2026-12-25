//! What this computer is called, and which computer its environments stand under; and how another one is
//! added.
use super::{
    forms::{named, open_dialog, text_state, trouble},
    pair::PairDialog,
    standing::Standing,
};
use crate::{
    kit::{self, Choice, cancel, dialog, el, go, icon, opt, pick},
    model::{HasModel, Pairing, fleet},
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, Focusable as _, IntoElement, Render,
    SharedString, Window, base::input::InputState,
};

const NAME: &str = "computer";
const ADD: &str = "add-computer";

pub struct ComputerDialog {
    name: Entity<InputState>,
    group: SharedString,
    busy: bool,
    error: Option<SharedString>,
}

impl ComputerDialog {
    pub fn open(window: &mut Window, cx: &mut App) {
        let standing = Standing::of(cx);
        let own = standing
            .own_computer()
            .and_then(|id| standing.fleet.computer(id));
        let Some((name, group)) = own.map(|own| (own.name.clone(), own.id.clone())) else {
            return;
        };
        let dialog = cx.new(|cx| Self {
            name: text_state(name, "Name", Self::save, window, cx),
            group,
            busy: false,
            error: None,
        });
        open_dialog(NAME, dialog, window, cx);
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn save(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        let workspace = cx.model().workspace.read(cx);
        let here = workspace.installation().map(|here| here.id.clone());
        let Some(here) = here.filter(|_| !self.busy && !name.is_empty()) else {
            return;
        };
        (self.busy, self.error) = (true, None);
        let group = self.group.clone();
        let saved = workspace.keep_settings(move |raw| {
            fleet::group_computer(fleet::registry(raw), &here, &name, &group);
        });
        cx.spawn(async move |form, cx| {
            let saved = saved.await;
            let _ = form.update(cx, |form, cx| {
                form.busy = false;
                match saved {
                    Ok(()) => kit::shut_dialog(NAME, cx),
                    Err(error) => form.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for ComputerDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| kit::shut_dialog(NAME, cx);
        let standing = Standing::of(cx);
        let computers = standing.fleet.computers.iter();
        let choices: Vec<Choice<SharedString>> = computers
            .map(|computer| Choice::new(computer.id.clone(), computer.name.clone()))
            .collect();
        let group = (choices.len() > 1).then(|| {
            let choose = cx.processor(|form: &mut Self, id: SharedString, _, cx| {
                form.group = id;
                cx.notify();
            });
            let picks = pick("Under", self.group.clone(), choices, choose).off(self.busy);
            opt(
                "Stands under",
                None,
                vec![picks.draw().key("computer-group").into()],
            )
        });
        let own = cx.weak_entity();
        let save = go("Rename")
            .key("computer/save")
            .disabled(self.busy || self.typed(cx).is_empty())
            .press(move |_, window, cx| {
                let _ = own.update(cx, |form, cx| form.save(window, cx));
            });
        dialog(NAME, "Name of the computer")
            .size("small")
            .busy(self.busy)
            .on_close(close)
            .first(&self.name.focus_handle(cx))
            .child(named("Name", "computer-name", &self.name))
            .children(group)
            .children(self.error.as_ref().map(trouble))
            .foot(cancel("Cancel", close).disabled(self.busy))
            .foot(save)
            .draw(window, cx)
    }
}

/// How another computer comes to stand beside this one.
pub struct AddComputer;

impl AddComputer {
    pub fn open(window: &mut Window, cx: &mut App) {
        let dialog = cx.new(|cx| {
            let link = cx.model().link.clone();
            cx.observe(&link, |_: &mut Self, _, cx| cx.notify())
                .detach();
            Self
        });
        open_dialog(ADD, dialog, window, cx);
    }
}

impl Render for AddComputer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| kit::shut_dialog(ADD, cx);
        let dialog = dialog(ADD, "Add a computer").size("small").on_close(close);
        let link = cx.model().link.read(cx);
        let Pairing::Paired(address) = link.pairing() else {
            let sets_up = go("Set up sync")
                .key("add-computer/pair")
                .press(|_, window, cx| {
                    kit::shut_dialog(ADD, cx);
                    PairDialog::open(window, cx);
                });
            return dialog
                .child(
                    el("p").child(
                        "Your computers meet over a relay of your own. Set it up here first.",
                    ),
                )
                .foot(cancel("Cancel", close))
                .foot(sets_up)
                .draw(window, cx);
        };
        let address = address.clone();
        let copied = address.clone();
        let copy = el("button.soft").child(icon("copy", 14.)).child("Copy");
        let copy = copy.key("add-computer/copy").press(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
            kit::tell("Copied.", cx);
        });
        let does = "Install Agent Studio there and set up its sync with this address and the key of \
                    your workspace. It appears here once it is up.";
        dialog
            .child(el("p").child(does))
            .child(el("pre.d-text").child(address))
            .child(el("div.acts").child(copy))
            .child(
                el("p.does")
                    .child(el("i.light.work"))
                    .child(el("span").child("Waits for it…")),
            )
            .foot(go("Done").press(move |_, window, cx| close(window, cx)))
            .draw(window, cx)
    }
}
