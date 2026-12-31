//! What a user does with their accounts and computers, in the whole window over an app a test plays:
//! the checks of 1.x's specs that open Connections (tests/account-sign-in, wsl-setup, claude-sharing,
//! account-colors and federation .spec.ts) which are the window's own.
use crate::{
    frame,
    model::{HasModel, Model, Place, Provider, staged::Staged},
    shell::Shell,
    testing::{
        choose, choose_all, click, dead, disabled, keys, place, reads, settle, silent, stage,
        told_now,
    },
};
use gpui_kit::{
    App, AppContext as _, Entity, IntoElement, SharedString, TestAppContext, VisualTestContext, px,
    size,
};
use serde_json::{Value, json};
use std::time::Duration;

/// The page, in a window high enough for all of it.
struct Page<'a> {
    staged: Staged,
    cx: &'a mut VisualTestContext,
}

fn environment(id: &str, computer: &str, name: &str, platform: &str) -> Value {
    json!({ "id": id, "computerId": computer, "name": name, "platform": platform })
}

fn ubuntu() -> Value {
    let mut ubuntu = environment("u", "pc", "WSL · Ubuntu", "wsl");
    ubuntu["discoveredOn"] = "win".into();
    ubuntu["distribution"] = "Ubuntu".into();
    ubuntu
}

fn account(id: &str, name: &str, provider: &str) -> Value {
    json!({ "id": id, "name": name, "provider": provider, "purpose": "personal" })
}

fn connection(id: &str, place: &str, account: &str, profile: &str) -> Value {
    json!({ "id": id, "environmentId": place, "accountId": account, "profile": profile })
}

fn ready(provider: &str, who: &str) -> Value {
    json!({ "id": provider, "installed": true, "auth": "ready", "account": who })
}

fn login(provider: &str) -> Value {
    json!({ "id": provider, "installed": true, "auth": "login" })
}

fn clis(folder: &str, found: &[&str]) -> Value {
    let all = ["claude", "codex", "gemini"].into_iter();
    all.map(|id| {
        let path = found.contains(&id).then(|| format!("{folder}/{id}"));
        json!({ "id": id, "path": path })
    })
    .collect()
}

/// A Windows computer with every CLI, an account of each agent and a second one of Claude's, whose
/// login lapsed. `more` replaces parts of it.
fn desktop(more: Value) -> Value {
    let mut workspace = json!({
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [environment("win", "pc", "Windows", "windows")],
            "accounts": [
                account("a1", "Personal", "claude"), account("a2", "Second", "claude"),
                account("a3", "Codex", "codex"), account("a4", "Google", "gemini"),
            ],
            "connections": [
                connection("c1", "win", "a1", "existing"),
                connection("c2", "win", "a2", "isolated"),
                connection("c3", "win", "a3", "existing"),
                connection("c4", "win", "a4", "existing"),
            ],
        },
        "accountColors": [
            { "accountId": "a1", "color": "orange" }, { "accountId": "a2", "color": "violet" },
            { "accountId": "a3", "color": "teal" }, { "accountId": "a4", "color": "blue" },
        ],
        "accounts": {
            "clis": [
                ready("claude", "me@a.b"), ready("codex", "me@a.b"), ready("gemini", "me@a.b"),
            ],
            "inventories": { "win": clis("C:/CLIs", &["claude", "codex", "gemini"]) },
            "statuses": {
                "c1": ready("claude", "me@a.b"), "c2": login("claude"),
                "c3": ready("codex", "me@a.b"), "c4": ready("gemini", "me@a.b"),
            },
        },
    });
    merge(&mut workspace, more);
    workspace
}

/// The computer with Ubuntu on it, which has `found` and no accounts.
fn with_ubuntu(found: &[&str]) -> Value {
    desktop(json!({
        "fleet": { "environments": [environment("win", "pc", "Windows", "windows"), ubuntu()] },
        "accounts": {
            "wsl": { "distributions": [{ "id": "u", "name": "Ubuntu", "running": true }],
                "warning": null },
            "inventories": { "u": clis("/usr/bin", found) },
        },
    }))
}

fn merge(into: &mut Value, more: Value) {
    match (into, more) {
        (Value::Object(into), Value::Object(more)) => {
            for (name, value) in more {
                merge(into.entry(name).or_insert(Value::Null), value);
            }
        }
        (into, more) => *into = more,
    }
}

fn open(workspace: Value, cx: &mut TestAppContext) -> Page<'_> {
    let staged = cx.update(|cx| {
        let staged = Model::stage(workspace, 1_797_951_600_000, cx);
        frame::go_setting("accounts", cx);
        staged
    });
    let mut shell: Option<Entity<Shell>> = None;
    let (_, cx) = stage(cx, move |window, cx| {
        let shell = shell.get_or_insert_with(|| cx.new(|cx| Shell::new(window, cx)));
        shell.clone().into_any_element()
    });
    cx.simulate_resize(size(px(1300.), px(1600.)));
    settle(cx);
    Page { staged, cx }
}

impl Page<'_> {
    #[track_caller]
    fn is_read(&mut self, text: &str) {
        let lines = reads(self.cx);
        assert!(
            lines.iter().any(|line| line.contains(text)),
            "nothing reads {text}: {lines:#?}"
        );
    }

    #[track_caller]
    fn is_not_read(&mut self, text: &str) {
        let lines = reads(self.cx);
        let line = lines.iter().find(|line| line.contains(text));
        assert_eq!(line, None);
    }

    /// Whether a button that reads so is there and can be pressed.
    fn can(&mut self, text: &str) -> bool {
        self.is_read(text);
        !disabled(self.cx).iter().any(|line| line.contains(text))
    }

    fn click(&mut self, name: &str) {
        click(name, self.cx);
    }

    /// Opens the menu of `at` and chooses `name` in it.
    fn choose(&mut self, at: &str, name: &str) {
        choose(at, name, self.cx);
    }

    fn has(&mut self, name: &str) -> bool {
        place(name, self.cx).is_some()
    }

    /// Writes `text` in the field `name`, in place of what it holds.
    fn write(&mut self, name: &str, text: &str) {
        self.click(name);
        choose_all(self.cx);
        self.cx.simulate_input(text);
        settle(self.cx);
    }

    fn does(&mut self, does: impl FnOnce(&mut App)) {
        self.cx.update(|_, cx| does(cx));
        settle(self.cx);
    }

    fn goes(&mut self, to: Place) {
        self.does(|cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
        });
    }

    /// What the app keeps of the registry.
    fn fleet(&self) -> Value {
        self.staged.settings()["fleet"].clone()
    }

    /// The names of the accounts as they are kept.
    fn names(&self) -> Vec<String> {
        let accounts = self.fleet()["accounts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let names = accounts
            .iter()
            .filter_map(|own| own["name"].as_str().map(str::to_owned));
        names.collect()
    }

    /// The connections of the account called `name`, as they are kept.
    fn connections(&self, name: &str) -> Vec<Value> {
        let fleet = self.fleet();
        let list = |part: &str| fleet[part].as_array().cloned().unwrap_or_default();
        let accounts = list("accounts").into_iter();
        let accounts: Vec<Value> = accounts
            .filter(|account| account["name"] == name)
            .map(|account| account["id"].clone())
            .collect();
        let connections = list("connections").into_iter();
        connections
            .filter(|own| accounts.contains(&own["accountId"]))
            .collect()
    }

    /// The app tells the window of a sign-in.
    fn tells(&mut self, news: Value) {
        self.does(|cx| {
            let client = cx.model().client.clone();
            client.tell("studio-sign-in", &news, cx);
        });
    }

    fn told(&mut self) -> Option<String> {
        told_now(self.cx)
    }
}

/// A sign-in of `connection` that waits for the browser.
fn waits(id: &str, connection: &str, provider: &str) -> Value {
    json!({
        "id": id, "provider": provider, "connectionId": connection, "phase": "waiting",
        "url": "https://example.com/sign-in", "code": provider == "claude",
        "message": "Finish signing in to Claude in your browser.",
    })
}

/// Each account stands once, with how it is on each computer, which assistive technology hears too.
#[gpui_kit::test]
fn the_menu_of_a_computer_says_where_its_agents_are(cx: &mut TestAppContext) {
    let mut page = open(with_ubuntu(&["codex"]), cx);
    page.choose("computer/pc", "Claude");
    let copied = page.cx.update(|_, cx| cx.read_from_clipboard());
    let copied = copied.and_then(|copied| copied.text());
    assert_eq!(copied.as_deref(), Some("C:/CLIs/claude"));
    page.choose("computer/u", "Codex");
    let copied = page.cx.update(|_, cx| cx.read_from_clipboard());
    let copied = copied.and_then(|copied| copied.text());
    assert_eq!(copied.as_deref(), Some("/usr/bin/codex"));
}

#[gpui_kit::test]
fn each_account_stands_once_with_how_it_is_on_each_computer(cx: &mut TestAppContext) {
    let mut page = open(far(true, json!(["signIn", "server"]), &[]), cx);
    page.is_read("Personal on Desktop: Signed in");
    page.is_read("Personal on VPS: Signed in");
    page.is_read("Second on VPS: Sign-in needed");
    assert!(page.can("Sign Second in on Desktop"));
    // Antigravity keeps no accounts apart on Linux.
    page.is_not_read("Sign Gemini in on VPS");
    assert_eq!(silent(page.cx), Vec::<String>::new());
    assert_eq!(dead(page.cx), Vec::<String>::new());
}

#[gpui_kit::test]
fn the_account_the_page_opens_for_can_be_signed_in_to_at_once(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.goes(Place::NewChat);
    page.does(|cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, _| nav.highlighted = Some("c2".into()));
        frame::go_setting("accounts", cx);
    });
    assert!(page.has("sign-in"));
    page.is_read("Sign in on Desktop");
    page.staged
        .answers("sign_in", |_| Ok(waits("s", "c2", "claude")));
    page.click("sign-in/open");
    assert_eq!(page.staged.asked("sign_in")[0]["connectionId"], "c2");
    keys("escape", page.cx);

    // One that is signed in shows what can be done with it, and coming back another way opens nothing.
    page.goes(Place::NewChat);
    page.does(|cx| frame::go_setting("accounts", cx));
    assert!(!page.has("sign-in") && !page.has("manage-account"));
    page.goes(Place::NewChat);
    page.does(|cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, _| nav.highlighted = Some("c3".into()));
        frame::go_setting("accounts", cx);
    });
    assert!(page.has("manage-account"));
}

#[gpui_kit::test]
fn sign_in_waits_for_no_check_and_says_why_it_cannot_open(cx: &mut TestAppContext) {
    let mut page = open(
        desktop(json!({ "accounts": { "statuses": { "c2": null } } })),
        cx,
    );
    // A check that fails says so instead of asking for the CLI, and keeps sign-in available.
    page.staged.answers("detect_connection", |asked| {
        match asked["connectionId"] == "c2" {
            true => Err("Cannot read connection registry".into()),
            false => Ok(ready("claude", "me@a.b")),
        }
    });
    page.choose("computer/pc", "Look for its agents again");
    page.is_read("Second on Desktop: Could not check this account");
    page.is_read("Cannot read connection registry");
    page.click("cell/a2/pc");
    page.staged
        .answers("sign_in", |_| Ok(waits("s", "c2", "claude")));
    page.click("sign-in/open");
    assert_eq!(page.staged.asked("sign_in").len(), 1);
    // What waits for the browser is left by its button, and Escape only puts it out of the way.
    page.click("sign-in/close");
    page.is_read("Second on Desktop: finish signing in in your browser");
    page.click("cell/a2/pc");
    page.click("sign-in/cancel");
    assert_eq!(page.staged.asked("cancel_sign_in")[0]["id"], "s");
    page.is_not_read("finish signing in in your browser");

    // Only a check that finds no CLI keeps sign-in closed.
    page.staged.answers("detect_connection", |asked| {
        match asked["connectionId"] == "c2" {
            true => Ok(
                json!({ "id": "claude", "installed": false, "auth": "unknown",
            "detail": "claude CLI was not found." }),
            ),
            false => Ok(ready("claude", "me@a.b")),
        }
    });
    page.choose("computer/pc", "Look for its agents again");
    page.is_read("Second on Desktop: Install the CLI");
    page.is_read("claude CLI was not found.");
}

#[gpui_kit::test]
fn sign_ins_open_side_by_side(cx: &mut TestAppContext) {
    let lapsed = json!({ "accounts": { "statuses": { "c1": login("claude") } } });
    let mut page = open(desktop(lapsed), cx);
    page.staged.holds("sign_in");
    page.click("cell/a1/pc");
    page.click("sign-in/open");
    page.is_read("Opens…");
    page.click("sign-in/close");
    page.click("cell/a2/pc");
    page.click("sign-in/open");
    let asked = page.staged.asked("sign_in");
    let asked: Vec<_> = asked.iter().map(|asked| &asked["connectionId"]).collect();
    assert_eq!(asked, ["c1", "c2"], "one that opens holds no other back");
    for (id, connection) in [("one", "c1"), ("two", "c2")] {
        let opened = waits(id, connection, "claude");
        page.staged.release("sign_in", Ok(opened));
    }
    settle(page.cx);
    page.is_read("Personal on Desktop: finish signing in in your browser");
    page.is_read("Finish in your browser. This closes by itself.");

    // One that finishes is checked, and only its own dialog closes.
    page.staged
        .answers("detect_connection", |_| Ok(ready("claude", "me@a.b")));
    let mut done = waits("one", "c1", "claude");
    done["phase"] = "connected".into();
    page.tells(done);
    assert!(page.has("sign-in"));
    page.is_not_read("Personal on Desktop: finish signing in in your browser");
    let mut done = waits("two", "c2", "claude");
    done["phase"] = "connected".into();
    page.tells(done);
    assert!(!page.has("sign-in"));
    assert_eq!(
        page.told().as_deref(),
        Some("Second is signed in on Desktop.")
    );
}

#[gpui_kit::test]
fn claude_takes_the_code_its_page_shows_and_says_how_it_ended(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.staged
        .answers("sign_in", |_| Ok(waits("s", "c2", "claude")));
    page.click("cell/a2/pc");
    page.click("sign-in/open");
    // The page normally comes back by itself, so the field waits until one shows a code.
    assert!(!page.has("sign-in/code"));
    page.click("sign-in/has-code");
    assert!(page.has("sign-in/code"));
    let another = "This code is from another sign-in.";
    page.staged
        .answers("sign_in_code", move |_| Err(another.into()));
    page.cx.simulate_input("abc#another");
    settle(page.cx);
    page.click("sign-in/send");
    page.is_read(another);
    let mut checking = waits("s", "c2", "claude");
    checking["message"] = "Checking the code…".into();
    page.staged
        .answers("sign_in_code", move |_| Ok(checking.clone()));
    page.write("sign-in/code", " abc#state ");
    page.click("sign-in/send");
    page.is_not_read(another);
    let sent = page.staged.asked("sign_in_code");
    assert_eq!(sent.last().unwrap()["code"], "abc#state");
    page.click("sign-in/send");
    let again = page.staged.asked("sign_in_code").len();
    assert_eq!(again, sent.len(), "it is empty again");

    // The CLI refuses the code: the dialog says why and can sign in again.
    let refused = "Claude did not accept the code. Open sign-in to try again.";
    let mut failed = waits("s", "c2", "claude");
    (failed["phase"], failed["message"]) = ("failed".into(), refused.into());
    page.tells(failed);
    page.is_read(refused);
    page.staged
        .answers("sign_in", |_| Ok(waits("t", "c2", "claude")));
    page.click("sign-in/open");
    page.is_not_read(refused);
    page.click("sign-in/cancel");
    assert_eq!(page.staged.asked("cancel_sign_in")[0]["id"], "t");
    assert!(!page.has("sign-in"));
}

#[gpui_kit::test]
fn an_account_is_added_and_its_sign_in_can_be_tried_again(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.click("add-account");
    page.click("add-account/submit");
    assert!(page.has("account-name"), "it needs a name");
    page.write("account-name", "Company");
    page.click("color/pink");
    page.staged.holds("sign_in");
    page.click("add-account/submit");
    // It goes on with its sign-in, on the computer that was chosen.
    assert!(!page.has("account-name") && page.has("sign-in"));
    page.is_read("Sign in on Desktop");
    let colors = page.staged.settings()["accountColors"].clone();
    let colors: Vec<_> = colors
        .as_array()
        .unwrap()
        .iter()
        .map(|own| own["color"].clone())
        .collect();
    assert!(colors.contains(&json!("pink")), "{colors:?}");
    page.click("sign-in/open");
    page.staged
        .release("sign_in", Err("The browser did not open.".into()));
    settle(page.cx);
    page.is_read("The browser did not open.");
    let added = page.connections("Company");
    assert_eq!(added.len(), 1);
    assert_eq!(
        (&added[0]["profile"], &added[0]["environmentId"]),
        (&json!("isolated"), &json!("win"))
    );
    let id = added[0]["id"].as_str().unwrap().to_owned();
    page.staged
        .answers("sign_in", move |_| Ok(waits("s", &id, "claude")));
    page.click("sign-in/open");
    page.is_read("Finish in your browser. This closes by itself.");
    let asked = page.staged.asked("sign_in");
    assert_eq!(asked[0], asked[1], "the same one is tried again");
    assert_eq!(
        page.names(),
        ["Personal", "Second", "Codex", "Google", "Company"]
    );
}

/// An account is signed in on another computer from its cell there, as the same account.
#[gpui_kit::test]
fn an_account_is_signed_in_on_another_computer(cx: &mut TestAppContext) {
    let mut page = open(far(true, json!(["signIn", "server"]), &[]), cx);
    page.staged.answers("sign_in", |asked| {
        Ok(waits(
            "s",
            asked["connectionId"].as_str().unwrap(),
            "claude",
        ))
    });
    page.click("cell/a2/pc");
    page.is_read("Sign in on Desktop");
    assert_eq!(
        page.connections("Second").len(),
        1,
        "looking at it adds nothing"
    );
    page.click("sign-in/open");
    let there = page.connections("Second");
    assert_eq!(there.len(), 2);
    assert_eq!(there[1]["environmentId"], "win");
    assert_eq!(page.names().len(), 4, "it is the same account");
}

#[gpui_kit::test]
fn what_cannot_be_saved_changes_nothing_and_says_why(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.staged
        .answers("change_workspace", |_| Err("Disk full".into()));
    page.click("add-account");
    page.write("account-name", "Company");
    page.click("add-account/submit");
    page.is_read("Disk full");
    assert!(page.has("account-name"));
    keys("escape", page.cx);
    page.is_not_read("Company");

    page.click("account/a2");
    page.write("edit-account-name", "Renamed");
    page.click("manage-account/save");
    page.is_read("Disk full");
    keys("escape", page.cx);
    page.is_not_read("Renamed");
}

#[gpui_kit::test]
fn an_account_is_renamed_colored_signed_out_and_removed(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.click("account/a2");
    // Its name is written in at once.
    page.cx.simulate_input("!");
    settle(page.cx);
    page.is_read("TextInput Name !Second");
    page.write("edit-account-name", "  Company ");
    // The arrows go through the palette, and End to its last color.
    page.click("color/orange");
    keys("right", page.cx);
    keys("end", page.cx);
    page.click("manage-account/save");
    assert!(!page.has("manage-account"));
    assert_eq!(page.names(), ["Personal", "Company", "Codex", "Google"]);
    let colors = page.staged.settings()["accountColors"].clone();
    let mut colors = colors.as_array().unwrap().iter();
    let own = colors.find(|color| color["accountId"] == "a2").unwrap();
    assert_eq!(own["color"], "gray");

    // Signing out asks first, and Escape leaves everything as it is.
    page.click("account/a3");
    page.click("sign-out/pc");
    page.is_read("Sign Codex out on Desktop?");
    keys("escape", page.cx);
    assert_eq!(page.connections("Codex").len(), 1);
    page.click("sign-out/pc");
    page.click("sure/yes");
    assert_eq!(page.connections("Codex"), Vec::<Value>::new());
    assert_eq!(page.told().as_deref(), Some("Signed out on Desktop."));
    // Its name stays, and it comes back as it was.
    page.is_read("Codex");
    page.click("toast-way");
    assert_eq!(page.connections("Codex")[0]["id"], "c3");

    page.click("remove-account");
    page.is_read("It signs out on every computer. Its chats stay.");
    page.click("sure/yes");
    assert!(!page.has("manage-account"));
    assert_eq!(page.names(), ["Personal", "Company", "Google"]);
    page.click("toast-way");
    assert_eq!(page.connections("Codex")[0]["id"], "c3");
}

/// What a cell offers where the account is signed in: a chat there, its settings, and going from it.
#[gpui_kit::test]
fn a_cell_offers_a_chat_there_and_signing_out(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.choose("cell/a3/pc", "Sign out here");
    page.click("sure/yes");
    assert_eq!(page.connections("Codex"), Vec::<Value>::new());
    page.click("toast-way");
    page.choose("cell/a3/pc", "Manage");
    assert!(page.has("manage-account"));
    keys("escape", page.cx);
    page.choose("cell/a3/pc", "New chat here");
    page.cx.update(|_, cx| {
        assert_eq!(*cx.model().nav.read(cx).place(), Place::NewChat);
        let settings = cx.model().next.read(cx).settings(cx);
        assert_eq!(settings.provider, Provider::Codex);
        assert_eq!(settings.connection_id.as_deref(), Some("c3"));
    });
}

#[gpui_kit::test]
fn whose_files_an_account_shares_is_chosen_and_saved(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.click("account/a2");
    page.choose("source/c2", "Personal");
    keys("escape", page.cx);
    let kept = page.connections("Second")[0].clone();
    assert_eq!(kept.get("sharedContextConnectionId"), None);
    page.click("account/a2");
    page.choose("source/c2", "Personal");
    page.click("manage-account/save");
    let kept = page.connections("Second")[0].clone();
    assert_eq!(kept["sharedContextConnectionId"], "c1");
    assert_eq!(kept.get("sharedContext"), None);
    // One others share from shares nobody else's.
    page.click("account/a1");
    page.click("source/c1");
    assert!(!page.has("menu/Second"));
    keys("escape", page.cx);
    keys("escape", page.cx);

    page.click("account/a2");
    page.choose("source/c2", "This account only");
    page.click("manage-account/save");
    let kept = page.connections("Second")[0].clone();
    assert_eq!(kept["sharedContext"], "none");
    assert_eq!(kept.get("sharedContextConnectionId"), None);
}

#[gpui_kit::test]
fn a_terminal_login_becomes_a_profile_of_its_own(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.staged
        .answers("sign_in", |_| Ok(waits("s", "c1", "claude")));
    page.click("account/a1");
    page.choose("source/c1", "This account only");
    page.is_read("It gets a profile of its own and signs in again");
    page.click("manage-account/save");
    let kept = page.connections("Personal");
    assert_eq!(kept.len(), 1, "the login is not added again beside it");
    assert_eq!(kept[0]["profile"], "isolated");
    assert_eq!(page.staged.asked("sign_in")[0]["connectionId"], "c1");
}

#[gpui_kit::test]
fn a_cli_is_installed_in_a_distribution_whose_accounts_join_it(cx: &mut TestAppContext) {
    let mut page = open(with_ubuntu(&["codex"]), cx);
    page.is_read("WSL · Ubuntu, WSL running");
    page.is_read("Install Claude on WSL · Ubuntu");
    page.is_read(" on WSL · Ubuntu: Signed in");

    page.staged
        .answers("install_cli", |_| Err("curl is not installed.".into()));
    page.click("install/claude/u");
    page.is_read("curl is not installed.");
    page.staged.holds("install_cli");
    page.click("install/claude/u");
    assert!(!page.has("install/claude/u"));
    page.is_not_read("curl is not installed.");
    let found = clis("/usr/bin", &["codex", "claude"]);
    let here = clis("C:/CLIs", &["claude", "codex", "gemini"]);
    page.staged
        .answers("inspect_environment_clis", move |asked| {
            Ok(match asked["environmentId"] == "u" {
                true => found.clone(),
                false => here.clone(),
            })
        });
    page.staged.answers("detect_connection", |asked| {
        let own = ["c1", "c2", "c3", "c4"]
            .iter()
            .any(|id| asked["connectionId"] == *id);
        let provider = asked["provider"].as_str().unwrap_or_default().to_owned();
        Ok(if own {
            ready(&provider, "me@a.b")
        } else {
            login(&provider)
        })
    });
    page.staged.release("install_cli", Ok(json!("2.1.340")));
    settle(page.cx);
    assert!(!page.has("install/claude/u"));
    // The computer's accounts join it by themselves, to sign in there once as the same login.
    page.is_read("Personal on WSL · Ubuntu: Sign-in needed");
    page.is_read("Second on WSL · Ubuntu: Sign-in needed");
    page.click("cell/a1/u");
    page.is_read("Sign in there as me@a.b.");
}

#[gpui_kit::test]
fn an_account_renamed_on_one_computer_becomes_one_of_its_own_there(cx: &mut TestAppContext) {
    let mut workspace = with_ubuntu(&["claude"]);
    let there = connection("w1", "u", "a1", "isolated");
    let connections = workspace["fleet"]["connections"].as_array_mut().unwrap();
    connections.push(there);
    workspace["accounts"]["statuses"]["w1"] = ready("claude", "me@a.b");
    let mut page = open(workspace, cx);
    page.choose("cell/a1/u", "Manage");
    assert!(
        !page.has("rename-elsewhere"),
        "it asks once there is another name"
    );
    page.write("edit-account-name", "Mine");
    page.is_read("Also rename on Desktop");
    page.click("manage-account/save");
    assert_eq!(page.connections("Mine").len(), 2);

    page.choose("cell/a1/u", "Manage");
    page.write("edit-account-name", "In Ubuntu");
    page.click("rename-elsewhere");
    page.click("manage-account/save");
    assert_eq!(page.connections("Mine").len(), 1);
    assert_ne!(page.connections("In Ubuntu")[0]["accountId"], "a1");
}

#[gpui_kit::test]
fn windows_is_asked_once_to_share_the_files_of_an_account(cx: &mut TestAppContext) {
    let asks = "Windows asks once before this account shares settings.json.";
    let mut second = ready("claude", "two@a.b");
    (second["sharing"], second["sharingPermission"]) = (asks.into(), true.into());
    let mut page = open(
        desktop(json!({ "accounts": { "statuses": { "c2": second } } })),
        cx,
    );
    page.click("account/a2");
    page.is_read(asks);
    let declined = "Windows' permission was declined";
    page.staged
        .answers("share_claude_files", move |_| Err(declined.into()));
    page.click("allow-sharing");
    page.is_read(declined);
    page.staged
        .answers("share_claude_files", |_| Ok(Value::Null));
    page.staged
        .answers("detect_connection", |_| Ok(ready("claude", "two@a.b")));
    page.click("allow-sharing");
    page.is_not_read(asks);
    assert!(!page.has("allow-sharing"));
}

/// The computer with a server beside it, which has `features` and the replies `running`.
fn far(online: bool, features: Value, running: &[&str]) -> Value {
    desktop(json!({
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }, { "id": "vps", "name": "VPS" }],
            "environments": [
                environment("win", "pc", "Windows", "windows"),
                environment("lin", "vps", "Linux", "linux"),
            ],
            "connections": [
                connection("c1", "win", "a1", "existing"),
                connection("c3", "win", "a3", "existing"),
                connection("c4", "win", "a4", "existing"),
                connection("r1", "lin", "a1", "existing"),
                connection("r2", "lin", "a2", "isolated"),
            ],
        },
        "accounts": { "presence": [{
            "environmentId": "lin", "online": online, "features": features,
            "running": running,
            "connections": [
                { "connectionId": "r1", "installed": true, "auth": "ready" },
                { "connectionId": "r2", "installed": true, "auth": "login" },
            ],
        }] },
        "answers": {
            "relay_resume": "https://relay.example.com",
            "relay_sync": { "left": 0, "notice": "" },
        },
    }))
}

/// What a computer says of itself follows it while the page shows, though nothing else there is new.
#[gpui_kit::test]
fn another_computer_works_while_replies_run_there(cx: &mut TestAppContext) {
    let mut page = open(far(true, json!([]), &[]), cx);
    for (running, says) in [(&["run"][..], "VPS, Working"), (&[], "VPS, Online")] {
        let peers = far(true, json!([]), running)["accounts"]["presence"].take();
        let heard = json!({ "peers": peers, "work": [] });
        page.staged
            .answers("relay_devices", move |_| Ok(heard.clone()));
        page.cx.executor().advance_clock(Duration::from_secs(4));
        page.cx.run_until_parked();
        // Which holds what is kept to what it would be drawn as now.
        settle(page.cx);
        page.is_read(says);
    }
}

#[gpui_kit::test]
fn another_computer_keeps_its_accounts_apart(cx: &mut TestAppContext) {
    {
        let mut page = open(far(false, json!([]), &[]), cx);
        page.is_read("VPS, Offline");
        page.is_read("Personal on VPS: Offline");
        assert!(!page.can("Sign Codex in on VPS: offline"));
    }
    // A server no one sits at takes sign-ins and accounts from here.
    let mut page = open(far(true, json!(["signIn", "server"]), &[]), cx);
    page.is_read("Second on VPS: Sign-in needed");
    page.choose("computer/vps", "New account here");
    page.is_read("VPS");
    page.write("account-name", "There");
    page.click("tab/Gemini");
    page.is_not_read("Install the Gemini CLI on one of your computers first.");
    page.click("tab/Claude");
    page.choose("account-computer", "VPS");
    page.click("add-account/submit");
    assert_eq!(page.connections("There")[0]["environmentId"], "lin");
}

#[gpui_kit::test]
fn the_relay_is_joined_and_left(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.does(|cx| frame::go_setting("data", cx));
    page.is_read("Only on this computer");
    page.click("set-up-sync");
    page.write("relay-url", "https://relay.example.com/");
    page.write("relay-key", "short");
    page.click("pair/submit");
    page.is_read("The key of a workspace has at least 32 characters.");
    assert!(page.staged.asked("relay_connect").is_empty());
    page.write("relay-key", &"k".repeat(43));
    page.staged.answers(
        "relay_connect",
        |_| Err("The relay refused the key.".into()),
    );
    page.click("pair/submit");
    page.is_read("The relay refused the key.");
    page.staged.answers("relay_connect", |_| Ok(Value::Null));
    page.staged
        .answers("relay_resume", |_| Ok(json!("https://relay.example.com")));
    page.staged
        .answers("relay_sync", |_| Ok(json!({ "left": 0, "notice": "" })));
    page.click("pair/submit");
    assert!(!page.has("pair"));
    let asked = page.staged.asked("relay_connect").pop().unwrap();
    assert_eq!(asked["url"], "https://relay.example.com");
    page.is_read("1 computer, last at");

    page.staged.answers("relay_disconnect", |_| Ok(Value::Null));
    // What it does for another device keeps it joined until that ends.
    page.staged
        .answers("work_for_devices", |_| Ok(json!([{ "holds": true }])));
    page.click("leave");
    page.click("sure/yes");
    page.is_read("Stop remote responses and wait for requests to finish before disconnecting.");
    assert!(page.has("leave"));
    page.staged
        .answers("work_for_devices", |_| Ok(json!([{ "holds": false }])));
    page.click("leave");
    page.click("sure/yes");
    page.is_read("Only on this computer");
    assert!(page.has("set-up-sync"));
}

#[gpui_kit::test]
fn settings_changed_on_both_devices_are_taken_from_the_relay(cx: &mut TestAppContext) {
    let conflict = "Computer or account settings changed on both devices. Export this workspace \
                    before resolving the conflicting settings.";
    let answers = json!({
        "relay_resume": "https://relay.example.com", "relay_sync": { "$fails": conflict },
    });
    let mut page = open(desktop(json!({ "answers": answers })), cx);
    page.does(|cx| frame::go_setting("data", cx));
    page.is_read("Looks for the relay again");
    page.is_read(conflict);
    page.staged.answers("export_workspace", |_| {
        Ok(json!({ "path": "C:/backup.json" }))
    });
    let mut theirs = page.fleet();
    theirs["accounts"][0]["name"] = "As the relay has it".into();
    page.staged.answers("relay_request", move |_| {
        Ok(json!({ "status": 200, "body": { "meta": { "fleet": theirs } } }))
    });
    page.staged
        .answers("relay_sync", |_| Ok(json!({ "left": 0, "notice": "" })));
    page.click("take-relay-settings");
    assert_eq!(page.names()[0], "As the relay has it");
    let notice = page
        .cx
        .update(|_, cx| cx.model().nav.read(cx).notice().cloned());
    let told: SharedString = notice.expect("it says where the backup is");
    assert!(told.contains("C:/backup.json"), "{told}");
    page.is_read("last at");
}

/// Pressed faster than the relay answers, the switch asks for one thing after the other. It shows what was asked for
/// last, and once the relay took none of it what that had before.
#[gpui_kit::test]
fn the_alerts_of_the_phones_come_to_what_was_asked_for_last(cx: &mut TestAppContext) {
    let answers = json!({
        "relay_resume": "https://relay.example.com", "relay_sync": { "left": 0, "notice": "" },
        "desktop_notification_settings": { "enabled": true, "sound": true },
    });
    let mut page = open(desktop(json!({ "answers": answers })), cx);
    let devices = |alerts: bool| {
        json!({ "status": 200, "body": { "alerts": alerts, "devices": [
            { "id": "a", "kind": "phone", "name": "iPhone", "alerts": true },
        ] } })
    };
    page.staged
        .answers("relay_request", move |_| Ok(devices(true)));
    page.does(|cx| frame::go_setting("alerts", cx));
    let asked = |page: &Page| -> Vec<bool> {
        let asked = page.staged.asked("relay_request").into_iter();
        let asked = asked.filter(|asked| asked["method"] == "PUT");
        asked.map(|asked| asked["body"]["on"] == true).collect()
    };
    page.staged.holds("relay_request");
    // Off and on again: only the first is on its way.
    page.click("phone");
    page.click("phone");
    assert_eq!(asked(&page), [false]);
    let refuse = |page: &mut Page| {
        let why = json!({ "status": 503, "body": { "error": "The relay is busy." } });
        page.staged.release("relay_request", Ok(why));
        settle(page.cx);
    };
    // What is wanted now is what the relay has, so nothing more is asked of it.
    refuse(&mut page);
    assert_eq!(asked(&page), [false]);
    page.click("phone");
    assert_eq!(asked(&page), [false, false], "it was on");
    refuse(&mut page);
    page.click("phone");
    assert_eq!(asked(&page), [false, false, false], "it is on still");
    page.staged.release("relay_request", Ok(devices(false)));
    settle(page.cx);
    page.click("phone");
    assert_eq!(asked(&page).last(), Some(&true));
}

/// The relay alone knows of the phones and browsers signed in to it, and whether they are told.
#[gpui_kit::test]
fn phones_and_browsers_are_listed_and_their_alerts_held_back(cx: &mut TestAppContext) {
    const NOW: i64 = 1_797_951_600_000;
    let answers = json!({
        "relay_resume": "https://relay.example.com", "relay_sync": { "left": 0, "notice": "" },
        "desktop_notification_settings": { "enabled": true, "sound": true },
    });
    let mut page = open(desktop(json!({ "answers": answers })), cx);
    let devices = |alerts: bool| {
        json!({ "status": 200, "body": { "alerts": alerts, "devices": [
            { "id": "a", "kind": "phone", "name": "iPhone", "seen": NOW - 5000, "alerts": true },
            { "id": "b", "kind": "computer", "name": "Browser on Windows",
                "seen": NOW - 3 * 3_600_000, "alerts": false },
        ] } })
    };
    page.staged.answers("relay_request", move |asked| {
        Ok(devices(asked["body"]["on"] != false))
    });
    page.does(|cx| frame::go_setting("data", cx));
    page.is_read("devices, last at");
    page.is_read("iPhone");
    page.is_read("3 h ago");
    page.does(|cx| frame::go_setting("alerts", cx));
    page.click("phone");
    let asked = page.staged.asked("relay_request");
    let last = asked.last().unwrap();
    assert_eq!(
        (&last["method"], &last["path"], &last["body"]),
        (
            &json!("PUT"),
            &json!("v1/devices/alerts"),
            &json!({ "on": false })
        )
    );
}

#[gpui_kit::test]
fn a_computer_is_renamed_and_an_empty_one_forgotten(cx: &mut TestAppContext) {
    let computers = json!({ "fleet": { "computers": [
        { "id": "pc", "name": "Desktop" }, { "id": "old", "name": "Old laptop" },
    ] } });
    let mut page = open(desktop(computers), cx);
    page.choose("computer/old", "Forget it");
    assert!(!page.has("computer/old"));
    page.choose("computer/pc", "Rename");
    page.write("computer-name", "Workshop");
    page.click("computer/save");
    page.is_read("Workshop, This computer");
    assert_eq!(page.fleet()["computers"][0]["name"], "Workshop");
}

/// A distribution is stopped once that is confirmed, and started again at once.
#[gpui_kit::test]
fn a_distribution_is_stopped_and_started_from_its_menu(cx: &mut TestAppContext) {
    let mut page = open(with_ubuntu(&["codex"]), cx);
    page.is_read("WSL running");
    let found = |running: bool| {
        json!({ "distributions": [{ "id": "u", "name": "Ubuntu", "running": running }],
            "warning": null })
    };
    page.staged
        .answers("discover_wsl", move |_| Ok(found(false)));
    page.staged.answers("set_wsl_running", |_| Ok(Value::Null));
    let asked = |page: &Page| -> Vec<Value> {
        let all = page.staged.asked("set_wsl_running").into_iter();
        all.map(|asked| asked["running"].clone()).collect()
    };
    page.choose("computer/u", "Stop Ubuntu");
    assert!(asked(&page).is_empty(), "it asks first");
    page.is_read("It starts again with the next message.");
    page.click("sure/yes");
    assert_eq!(asked(&page), [json!(false)]);
    page.is_read("WSL stopped");
    assert_eq!(told_now(page.cx).as_deref(), Some("Ubuntu has stopped."));
    page.staged
        .answers("discover_wsl", move |_| Ok(found(true)));
    page.choose("computer/u", "Start Ubuntu");
    assert_eq!(asked(&page), [json!(false), json!(true)]);
    page.is_read("WSL running");
    page.staged
        .answers("set_wsl_running", |_| Err("Ubuntu did not start.".into()));
    page.staged
        .answers("discover_wsl", move |_| Ok(found(false)));
    page.choose("computer/u", "Stop Ubuntu");
    page.click("sure/yes");
    page.choose("computer/u", "Start Ubuntu");
    assert_eq!(told_now(page.cx).as_deref(), Some("Ubuntu did not start."));
}

#[gpui_kit::test]
fn wsl_is_looked_at_again_only_while_the_page_shows(cx: &mut TestAppContext) {
    let mut page = open(with_ubuntu(&["codex"]), cx);
    page.is_read("WSL running");
    let looks = |page: &Page| page.staged.asked("discover_wsl").len();
    page.staged.answers("discover_wsl", |_| {
        Ok(
            json!({ "distributions": [{ "id": "u", "name": "Ubuntu", "running": false }],
            "warning": null }),
        )
    });
    let before = looks(&page);
    page.cx.executor().advance_clock(Duration::from_secs(16));
    settle(page.cx);
    assert_eq!(looks(&page), before + 1);
    page.is_read("WSL stopped");
    page.staged
        .answers("discover_wsl", |_| Err("WSL does not answer".into()));
    page.cx.executor().advance_clock(Duration::from_secs(16));
    settle(page.cx);
    page.is_read("WSL state unavailable");
    page.is_read("WSL does not answer");
    // Nor while another page of Settings does.
    page.does(|cx| frame::go_setting("alerts", cx));
    let before = looks(&page);
    page.cx.executor().advance_clock(Duration::from_secs(60));
    settle(page.cx);
    assert_eq!(looks(&page), before);
}
