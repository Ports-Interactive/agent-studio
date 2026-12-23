//! The sign-ins under way (src/lib/sign-in.ts, and `login` to `checkSignIn` in
//! src/routes/+page.svelte): an account's CLI signs in hidden, on the computer that runs it, while
//! its page is open in the browser. Each is followed here until the CLI says how it ended and the
//! account reports ready, whatever page the window shows meanwhile, and one that waited through a
//! reload of the window is found again. Pages and codes stay in memory: they are never saved, synced
//! or written to a log.
use super::{
    accounts::{Accounts, ProviderStatus},
    clis::Clis,
    message::Provider,
    nav::Nav,
    workspace::{Told, Workspace, new_id},
};
use crate::{
    client::{Client, Host},
    format::{self, Millis},
};
use agent_studio_core::api::Sink;
use futures::{
    FutureExt, StreamExt,
    channel::{mpsc, oneshot},
    future::BoxFuture,
    select,
};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

/// How often an account that should be ready by now is checked again.
const EVERY: Duration = Duration::from_secs(5);
/// How long an account is followed after its CLI said it signed in, and after a terminal opened for
/// it, which says nothing of how it ends.
const SIGNED: Millis = 60_000;
const IN_A_TERMINAL: Millis = 600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Waiting,
    Connected,
    Failed,
    Cancelled,
    Expired,
}

/// A sign-in, as the computer that runs it tells of it (`SignInView`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignIn {
    pub id: SharedString,
    pub provider: Provider,
    /// None for a CLI's own login.
    #[serde(default)]
    pub connection_id: Option<SharedString>,
    pub phase: Phase,
    /// Its page, to open again while it waits.
    #[serde(default)]
    pub url: Option<SharedString>,
    /// The page can end with a code to paste here (Claude).
    pub code: bool,
    /// The page that opened always does: for Claude inside WSL, or on another computer.
    #[serde(default)]
    pub code_expected: bool,
    /// The code to enter on the page (Codex on another computer).
    #[serde(default)]
    pub user_code: Option<SharedString>,
    /// What to do now, or why it ended.
    pub message: SharedString,
}

/// What sign-ins are kept by: the connection each signs in to, or the agent of a CLI's own login
/// (`signInKey`).
pub fn key(provider: Provider, connection: Option<&SharedString>) -> SharedString {
    connection.cloned().unwrap_or_else(|| provider.id().into())
}

/// What a sign-in's news does here (`signInUpdate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Update {
    Show,
    Ended,
    Connected,
    Clear,
    /// It is of a sign-in its account has started another after.
    Ignore,
}

fn update(shown: Option<&SignIn>, news: &SignIn) -> Update {
    let waits = |shown: &&SignIn| shown.phase == Phase::Waiting;
    if shown.filter(waits).is_some_and(|shown| shown.id != news.id) {
        return Update::Ignore;
    }
    match news.phase {
        Phase::Waiting => Update::Show,
        Phase::Connected => Update::Connected,
        // One another took the place of says so; one the user cancelled just goes.
        Phase::Cancelled if news.message.is_empty() => Update::Clear,
        _ => Update::Ended,
    }
}

/// An account looked at until it reports ready.
struct Followed {
    provider: Provider,
    connection: Option<SharedString>,
    until: Millis,
}

/// A sign-in another computer runs for this window: the request it runs as, and where.
struct Elsewhere {
    request: SharedString,
    computer: SharedString,
    connection: SharedString,
}

pub struct SignIns {
    client: Client,
    workspace: Entity<Workspace>,
    accounts: Entity<Accounts>,
    clis: Entity<Clis>,
    nav: Entity<Nav>,
    /// Those that wait for the browser, or ended with something to say.
    shown: HashMap<SharedString, SignIn>,
    /// Those whose page is opening.
    opening: HashSet<SharedString>,
    followed: HashMap<SharedString, Followed>,
    looks: Option<Task<()>>,
    /// The notice that asked to finish the last one opened here, and which that is.
    prompt: Option<(SharedString, SharedString)>,
    elsewhere: HashMap<SharedString, Elsewhere>,
}

/// The parts of the model it works with.
pub(super) struct Parts {
    pub workspace: Entity<Workspace>,
    pub accounts: Entity<Accounts>,
    pub clis: Entity<Clis>,
    pub nav: Entity<Nav>,
}

impl SignIns {
    pub(super) fn new(client: &Client, parts: Parts, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(client.events(), |this, _, told, cx| {
                if &*told.event == "studio-sign-in"
                    && let Some(news) = told.read::<SignIn>()
                {
                    this.hear(news, cx);
                }
            })
            .detach();
            cx.subscribe(&parts.workspace, |this, _, told, cx| {
                if *told == Told::Opened {
                    this.find_again(cx);
                }
            })
            .detach();
            cx.observe(&parts.accounts, |this, _, cx| this.note_ready(cx))
                .detach();
            Self {
                client: client.clone(),
                workspace: parts.workspace,
                accounts: parts.accounts,
                clis: parts.clis,
                nav: parts.nav,
                shown: HashMap::new(),
                opening: HashSet::new(),
                followed: HashMap::new(),
                looks: None,
                prompt: None,
                elsewhere: HashMap::new(),
            }
        })
    }

    /// The sign-in shown for `key`, waiting or ended.
    pub fn of(&self, key: &str) -> Option<&SignIn> {
        self.shown.get(key)
    }

    /// Whether the sign-in of `key` waits for the browser.
    pub fn waits(&self, key: &str) -> bool {
        let shown = self.of(key);
        shown.is_some_and(|shown| shown.phase == Phase::Waiting)
    }

    /// Those that wait for the browser.
    pub fn waiting(&self) -> impl Iterator<Item = &SignIn> {
        let shown = self.shown.values();
        shown.filter(|shown| shown.phase == Phase::Waiting)
    }

    pub fn is_opening(&self, key: &str) -> bool {
        self.opening.contains(key)
    }

    /// The sign-ins the app waits on since before this window.
    fn find_again(&mut self, cx: &mut Context<Self>) {
        let waiting = self.client.call::<Vec<SignIn>>("sign_ins", json!({}));
        cx.spawn(async move |this, cx| {
            let Ok(waiting) = waiting.await else { return };
            let _ = this.update(cx, |this, cx| {
                for sign_in in waiting {
                    this.hear(sign_in, cx);
                }
            });
        })
        .detach();
    }

    /// Opens the sign-in of `connection`, or of the CLI's own login (`login`), and ends once its page
    /// is open: it goes on by itself from there. Each signs in on its own, whatever else runs. Why it
    /// could not open is told atop the window too.
    pub fn open(
        &mut self,
        provider: Provider,
        connection: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let key = key(provider, connection.as_ref());
        if !self.opening.insert(key.clone()) {
            return Task::ready(Ok(()));
        }
        cx.notify();
        // An account just added is known to the app before its CLI signs in.
        let saved = self.workspace.read(cx).saved();
        cx.spawn(async move |this, cx| {
            saved.await;
            let gone = |_| "The window has closed.".to_owned();
            let opened = this.update(cx, |this, cx| {
                let host = this.workspace.read(cx).host_of(connection.as_deref());
                match (host, connection.clone()) {
                    (Host::Other(computer), Some(connection)) => {
                        this.open_elsewhere(provider, connection, computer, cx)
                    }
                    (_, connection) => {
                        let asked =
                            json!({ "provider": provider.id(), "connectionId": connection });
                        this.client.call("sign_in", asked)
                    }
                }
            });
            let opened = opened.map_err(gone)?.await;
            this.update(cx, |this, cx| {
                this.opening.remove(&key);
                cx.notify();
                match opened {
                    Ok(opened) => {
                        this.opened(provider, connection, opened, cx);
                        Ok(())
                    }
                    Err(error) => {
                        let told: SharedString = error.clone().into();
                        this.nav.update(cx, |nav, cx| nav.tell(told, cx));
                        Err(error)
                    }
                }
            })
            .map_err(gone)?
        })
    }

    /// Asks the user to finish a sign-in whose page is open, or in the terminal Antigravity signs in
    /// in, which no sign-in tells of: its account is looked at instead.
    fn opened(
        &mut self,
        provider: Provider,
        connection: Option<SharedString>,
        sign_in: Option<SignIn>,
        cx: &mut Context<Self>,
    ) {
        let key = key(provider, connection.as_ref());
        let name = provider.name();
        let asks: SharedString = match &sign_in {
            Some(SignIn {
                user_code: Some(code),
                ..
            }) => format!("Open the sign-in page and enter {code} to sign in to {name}.").into(),
            Some(_) => format!("Finish signing in to {name} in your browser.").into(),
            None => format!("Finish signing in through {name}.").into(),
        };
        self.prompt = Some((key, asks.clone()));
        self.nav.update(cx, |nav, cx| nav.tell(asks, cx));
        match sign_in {
            Some(sign_in) => self.hear(sign_in, cx),
            None => {
                self.follow(provider, connection, IN_A_TERMINAL, cx);
                self.clis.update(cx, |clis, cx| clis.refresh(cx));
            }
        }
    }

    /// Opens a sign-in on another computer, through the relay (`remoteSignIn`): its CLI waits there
    /// while this window shows the page and the code. Answers once the page is known; what becomes of
    /// it after that is heard as any other.
    fn open_elsewhere(
        &mut self,
        provider: Provider,
        connection: SharedString,
        computer: SharedString,
        cx: &mut Context<Self>,
    ) -> BoxFuture<'static, Result<Option<SignIn>, String>> {
        let request = new_id();
        let (tell, mut told) = mpsc::unbounded::<SignIn>();
        let sink: Sink = Arc::new(move |news| {
            // What is no sign-in says nothing.
            if let Ok(news) = serde_json::from_str(news.get()) {
                let _ = tell.unbounded_send(news);
            }
            Ok(())
        });
        let asked = json!({
            "computer": computer, "method": "signIn", "id": request,
            "args": { "provider": provider.id(), "connectionId": connection },
        });
        let ended = self.client.follow::<Value>("ask_computer", asked, sink);
        let (page, first) = oneshot::channel();
        cx.spawn(async move |this, cx| {
            let mut page = Some(page);
            let mut started: Option<SignIn> = None;
            let mut ended = ended.fuse();
            let ended = loop {
                let news = select! {
                    // What it told before it ended comes first.
                    news = told.next() => match news {
                        Some(news) => news,
                        None => break (&mut ended).await,
                    },
                    ended = ended => break ended,
                };
                match page.take() {
                    Some(page) => {
                        started = Some(news.clone());
                        let elsewhere = Elsewhere {
                            request: request.clone(),
                            computer: computer.clone(),
                            connection: connection.clone(),
                        };
                        let id = news.id.clone();
                        let _ = this.update(cx, |this, _| this.elsewhere.insert(id, elsewhere));
                        let _ = page.send(Ok(Some(news)));
                    }
                    None => {
                        let _ = this.update(cx, |this, cx| this.hear(news, cx));
                    }
                }
            };
            let Some(started) = started else {
                let error = match ended {
                    Ok(end) if end == "cancelled" => "Sign-in was cancelled.".to_owned(),
                    Ok(end) if SignIn::deserialize(&end).is_err() => {
                        "The sign-in ended without saying how.".into()
                    }
                    Ok(_) => "The sign-in ended before it showed its page.".into(),
                    Err(error) => error,
                };
                if let Some(page) = page {
                    let _ = page.send(Err(error));
                }
                return;
            };
            let id = started.id.clone();
            let over = |phase: Phase, message: String| SignIn {
                phase,
                message: message.into(),
                url: None,
                code: false,
                code_expected: false,
                user_code: None,
                ..started.clone()
            };
            let end = match ended {
                Ok(end) if end == "cancelled" => over(Phase::Cancelled, String::new()),
                Ok(end) => SignIn::deserialize(&end).unwrap_or_else(|_| {
                    over(
                        Phase::Failed,
                        "The sign-in ended without saying how.".into(),
                    )
                }),
                Err(error) => over(Phase::Failed, error),
            };
            let _ = this.update(cx, |this, cx| {
                this.elsewhere.remove(&id);
                this.hear(end, cx);
            });
        })
        .detach();
        async move {
            let closed = |_| Err("The window has closed.".to_owned());
            first.await.unwrap_or_else(closed)
        }
        .boxed()
    }

    /// Takes a sign-in's news (`applySignIn`). Once its CLI saved a login the account is checked at
    /// once, and says itself that it is connected; one that ended says why at its account.
    fn hear(&mut self, news: SignIn, cx: &mut Context<Self>) {
        let key = key(news.provider, news.connection_id.as_ref());
        let update = update(self.shown.get(&key), &news);
        match update {
            Update::Ignore => return,
            Update::Show | Update::Ended => {
                self.shown.insert(key.clone(), news.clone());
            }
            Update::Connected | Update::Clear => {
                self.shown.remove(&key);
            }
        }
        if update != Update::Show {
            self.end_prompt(&key, cx);
        }
        match update {
            Update::Connected => {
                self.follow(news.provider, news.connection_id, SIGNED, cx);
                self.look(cx);
            }
            Update::Ended => {
                let fleet = &self.workspace.read(cx).settings().fleet;
                let account = news.connection_id.as_ref();
                let account = account.and_then(|id| fleet.account_of(id));
                let account = account.map(|account| format!(" · {}", account.name));
                let said = format!(
                    "{}{}: {}",
                    news.provider.name(),
                    account.unwrap_or_default(),
                    news.message
                );
                self.nav.update(cx, |nav, cx| nav.tell(said, cx));
            }
            _ => {}
        }
        cx.notify();
    }

    /// Gives up the sign-in `id` (`stopSignIn`), which leaves its account at once.
    pub fn cancel(&mut self, id: &str, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let shown = self.shown.iter().find(|(_, shown)| shown.id == id);
        if let Some(key) = shown.map(|(key, _)| key.clone()) {
            self.shown.remove(&key);
            self.end_prompt(&key, cx);
            cx.notify();
        }
        let cancelled = match self.elsewhere.get(id) {
            // The computer that runs it stops it once the relay says so.
            Some(there) => {
                let asked = json!({ "id": there.request });
                self.client.call::<Value>("cancel_asked", asked)
            }
            None => self.client.call("cancel_sign_in", json!({ "id": id })),
        };
        cx.background_spawn(async move { cancelled.await.map(|_| ()) })
    }

    /// Sends the code Claude's page showed to the CLI that waits for it (`sendSignInCode`).
    pub fn send_code(
        &mut self,
        id: &str,
        code: &str,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let sent = match self.elsewhere.get(id) {
            Some(there) => {
                let args = json!({ "connectionId": there.connection, "id": id, "code": code });
                let asked = json!({
                    "computer": there.computer, "method": "signInCode", "args": args,
                });
                self.client.call::<SignIn>("ask_computer", asked)
            }
            None => {
                let code = json!({ "id": id, "code": code });
                self.client.call("sign_in_code", code)
            }
        };
        cx.spawn(async move |this, cx| {
            let news = sent.await?;
            let _ = this.update(cx, |this, cx| this.hear(news, cx));
            Ok(())
        })
    }

    /// Looks at an account every few seconds until it reports ready, for as long as `lasts`.
    fn follow(
        &mut self,
        provider: Provider,
        connection: Option<SharedString>,
        lasts: Millis,
        cx: &mut Context<Self>,
    ) {
        let key = key(provider, connection.as_ref());
        let followed = Followed {
            provider,
            connection,
            until: format::now() + lasts,
        };
        self.followed.insert(key, followed);
        self.looks = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let goes_on = this.update(cx, |this, cx| {
                    this.look(cx);
                    !this.followed.is_empty()
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    /// Checks each account that is followed, and that account alone (`checkSignIn`): signing in ends
    /// in the browser or a terminal, whatever replies run meanwhile. A CLI's own login is found by
    /// looking at everything.
    pub(super) fn look(&mut self, cx: &mut Context<Self>) {
        let now = format::now();
        self.followed.retain(|_, followed| followed.until > now);
        let workspace = self.workspace.read(cx);
        let mut everything = false;
        let mut checked = Vec::new();
        for followed in self.followed.values() {
            match &followed.connection {
                // Another computer checks its own accounts, and tells how they stand.
                Some(id) if workspace.host_of(Some(id)) == Host::Here => checked.push(id.clone()),
                Some(_) => {}
                None => everything = true,
            }
        }
        for id in checked {
            self.accounts
                .update(cx, |accounts, cx| accounts.check_again(&id, cx).detach());
        }
        if everything {
            self.clis.update(cx, |clis, cx| clis.refresh(cx));
        }
        self.note_ready(cx);
    }

    /// Lets go of the accounts that report ready (`noteSignIn`), and of the notice that asked to
    /// finish signing in to one: its row says that it is connected.
    fn note_ready(&mut self, cx: &mut Context<Self>) {
        let accounts = self.accounts.read(cx);
        let ready = |followed: &Followed| match &followed.connection {
            Some(id) => accounts.status(id, cx).is_some_and(|it| it.auth == "ready"),
            None => {
                let id = followed.provider.id();
                let own = |login: &ProviderStatus| login.id == id && login.auth == "ready";
                accounts.clis.iter().any(own)
            }
        };
        let followed = self.followed.iter();
        let ready: Vec<_> = followed
            .filter(|(_, followed)| ready(followed))
            .map(|(key, _)| key.clone())
            .collect();
        for key in ready {
            self.followed.remove(&key);
            self.end_prompt(&key, cx);
        }
    }

    fn end_prompt(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some((_, asks)) = self.prompt.take_if(|(of, _)| of == key) else {
            return;
        };
        self.nav.update(cx, |nav, cx| {
            if nav.notice() == Some(&asks) {
                nav.dismiss(cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model, staged::Staged};
    use gpui_kit::TestAppContext;

    fn waiting(id: &str, connection: &str) -> Value {
        json!({
            "id": id, "provider": "claude", "connectionId": connection, "phase": "waiting",
            "url": "https://claude.com/authorize?state=s", "code": true, "message": "",
        })
    }

    fn with(mut view: Value, change: Value) -> Value {
        let change = change.as_object().unwrap().clone();
        view.as_object_mut().unwrap().extend(change);
        view
    }

    fn read(view: Value) -> SignIn {
        SignIn::deserialize(view).unwrap()
    }

    #[test]
    fn news_of_a_sign_in_show_it_end_it_or_are_of_an_older_one() {
        let first = read(waiting("one", "c1"));
        let news = |change: Value| read(with(waiting("one", "c1"), change));
        let of = |change: Value| update(Some(&first), &news(change));
        assert_eq!(update(None, &first), Update::Show);
        assert_eq!(of(json!({ "message": "Checking the code…" })), Update::Show);
        assert_eq!(
            of(json!({ "phase": "connected", "url": null })),
            Update::Connected
        );
        assert_eq!(
            of(json!({ "phase": "failed", "message": "No" })),
            Update::Ended
        );
        assert_eq!(
            of(json!({ "phase": "expired", "message": "Late" })),
            Update::Ended
        );
        assert_eq!(of(json!({ "phase": "cancelled" })), Update::Clear);
        assert_eq!(
            of(json!({ "phase": "cancelled", "message": "Replaced" })),
            Update::Ended
        );
        // An older sign-in of an account that started another since.
        assert_eq!(
            of(json!({ "id": "two", "phase": "cancelled" })),
            Update::Ignore
        );
        // One that ended gives way to the next.
        let failed = news(json!({ "phase": "failed", "message": "No" }));
        assert_eq!(
            update(Some(&failed), &news(json!({ "id": "two" }))),
            Update::Show
        );
        assert_eq!(key(Provider::Claude, Some(&"c1".into())), "c1");
        assert_eq!(key(Provider::Codex, None), "codex");
        let unknown = with(waiting("one", "c1"), json!({ "phase": "opened" }));
        assert!(SignIn::deserialize(unknown).is_err());
    }

    /// Two Claude accounts here, one of them signed out, and one on a server through the relay.
    fn stage(cx: &mut TestAppContext) -> (Staged, Model) {
        let status = |auth: &str| json!({ "id": "claude", "installed": true, "auth": auth });
        let connection = |id: &str, environment: &str| {
            json!({ "id": id, "environmentId": environment, "accountId": format!("a-{id}"),
                "profile": "isolated" })
        };
        let account = |id: &str, name: &str| {
            json!({ "id": format!("a-{id}"), "name": name, "provider": "claude",
                "purpose": "personal" })
        };
        let workspace = json!({
            "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
                "platform": "windows" },
            "fleet": {
                "computers": [{ "id": "pc", "name": "Desktop" }, { "id": "vps", "name": "VPS" }],
                "environments": [
                    { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                    { "id": "lin", "computerId": "vps", "name": "Linux", "platform": "linux" },
                ],
                "accounts": [
                    account("c1", "Personal"), account("c2", "Second"), account("c3", "Server"),
                ],
                "connections": [
                    connection("c1", "win"), connection("c2", "win"), connection("c3", "lin"),
                ],
            },
            "accounts": {
                "clis": [status("ready")],
                "statuses": { "c1": status("ready"), "c2": status("login") },
            },
        });
        let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
        staged.answers("sign_in", |asked| {
            Ok(match asked["connectionId"].as_str() {
                Some(id) => waiting(&format!("s-{id}"), id),
                None => with(waiting("own", ""), json!({ "connectionId": null })),
            })
        });
        cx.run_until_parked();
        (staged, cx.update(|cx| cx.model().clone()))
    }

    fn open(model: &Model, connection: &'static str, cx: &mut TestAppContext) {
        let opened = model.sign_ins.update(cx, |sign_ins, cx| {
            sign_ins.open(Provider::Claude, Some(connection.into()), cx)
        });
        opened.detach();
        cx.run_until_parked();
    }

    fn notice(model: &Model, cx: &mut TestAppContext) -> Option<String> {
        model
            .nav
            .read_with(cx, |nav, _| nav.notice().map(ToString::to_string))
    }

    fn tell(model: &Model, news: Value, cx: &mut TestAppContext) {
        cx.update(|cx| model.client.tell("studio-sign-in", &news, cx));
        cx.run_until_parked();
    }

    const ASKS: &str = "Finish signing in to Claude in your browser.";

    #[gpui_kit::test]
    fn a_sign_in_is_followed_until_its_account_connects(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        let sign_ins = model.sign_ins.clone();
        staged.holds("sign_in");
        open(&model, "c2", cx);
        assert!(sign_ins.read_with(cx, |all, _| all.is_opening("c2") && !all.is_opening("c1")));
        // One opens beside it, and the same twice opens once.
        open(&model, "c1", cx);
        open(&model, "c2", cx);
        assert_eq!(staged.asked("sign_in").len(), 2);
        staged.release("sign_in", Ok(waiting("s-c2", "c2")));
        staged.release("sign_in", Err("The CLI did not start.".into()));
        cx.run_until_parked();
        sign_ins.read_with(cx, |all, _| {
            assert!(all.waits("c2") && all.of("c1").is_none());
            assert!(!all.is_opening("c1") && !all.is_opening("c2"));
        });
        assert_eq!(
            notice(&model, cx).as_deref(),
            Some("The CLI did not start.")
        );

        // The browser is done and the CLI saved its login, but the account is not ready yet.
        tell(
            &model,
            with(waiting("s-c2", "c2"), json!({ "phase": "connected" })),
            cx,
        );
        assert!(sign_ins.read_with(cx, |all, _| all.of("c2").is_none()));
        let checks = |staged: &Staged| {
            let asked = staged.asked("detect_connection").into_iter();
            asked.filter(|asked| asked["connectionId"] == "c2").count()
        };
        assert_eq!(checks(&staged), 1);
        cx.executor().advance_clock(EVERY);
        cx.run_until_parked();
        assert_eq!(checks(&staged), 2, "it is looked at until it is");
        let ready = |_: &Value| Ok(json!({ "id": "claude", "installed": true, "auth": "ready" }));
        staged.answers("detect_connection", ready);
        cx.executor().advance_clock(EVERY);
        cx.run_until_parked();
        assert_eq!(checks(&staged), 3);
        cx.executor().advance_clock(EVERY * 3);
        cx.run_until_parked();
        assert_eq!(checks(&staged), 3, "and no longer");
        let ready = model.accounts.read_with(cx, |accounts, cx| {
            accounts.status("c2", cx).unwrap().is_ready()
        });
        assert!(ready);
    }

    #[gpui_kit::test]
    fn the_notice_goes_with_its_sign_in(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        open(&model, "c2", cx);
        assert_eq!(notice(&model, cx).as_deref(), Some(ASKS));
        // Cancelled here, the sign-in and its notice leave at once.
        model
            .sign_ins
            .update(cx, |all, cx| all.cancel("s-c2", cx).detach());
        assert_eq!(notice(&model, cx), None);
        assert!(
            model
                .sign_ins
                .read_with(cx, |all, _| all.of("c2").is_none())
        );
        cx.run_until_parked();
        assert_eq!(staged.asked("cancel_sign_in"), [json!({ "id": "s-c2" })]);

        // One that connects adds no notice, and one that fails says why at its account and here.
        open(&model, "c2", cx);
        tell(
            &model,
            with(waiting("s-c2", "c2"), json!({ "phase": "connected" })),
            cx,
        );
        assert_eq!(notice(&model, cx), None);
        open(&model, "c2", cx);
        let refused = json!({ "phase": "failed", "message": "Claude did not accept the code." });
        tell(&model, with(waiting("s-c2", "c2"), refused), cx);
        let said = "Claude · Second: Claude did not accept the code.";
        assert_eq!(notice(&model, cx).as_deref(), Some(said));
        let ended = model.sign_ins.read_with(cx, |all, _| all.of("c2").cloned());
        assert_eq!(ended.unwrap().phase, Phase::Failed);
        // Another notice of the user's is not taken away.
        open(&model, "c2", cx);
        model
            .nav
            .update(cx, |nav, cx| nav.tell("Something else", cx));
        model
            .sign_ins
            .update(cx, |all, cx| all.cancel("s-c2", cx).detach());
        assert_eq!(notice(&model, cx).as_deref(), Some("Something else"));
    }

    #[gpui_kit::test]
    fn a_code_goes_to_the_sign_in_that_waits_for_it(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        open(&model, "c2", cx);
        let send = |code: &'static str, cx: &mut TestAppContext| {
            let sent = model
                .sign_ins
                .update(cx, |all, cx| all.send_code("s-c2", code, cx));
            cx.run_until_parked();
            cx.foreground_executor().block_test(sent)
        };
        staged.answers("sign_in_code", |_| {
            Err("This code is from another sign-in.".into())
        });
        let refused = Err("This code is from another sign-in.".to_owned());
        assert_eq!(send("abc#other", cx), refused);
        staged.answers("sign_in_code", |_| {
            Ok(with(
                waiting("s-c2", "c2"),
                json!({ "message": "Checking the code…" }),
            ))
        });
        assert_eq!(send("abc#s", cx), Ok(()));
        let asked = staged.asked("sign_in_code").pop().unwrap();
        assert_eq!(asked, json!({ "id": "s-c2", "code": "abc#s" }));
        let shown = model.sign_ins.read_with(cx, |all, _| all.of("c2").cloned());
        assert_eq!(shown.unwrap().message, "Checking the code…");
    }

    #[gpui_kit::test]
    fn one_waiting_from_before_the_window_is_found_again(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        staged.answers("sign_ins", |_| Ok(json!([waiting("before", "c2")])));
        model
            .sign_ins
            .update(cx, |sign_ins, cx| sign_ins.find_again(cx));
        cx.run_until_parked();
        assert!(model.sign_ins.read_with(cx, |all, _| all.waits("c2")));
        assert_eq!(notice(&model, cx), None);
    }

    #[gpui_kit::test]
    fn another_computer_signs_in_through_the_relay(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        let sign_ins = model.sign_ins.clone();
        staged.holds("ask_computer");
        open(&model, "c3", cx);
        let asked = staged.asked("ask_computer").pop().unwrap();
        let args = json!({ "provider": "claude", "connectionId": "c3" });
        assert_eq!(
            (&asked["computer"], &asked["method"]),
            (&json!("lin"), &json!("signIn"))
        );
        assert_eq!(asked["args"], args);
        assert!(sign_ins.read_with(cx, |all, _| all.is_opening("c3")));
        let page = with(waiting("far", "c3"), json!({ "userCode": "ABCD-12345" }));
        staged.reports("ask_computer", page.clone());
        cx.run_until_parked();
        assert!(sign_ins.read_with(cx, |all, _| all.waits("c3") && !all.is_opening("c3")));
        let asks = "Open the sign-in page and enter ABCD-12345 to sign in to Claude.";
        assert_eq!(notice(&model, cx).as_deref(), Some(asks));
        let checking = json!({ "message": "Checking the code…" });
        staged.reports("ask_computer", with(page.clone(), checking));
        cx.run_until_parked();
        let shown = sign_ins.read_with(cx, |all, _| all.of("c3").cloned());
        assert_eq!(shown.unwrap().message, "Checking the code…");
        // Its account is checked by its own computer.
        staged.release(
            "ask_computer",
            Ok(with(page, json!({ "phase": "connected" }))),
        );
        cx.run_until_parked();
        assert!(sign_ins.read_with(cx, |all, _| all.of("c3").is_none()));
        assert_eq!(notice(&model, cx), None);
        assert!(staged.asked("detect_connection").is_empty());

        // Cancelled, the relay is asked to stop the request it runs as.
        open(&model, "c3", cx);
        staged.reports("ask_computer", waiting("again", "c3"));
        cx.run_until_parked();
        let request = staged.asked("ask_computer").pop().unwrap()["id"].clone();
        sign_ins.update(cx, |all, cx| all.cancel("again", cx).detach());
        cx.run_until_parked();
        assert_eq!(staged.asked("cancel_asked"), [json!({ "id": request })]);
        staged.release("ask_computer", Ok("cancelled".into()));
        cx.run_until_parked();
        assert!(sign_ins.read_with(cx, |all, _| all.of("c3").is_none()));

        // One that never showed its page says why.
        open(&model, "c3", cx);
        staged.release("ask_computer", Err("The computer is offline.".into()));
        cx.run_until_parked();
        assert_eq!(
            notice(&model, cx).as_deref(),
            Some("The computer is offline.")
        );
        assert!(!sign_ins.read_with(cx, |all, _| all.is_opening("c3")));
    }

    #[gpui_kit::test]
    fn a_terminal_s_sign_in_is_followed_by_its_account(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        staged.answers("sign_in", |_| Ok(Value::Null));
        let opened = model
            .sign_ins
            .update(cx, |all, cx| all.open(Provider::Gemini, None, cx));
        cx.run_until_parked();
        assert_eq!(cx.foreground_executor().block_test(opened), Ok(()));
        let asks = "Finish signing in through Gemini.";
        assert_eq!(notice(&model, cx).as_deref(), Some(asks));
        staged.answers("detect_providers", |_| {
            Ok(json!([{ "id": "gemini", "installed": true, "auth": "ready" }]))
        });
        cx.executor().advance_clock(EVERY);
        cx.run_until_parked();
        assert_eq!(notice(&model, cx), None);
    }
}
