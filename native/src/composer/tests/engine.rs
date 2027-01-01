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

/// How far off what is expected by now the limits are that show, as it stands beside each bar.
fn paces(stand: &mut Stand) -> Vec<String> {
    let texts = stand.cx.update(|window, _| window.drawn_texts());
    let texts = texts.into_iter().map(|(text, _)| text.to_string());
    let is_pace = |text: &String| text.ends_with("% over") || text.ends_with("% under");
    texts.filter(is_pace).collect()
}

/// Every limit an account reports has a bar, with how far off what is expected by now it is: half of its five
/// hours, and four of the seven days of its week.
#[gpui_kit::test]
fn the_accounts_show_each_of_their_limits(cx: &mut TestAppContext) {
    let mut stand = open(two_accounts(vec![]), Place::NewChat, cx);
    let under_the_box = paces(&mut stand).len();
    stand.click("engine");
    let (home, lab) = (
        ["10% under", "33% over", "37% under"],
        ["40% under", "45% under", "52% under"],
    );
    assert_eq!(paces(&mut stand)[under_the_box..], [home, lab].concat());
    let left = |stand: &mut Stand, name: &str| stand.lies(&format!("column/{name}")).left();
    let lies = ["5-hour", "Weekly", "Fable weekly"].map(|name| left(&mut stand, name));
    assert!(lies[0] < lies[1] && lies[1] < lies[2], "{lies:?}");
    // Codex reports no five hours here, and its week stands under the same name.
    stand.click("tab/Codex");
    assert_eq!(left(&mut stand, "Weekly"), lies[1]);
    assert!(!stand.shows("column/5-hour") && !stand.shows("column/Fable weekly"));
}

/// A limit of another length than its column tells says its own name there, clear of its words in the largest text
/// too, and also once it is used up.
#[gpui_kit::test]
fn a_limit_of_thirty_days_says_so_in_the_column_of_the_week(cx: &mut TestAppContext) {
    let at = now() / 1000;
    for (used, says) in [(30., "23% under"), (30., "30%"), (100., "Back ")] {
        let mut all = workspace(vec![]);
        let month = json!({ "id": "codex-primary", "label": "30-day", "usedPercent": used,
            "windowMinutes": 43_200, "resetsAt": at + 15 * 86_400, "bucket": "codex" });
        all["accounts"]["usage"] =
            json!({ CODEX: { "provider": "codex", "checkedAt": at, "windows": [month] } });
        let mut stand = open(all, Place::NewChat, cx);
        stand.looks("text", 20.into());
        stand.click("engine");
        stand.click("tab/Codex");
        let texts = stand.cx.update(|window, _| window.drawn_texts());
        // The menu lies over the line under the message box, and is drawn last.
        let lies = |says: &str| {
            let mut own = texts.iter().rev();
            let own = own.find(|(text, _)| text.starts_with(says));
            own.unwrap_or_else(|| panic!("nobody sees {says}: {texts:?}"))
                .1
        };
        let (name, words) = (lies("30-day"), lies(says));
        assert!(!name.intersects(&words), "{name:?} and {words:?}");
    }
}

/// The one button tells why nothing would answer, and so does the row of the account in its menu.
#[gpui_kit::test]
fn the_button_says_what_is_wrong_with_who_answers(cx: &mut TestAppContext) {
    let mut out = two_accounts(vec![]);
    out["accounts"]["statuses"][CLAUDE]["auth"] = "login".into();
    let mut stand = open(out, Place::NewChat, cx);
    let button = |stand: &mut Stand, says: &str| {
        let read = reads(stand.cx);
        let found = |line: &String| line.starts_with("Button ") && line.contains(says);
        assert!(read.iter().any(found), "no button says {says}: {read:#?}");
    };
    button(&mut stand, "Claude · Home is signed out, Home, ");
    stand.looks("engine", "two".into());
    button(&mut stand, "Claude · Home is signed out, Home, ");
    stand.looks("engine", "one".into());
    stand.click("engine");
    let read = reads(stand.cx);
    let rows = |says: &str| read.iter().filter(|line| line.contains(says)).count();
    assert_eq!(rows("Home, Claude · Home is signed out"), 1, "{read:#?}");
    // Another account is fine.
    stand.click("menu/Lab");
    stand.press("escape");
    let read = reads(stand.cx);
    let out = |line: &String| line.starts_with("Button ") && line.contains("signed out");
    assert!(!read.iter().any(out), "{read:#?}");
}

#[gpui_kit::test]
fn the_button_says_that_its_computer_is_offline_or_its_agent_not_there(cx: &mut TestAppContext) {
    let mut away = with_laptop(vec![
        on_laptop(ONE, json!({})),
        chat(TWO, "Here", claude(), json!({})),
    ]);
    away["accounts"]["presence"][0]["online"] = false.into();
    away["accounts"]["statuses"][CLAUDE]["installed"] = false.into();
    let mut stand = open(away, Place::Chat(ONE.to_owned().into()), cx);
    for (id, says) in [
        (ONE, "Laptop is offline, "),
        (TWO, "Claude is not set up here, "),
    ] {
        stand.chat(id);
        let read = reads(stand.cx);
        let found = |line: &String| line.starts_with(&format!("Button {says}"));
        assert!(read.iter().any(found), "{says}: {read:#?}");
    }
}

/// Nothing in the menu lies elsewhere for another agent, another account or another model.
#[gpui_kit::test]
fn nothing_in_the_menu_moves_from_one_agent_to_the_next(cx: &mut TestAppContext) {
    let mut stand = open(two_accounts(vec![]), Place::NewChat, cx);
    stand.click("engine");
    // A step is as wide as its name asks for, and stands where it does in every other way.
    let parts = [
        "engine-menu",
        "agents",
        "column/Weekly",
        "models",
        "reasoning",
        "fast",
    ];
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
    let mut own = read.filter(|line| line.contains("Weekly: "));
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
        assert!(told.contains("90% used, 57% expected by "), "{told}");
        assert!(told.contains(", 33% over pace. Resets "), "{told}");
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

/// The button said Opus and then Opus 5.6, a moment after each start.
#[gpui_kit::test]
fn a_model_has_its_name_from_the_start(cx: &mut TestAppContext) {
    let opus = json!([{ "id": "opus", "name": "Opus 5.6", "reasoningLevels": ["low", "high"] }]);
    let mut begun = workspace(vec![]);
    begun["answers"]["list_models"]["claude"] = opus;
    begun["preferences"] = json!({ "lastProvider": "claude", "recentLocations": [folder()],
        "modelByProvider": { "claude": "opus" } });
    let says = |stand: &mut Stand<'_>| {
        let read = reads(stand.cx);
        read.iter().any(|line| line.contains("Opus 5.6"))
    };
    let mut stand = open(begun.clone(), Place::NewChat, cx);
    assert!(says(&mut stand));
    let kept = stand.cx.update(|_, cx| {
        let device = cx.model().device.read(cx);
        device.get("agent-studio.model-lists").map(str::to_owned)
    });
    // The next start, before the CLI answered anything.
    begun["device"] = json!({ "agent-studio.model-lists": kept.unwrap() });
    begun["accounts"]["statuses"] = json!({});
    let waits = |app: &Staged| app.holds("detect_connection");
    let mut stand = open_with(begun, Place::NewChat, waits, cx);
    assert!(says(&mut stand));
}
