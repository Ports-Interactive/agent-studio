//! What a call that is under way is about to show, in the place of what it then shows.
use crate::{
    chat::{Of, Piece},
    kit::el,
    model::{ActivityStatus, Tool},
    ui::made_of,
    work::timeline::shows_user,
};
use gpui_kit::{IntoElement as _, SharedString};
use serde::Deserialize;

const SENDING: &str = "Sending";

/// What the files a call sends are read from.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Sends {
    files: Vec<String>,
}

/// What it shows, as far as its call tells, and what is done for it. None for a visual, which draws
/// itself while it is written.
fn told(tool: &Tool) -> Option<(SharedString, &'static str)> {
    if tool.operation.as_deref() == Some("generateImage") {
        let asked = tool.facts.iter().find(|fact| fact.label == "Prompt");
        let asked = asked.map(|fact| fact.value.clone());
        return Some((asked.unwrap_or("Picture".into()), "Drawing"));
    }
    if tool.name.ends_with("visualize") {
        return None;
    }
    let sends = tool.input.as_deref().unwrap_or_default();
    let sends: Sends = serde_json::from_str(sends).unwrap_or_default();
    let name = |path: &String| {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        SharedString::from(name.to_owned())
    };
    let named = match &sends.files[..] {
        [] => "Files".into(),
        [one] => name(one),
        all => {
            let is_picture = |path: &String| {
                let kind = path.rsplit('.').next().unwrap_or_default().to_lowercase();
                matches!(kind.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp")
            };
            let (one, more) = match all.iter().all(is_picture) {
                true => ("picture", "pictures"),
                false => ("file", "files"),
            };
            crate::kit::many(all.len(), one, more).into()
        }
    };
    Some((named, SENDING))
}

/// What the call `tool` sends the user, in a few words.
pub fn sending(tool: &Tool) -> Option<SharedString> {
    told(tool)
        .filter(|(_, does)| *does == SENDING && is_coming(tool))
        .map(|(name, _)| name)
}

/// Whether the call `tool` has a card of what it makes, until that is there.
pub fn is_coming(tool: &Tool) -> bool {
    tool.status == ActivityStatus::Running && shows_user(tool) && told(tool).is_some()
}

/// The card of what the call `tool` makes, until it is there.
pub fn coming(of: &Of, tool: &Tool) -> Option<Piece> {
    let (name, does) = told(tool).filter(|_| is_coming(tool))?;
    let key = of.key(format_args!("coming/{}", tool.id));
    let own = key.clone();
    let piece = Piece::new(key, made_of((&name, does)), move |_, _| {
        let card = el("div.card.busy")
            .key(own.clone())
            .role("status")
            .says(format!("{name}, {does}"))
            .child(el("i.light.work"))
            .child(el("b").title(name.clone()).child(name.clone()))
            .child(el("small").child(does));
        card.into_any_element()
    });
    Some(piece.slides())
}
