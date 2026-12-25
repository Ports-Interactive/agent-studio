//! The phones and browsers signed in to the relay, which it alone knows of, and whether they are told of
//! chats (relay/devices.ts). An earlier relay has nothing of either.
use crate::{client::Client, format::Millis, kit::El, kit::icon};
use futures::{FutureExt as _, future::BoxFuture};
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Device {
    #[serde(default)]
    pub kind: SharedString,
    #[serde(default)]
    pub name: SharedString,
    /// When it last asked the relay for something.
    #[serde(default)]
    pub seen: Millis,
    /// Whether it takes alerts, as its user chose there.
    #[serde(default)]
    pub alerts: bool,
}

impl Device {
    pub fn icon(&self) -> El {
        let name = match self.kind.as_ref() {
            "phone" | "tablet" => "smartphone",
            _ => "globe",
        };
        icon(name, 16.)
    }
}

/// When something was here last: Online, 12 min ago, Yesterday, 4 days ago.
pub fn last_here(seen: Millis, now: Millis) -> String {
    match crate::panel::ago(seen, now) {
        ago if ago == "Now" => "Online".into(),
        ago if ago == "Yesterday" => ago,
        ago => format!("{ago} ago"),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Devices {
    /// Whether those that take alerts are told of chats now.
    #[serde(default)]
    pub alerts: bool,
    #[serde(default)]
    pub devices: Vec<Device>,
}

#[derive(Deserialize)]
struct Answered {
    status: u16,
    #[serde(default)]
    body: Value,
}

fn ask(client: &Client, asked: Value) -> BoxFuture<'static, Result<Option<Devices>, String>> {
    let answer = client.call::<Answered>("relay_request", asked);
    async move {
        let Answered { status, body } = answer.await?;
        match status {
            200 => Ok(serde_json::from_value(body).ok()),
            404 => Ok(None),
            _ => Err(body["error"]
                .as_str()
                .unwrap_or("The relay did not answer.")
                .to_owned()),
        }
    }
    .boxed()
}

pub fn read(client: &Client) -> BoxFuture<'static, Result<Option<Devices>, String>> {
    ask(client, json!({ "method": "GET", "path": "v1/devices" }))
}

/// Has every device that takes alerts told of chats, or none.
pub fn tell(client: &Client, on: bool) -> BoxFuture<'static, Result<Option<Devices>, String>> {
    let body = json!({ "on": on });
    ask(
        client,
        json!({ "method": "PUT", "path": "v1/devices/alerts", "body": body }),
    )
}
