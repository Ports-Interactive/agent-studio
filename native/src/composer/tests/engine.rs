//! Who answers, chosen in the one menu by the button that sends, and the limits of its account.
use super::*;
use crate::{look, model::ChatSettings, testing::reads};
use gpui_kit::{Bounds, Modifiers, MouseButton, Pixels};

const HOME: &str = "00000000-0000-4000-8000-000000000124";

/// An account's reading, with so much of its five hours, of its week and of Fable's used.
fn used([five, week, fable]: [f64; 3]) -> Value {
    let at = now() / 1000;
    let window = |id: &str, label: &str, minutes: i64, used: f64| {
        let model = if id.ends_with("fable") { "Fable" } else { "" };
        json!({ "id": id, "label": label, "usedPercent": used, "windowMinutes": minutes,
            "resetsAt": at + minutes * 30, "model": model })
    };
    json!({ "provider": "claude", "checkedAt": at, "windows": [
        window("five_hour", "5-hour", 300, five),
        window("seven_day", "Weekly", 10_080, week),
        window("seven_day_fable", "Fable weekly", 10_080, fable),
    ] })
}

/// `workspace` with another account of Claude, the first nearly used up.
fn two_accounts(chats: Vec<Value>) -> Value {
    let mut workspace = workspace(chats);
    let fleet = &mut workspace["fleet"];
    let mut add = |list: &str, item: Value| fleet[list].as_array_mut().unwrap().push(item);
    add(
        "accounts",
        json!({ "id": "work", "name": "Lab", "provider": "claude", "purpose": "work" }),
    );
    add(
        "connections",
        json!({ "id": HOME, "environmentId": HERE, "accountId": "work",
        "profile": "isolated" }),
    );
    let accounts = &mut workspace["accounts"];
    accounts["statuses"][HOME] = json!({ "id": "claude", "installed": true, "auth": "ready" });
    accounts["usage"] = json!({ CLAUDE: used([40., 90., 20.]), HOME: used([10., 12., 5.]) });
    workspace["preferences"]["lastProvider"] = "claude".into();
    workspace["preferences"]["connectionByProvider"] = json!({ "claude": CLAUDE });
    workspace
}

impl Stand<'_> {
    fn next(&mut self) -> ChatSettings {
        self.cx
            .update(|_, cx| cx.model().next.read(cx).settings(cx))
    }

    fn lies(&mut self, name: &str) -> Bounds<Pixels> {
        place(name, self.cx).unwrap_or_else(|| panic!("there is no {name}"))
    }

    fn looks(&mut self, path: &str, to: Value) {
        self.cx.update(|_, cx| look::set(path, to, cx));
        settle(self.cx);
    }
}

#[gpui_kit::test]
fn who_answers_is_chosen_in_one_menu_that_stays(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("engine");
    stand.click("model/astra");
    stand.click("level/high");
    assert_eq!(&*stand.next().model, "astra");
    assert_eq!(&*stand.next().reasoning, "high");
    stand.click("tab/Claude");
    assert_eq!(stand.next().connection_id.as_deref(), Some(CLAUDE));
    stand.click("fast");
    assert_eq!(stand.next().fast_mode, Some(true));
    // Each agent has its own back.
    stand.click("tab/Codex");
    assert_eq!(
        (&*stand.next().model, &*stand.next().reasoning),
        ("astra", "high")
    );
    assert!(stand.shows("engine-menu"));
    stand.press("escape");
    assert!(!stand.shows("engine-menu"));
    assert_eq!(focused(stand.cx).as_deref(), Some("engine"));
}

/// Nothing in the menu lies elsewhere for another agent, another account or another model.
#[gpui_kit::test]
fn nothing_in_the_menu_moves_from_one_agent_to_the_next(cx: &mut TestAppContext) {
    let mut stand = open(two_accounts(vec![]), Place::NewChat, cx);
    stand.click("engine");
    // A step is as wide as its name asks for, and stands where it does in every other way.
    let parts = ["engine-menu", "agents", "models", "reasoning", "fast"];
    let lie = |stand: &mut Stand| {
        (
            parts.map(|part| stand.lies(part)),
            stand.lies("level/high").top(),
        )
    };
    let first = lie(&mut stand);
    for press in [
        "menu/Lab",
        "level/high",
        "tab/Codex",
        "model/astra",
        "tab/Claude",
    ] {
        stand.click(press);
        assert_eq!(lie(&mut stand), first, "after {press}");
    }
}

#[gpui_kit::test]
fn the_steps_go_by_the_keys_and_under_the_pointer(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("engine");
    let level = |stand: &mut Stand| stand.next().reasoning.to_string();
    stand.click("level/low");
    // A level the model has not is passed by.
    stand.press("right");
    assert_eq!(level(&mut stand), "high");
    assert_eq!(focused(stand.cx).as_deref(), Some("level/high"));
    stand.press("right");
    assert_eq!(level(&mut stand), "high", "it is the last");
    stand.press("home");
    assert_eq!(level(&mut stand), "");
    // Held down, the pointer goes along them as over a slider.
    let none = Modifiers::default();
    let (from, to) = (
        stand.lies("level/low").center(),
        stand.lies("level/high").center(),
    );
    stand.cx.simulate_mouse_down(from, MouseButton::Left, none);
    settle(stand.cx);
    assert_eq!(level(&mut stand), "low");
    stand
        .cx
        .simulate_mouse_move(to, Some(MouseButton::Left), none);
    settle(stand.cx);
    assert_eq!(level(&mut stand), "high");
    stand.cx.simulate_mouse_up(to, MouseButton::Left, none);
    settle(stand.cx);
    assert_eq!(level(&mut stand), "high");
}

#[gpui_kit::test]
fn persistent_is_the_last_step_where_a_model_has_it(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("engine");
    assert!(!stand.shows("level/persistent"));
    stand.click("model/astra");
    stand.click("level/persistent");
    assert_eq!(stand.next().persistent, Some(true));
    let read = reads(stand.cx);
    assert!(
        read.iter()
            .any(|line| line.contains("Persistent reasoning")),
        "{read:#?}"
    );
    // A model that has it not ends it.
    stand.click("model/");
    assert!(!stand.next().persists() && !stand.shows("level/persistent"));
}

/// A new chat goes with the account that has the most room, until its user chooses one.
#[gpui_kit::test]
fn the_least_used_account_answers_until_another_is_chosen(cx: &mut TestAppContext) {
    let mut stand = open(two_accounts(vec![]), Place::NewChat, cx);
    assert_eq!(stand.next().connection_id.as_deref(), Some(CLAUDE));
    stand.click("engine");
    stand.click("menu/Least used");
    assert_eq!(stand.next().connection_id.as_deref(), Some(HOME));
    let follows = |stand: &mut Stand| {
        stand.cx.update(|_, cx| {
            cx.model()
                .next
                .read(cx)
                .scratch()
                .is_some_and(|scratch| scratch.balanced)
        })
    };
    assert!(follows(&mut stand));
    stand.click("menu/Home");
    assert_eq!(stand.next().connection_id.as_deref(), Some(CLAUDE));
    assert!(!follows(&mut stand));
}

#[gpui_kit::test]
fn the_model_and_the_reasoning_can_have_a_button_each(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    assert!(!stand.shows("level"));
    stand.looks("engine", "two".into());
    stand.click("level");
    assert!(stand.shows("reasoning") && !stand.shows("models"));
    stand.click("level/low");
    assert_eq!(&*stand.next().reasoning, "low");
    stand.press("escape");
    stand.click("engine");
    assert!(stand.shows("models"));
}

/// What the line under the box is read as.
fn limits(stand: &mut Stand) -> Option<String> {
    let read = reads(stand.cx).into_iter();
    let mut own = read.filter(|line| line.contains("Weekly "));
    own.find(|line| line.starts_with("Button "))
}

#[gpui_kit::test]
fn the_limits_show_as_their_user_has_them_and_lead_to_the_rest(cx: &mut TestAppContext) {
    let mut chat = chat(ONE, "Idle", claude(), json!({}));
    chat["settings"]["model"] = "opus".into();
    let mut stand = open(two_accounts(vec![chat]), Place::NewChat, cx);
    for how in ["line", "bars", "ring"] {
        stand.looks("limits", how.into());
        let told = limits(&mut stand).unwrap_or_else(|| panic!("nothing is told as {how}"));
        assert!(told.contains("90%"), "{told}");
    }
    stand.looks("limits", "off".into());
    assert!(!stand.shows("limits"));
    stand.looks("limits", "line".into());
    // Fable's own week counts for its models, or for all of Claude's where its user wants to see it.
    let fable = |stand: &mut Stand| limits(stand).unwrap().contains("Fable");
    stand.looks("fable", "own".into());
    assert!(!fable(&mut stand));
    stand.looks("fable", "always".into());
    assert!(fable(&mut stand));
    // From a new chat to their page, and from a chat to the panel beside it.
    stand.click("limits");
    assert_eq!(stand.place(), Place::Usage);
    stand.chat(ONE);
    stand.click("limits");
    let panel = stand
        .cx
        .update(|_, cx| cx.model().frame.read(cx).panel(ONE, cx));
    assert!(panel.open);
    assert_eq!(panel.at.map(|at| at.kind), Some("limits"));
}

/// The box keeps its height as what is known of an account comes.
#[gpui_kit::test]
fn the_limits_have_their_room_before_they_are_known(cx: &mut TestAppContext) {
    let mut unknown = two_accounts(vec![]);
    unknown["accounts"]["usage"] = json!({});
    let mut stand = open(unknown, Place::NewChat, cx);
    assert!(limits(&mut stand).is_none());
    let empty = stand.lies("composer");
    // Its reading comes.
    let key = crate::model::accounts::UsageKey::of(&stand.next());
    stand
        .app
        .answers("read_usage", |_| Ok(used([40., 90., 20.])));
    stand.cx.update(|_, cx| {
        let accounts = cx.model().accounts.clone();
        accounts.update(cx, |accounts, cx| accounts.read_usage(&key, true, cx));
    });
    settle(stand.cx);
    assert!(limits(&mut stand).is_some());
    assert_eq!(stand.lies("composer"), empty);
}
