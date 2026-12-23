//! The pickers of the toolbar, each with its icon: Computer, Folder and Agent, and for a chat that is
//! only read its Model and Reasoning.
use super::{
    Shape,
    options::{BROWSE, Offered, Offers, STANDALONE},
};
use crate::{
    chat::{ChatPage, folders},
    composer,
    look::{HasLook, Tokens},
    model::{HasModel, Location, accounts::UsageKey, names},
    ui::{
        Choice, MarkShape, MarkSize, ModelMark, Picker, TextStyles, account_mark_of, icon,
        measured, model_mark, picker, provider_glyph, spoken,
    },
    usage, workflows,
};
use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement, Pixels, SharedString, Styled, Task,
    Window, div, px,
};
use serde_json::json;
use std::{cell::Cell, rc::Rc};

/// How wide the picker's list gets beside an account's bars, over their own width.
const BESIDE_BARS: f32 = 312.;

/// What the toolbar's pickers keep.
#[derive(Default)]
pub struct Pickers {
    /// Something else asked for the Agent picker to open.
    pub agent: Rc<Cell<bool>>,
    /// A folder is looked at on its computer before it is chosen.
    choosing: Option<Task<()>>,
    /// What there is to choose, and the look it was worked out in.
    offered: Option<(Rc<Tokens>, Rc<Offered>)>,
}

impl Pickers {
    /// Has what there is to choose worked out again.
    pub fn forget(&mut self) {
        self.offered = None;
    }
}

impl ChatPage {
    /// What there is to choose now.
    pub(in crate::chat) fn offered(&mut self, cx: &App) -> Rc<Offered> {
        let look = cx.look();
        if let Some((drawn, offered)) = &self.pickers.offered
            && Rc::ptr_eq(drawn, &look)
        {
            return offered.clone();
        }
        let offered = Rc::new(Offered::now(cx));
        self.pickers.offered = Some((look, offered.clone()));
        offered
    }

    /// The settings of the toolbar, in their order.
    pub(super) fn pickers(&mut self, shape: Shape, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let offered = self.offered(cx);
        let offers = &offered.offers;
        let look = cx.look();
        let widest =
            |usual: f32, narrow: f32| look.text_px(if shape.narrow { narrow } else { usual });
        let read_only = offers
            .chat
            .as_ref()
            .is_some_and(|chat| workflows::read_only(chat, cx));
        // What a chat works on is fixed with its first message.
        let fixed = offers.chat.is_some() || self.pickers.choosing.is_some();
        let mut settings = vec![
            self.computer_picker(&offered, fixed, widest(220., 170.), &look),
            self.folder_picker(&offered, fixed, widest(220., 170.), cx),
            self.agent_picker(&offered, read_only, widest(280., 220.), cx),
        ];
        if read_only {
            settings.extend(read_pickers(offers, widest(220., 170.), cx));
        }
        settings
    }

    fn computer_picker(
        &self,
        offered: &Offered,
        fixed: bool,
        widest: Pixels,
        look: &Tokens,
    ) -> AnyElement {
        let offers = &offered.offers;
        let mut computer = picker(
            "computer",
            "Computer",
            offered.computers.clone(),
            offers.computer.clone(),
        )
        .icon(icon("laptop", 16.))
        .at_most(widest)
        .disabled(fixed)
        .on_change(|id, _, cx| {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| next.choose_computer(id, cx));
        });
        if offers.chat.is_some() {
            computer = computer.hint("Fixed for this conversation");
        } else {
            computer = computer.hint("Computer");
        }
        let offline = offered.offline.then(|| {
            spoken("offline", "Offline")
                .flex_none()
                .ml(px(2.))
                .px(px(7.))
                .rounded_full()
                .bg(look.warning_soft)
                .text_color(look.warning)
                .text_size(look.text_2xs)
                .weight(600.)
                .line_height(look.text_px(18.))
                .child("Offline")
        });
        div()
            .flex()
            .items_center()
            .min_w(px(0.))
            .child(filling(computer))
            .children(offline)
            .into_any_element()
    }

    fn folder_picker(
        &self,
        offered: &Offered,
        fixed: bool,
        widest: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (offers, known) = (&offered.offers, offered.known.clone());
        let choose = cx.processor(move |page: &mut Self, id: SharedString, window, cx| {
            page.choose_folder(&id, &known, window, cx);
        });
        let mut folder = picker(
            "folder",
            "Folder",
            offered.folders.clone(),
            offers.folder_id(),
        )
        .icon(icon(offers.own_folder_icon(cx), 16.))
        .at_most(widest)
        .disabled(fixed || !offers.has_computer(cx))
        .on_change(move |id, window, cx| choose(id.clone(), window, cx));
        folder = folder.hint(offers.folder_hint().unwrap_or("Folder".into()));
        filling(folder)
    }

    /// Takes a choice of the Folder picker. A folder is looked for first, on the computer that has
    /// it: one that is gone, or cannot be read, says so and changes nothing.
    fn choose_folder(
        &mut self,
        id: &SharedString,
        known: &[Location],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let model = cx.model().clone();
        let next = model.next.clone();
        if id == STANDALONE {
            let computer = next.read(cx).computer(cx);
            let fleet = &model.workspace.read(cx).settings().fleet;
            if let Some(location) = fleet.standalone_at(&computer) {
                next.update(cx, |next, cx| next.choose_location(location, cx));
            }
            return;
        }
        let folder = known.iter().find(|folder| folder.key() == id.as_ref());
        let Some(folder) = folder.cloned().filter(|_| id != BROWSE) else {
            folders::browse(window, cx);
            return;
        };
        let scratch = next.read(cx).scratch().map(|scratch| scratch.id.clone());
        let host = model
            .workspace
            .read(cx)
            .host_of_environment(&folder.environment_id);
        let asked = model.client.at::<folders::Listing>(
            &host,
            "list_folders",
            json!({ "environmentId": folder.environment_id, "path": folder.path }),
        );
        self.pickers.choosing = Some(cx.spawn(async move |page, cx| {
            let found = asked.await;
            let _ = page.update(cx, |page, cx| {
                page.pickers.choosing = None;
                cx.notify();
                match found {
                    Ok(found) => next.update(cx, |next, cx| {
                        // Another new chat may show by now.
                        if next.scratch().map(|scratch| &scratch.id) == scratch.as_ref() {
                            let path = found.path;
                            next.choose_location(Location { path, ..folder }, cx);
                        }
                    }),
                    Err(error) => {
                        let nav = cx.model().nav.clone();
                        nav.update(cx, |nav, cx| nav.tell(error, cx));
                    }
                }
            });
        }));
        cx.notify();
    }

    fn agent_picker(
        &self,
        offered: &Offered,
        read_only: bool,
        widest: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (offers, agents) = (&offered.offers, &offered.agents);
        let chosen = offered.chosen();
        let id = match chosen {
            Some(chosen) => chosen.id.clone(),
            None if offers.chat.is_some() => offers.settings.provider.id().into(),
            None => SharedString::default(),
        };
        let switchable = !cx.model().next.read(cx).switchable(cx).is_empty();
        let has_place = cx.model().next.read(cx).location(cx).is_some();
        let balances = cx.model().next.read(cx);
        let balances = balances.scratch().is_some_and(|scratch| scratch.balanced);
        let same = agents.iter();
        let same = same.filter(|agent| agent.provider == offers.settings.provider);
        let hint = format!(
            "{}{}",
            match () {
                () if offers.chat.is_some() && switchable =>
                    "Another account applies to the next message. ",
                () if offers.chat.is_some() => "Fixed for this conversation. ",
                () if balances && same.count() > 1 => "Account chosen by usage. ",
                () => "",
            },
            match offers.settings.plans() {
                true => "Plan mode: proposes changes before making them.",
                false => "Full access: tools run without approval prompts.",
            }
        );
        let placeholder = match agents.is_empty() {
            true => "No agents",
            false => "Select agent",
        };
        let (asides, listed) = (agents.clone(), agents.clone());
        let (opening, choosing) = (agents.clone(), agents.clone());
        let agent = picker("agent", "Agent", offered.choices.clone(), id)
            .placeholder(placeholder)
            .hint(hint)
            .at_most(widest)
            .opens_as_asked(&self.pickers.agent)
            // The accounts stay as they are under the pointer, whatever their usage does.
            .on_toggle(|open, _, cx| composer::picks_agent(open, cx))
            .disabled(
                read_only
                    || self.pickers.choosing.is_some()
                    || match offers.chat.is_some() {
                        true => !switchable,
                        false => !has_place,
                    },
            )
            .aside(move |id, _, cx| {
                let agent = asides.iter().find(|agent| agent.id == *id)?;
                let connection = agent.connection.as_ref().filter(|_| !agent.signs_in)?;
                usage::bars(agent.provider, connection, cx)
            })
            // The names keep their room beside the widest of the bars.
            .width_as_opened(move |cx| {
                let bars = listed.iter().filter(|agent| !agent.signs_in);
                let bars = bars.filter_map(|agent| {
                    let connection = agent.connection.as_ref()?;
                    Some(usage::bars(agent.provider, connection, cx)?.1)
                });
                let bars = bars.reduce(Pixels::max)?;
                Some(bars + cx.look().text_px(BESIDE_BARS))
            })
            .on_open(move |_, cx| {
                // Each account's login and limits are asked for as the list opens.
                let accounts = cx.model().accounts.clone();
                accounts.update(cx, |accounts, cx| {
                    for agent in opening.iter() {
                        let Some(connection) = &agent.connection else {
                            continue;
                        };
                        accounts.recheck(connection, cx);
                        let key = UsageKey {
                            provider: agent.provider,
                            connection: Some(connection.clone()),
                            ..UsageKey::default()
                        };
                        accounts.read_usage(&key, false, cx);
                    }
                });
            })
            .on_change(move |id, _, cx| {
                let Some(agent) = choosing.iter().find(|agent| agent.id == *id) else {
                    return;
                };
                let next = cx.model().next.clone();
                let connection = agent.connection.clone();
                next.update(cx, |next, cx| {
                    next.choose_agent(agent.provider, connection.clone(), cx)
                });
                // One to sign in to is chosen, and shown where its sign-in is.
                if agent.signs_in {
                    super::super::open_connections(connection, cx);
                }
            });
        let agent = match chosen.and_then(|chosen| chosen.color.map(|color| (chosen, color))) {
            Some((chosen, color)) => agent.mark(account_mark_of(
                MarkSize::Chip,
                provider_glyph(chosen.provider),
                color,
                cx,
            )),
            None => agent.icon(icon("bot", 16.)),
        };
        filling(agent)
    }
}

/// A picker that fills what its setting gives it.
fn filling(picker: Picker) -> AnyElement {
    div().min_w(px(0.)).child(picker).into_any_element()
}

/// The model and the reasoning of a chat that is only read, which nothing here changes.
fn read_pickers(offers: &Offers, widest: Pixels, cx: &mut App) -> Vec<AnyElement> {
    let settings = &offers.settings;
    let accounts = cx.model().accounts.clone();
    let connection = settings.connection_id.as_ref();
    let models = accounts.update(cx, |accounts, cx| {
        accounts.models(settings.provider, connection, cx)
    });
    let name = names::selected_model_name(&settings.model, &models);
    let mark = ModelMark::of(settings.provider, &name);
    let model = picker(
        "read-model",
        "Model",
        Rc::new(vec![Choice::new(settings.model.clone(), name)]),
        settings.model.clone(),
    )
    .at_most(widest)
    .disabled(true);
    let model = match mark.line {
        Some(_) => model.mark(model_mark(mark, MarkShape::Chip)),
        None => model.icon(icon("cpu", 16.)),
    };
    let (level, glyph) = match settings.persists() {
        true => (names::PERSISTENT_NAME.into(), "infinity"),
        false => (names::reasoning_name(&settings.reasoning), "brain"),
    };
    let reasoning = picker(
        "read-reasoning",
        "Reasoning",
        Rc::new(vec![Choice::new("level", level)]),
        "level",
    )
    .at_most(widest)
    .icon(icon(glyph, 16.))
    .disabled(true);
    vec![
        measured("read-model", filling(model)).into_any_element(),
        filling(reasoning),
    ]
}
