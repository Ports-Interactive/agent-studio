//! What a run is called where runs are chosen and where they stand side by side (`runLabel` in
//! src/routes/+page.svelte): its model and reasoning, beside the model's mark and its account.
use crate::{
    look::HasLook,
    model::{
        ChatSettings, HasModel,
        names::{PERSISTENT_NAME, reasoning_name, sent_model_name},
    },
    ui::{ModelMark, account_color},
};
use gpui_kit::{App, Hsla, SharedString};

/// The account a run is of, by the color it goes by everywhere.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Account {
    pub name: SharedString,
    pub color: Hsla,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Named {
    /// Its model and how it answers in one line, and each by itself.
    pub label: SharedString,
    pub model: SharedString,
    pub level: SharedString,
    pub mark: ModelMark,
    pub account: Option<Account>,
}

/// A run of `settings`, by the name of the model that answered it where one did.
pub(super) fn named(settings: &ChatSettings, model: Option<SharedString>, cx: &mut App) -> Named {
    let model = model.filter(|name| !name.is_empty());
    let model = model.unwrap_or_else(|| sent_model_name(settings, cx));
    let level = if settings.persists() {
        PERSISTENT_NAME.into()
    } else {
        reasoning_name(&settings.reasoning)
    };
    let fast = settings.fast().then_some("Fast");
    let parts = [Some(&*model), Some(&*level), fast].into_iter().flatten();
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    let how: Vec<&str> = parts.iter().skip(1).copied().collect();
    let look = cx.look();
    let index = cx.model().workspace.read(cx).settings();
    let connection = settings.connection_id.as_deref();
    let account = connection.and_then(|id| index.fleet.account_of(id));
    let account = account.map(|account| {
        let mut colors = index.account_colors.iter();
        let color = colors.find(|color| color.account_id == account.id);
        Account {
            name: account.name.clone(),
            color: account_color(color.map(|color| &*color.color), &look),
        }
    });
    Named {
        label: parts.join(" · ").into(),
        level: how.join(", ").into(),
        model: model.clone(),
        mark: ModelMark::of(settings.provider, &model),
        account,
    }
}
