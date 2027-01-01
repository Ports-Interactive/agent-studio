//! What the window holds of the app, for every screen to show and none to own: the chats and the
//! workspace's settings, the replies that run, the accounts and what they answer. Screens read it
//! here and ask for changes here, and all of it reaches the app through its one interface API
//! (client.rs), so a second interface could stand beside this one over the same chats.
//!
//! `cx.model()` is it, from anywhere. What an element reads of an entity while it is drawn is drawn
//! again as that changes, so no screen has to be told.
pub mod account_colors;
pub mod accounts;
pub mod background;
pub mod balance;
pub mod chat;
pub mod cli_updates;
pub mod clis;
pub mod clock;
pub mod computer;
pub mod cut_off;
pub mod device;
pub mod events;
pub mod fleet;
pub mod folder_icons;
pub mod limits;
pub mod link;
pub mod live_usage;
pub mod message;
pub mod names;
pub mod naming;
pub mod nav;
pub mod next;
pub mod places;
pub mod read;
pub mod recall;
pub mod replies;
pub mod reservations;
pub mod resources;
pub mod rounds;
#[cfg(test)]
mod saved_tests;
pub mod settings;
pub mod sign_ins;
pub mod sources;
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub mod staged;
pub mod started;
#[cfg(test)]
mod tests;
pub mod workspace;

pub use accounts::Accounts;
pub use background::Background;
pub use chat::{Chat, Reading, Row, Said, Stamp, Within, WorkingAgent, asks_the_user};
pub use cli_updates::CliUpdates;
pub use clis::Clis;
pub use clock::Clock;
pub use computer::Computer;
pub use device::Device;
pub use events::{Event, FileKind, file_kind};
pub use link::{Link, Pairing};
pub use message::*;
pub use nav::{Awaited, Came, How, Nav, Place, STANDS, Stop, Tab, Ways, Went};
pub use next::{Flow, Next, Picked, Scratch, Start, WentToNew};
pub use places::folder_name;
pub use replies::{Letter, Replies, ReplyTold, Sent, user_message};
pub use reservations::Reservations;
pub use resources::Resources;
pub use rounds::Rounds;
pub use sign_ins::SignIns;
pub use sources::Sources;
pub use workspace::{Phase, Told, Workspace, new_id};

use crate::{
    client::Client,
    format::Millis,
    frame::Frame,
    workflows::{Flows, Parts},
};
use gpui_kit::{App, Entity, Global};
use std::collections::BTreeMap;

/// Everything the screens share, for the app's life, whichever window shows it.
#[derive(Clone)]
pub struct Model {
    pub client: Client,
    pub workspace: Entity<Workspace>,
    pub replies: Entity<Replies>,
    pub accounts: Entity<Accounts>,
    pub background: Entity<Background>,
    pub cli_updates: Entity<CliUpdates>,
    pub clis: Entity<Clis>,
    pub sign_ins: Entity<SignIns>,
    pub link: Entity<Link>,
    pub nav: Entity<Nav>,
    pub next: Entity<Next>,
    pub rounds: Entity<Rounds>,
    pub reservations: Entity<Reservations>,
    /// Whether PowerShell starts on this computer, and a restart of it on its way.
    pub computer: Entity<Computer>,
    pub resources: Entity<Resources>,
    pub sources: Entity<Sources>,
    pub clock: Entity<Clock>,
    pub device: Entity<Device>,
    /// What stands where in the window.
    pub frame: Entity<Frame>,
    /// The workflows and their runs.
    pub flows: Entity<Flows>,
}

impl Global for Model {}

impl Model {
    /// What stands behind `client`, whose chats are not read yet (`Workspace::open`). `kept` is what
    /// this device keeps of its interface.
    pub fn new(client: Client, kept: BTreeMap<String, String>, cx: &mut App) -> Self {
        let clock = Clock::new(cx);
        Self::over(client, clock, kept, cx)
    }

    fn over(
        client: Client,
        clock: Entity<Clock>,
        kept: BTreeMap<String, String>,
        cx: &mut App,
    ) -> Self {
        let workspace = Workspace::new(&client, cx);
        let device = Device::new(&client, kept, cx);
        let accounts = Accounts::new(&client, &workspace, &device, cx);
        let nav = Nav::new(Place::default(), cx);
        let replies = Replies::new(&client, &workspace, cx);
        let next = Next::new(&workspace, &accounts, &nav, cx);
        let link = Link::new(&client, &workspace, cx);
        let clis = Clis::new(&client, &workspace, &accounts, cx);
        let signing_in = sign_ins::Parts {
            workspace: workspace.clone(),
            accounts: accounts.clone(),
            clis: clis.clone(),
            nav: nav.clone(),
        };
        let sign_ins = SignIns::new(&client, signing_in, cx);
        let looked_after = rounds::Parts {
            workspace: workspace.clone(),
            replies: replies.clone(),
            accounts: accounts.clone(),
            clis: clis.clone(),
            sign_ins: sign_ins.clone(),
            link: link.clone(),
            nav: nav.clone(),
            next: next.clone(),
        };
        let flows = Parts {
            client: client.clone(),
            workspace: workspace.clone(),
            nav: nav.clone(),
            device: device.clone(),
        };
        Self {
            frame: Frame::new(&nav, &workspace, &next, &device, cx),
            flows: Flows::new(flows, cx),
            background: Background::new(&client, &workspace, &accounts, cx),
            rounds: Rounds::new(looked_after, cx),
            sources: Sources::new(&client, &workspace, &next, &nav, &replies, cx),
            replies,
            next,
            link,
            cli_updates: CliUpdates::new(&client, &accounts, cx),
            accounts,
            clis,
            sign_ins,
            nav,
            reservations: Reservations::new(&client, cx),
            computer: Computer::new(&client, cx),
            resources: Resources::new(&client, cx),
            device,
            clock,
            workspace,
            client,
        }
    }
}

pub trait HasModel {
    fn model(&self) -> &Model;
    /// The time now, for what is being drawn: it is drawn again each second while it is on screen.
    fn clock(&mut self) -> Millis;
    /// The time now, for what is worked out rather than drawn: whoever asks is not drawn again for it.
    fn now(&self) -> Millis;
}

impl HasModel for App {
    fn model(&self) -> &Model {
        self.global::<Model>()
    }

    fn clock(&mut self) -> Millis {
        let clock = self.model().clock.clone();
        Clock::read(&clock, self)
    }

    fn now(&self) -> Millis {
        clock::now(self)
    }
}
