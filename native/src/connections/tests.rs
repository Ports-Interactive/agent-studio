//! What a user does with Connections, in the whole window over an app a test plays: the checks of
//! 1.x's specs that open the page (tests/account-sign-in, wsl-setup, claude-sharing, account-colors
//! and federation .spec.ts) which are the window's own.
use crate::{
    model::{HasModel, Model, Place, Provider, staged::Staged},
    shell::Shell,
    testing::{choose_all, click, focused, keys, place, settle, stage},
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
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Connections, cx));
        staged
    });
    let mut shell: Option<Entity<Shell>> = None;
    let (_, cx) = stage(cx, move |window, cx| {
        let shell = shell.get_or_insert_with(|| cx.new(|cx| Shell::new(window, cx)));
        shell.clone().into_any_element()
    });
    cx.simulate_resize(size(px(1300.), px(3200.)));
    settle(cx);
    Page { staged, cx }
}

/// The nodes of the window as assistive technology has them.
type Nodes = serde_json::Map<String, Value>;

/// What a node says: its name and its value.
fn says(node: &Value) -> String {
    let part = |name: &str| node["aria"][name].as_str().unwrap_or_default().to_owned();
    format!("{} {}", part("label"), part("value"))
        .trim()
        .to_owned()
}

fn walk(nodes: &Nodes, id: &str, visit: &mut dyn FnMut(&str, &Value)) {
    let node = &nodes[id];
    visit(id, node);
    for child in node["children"].as_array().into_iter().flatten() {
        walk(nodes, child.as_str().unwrap_or_default(), visit);
    }
}

impl Page<'_> {
    fn tree(&mut self) -> (Nodes, String) {
        self.cx.simulate_accessibility_activation();
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let tree = self
            .cx
            .update(|window, _| window.debug_a11y_tree_json().expect("a tree"));
        let tree: Value = serde_json::from_str(&tree).unwrap();
        let root = tree["root"].as_str().expect("its root").to_owned();
        (tree["nodes"].as_object().expect("its nodes").clone(), root)
    }

    /// What the whole window reads as, a line for each thing.
    fn reads(&mut self) -> Vec<String> {
        let (nodes, root) = self.tree();
        let mut lines = Vec::new();
        walk(&nodes, &root, &mut |_, node| lines.push(says(node)));
        lines
    }

    /// The same of the part `name`, within the part `of` where it has several.
    fn part(&mut self, of: &str, name: &str) -> Vec<String> {
        let (nodes, root) = self.tree();
        let find = |from: &str, name: &str| {
            let mut found = None;
            walk(&nodes, from, &mut |id, node| {
                if found.is_none() && node["aria"]["label"] == name {
                    found = Some(id.to_owned());
                }
            });
            found
        };
        let from = if of.is_empty() {
            Some(root)
        } else {
            find(&root, of)
        };
        let mut lines = Vec::new();
        if let Some(part) = from.and_then(|from| find(&from, name)) {
            walk(&nodes, &part, &mut |_, node| lines.push(says(node)));
        }
        lines
    }

    /// The accounts of an agent on a computer, by their headings.
    fn accounts(&mut self, computer: &str, agent: &str) -> Vec<String> {
        let (nodes, root) = self.tree();
        let mut names = Vec::new();
        let (computer, agent) = (
            format!("{computer} computer"),
            format!("{agent} connections"),
        );
        walk(&nodes, &root, &mut |id, node| {
            if node["aria"]["label"] != *computer {
                return;
            }
            walk(&nodes, id, &mut |id, node| {
                if node["aria"]["label"] != *agent {
                    return;
                }
                walk(&nodes, id, &mut |_, node| {
                    if node["aria"]["role"].as_str() == Some("Heading") {
                        names.push(says(node));
                    }
                });
            });
        });
        // The first is the agent's own.
        names.drain(..1.min(names.len()));
        names
    }

    #[track_caller]
    fn is_read(&mut self, text: &str) {
        let lines = self.reads();
        assert!(
            lines.iter().any(|line| line.contains(text)),
            "nothing reads {text}: {lines:#?}"
        );
    }

    #[track_caller]
    fn is_not_read(&mut self, text: &str) {
        let lines = self.reads();
        let line = lines.iter().find(|line| line.contains(text));
        assert_eq!(line, None);
    }

    fn click(&mut self, name: &str) {
        click(name, self.cx);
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

    fn notice(&mut self) -> Option<SharedString> {
        self.cx
            .update(|_, cx| cx.model().nav.read(cx).notice().cloned())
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

#[gpui_kit::test]
fn the_account_the_page_opens_for_is_marked_until_it_connects(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.goes(Place::NewChat);
    // Too low for all of it, so that the account has to be brought into view.
    page.cx.simulate_resize(size(px(1300.), px(500.)));
    page.does(|cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| {
            nav.highlighted = Some("c2".into());
            nav.go(Place::Connections, cx);
        });
    });
    assert_eq!(focused(page.cx).as_deref(), None, "the pointer brought it");
    let sign_in = place("c2/sign-in", page.cx).expect("its sign-in shows");
    assert!(sign_in.origin.y > px(60.) && sign_in.bottom_right().y < px(480.));
    page.staged
        .answers("sign_in", |_| Ok(waits("s", "c2", "claude")));
    keys("enter", page.cx);
    assert_eq!(page.staged.asked("sign_in")[0]["connectionId"], "c2");

    // Going elsewhere and back another way marks nothing.
    page.goes(Place::NewChat);
    page.goes(Place::Connections);
    let marked = |page: &mut Page| {
        page.cx
            .update(|_, cx| cx.model().nav.read(cx).highlighted.clone())
    };
    assert_eq!(marked(&mut page), None);
}

#[gpui_kit::test]
fn sign_in_waits_for_no_check_and_says_why_it_cannot_open(cx: &mut TestAppContext) {
    let mut page = open(
        desktop(json!({ "accounts": { "statuses": { "c2": null } } })),
        cx,
    );
    let row = |page: &mut Page| page.part("Claude connections", "Account actions in Windows");
    let _ = row(&mut page);
    // While its check has not answered, the account can already be signed in to.
    page.staged.holds("detect_connection");
    page.does(|cx| {
        let accounts = cx.model().accounts.clone();
        accounts.update(cx, |accounts, cx| {
            accounts.forget("c2", cx);
            accounts.check(&"c2".into(), cx);
        });
    });
    page.is_read("Checking…");
    page.staged
        .answers("sign_in", |_| Ok(waits("s", "c2", "claude")));
    page.click("c2/sign-in");
    assert_eq!(page.staged.asked("sign_in").len(), 1);
    assert!(!page.has("c2/sign-in") && page.has("s/cancel"));
    page.click("s/cancel");
    assert!(page.has("c2/sign-in"));

    // A check that fails says so instead of asking for the CLI, and keeps sign-in available.
    page.staged.answers("detect_connection", |asked| {
        match asked["connectionId"] == "c2" {
            true => Err("Cannot read connection registry".into()),
            false => Ok(ready("claude", "me@a.b")),
        }
    });
    page.click("refresh-connections");
    page.is_read("Could not check this account");
    page.is_read("Cannot read connection registry");
    page.is_not_read("Install the CLI");
    page.click("c2/sign-in");
    assert_eq!(page.staged.asked("sign_in").len(), 2);
    page.click("s/cancel");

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
    page.click("refresh-connections");
    page.is_read("Install the CLI");
    page.is_read("claude CLI was not found.");
    page.click("c2/sign-in");
    assert_eq!(page.staged.asked("sign_in").len(), 2, "it is disabled");
}

#[gpui_kit::test]
fn sign_ins_open_side_by_side(cx: &mut TestAppContext) {
    let lapsed = json!({ "accounts": { "statuses": { "c1": login("claude") } } });
    let mut page = open(desktop(lapsed), cx);
    page.staged.holds("sign_in");
    page.click("c1/sign-in");
    page.is_read("Opening sign-in…");
    page.click("c2/sign-in");
    let asked = page.staged.asked("sign_in");
    let asked: Vec<_> = asked.iter().map(|asked| &asked["connectionId"]).collect();
    assert_eq!(asked, ["c1", "c2"], "one that opens holds no other back");
    for (id, connection) in [("one", "c1"), ("two", "c2")] {
        let opened = waits(id, connection, "claude");
        page.staged.release("sign_in", Ok(opened));
    }
    settle(page.cx);
    assert!(page.has("waiting one") && page.has("waiting two"));

    // Each that finishes is checked, and its account reads connected.
    page.staged
        .answers("detect_connection", |_| Ok(ready("claude", "me@a.b")));
    let mut done = waits("one", "c1", "claude");
    done["phase"] = "connected".into();
    page.tells(done);
    assert!(!page.has("waiting one") && page.has("waiting two"));
    let cards = page.accounts("Desktop", "Claude");
    assert_eq!(cards, ["Personal", "Second"]);
}

#[gpui_kit::test]
fn claude_takes_the_code_its_page_shows_and_says_how_it_ended(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.staged
        .answers("sign_in", |_| Ok(waits("s", "c2", "claude")));
    page.click("c2/sign-in");
    let asks = "Finish signing in to Claude in your browser.";
    page.is_read(asks);
    assert_eq!(page.notice().as_deref(), Some(asks));
    // The page normally comes back by itself, so the field waits until one shows a code.
    assert!(!page.has("s/code"));
    page.click("s/has-code");
    assert!(page.has("s/code") && !page.has("s/has-code"));
    let another = "This code is from another sign-in.";
    page.staged
        .answers("sign_in_code", move |_| Err(another.into()));
    page.cx.simulate_input("abc#another");
    settle(page.cx);
    page.click("s/submit");
    page.is_read(another);
    let mut checking = waits("s", "c2", "claude");
    checking["message"] = "Checking the code…".into();
    page.staged
        .answers("sign_in_code", move |_| Ok(checking.clone()));
    page.write("s/code", " abc#state ");
    page.click("s/submit");
    page.is_not_read(another);
    let sent = page.staged.asked("sign_in_code");
    assert_eq!(sent.last().unwrap()["code"], "abc#state");
    page.click("s/submit");
    assert_eq!(
        page.staged.asked("sign_in_code").len(),
        sent.len(),
        "it is empty again"
    );

    // The CLI refuses the code: the account says why and can sign in again.
    let refused = "Claude did not accept the code. Open sign-in to try again.";
    let mut failed = waits("s", "c2", "claude");
    (failed["phase"], failed["message"]) = ("failed".into(), refused.into());
    page.tells(failed);
    assert!(page.has("ended c2") && !page.has("waiting s"));
    assert_eq!(
        page.notice().as_deref(),
        Some(format!("Claude · Second: {refused}").as_str())
    );
    page.staged
        .answers("sign_in", |_| Ok(waits("t", "c2", "claude")));
    page.click("c2/sign-in");
    assert!(!page.has("ended c2") && page.has("waiting t"));
    assert!(!page.has("t/code"), "each sign-in shows its own field");
    page.click("t/cancel");
    assert_eq!(page.staged.asked("cancel_sign_in")[0]["id"], "t");
    assert!(page.has("c2/sign-in") && !page.has("ended c2"));
    assert_eq!(page.notice(), None);
}

#[gpui_kit::test]
fn an_account_is_added_and_its_sign_in_can_be_tried_again(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.click("pc/add");
    page.is_read("Add an account on Desktop.");
    page.click("add-account/submit");
    assert!(page.has("add-account"), "it needs a name");
    page.write("account-name", "Company");
    page.staged.holds("change_workspace");
    page.staged.holds("sign_in");
    page.click("add-account/submit");
    page.is_read("Creating account…");
    page.staged.release("change_workspace", Ok(json!(0)));
    settle(page.cx);
    page.is_read("Opening sign-in…");
    // Its color is saved too before its CLI signs in, which looks for the account.
    assert!(page.staged.asked("sign_in").is_empty());
    page.staged.release("change_workspace", Ok(json!(0)));
    settle(page.cx);
    page.staged
        .release("sign_in", Err("The browser did not open.".into()));
    settle(page.cx);
    page.is_read("The browser did not open.");
    page.is_read("Retry sign-in");
    let added = page.cx.update(|_, cx| {
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        let account = fleet.accounts.iter().find(|own| own.name == "Company");
        let id = account.expect("it was saved").id.clone();
        fleet.connections_of(&id).cloned().collect::<Vec<_>>()
    });
    assert_eq!(added.len(), 1);
    assert_eq!(
        (&*added[0].profile, &*added[0].environment_id),
        ("isolated", "win")
    );
    let id = added[0].id.clone();
    let opened = waits("s", &id, "claude");
    page.staged.answers("sign_in", move |_| Ok(opened.clone()));
    page.click("add-account/submit");
    assert!(!page.has("add-account"));
    let asked = page.staged.asked("sign_in");
    assert_eq!(asked[0], asked[1], "the same one is tried again");
    // A new account waits for its sign-in, and no check of it says otherwise.
    assert!(page.has("waiting s"));
    assert_eq!(
        page.accounts("Desktop", "Claude"),
        ["Personal", "Second", "Company"]
    );
}

#[gpui_kit::test]
fn what_cannot_be_saved_changes_nothing_and_says_why(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.staged
        .answers("change_workspace", |_| Err("Disk full".into()));
    page.click("pc/add");
    page.write("account-name", "Company");
    page.click("add-account/submit");
    page.is_read("Disk full");
    assert!(page.has("add-account"));
    page.click("add-account/cancel");
    assert_eq!(page.accounts("Desktop", "Claude"), ["Personal", "Second"]);

    page.click("pc/a2/manage");
    page.write("edit-account-name", "Renamed");
    page.click("manage-account/save");
    page.is_read("Disk full");
    page.click("manage-account/cancel");
    assert_eq!(page.accounts("Desktop", "Claude"), ["Personal", "Second"]);
}

#[gpui_kit::test]
fn an_account_is_renamed_colored_and_disconnected(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.click("pc/a2/manage");
    page.write("edit-account-name", "  Company ");
    // The arrows go through the palette, and End to its last color.
    page.click("account-color/orange");
    keys("right", page.cx);
    keys("end", page.cx);
    page.click("manage-account/save");
    assert!(!page.has("manage-account"));
    assert_eq!(page.accounts("Desktop", "Claude"), ["Personal", "Company"]);
    let colors = page.staged.settings()["accountColors"].clone();
    let mut colors = colors.as_array().unwrap().iter();
    let own = colors.find(|color| color["accountId"] == "a2").unwrap();
    assert_eq!(own["color"], "gray");

    // Disconnecting asks first, and Escape leaves everything as it is.
    page.click("pc/a2/manage");
    page.click("c2/disconnect");
    page.is_read("Remove this connection? Chats and login files are kept.");
    page.click("c2/keep");
    assert!(!page.has("manage-account/confirm"));
    keys("escape", page.cx);
    assert!(!page.has("manage-account"));
    page.click("pc/a2/manage");
    page.click("c2/disconnect");
    page.click("c2/remove");
    assert_eq!(page.accounts("Desktop", "Claude"), ["Personal"]);

    // Its label stays, on no computer, until it is removed too.
    page.click("unassigned-accounts");
    page.is_read("No computers connected yet.");
    page.click("a2/manage");
    page.click("remove-account-label");
    assert!(!page.has("unassigned"));
    assert_eq!(page.connections("Company"), Vec::<Value>::new());
}

#[gpui_kit::test]
fn whose_files_an_account_shares_is_chosen_and_saved(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    let choose = |page: &mut Page, source: &str| {
        page.click("pc/a2/manage");
        page.click("c2/source");
        page.click(&format!("c2/source/options/{source}"));
    };
    choose(&mut page, "c1");
    page.click("manage-account/cancel");
    assert_eq!(
        page.connections("Second")[0].get("sharedContextConnectionId"),
        None
    );
    choose(&mut page, "c1");
    page.click("manage-account/save");
    let kept = page.connections("Second")[0].clone();
    assert_eq!(kept["sharedContextConnectionId"], "c1");
    assert_eq!(kept.get("sharedContext"), None);
    // One others share from shares nobody else's.
    page.click("pc/a1/manage");
    page.click("c1/source");
    assert!(!page.has("c1/source/options/c2"));
    keys("escape", page.cx);
    keys("escape", page.cx);

    choose(&mut page, "");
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
    page.click("pc/a1/manage");
    page.is_read("Existing CLI login");
    page.click("c1/source");
    page.click("c1/source/options/");
    page.is_read("Saving creates a separate profile and opens its sign-in.");
    page.click("manage-account/save");
    let kept = page.connections("Personal");
    assert_eq!(kept.len(), 1, "the login is not added again beside it");
    assert_eq!(kept[0]["profile"], "isolated");
    assert_eq!(page.staged.asked("sign_in")[0]["connectionId"], "c1");
    assert!(page.has("waiting s"));
}

#[gpui_kit::test]
fn a_cli_is_installed_in_a_distribution_whose_accounts_join_it(cx: &mut TestAppContext) {
    let mut page = open(with_ubuntu(&["codex"]), cx);
    page.is_read("WSL running");
    let installed = page.part(
        "WSL · Ubuntu computer",
        "Claude installation in WSL · Ubuntu",
    );
    assert!(
        installed.contains(&"Not installed".to_owned()),
        "{installed:?}"
    );
    assert_eq!(page.accounts("WSL · Ubuntu", "Codex"), ["Codex"]);
    page.is_read("Not supported in WSL.");

    page.staged
        .answers("install_cli", |_| Err("curl is not installed.".into()));
    page.click("u/install/claude");
    page.is_read("curl is not installed.");
    page.staged.holds("install_cli");
    page.click("u/install/claude");
    page.is_read("Installing…");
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
    assert!(!page.has("u/install/claude"));
    // The computer's accounts join it by themselves, to sign in there once as the same login.
    let joined = page.accounts("WSL · Ubuntu", "Claude");
    assert_eq!(joined, ["Personal", "Second"]);
    page.is_read("Sign in as me@a.b.");
}

#[gpui_kit::test]
fn an_account_renamed_on_one_computer_becomes_one_of_its_own_there(cx: &mut TestAppContext) {
    let mut workspace = with_ubuntu(&["claude"]);
    let there = connection("w1", "u", "a1", "isolated");
    let connections = workspace["fleet"]["connections"].as_array_mut().unwrap();
    connections.push(there);
    workspace["accounts"]["statuses"]["w1"] = ready("claude", "me@a.b");
    let mut page = open(workspace, cx);
    page.click("u/a1/manage");
    page.is_read("Also rename on Desktop");
    page.write("edit-account-name", "Mine");
    page.click("manage-account/save");
    assert_eq!(page.accounts("Desktop", "Claude")[0], "Mine");
    assert_eq!(page.accounts("WSL · Ubuntu", "Claude")[0], "Mine");

    page.click("u/a1/manage");
    page.click("rename-elsewhere/box");
    page.write("edit-account-name", "In Ubuntu");
    page.click("manage-account/save");
    assert_eq!(page.accounts("Desktop", "Claude")[0], "Mine");
    assert!(
        page.accounts("WSL · Ubuntu", "Claude")
            .contains(&"In Ubuntu".to_owned())
    );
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
    page.is_read(asks);
    let declined = "Windows' permission was declined";
    page.staged
        .answers("share_claude_files", move |_| Err(declined.into()));
    page.click("allow-sharing");
    page.is_read(declined);
    page.is_read(asks);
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
    for (running, says) in [(&["run"][..], "Working"), (&[], "Online")] {
        let peers = far(true, json!([]), running)["accounts"]["presence"].take();
        let heard = json!({ "peers": peers, "work": [] });
        page.staged
            .answers("relay_devices", move |_| Ok(heard.clone()));
        page.cx.executor().advance_clock(Duration::from_secs(4));
        page.cx.run_until_parked();
        // Which holds what is kept to what it would be drawn as now.
        settle(page.cx);
        let vps = page.part("", "VPS computer");
        assert!(vps.iter().any(|line| line == says), "{vps:?}");
    }
}

#[gpui_kit::test]
fn another_computer_keeps_its_accounts_apart(cx: &mut TestAppContext) {
    {
        let mut page = open(far(false, json!([]), &[]), cx);
        let vps = page.part("", "VPS computer");
        assert!(vps.iter().any(|line| line == "Offline"));
        assert!(!page.has("vps/add") && !page.has("r1/sign-in"));
        assert_eq!(page.accounts("Desktop", "Claude"), ["Personal"]);
        assert_eq!(page.accounts("VPS", "Claude"), ["Personal", "Second"]);
    }
    // A server no one sits at takes sign-ins and accounts from here.
    let mut page = open(far(true, json!(["signIn", "server"]), &[]), cx);
    page.is_read("Sign-in needed");
    assert!(page.has("r2/sign-in"));
    page.click("vps/add");
    page.is_read("Add an account on VPS.");
    page.click("account-provider");
    assert!(
        page.has("account-provider/options/claude") && !page.has("account-provider/options/gemini")
    );
}

#[gpui_kit::test]
fn the_relay_is_joined_and_left(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.is_read("Local only");
    page.click("set-up-sync");
    page.write("relay-key", "short");
    page.click("pair/submit");
    page.is_read("A private workspace key has at least 32 characters.");
    assert!(page.staged.asked("relay_connect").is_empty());
    page.write("relay-url", "https://relay.example.com/");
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
    page.is_read("Paired");
    page.is_read("Synced ");

    page.staged.answers("relay_disconnect", |_| Ok(Value::Null));
    page.click("sync-settings");
    // What it does for another device keeps it joined until that ends.
    page.staged
        .answers("work_for_devices", |_| Ok(json!([{ "holds": true }])));
    page.click("leave");
    page.is_read("Stop remote responses and wait for requests to finish before disconnecting.");
    page.is_read("Paired");
    page.staged
        .answers("work_for_devices", |_| Ok(json!([{ "holds": false }])));
    page.click("leave");
    page.is_read("Local only");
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
    page.is_read("Reconnecting");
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
    assert_eq!(page.accounts("Desktop", "Claude")[0], "As the relay has it");
    let told = page.notice().expect("it says where the backup is");
    assert!(told.contains("C:/backup.json"), "{told}");
    page.is_read("Paired");
}

#[gpui_kit::test]
fn a_computer_is_renamed_and_an_empty_one_removed(cx: &mut TestAppContext) {
    let computers = json!({ "fleet": { "computers": [
        { "id": "pc", "name": "Desktop" }, { "id": "old", "name": "Old laptop" },
    ] } });
    let mut page = open(desktop(computers), cx);
    page.is_read("2 computers");
    page.is_read("No environments connected to this computer.");
    page.click("old/remove");
    page.is_read("1 computer");
    page.click("pc/manage");
    page.click("group-environments");
    assert!(page.has("computer-group"));
    page.write("computer-name", "Workshop");
    page.click("manage-computer/save");
    page.is_read("Workshop computer");
    assert_eq!(page.fleet()["computers"][0]["name"], "Workshop");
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
    page.goes(Place::NewChat);
    let before = looks(&page);
    page.cx.executor().advance_clock(Duration::from_secs(60));
    settle(page.cx);
    assert_eq!(looks(&page), before);
}

#[gpui_kit::test]
fn chat_starts_with_the_account_it_is_on(cx: &mut TestAppContext) {
    let mut page = open(desktop(json!({})), cx);
    page.click("c3/chat");
    page.cx.update(|_, cx| {
        assert_eq!(*cx.model().nav.read(cx).place(), Place::NewChat);
        let settings = cx.model().next.read(cx).settings(cx);
        assert_eq!(settings.provider, Provider::Codex);
        assert_eq!(settings.connection_id.as_deref(), Some("c3"));
    });
}
