//! The page itself (FleetManager.svelte): the computers, the accounts that are on none of them, and
//! the relay that joins them; and what goes on only while it shows, the accounts' usage and the
//! state of WSL looked at again.
use super::{
    account::rings,
    computer_dialog::ComputerDialog,
    manage::ManageAccount,
    marks::{hint, read, titled, told},
    pair::PairDialog,
    standing::Standing,
};
use crate::{
    look::HasLook,
    model::{HasModel, Place, Provider, accounts::UsageKey, clis::Looked, settings::Connection},
    ui::{Button, TextStyles, disclosure, error_banner, icon, measured, scroll_box},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, IntoElement,
    ParentElement, Pixels, Render, Role, ScrollHandle, SharedString, Styled, Task, Window,
    base::input::{InputEvent, InputState},
    canvas, div, point, px,
};
use std::{collections::HashMap, time::Duration};

/// How often WSL is asked what runs, and the accounts' usage is read, while the page shows.
const WSL: Duration = Duration::from_secs(15);
const USAGE: Duration = Duration::from_secs(60);

/// What a frame of the page is drawn from.
pub struct Frame<'a> {
    pub standing: Standing<'a>,
    /// The connection the page was opened for.
    pub highlighted: Option<SharedString>,
    /// The window is too narrow for an account's usage to stand beside what can be done about it.
    pub narrow: bool,
    /// The card of that connection's account shows that it has the keyboard.
    pub rings: bool,
}

/// A code from a sign-in page, while it is typed and sent.
pub struct Code {
    pub field: Entity<InputState>,
    pub sending: bool,
    pub error: Option<SharedString>,
}

pub struct ConnectionsPage {
    scroll: ScrollHandle,
    /// The account the page was opened for is still to be brought into view.
    bring: bool,
    /// That account's card, and its sign-in, which gets the keyboard where there is one.
    pub(super) card: FocusHandle,
    pub(super) opens: FocusHandle,
    /// Why what was asked for on the page itself failed.
    pub(super) error: Option<SharedString>,
    pub(super) busy: bool,
    refreshing: bool,
    /// By sign-in: the field for its code shows once a page that ends with one was opened, or on
    /// request.
    pub(super) codes: HashMap<SharedString, Code>,
    unassigned_open: bool,
    pub(super) sync_open: bool,
    /// The accounts whose usage was read last.
    read: Vec<UsageKey>,
    /// The page is what the window shows.
    shows: bool,
    _polls: [Task<()>; 2],
}

impl ConnectionsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        // Accounts that became ready, here or elsewhere, are read at once.
        cx.observe(&model.accounts, |page, _, cx| page.read_new(cx))
            .detach();
        cx.subscribe(&model.clis, |page, _, _: &Looked, cx| {
            page.read_usage(false, cx);
        })
        .detach();
        cx.observe_in(&model.nav, window, |page, nav, _, cx| {
            let shows = *nav.read(cx).place() == Place::Connections;
            let was = std::mem::replace(&mut page.shows, shows);
            if shows && nav.read(cx).highlighted.is_some() && !was {
                page.bring = true;
            }
            if shows && !was {
                page.read_usage(false, cx);
            }
            if !shows {
                page.leave(cx);
            }
        })
        .detach();
        let every = |time: Duration, act: fn(&mut Self, &mut Context<Self>)| {
            cx.spawn(async move |page, cx| {
                loop {
                    cx.background_executor().timer(time).await;
                    let done = page.update(cx, |page: &mut Self, cx| {
                        if page.shows && cx.model().rounds.read(cx).is_seen() {
                            act(page, cx);
                        }
                    });
                    if done.is_err() {
                        break;
                    }
                }
            })
        };
        let polls = [
            every(WSL, |_, cx| {
                let clis = cx.model().clis.clone();
                clis.update(cx, |clis, cx| drop(clis.find_distributions(cx)));
            }),
            every(USAGE, |page, cx| page.read_usage(false, cx)),
        ];
        let mut page = Self {
            scroll: ScrollHandle::new(),
            bring: model.nav.read(cx).highlighted.is_some(),
            card: cx.focus_handle(),
            opens: cx.focus_handle(),
            error: None,
            busy: false,
            refreshing: false,
            codes: HashMap::new(),
            unassigned_open: false,
            sync_open: false,
            read: Vec::new(),
            shows: true,
            _polls: polls,
        };
        page.read_new(cx);
        page
    }

    /// The window shows something else: the account the page was opened for is no longer marked.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.read.clear();
        self.codes.clear();
        self.error = None;
        let nav = cx.model().nav.clone();
        if nav.read(cx).highlighted.is_some() {
            nav.update(cx, |nav, cx| {
                nav.highlighted = None;
                cx.notify();
            });
        }
    }

    /// The accounts whose usage can be read (`accountUsageTargets`): those signed in, on computers
    /// that can be asked.
    fn readable(cx: &App) -> Vec<UsageKey> {
        let model = cx.model();
        let accounts = model.accounts.read(cx);
        let fleet = &model.workspace.read(cx).settings().fleet;
        let key = |connection: &Connection| {
            let account = fleet.account(&connection.account_id)?;
            let id = connection.id.clone();
            accounts
                .can_ask(account.provider, Some(&id), cx)
                .then(|| UsageKey {
                    provider: account.provider,
                    connection: Some(id),
                    ..UsageKey::default()
                })
        };
        fleet.connections.iter().filter_map(key).collect()
    }

    /// Reads them all once there are others than were read last.
    fn read_new(&mut self, cx: &mut Context<Self>) {
        if self.shows && Self::readable(cx) != self.read {
            self.read_usage(false, cx);
        }
    }

    /// Reads the usage of every account that can be asked. `force` reads past what its computer
    /// keeps.
    fn read_usage(&mut self, force: bool, cx: &mut Context<Self>) {
        if !self.shows {
            return;
        }
        self.read = Self::readable(cx);
        let accounts = cx.model().accounts.clone();
        for key in &self.read {
            accounts.update(cx, |accounts, cx| accounts.read_usage(key, force, cx));
        }
    }

    /// Runs one thing asked for on the page at a time, and says why it failed.
    pub(super) fn act(
        &mut self,
        work: impl Future<Output = Result<(), String>> + 'static,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.spawn(async move |page, cx| {
            let done = work.await;
            let _ = page.update(cx, |page, cx| {
                page.busy = false;
                page.error = done.err().map(Into::into);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Refresh connections: a look at everything, then the usage of every account anew.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let clis = cx.model().clis.clone();
        let look = clis.update(cx, |clis, cx| clis.refreshed(cx));
        self.refreshing = true;
        let page = cx.weak_entity();
        let app = cx.to_async();
        self.act(
            async move {
                look.await;
                let mut app = app;
                let _ = page.update(&mut app, |page, cx| {
                    page.refreshing = false;
                    page.read_usage(true, cx);
                });
                Ok(())
            },
            cx,
        );
    }

    /// Opens the sign-in of `connection`, or of the CLI's own login. No other sign-in, nor anything
    /// else done here, holds it back.
    pub(super) fn sign_in(
        &mut self,
        provider: Provider,
        connection: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        let sign_ins = cx.model().sign_ins.clone();
        let opened = sign_ins.update(cx, |all, cx| all.open(provider, connection, cx));
        self.report(opened, cx);
    }

    pub(super) fn cancel_sign_in(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        self.codes.remove(id);
        let sign_ins = cx.model().sign_ins.clone();
        let cancelled = sign_ins.update(cx, |all, cx| all.cancel(id, cx));
        self.report(cancelled, cx);
    }

    /// Says atop the page why `work` failed.
    fn report(&self, work: Task<Result<(), String>>, cx: &mut Context<Self>) {
        cx.spawn(async move |page, cx| {
            if let Err(error) = work.await {
                let _ = page.update(cx, |page, cx| {
                    page.error = Some(error.into());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Shows the field for the code the page of the sign-in `id` ends with.
    pub(super) fn show_code(
        &mut self,
        id: &SharedString,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hold_code(id, window, cx);
        if focus && let Some(code) = self.codes.get(id) {
            let field = code.field.clone();
            field.update(cx, |field, cx| field.focus(window, cx));
        }
        cx.notify();
    }

    fn hold_code(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.codes.contains_key(id) {
            return;
        }
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Paste the code"));
        let of = id.clone();
        cx.subscribe_in(
            &field,
            window,
            move |page, _, told: &InputEvent, window, cx| match told {
                InputEvent::PressEnter { .. } => page.send_code(&of, window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )
        .detach();
        let code = Code {
            field,
            sending: false,
            error: None,
        };
        self.codes.insert(id.clone(), code);
    }

    /// Sends the code that was typed to the CLI that waits for it (`submitCode`).
    pub(super) fn send_code(
        &mut self,
        id: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(code) = self.codes.get_mut(id) else {
            return;
        };
        let typed = code.field.read(cx).value();
        let typed = typed.trim();
        if typed.is_empty() || code.sending {
            return;
        }
        (code.sending, code.error) = (true, None);
        let sign_ins = cx.model().sign_ins.clone();
        let sent = sign_ins.update(cx, |all, cx| all.send_code(id, typed, cx));
        let id = id.clone();
        cx.spawn_in(window, async move |page, cx| {
            let sent = sent.await;
            let _ = page.update_in(cx, |page, window, cx| {
                let Some(code) = page.codes.get_mut(&id) else {
                    return;
                };
                code.sending = false;
                match sent {
                    Ok(()) => {
                        let field = code.field.clone();
                        field.update(cx, |field, cx| field.set_value("", window, cx));
                    }
                    Err(error) => code.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Codes are kept only for sign-ins that wait, whose field shows at once where their page always
    /// ends with one.
    fn follow_codes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = cx.model().sign_ins.read(cx).waiting();
        let waiting: HashMap<_, _> = waiting
            .map(|sign_in| (sign_in.id.clone(), sign_in.code && sign_in.code_expected))
            .collect();
        self.codes.retain(|id, _| waiting.contains_key(id));
        for (id, _) in waiting.iter().filter(|(_, expected)| **expected) {
            self.hold_code(id, window, cx);
        }
    }

    pub(super) fn manage(
        &mut self,
        account: &SharedString,
        view: Option<&SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (account, view) = (account.clone(), view.cloned());
        ManageAccount::open(account, view, window, cx);
    }

    /// Where the card of the account the page was opened for lies, which is brought to the middle of
    /// the page once, with the keyboard on its sign-in.
    pub(super) fn bring_into_view(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let page = cx.weak_entity();
        self.bring.then(|| {
            canvas(
                move |card, window, cx| {
                    window.defer(cx, move |window, cx| {
                        let _ = page.update(cx, |page, cx| page.bring_to_middle(card, window, cx));
                    });
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
        })
    }

    fn bring_to_middle(
        &mut self,
        card: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !std::mem::replace(&mut self.bring, false) {
            return;
        }
        let shown = self.scroll.bounds();
        let past = card.center().y - shown.center().y;
        let most = self.scroll.max_offset().y;
        let offset = (self.scroll.offset().y - past).clamp(-most, px(0.));
        self.scroll.set_offset(point(px(0.), offset));
        let highlighted = cx.model().nav.read(cx).highlighted.clone();
        let standing = Standing::of(cx);
        let connection = highlighted.and_then(|id| standing.fleet.connection(&id));
        let account = connection.and_then(|own| standing.fleet.account(&own.account_id));
        let opens = connection.zip(account).is_some_and(|(own, account)| {
            standing.signs_in(own, account.provider)
                && standing.sign_in_blocked(own, account.provider).is_none()
                && !cx.model().sign_ins.read(cx).waits(&own.id)
        });
        match opens {
            true => self.opens.focus(window, cx),
            false => self.card.focus(window, cx),
        }
        cx.notify();
    }

    fn heading(&self, computers: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let count = match computers {
            1 => "1 computer".to_owned(),
            count => format!("{count} computers"),
        };
        let title = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(measured(
                "title",
                div()
                    .text_size(look.text_md)
                    .leading(look.leading_tight)
                    .weight(600.)
                    .letter_spacing(look.tracking_tight, &look)
                    .child(titled("Your computers", 2)),
            ))
            .child(measured(
                "count",
                div()
                    .px(px(9.))
                    .py(px(1.))
                    .border_1()
                    .border_color(look.border_strong)
                    .rounded(look.radius_full)
                    .sized(look.text_xs, &look)
                    .weight(500.)
                    .text_color(look.text_muted)
                    .whitespace_nowrap()
                    .child(read(count)),
            ));
        let refresh = Button::new("refresh-connections", "Refresh connections")
            .leading(icon("refresh-cw", 15.).spins(self.refreshing))
            .disabled(self.busy)
            .on_click(cx.listener(|page, _, _, cx| page.refresh(cx)));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(14.))
            .mb(px(18.))
            .child(title)
            .child(refresh)
    }

    /// The accounts on none of the user's computers (`.unassigned-accounts`).
    fn unassigned(&self, frame: &Frame, cx: &Context<Self>) -> Option<AnyElement> {
        let accounts = frame.standing.unassigned();
        if accounts.is_empty() {
            return None;
        }
        let look = cx.look();
        let count = accounts.len();
        let open = self.unassigned_open;
        let cards: Vec<_> = accounts
            .iter()
            .filter(|_| open)
            .map(|account| self.account(frame, account, None, false, cx))
            .collect();
        let toggle = cx.processor(|page: &mut Self, open, _, cx| {
            page.unassigned_open = open;
            cx.notify();
        });
        let label = format!("Accounts without a computer {count}");
        let list = disclosure("unassigned-accounts", label, open)
            .heading(move |heading, cx| {
                let look = cx.look();
                div()
                    .w_full()
                    .flex()
                    .sized(look.text_sm, &look)
                    .weight(500.)
                    .text_color(look.text_secondary)
                    .child(heading.triangle(look.text_sm, look.text_secondary, &look))
                    .child("Accounts without a computer")
                    .child(
                        div()
                            .ml(px(9.))
                            .text_color(look.text_muted)
                            .child(count.to_string()),
                    )
            })
            .content(move |_, _| div().children(cards))
            .on_change(toggle);
        let card = div()
            .mt(px(24.))
            .px(px(16.))
            .py(px(14.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .bg(look.surface_1)
            .child(list);
        Some(measured("unassigned", card).into_any_element())
    }

    pub(super) fn open_computer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        ComputerDialog::open(window, cx);
    }

    pub(super) fn open_pairing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        PairDialog::open(window, cx);
    }
}

impl Render for ConnectionsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_codes(window, cx);
        let look = cx.look();
        let wide = window.viewport_size().width;
        let sides = if wide <= px(1190.) { 28. } else { 40. };
        let frame = Frame {
            standing: Standing::of(cx),
            highlighted: cx.model().nav.read(cx).highlighted.clone(),
            narrow: wide <= px(1000.),
            rings: rings(self, window),
        };
        let computers = frame.standing.computers();
        let list: Vec<_> = computers
            .iter()
            .enumerate()
            .map(|(at, computer)| self.computer(&frame, computer, at, cx))
            .collect();
        let none = computers
            .is_empty()
            .then(|| hint("Loading this computer’s connections…", cx));
        let heading = self.heading(computers.len(), cx);
        let unassigned = self.unassigned(&frame, cx);
        let relay = self.relay(&frame, cx);
        let error = self.error.clone();
        let content = div()
            .w_full()
            .max_w(look.page_width)
            .mx_auto()
            .px(px(sides))
            .pt(px(36.))
            .pb(px(32.))
            .children(error.map(|error| {
                let banner = error_banner(error.clone(), None, cx);
                told(banner, "page-error", Role::Alert, &error)
            }))
            .child(measured("heading", heading))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(28.))
                    .children(list)
                    .children(none),
            )
            .children(unassigned)
            .child(measured("relay", relay));
        scroll_box("connections")
            .shows_through()
            .track(&self.scroll)
            .flex_1()
            .min_h(px(0.))
            .child(content)
    }
}
