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
    model::{
        HasModel, Place, Provider,
        accounts::UsageKey,
        clis::Looked,
        settings::{Account, ComputerView, Connection},
    },
    shell::page_width,
    ui::{
        Button, TextStyles, container_width, disclosure, draws, error_banner, icon, made_of,
        measured, scroll_box, sliding_but_for,
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, ElementId, Entity, FocusHandle, IntoElement,
    ParentElement, Pixels, Render, Role, ScrollHandle, SharedString, Styled, Task, Window,
    base::input::{InputEvent, InputState},
    canvas, div, point, px,
};
use std::{collections::HashMap, hash::Hash, time::Duration};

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
    /// How wide the part is that is drawn.
    pub width: Pixels,
}

/// A computer as the page lists it, with its agents.
pub struct Listed {
    pub view: ComputerView,
    pub agents: Vec<OnComputer>,
}

/// An agent on a computer, with each of its accounts there, by its id, and the number of what is known
/// of it (`Accounts::number_of`).
pub struct OnComputer {
    pub provider: Provider,
    pub accounts: Vec<(SharedString, u64)>,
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

    /// What the part `width` wide is drawn from.
    fn frame<'a>(&self, width: Pixels, window: &Window, cx: &'a Context<Self>) -> Frame<'a> {
        Frame {
            standing: Standing::of(cx),
            highlighted: cx.model().nav.read(cx).highlighted.clone(),
            narrow: window.viewport_size().width <= px(1000.),
            rings: rings(self, window),
            width,
        }
    }

    /// The computers with their agents and accounts, as the page has them one under another.
    fn listed(&self, cx: &Context<Self>) -> Vec<Listed> {
        let (standing, accounts) = (Standing::of(cx), cx.model().accounts.read(cx));
        let known = |account: &Account, view: Option<&str>| {
            let own = standing.connections_on(&account.id, view);
            made_of(
                own.iter()
                    .map(|own| accounts.number_of(&own.id))
                    .collect::<Vec<_>>(),
            )
        };
        let computers = standing.computers().into_iter().map(|view| {
            let agents = Provider::ALL.map(|provider| {
                let there = standing.accounts_on(&view.id, provider).into_iter();
                let there = there.map(|own| (own.id.clone(), known(own, Some(&view.id))));
                OnComputer {
                    provider,
                    accounts: there.collect(),
                }
            });
            Listed {
                view,
                agents: agents.into(),
            }
        });
        computers.collect()
    }

    /// A number that stands for what the page itself keeps, and for as much as its parts show of what
    /// changes all the time: the chats beside the settings, the accounts, of which each part says its
    /// own, the replies and the relay.
    fn number(&self, cx: &App) -> u64 {
        let model = cx.model();
        let mut codes: Vec<_> = self
            .codes
            .iter()
            .map(|(id, code)| (id, code.sending, &code.error))
            .collect();
        codes.sort_unstable();
        made_of((
            model.workspace.read(cx).settings().number(),
            model.accounts.read(cx).number_of(""),
            model.link.read(cx).is_paired(),
            model.replies.read(cx).count() > 0,
            (self.busy, self.refreshing, self.bring),
            (self.unassigned_open, self.sync_open),
            codes,
        ))
    }

    /// The part `name` of the page by its `id`, `width` wide, which is moved as it was drawn while the
    /// page scrolls. `of` says what of the accounts it shows.
    pub(super) fn part(
        &self,
        (name, id): (&'static str, ElementId),
        width: Pixels,
        of: impl Hash,
        draw: impl Fn(&Self, &Frame, &Context<Self>) -> AnyElement + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (page, model) = (cx.entity(), cx.model().clone());
        let frame = self.frame(width, window, cx);
        let shown = (frame.highlighted, frame.narrow, frame.rings);
        let of = made_of((self.number(cx), shown, made_of(of)));
        let but_for = [
            page.entity_id(),
            model.workspace.entity_id(),
            model.accounts.entity_id(),
            model.link.entity_id(),
            model.replies.entity_id(),
            model.nav.entity_id(),
            // Nothing here shows the next message, nor what this device keeps by itself.
            model.next.entity_id(),
            model.device.entity_id(),
        ];
        let draw = move |window: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| {
                let frame = page.frame(width, window, cx);
                draw(page, &frame, cx)
            })
        };
        sliding_but_for(name, id, width, (of, &but_for), draw, window, cx)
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
    fn unassigned(&self, frame: &Frame, cx: &Context<Self>) -> AnyElement {
        let accounts = frame.standing.unassigned();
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
        measured("unassigned", card).into_any_element()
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
        draws("connections");
        self.follow_codes(window, cx);
        let look = cx.look();
        let sides = match window.viewport_size().width {
            narrow if narrow <= px(1190.) => px(28.),
            _ => px(40.),
        };
        let (wide, measures) = container_width(&"connections".into(), window, cx);
        let wide = wide.unwrap_or_else(|| page_width(window, cx));
        let width = wide.min(look.page_width) - sides * 2.;
        let computers = self.listed(cx);
        let list = computers.iter().enumerate();
        let list = list.map(|(at, computer)| self.computer(computer, at, width, window, cx));
        let list: Vec<_> = list.collect();
        let none = computers
            .is_empty()
            .then(|| hint("Loading this computer’s connections…", cx));
        let count = computers.len();
        let heading = move |page: &Self, _: &Frame, cx: &Context<Self>| {
            measured("heading", page.heading(count, cx)).into_any_element()
        };
        let place = ("connections/heading", "heading".into());
        let heading = self.part(place, width, count, heading, window, cx);
        let without = Standing::of(cx).unassigned();
        let without: Vec<_> = without.iter().map(|own| own.id.clone()).collect();
        let unassigned = (!without.is_empty()).then(|| {
            let place = ("connections/unassigned", "unassigned".into());
            self.part(place, width, without, Self::unassigned, window, cx)
        });
        let link = cx.model().link.read(cx);
        let synced = made_of((
            (link.synced_at, link.left, link.is_paired()),
            (&link.error, &link.notice),
        ));
        let relay = |page: &Self, frame: &Frame, cx: &Context<Self>| {
            measured("relay", page.relay(frame, cx)).into_any_element()
        };
        let place = ("connections/relay", "relay".into());
        let relay = self.part(place, width, synced, relay, window, cx);
        let error = self.error.clone();
        let content = div()
            .w_full()
            .max_w(look.page_width)
            .mx_auto()
            .px(sides)
            .pt(px(36.))
            .pb(px(32.))
            .children(error.map(|error| {
                let banner = error_banner(error.clone(), None, cx);
                told(banner, "page-error", Role::Alert, &error)
            }))
            .child(heading)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(28.))
                    .children(list)
                    .children(none),
            )
            .children(unassigned)
            .child(relay);
        let content = div().relative().w_full().child(measures).child(content);
        scroll_box("connections")
            .shows_through()
            .track(&self.scroll)
            .flex_1()
            .min_h(px(0.))
            .child(content)
    }
}
