//! Signing an account in on a computer. That happens in the browser: this says so, takes the code a page
//! may end with, and closes by itself once the account is there.
use super::{
    add::{self, Whose},
    forms::{open_dialog, text_state, trouble},
    standing::{Standing, Status, own_sign_in_blocked},
};
use crate::{
    kit::{self, El, cancel, dialog, dot, el, field, go, icon, soft},
    look::HasLook,
    model::{
        HasModel, Provider,
        sign_ins::{self, Phase, SignIn as Under},
    },
    ui::account_color,
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, IntoElement, Render, SharedString, Task,
    Window, base::input::InputState,
};

const NAME: &str = "sign-in";

pub struct SignIn {
    provider: Provider,
    /// The account; none for the login a CLI has by itself, which becomes an account.
    account: Option<SharedString>,
    computer: SharedString,
    /// Where it signs in, and its connection there, made as it is opened where there is none.
    environment: SharedString,
    connection: Option<SharedString>,
    /// Its page is being opened.
    opens: bool,
    /// The code its page ends with, while it is typed and sent.
    code: Option<Entity<InputState>>,
    sends: bool,
    error: Option<SharedString>,
    /// It was signed in as this opened: signing in once more ends with news of its own.
    was_ready: bool,
}

/// Opens the page of a sign-in in the user's browser.
fn open_page(url: &SharedString, cx: &App) {
    // A sign-in names no other kind of address.
    if url.starts_with("https://") || url.starts_with("http://") {
        cx.open_url(url);
    }
}

fn close(cx: &mut App) {
    kit::shut_dialog(NAME, cx);
}

impl SignIn {
    /// Opens it for the account `account` on the computer `view`, or for the login of the CLI of
    /// `provider` there.
    pub fn open(
        provider: Provider,
        account: Option<SharedString>,
        view: &SharedString,
        window: &mut Window,
        cx: &mut App,
    ) {
        let standing = Standing::of(cx);
        let Some(computer) = standing.computer(view) else {
            return;
        };
        let connection = account.as_ref().and_then(|account| {
            standing
                .connections_on(account, Some(view))
                .first()
                .copied()
        });
        let environment = match connection {
            Some(own) => own.environment_id.clone(),
            None => match standing.environment_for(view) {
                Some(place) => place.id.clone(),
                None => return,
            },
        };
        let was_ready = connection.is_some_and(|own| standing.status(own) == Status::Connected);
        let connection = connection.map(|own| own.id.clone());
        let model = cx.model().clone();
        let view = cx.new(|cx| {
            cx.observe(&model.sign_ins, |own: &mut Self, _, cx| own.follow(cx))
                .detach();
            cx.observe(&model.accounts, |own: &mut Self, _, cx| own.follow(cx))
                .detach();
            Self {
                provider,
                account,
                computer: computer.name.clone(),
                environment,
                connection,
                opens: false,
                code: None,
                sends: false,
                error: None,
                was_ready,
            }
        });
        open_dialog(NAME, view, window, cx);
    }

    /// Opens it for `connection`, on its computer.
    pub fn of(connection: &str, window: &mut Window, cx: &mut App) {
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        let Some((own, account)) = fleet
            .connection(connection)
            .zip(fleet.account_of(connection))
        else {
            return;
        };
        let place = fleet.environment(&own.environment_id);
        let Some(view) = place.map(|place| place.view_id().clone()) else {
            return;
        };
        let (provider, account) = (account.provider, account.id.clone());
        Self::open(provider, Some(account), &view, window, cx);
    }

    fn key(&self) -> SharedString {
        sign_ins::key(self.provider, self.connection.as_ref())
    }

    /// The sign-in that is under way, or how the last one ended.
    fn under(&self, cx: &App) -> Option<Under> {
        cx.model().sign_ins.read(cx).of(&self.key()).cloned()
    }

    fn is_ready(&self, cx: &App) -> bool {
        let standing = Standing::of(cx);
        match &self.connection {
            Some(connection) => {
                let own = standing.fleet.connection(connection);
                own.is_some_and(|own| standing.status(own) == Status::Connected)
            }
            None => {
                let own = standing.own_login(self.provider);
                self.account.is_none() && own.is_some_and(|own| own.auth == "ready")
            }
        }
    }

    fn name(&self, cx: &App) -> SharedString {
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        let account = self.account.as_ref().and_then(|id| fleet.account(id));
        account.map_or_else(
            || format!("{} CLI login", self.provider.name()).into(),
            |account| account.name.clone(),
        )
    }

    /// Something was told of the sign-ins or the accounts: it closes once the account is there.
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let connected = self
            .under(cx)
            .is_some_and(|under| under.phase == Phase::Connected);
        if self.is_ready(cx) && (!self.was_ready || connected) {
            let says = format!("{} is signed in on {}.", self.name(cx), self.computer);
            close(cx);
            kit::tell(says, cx);
        }
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        if self.opens {
            return;
        }
        (self.opens, self.error) = (true, None);
        cx.notify();
        let made: Task<Result<Option<SharedString>, String>> =
            match (&self.connection, &self.account) {
                (None, Some(account)) => {
                    let whose = Whose::Known(account.clone());
                    let made = add::connect(self.provider, whose, &self.environment, cx);
                    cx.spawn(async move |_, _| made.await.map(Some))
                }
                (connection, _) => Task::ready(Ok(connection.clone())),
            };
        let provider = self.provider;
        cx.spawn(async move |own, cx| {
            let opened = async {
                let connection = made.await?;
                let opens = own.update(cx, |own, cx| {
                    own.connection.clone_from(&connection);
                    let sign_ins = cx.model().sign_ins.clone();
                    // One that borrows its account's login of Windows has nothing to sign in to.
                    let lends = connection.as_ref().is_some_and(|id| {
                        let fleet = &cx.model().workspace.read(cx).settings().fleet;
                        fleet
                            .connection(id)
                            .is_some_and(|own| fleet.lending(own).is_some())
                    });
                    match lends {
                        true => Task::ready(Ok(())),
                        false => sign_ins.update(cx, |all, cx| all.open(provider, connection, cx)),
                    }
                });
                opens.map_err(|error| error.to_string())?.await
            };
            let opened = opened.await;
            let _ = own.update(cx, |own, cx| {
                own.opens = false;
                own.error = opened.err().map(Into::into);
                own.follow(cx);
            });
        })
        .detach();
    }

    fn type_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.code.take().is_none() {
            let field = text_state("", "Code from the page", Self::send_code, window, cx);
            field.update(cx, |field, cx| field.focus(window, cx));
            self.code = Some(field);
        }
        cx.notify();
    }

    /// Sends the code that was typed to the CLI that waits for it (`submitCode`).
    fn send_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(field), Some(under)) = (self.code.clone(), self.under(cx)) else {
            return;
        };
        let typed = field.read(cx).value().trim().to_owned();
        if typed.is_empty() || self.sends {
            return;
        }
        (self.sends, self.error) = (true, None);
        let sign_ins = cx.model().sign_ins.clone();
        let sent = sign_ins.update(cx, |all, cx| all.send_code(&under.id, &typed, cx));
        cx.spawn_in(window, async move |own, cx| {
            let sent = sent.await;
            let _ = own.update_in(cx, |own, window, cx| {
                own.sends = false;
                match sent {
                    Ok(()) => field.update(cx, |field, cx| field.set_value("", window, cx)),
                    Err(error) => own.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(under) = self.under(cx).filter(|under| under.phase == Phase::Waiting) {
            let sign_ins = cx.model().sign_ins.clone();
            sign_ins
                .update(cx, |all, cx| all.cancel(&under.id, cx))
                .detach();
        }
        close(cx);
    }

    /// What it says while it waits for the browser.
    fn waits(&self, under: &Under, cx: &mut Context<Self>) -> Vec<El> {
        let mut said = vec![
            el("p.does")
                .child(el("i.light.work"))
                .child(el("span").child("Finish in your browser. This closes by itself.")),
        ];
        if let Some(code) = under.user_code.clone() {
            let copied = code.clone();
            let copy = soft("Copy").key("sign-in/copy").press(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
                kit::tell("Copied.", cx);
            });
            said.push(el("p").child("The page asks for this code."));
            said.push(el("code.key").child(code));
            said.push(el("div.acts").child(copy));
        }
        let own = cx.weak_entity();
        let again = under.url.clone().map(|url| {
            el("button.quiet")
                .key("sign-in/page")
                .child("Open the page again")
                .press(move |_, _, cx| open_page(&url, cx))
        });
        let asks_code = (under.code && !under.code_expected).then(|| {
            el("button.quiet")
                .key("sign-in/has-code")
                .child("The page shows a code?")
                .press(move |_, window, cx| {
                    let _ = own.update(cx, |own, cx| own.type_code(window, cx));
                })
        });
        said.push(el("div.acts").children(again).children(asks_code));
        if let Some(code) = &self.code {
            let own = cx.weak_entity();
            let empty = code.read(cx).value().trim().is_empty();
            let send = go(if self.sends { "Sends…" } else { "Send" })
                .key("sign-in/send")
                .disabled(empty || self.sends)
                .press(move |_, window, cx| {
                    let _ = own.update(cx, |own, cx| own.send_code(window, cx));
                });
            said.push(field(code, "Code from the sign-in page").key("sign-in/code"));
            said.push(el("div.acts").child(send));
        }
        said
    }

    /// Why it cannot be opened now.
    fn blocked(&self, cx: &App) -> Option<String> {
        let standing = Standing::of(cx);
        match self
            .connection
            .as_ref()
            .and_then(|id| standing.fleet.connection(id))
        {
            Some(own) => standing.sign_in_blocked(own, self.provider),
            None if standing.is_here(&self.environment) => {
                own_sign_in_blocked(standing.own_login(self.provider), self.provider)
            }
            None => None,
        }
    }
}

/// Where the page of an agent's sign-in is.
fn page_of(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "claude.ai",
        Provider::Codex => "chatgpt.com",
        Provider::Gemini => "Google",
    }
}

impl Render for SignIn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let under = self.under(cx);
        let waiting = under
            .as_ref()
            .filter(|under| under.phase == Phase::Waiting)
            .cloned();
        // The field shows at once where its page always ends with a code.
        if waiting
            .as_ref()
            .is_some_and(|under| under.code && under.code_expected)
            && self.code.is_none()
        {
            self.code = Some(text_state(
                "",
                "Code from the page",
                Self::send_code,
                window,
                cx,
            ));
        }
        let look = cx.look();
        let settings = cx.model().workspace.read(cx).settings();
        let color = self
            .account
            .as_ref()
            .and_then(|id| settings.account_color(id));
        let who = el("div.who-line")
            .child(dot(account_color(color, &look), Some(11.)))
            .child(el("b").child(self.name(cx)))
            .child(el("small").child(self.provider.name()));
        let opening = self.opens || cx.model().sign_ins.read(cx).is_opening(&self.key());
        let own = cx.weak_entity();
        let leaves = move |_: &mut Window, cx: &mut App| {
            let _ = own.update(cx, |own, cx| own.cancel(cx));
        };
        let shell = dialog(NAME, format!("Sign in on {}", self.computer))
            .size("small")
            .on_close(|_, cx| close(cx))
            .child(who);
        let error = self.error.as_ref().map(trouble);
        if let Some(under) = waiting {
            return shell
                .children(self.waits(&under, cx))
                .children(error)
                .foot(cancel("Cancel", leaves).key("sign-in/cancel"))
                .draw(window, cx);
        }
        let ended = under.filter(|under| {
            matches!(under.phase, Phase::Failed | Phase::Expired) && !under.message.is_empty()
        });
        let ended = ended
            .filter(|_| error.is_none())
            .map(|under| trouble(&under.message));
        let blocked = self.blocked(cx);
        let standing = Standing::of(cx);
        // Which login to sign in with inside a distribution, where the account is one on Windows.
        let same = self
            .connection
            .as_ref()
            .and_then(|id| standing.fleet.connection(id));
        let same = same.and_then(|own| standing.login_on_windows(own));
        let says = match same {
            Some(login) => format!(
                "Your browser opens {}. Sign in there as {login}.",
                page_of(self.provider)
            ),
            None => format!(
                "Your browser opens {}. Sign in there with this account.",
                page_of(self.provider)
            ),
        };
        let own = cx.weak_entity();
        let opens = el("button.go")
            .key("sign-in/open")
            .disabled(opening || blocked.is_some())
            .child(icon("external-link", 14.))
            .child(if opening {
                "Opens…"
            } else {
                "Open the sign-in page"
            })
            .press(move |_, _, cx| {
                let _ = own.update(cx, |own, cx| own.begin(cx));
            });
        shell
            .child(el("p").child(says))
            .children(blocked.map(|why| el("p.error").child(why)))
            .children(ended)
            .children(error)
            .foot(cancel("Cancel", |_, cx| close(cx)))
            .foot(opens)
            .draw(window, cx)
    }
}
