//! The chat's own instructions with what else its model is told, and where it runs; and for the tab Context
//! what its agent is given, each a list that opens inside the panel (`crate::context`).
use super::{Inside, Of, Pulls, Side};
use crate::{
    chat::{fallbacks, open_chat},
    composer,
    context::{List, Reads, lists, trouble},
    frame::At,
    kit::{Child, El, Press, area, css, el, field, icon, menu, opt},
    look::{HasLook, arranged::Tab},
    model::{ChatSettings, HasModel, Provider, next::Picked},
    panels,
    ui::account_color,
    workflows, worktrees,
};
use agent_studio_core::structured_output;
use gpui_kit::{
    App, AppContext as _, Entity, SharedString, Window,
    base::input::{InputState, TextareaState},
};

/// What is written in the fields, of which chat.
struct Written {
    chat: SharedString,
    told: Entity<TextareaState>,
    schema: Entity<TextareaState>,
    budget: Entity<InputState>,
    /// As the chat had them when the fields were last its own.
    had: ChatSettings,
}

#[derive(Default)]
pub struct Shows {
    written: Option<Written>,
    /// More of the model shows, and answers are asked for as JSON.
    more: bool,
    json: bool,
    reads: Option<Entity<Reads>>,
}

/// What the next message goes with.
fn settings(cx: &App) -> ChatSettings {
    cx.model().next.read(cx).settings(cx)
}

fn change(cx: &mut App, change: impl FnOnce(&mut ChatSettings)) {
    let mut own = settings(cx);
    change(&mut own);
    let next = cx.model().next.clone();
    next.update(cx, |next, cx| next.change(own, None, cx));
}

/// The fields of the chat, with what it holds. What another device or the message box changed comes into
/// them, and what is typed in them is the chat's a moment later.
fn written<'a>(of: &Of, window: &mut Window, cx: &'a mut App) -> &'a Written {
    let now = settings(cx);
    let same = |own: &Written| own.chat == of.id;
    let known = of.side.read(cx).details.written.as_ref().is_some_and(same);
    if !known {
        let text = |text: &str, says: &'static str, window: &mut Window, cx: &mut App| {
            let text = text.to_owned();
            cx.new(|cx| {
                let mut area = TextareaState::new(window, cx).placeholder(says);
                area.set_value(text, window, cx);
                area
            })
        };
        let told = text(&now.instructions, "None", window, cx);
        let schema = now.output_schema.clone().unwrap_or_default();
        let schema = text(&schema, r#"{ "type": "object" }"#, window, cx);
        let tokens = now
            .max_thinking_tokens
            .map(|own| own.to_string())
            .unwrap_or_default();
        let budget = cx.new(|cx| {
            let mut line = InputState::new(window, cx).placeholder("Automatic");
            line.set_value(tokens, window, cx);
            line
        });
        of.side.update(cx, |side, cx| {
            cx.observe(&told, |side, told, cx| {
                let text = told.read(cx).value().to_string();
                side.details
                    .writes(cx, |own| own.instructions = text.into());
            })
            .detach();
            cx.observe(&schema, |side, schema, cx| {
                let text = schema.read(cx).value().trim().to_owned();
                let good = text.is_empty() || structured_output::schema(&text).is_ok();
                if good {
                    let own = Some(text).filter(|text| !text.is_empty());
                    side.details
                        .writes(cx, |settings| settings.output_schema = own.map(Into::into));
                }
                cx.notify();
            })
            .detach();
            cx.observe(&budget, |side, budget, cx| {
                let text = budget.read(cx).value().trim().to_owned();
                match (text.is_empty(), whole(&text)) {
                    (true, _) => side
                        .details
                        .writes(cx, |own| own.max_thinking_tokens = None),
                    (false, Some(count)) => {
                        side.details
                            .writes(cx, move |own| own.max_thinking_tokens = Some(count));
                    }
                    _ => {}
                }
                cx.notify();
            })
            .detach();
            side.details.json = now.output_schema.is_some();
            side.details.written = Some(Written {
                chat: of.id.clone(),
                told,
                schema,
                budget,
                had: now.clone(),
            });
        });
    } else {
        // Instructions that came from elsewhere while nobody types here.
        let own = of
            .side
            .read(cx)
            .details
            .written
            .as_ref()
            .expect("it is known");
        let other = now.instructions != own.had.instructions;
        let told = own.told.clone();
        let differs = other && told.read(cx).value().as_str() != now.instructions.as_ref();
        if differs {
            let text = now.instructions.to_string();
            told.update(cx, |told, cx| told.set_value(text, window, cx));
        }
        if other {
            of.side.update(cx, |side, _| {
                if let Some(own) = &mut side.details.written {
                    own.had = now;
                }
            });
        }
    }
    of.side
        .read(cx)
        .details
        .written
        .as_ref()
        .expect("it was made")
}

/// How many tokens Claude may think. A number as one types it: 1e3 is a whole one too.
fn whole(text: &str) -> Option<u64> {
    let number = text.parse::<f64>().ok()?;
    (number >= 0. && number.fract() == 0.).then_some(number as u64)
}

impl Shows {
    /// Has the chat take what was typed, once nothing draws.
    fn writes(
        &self,
        cx: &mut gpui_kit::Context<Side>,
        change_to: impl FnOnce(&mut ChatSettings) + 'static,
    ) {
        let chat = self.written.as_ref().map(|own| own.chat.clone());
        cx.defer(move |cx| {
            let shown = cx.model().nav.read(cx).of_chat().cloned();
            if shown == chat {
                change(cx, change_to);
            }
        });
    }
}

fn row(name: &'static str, value: impl Into<Child>) -> El {
    el("div")
        .child(el("dt").child(name))
        .child(el("dd").child(value))
}

fn link(key: &'static str, text: impl Into<SharedString>) -> El {
    el("button.link").key(key).child(text.into())
}

/// What else is told to the model: the shape of its answers, how much it may think, and who answers while
/// it is busy.
fn more(of: &Of, own: &ChatSettings, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let mut all: Vec<Child> = Vec::new();
    let runs = of.runs(cx);
    let (schema, budget, json) = {
        let shows = &of.side.read(cx).details;
        let Some(written) = &shows.written else {
            return all;
        };
        (written.schema.clone(), written.budget.clone(), shows.json)
    };
    if own.provider != Provider::Gemini {
        let side = of.side.clone();
        let tick = el("input")
            .key("details/json")
            .attr("type", "checkbox")
            .role("checkbox")
            .says("Answer as JSON")
            .checked(json)
            .aria(json)
            .disabled(runs)
            .press(move |_, _, cx| {
                Side::change(&side, cx, |side| side.details.json = !json);
                if json {
                    change(cx, |own| own.output_schema = None);
                }
            });
        all.push(opt("Answer as JSON", None, vec![tick.into()]).into());
        if json {
            let text = schema.read(cx).value().trim().to_owned();
            let wrong = (!text.is_empty())
                .then(|| structured_output::schema(&text).err())
                .flatten();
            all.push(
                area(&schema, "JSON schema", 3)
                    .key("details/schema")
                    .class("code")
                    .into(),
            );
            all.extend(wrong.map(|says| Child::from(trouble(says))));
        }
    }
    if own.provider == Provider::Claude {
        let saved = own.fallback_model.clone().unwrap_or_default();
        let choose = |models: SharedString, cx: &mut App| {
            change(cx, |own| {
                own.fallback_model = Some(models).filter(|models| !models.is_empty());
            });
        };
        all.extend(fallbacks(own, &saved, runs, choose, cx));
        let text = budget.read(cx).value().trim().to_owned();
        let wrong = !text.is_empty() && whole(&text).is_none();
        let line = field(&budget, "Tokens it may think").style("width:110px");
        all.push(opt("Tokens it may think", None, vec![line.into()]).into());
        if wrong {
            all.push(trouble("Use a whole number.").into());
        }
    }
    let _ = window;
    all
}

/// The accounts the chat can go on with, as a menu.
fn accounts(press: &Press, window: &mut Window, cx: &mut App) {
    let Some(chat) = cx.model().next.read(cx).chat(cx) else {
        return;
    };
    let choose = |id: &SharedString, cx: &mut App| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| {
            let settings = ChatSettings {
                connection_id: Some(id.clone()),
                ..next.settings(cx)
            };
            next.change(settings, Some(Picked::Agent), cx);
        });
    };
    composer::use_account(&chat, menu("accounts", press).ends(), choose, window, cx);
}

/// Where the chat runs.
fn place(of: &Of, cx: &mut App) -> El {
    let look = cx.look();
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let fleet = &workspace.settings().fleet;
    let chat = of.chat.read(cx);
    let computer = model.next.read(cx).computer(cx);
    let views = fleet.computer_views();
    let computer = views.iter().find(|view| view.id == computer);
    let mut name = computer.map_or("This computer".into(), |view| view.name.clone());
    let location = chat.location.as_ref();
    let within = location.and_then(|own| {
        fleet
            .environments
            .iter()
            .find(|place| place.id == own.environment_id)
    });
    if let Some(place) = within.filter(|place| place.distribution.is_some()) {
        name = format!("{name}, {}", place.name).into();
    }
    let mut rows = vec![row("Computer", name)];
    if let Some(path) = location
        .map(|own| own.path.clone())
        .filter(|path| !path.is_empty())
    {
        // Its end tells more than its beginning.
        let own = el("dd.path").title(path.clone());
        let own = crate::chat::path(own, &path);
        rows.push(el("div").child(el("dt").child("Folder")).child(own));
    }
    let branch = Pulls::get(cx).and_then(|pulls| pulls.read(cx).branch(&of.id).cloned());
    if let Some(branch) = branch {
        rows.push(row("Branch", branch));
    }
    if let Some(tree) = &chat.worktree {
        let id = of.id.clone();
        let removes = link("details/worktree", tree.branch.clone())
            .title(tree.folder.clone())
            .press(move |_, _, cx| worktrees::ask_to_remove(&id, cx));
        rows.push(row("Worktree", removes));
    }
    let connection = chat.settings.connection_id.clone();
    if let Some(account) = connection.as_deref().and_then(|id| fleet.account_of(id)) {
        let color = account_color(workspace.settings().account_color(&account.id), &look);
        let dot = el("i.dot").style(format!("background:{}", css(color)));
        let own = match of.is_users(cx) {
            true => el("button.link").key("details/account").press(accounts),
            false => el("span"),
        };
        let own = own.child(dot).child(format!(" {}", account.name));
        rows.push(row("Account", own));
    }
    let up = chat
        .started_by
        .as_ref()
        .and_then(|by| workspace.row(&by.chat_id));
    if let Some(up) = up {
        let id = up.id.clone();
        let own = link("details/started-by", up.title.clone())
            .press(move |_, _, cx| open_chat(id.clone(), cx));
        rows.push(row("Started by", own));
    }
    if let Some(flow) = workflows::of_chat(&of.id, cx) {
        let name = workflows::name(&flow, cx);
        let own = link("details/workflow", name).press(move |_, _, cx| workflows::open(&flow, cx));
        rows.push(row("Workflow", own));
    }
    el("dl").children(rows)
}

/// What is read of the chat's agent, made as it is first asked for.
fn read(of: &Of, cx: &mut App) -> Option<Entity<Reads>> {
    if let Some(known) = of.side.read(cx).details.reads.clone() {
        return Some(known);
    }
    let own = Reads::new(cx)?;
    of.side.update(cx, |side, cx| {
        cx.observe(&own, |_, _, cx| cx.notify()).detach();
        side.details.reads = Some(own.clone());
    });
    Some(own)
}

/// How much of each its agent is given, each of which opens as a list.
pub fn reads(of: &Of, cx: &mut App) -> El {
    let (known, id) = (read(of, cx), of.id.clone());
    let opens = move |list: List, cx: &mut App| {
        panels::show(&id, Tab::Context, Some(At::of("reads", list.name())), cx);
    };
    lists(known.as_ref(), opens, cx)
}

pub fn inside(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> Option<Inside> {
    let list = List::of(&at.id)?;
    let known = read(of, cx)?;
    Some(Inside {
        name: list.name().into(),
        bare: false,
        children: known.update(cx, |reads, cx| reads.draw(list, window, cx)),
    })
}

pub fn draw(of: &Of, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let own = settings(cx);
    let told = written(of, window, cx).told.clone();
    let is_users = of.is_users(cx);
    if told.read(cx).presentation().is_readonly() == is_users {
        told.update(cx, |told, cx| told.set_readonly(!is_users, cx));
    }
    let shows = &of.side.read(cx).details;
    let open = shows.more;
    let side = of.side.clone();
    let line = el("button.quiet.turn-line")
        .key("details/more")
        .expanded(open)
        .child(
            icon("chevron-right", 13.)
                .class("turn")
                .class_if(open, "down"),
        )
        .child("More of the model")
        .press(move |_, _, cx| Side::change(&side, cx, |side| side.details.more = !open));
    let mut all: Vec<Child> = Vec::new();
    // What a workflow told the chat it started stands there to be read.
    if is_users || !own.instructions.is_empty() {
        let name = "Instructions for this chat";
        all.push(el("h4").child(name).into());
        all.push(area(&told, name, 3).key("details/told").into());
    }
    if is_users {
        all.push(line.into());
    }
    if is_users && open {
        all.extend(more(of, &own, window, cx));
    }
    all.push(el("h4").child("Where it runs").into());
    all.push(place(of, cx).into());
    all
}
