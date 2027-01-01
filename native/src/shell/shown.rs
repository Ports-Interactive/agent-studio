//! What the window shows beside its sidebar: its title over the card of a chat or of a page. One gives
//! way to the next only once that can be seen as it will be: a chat that is still read and a page whose
//! first answers are on their way have what was there before stand until they came, as a browser leaves
//! a page until the next one has something to paint. Nobody sees a place empty, or its parts come one
//! after another. What stands is the last frame of its card, which nothing draws again, and of the side
//! panel beside it: all else in the window goes by the next place already, so a press there would be that
//! one's.
use crate::{
    chat::{self, ChatPage},
    kit::{El, el, ib, icon, soft},
    look::HasLook,
    model::{Chat, HasModel, Phase as Opened, Place, Reading, STANDS},
    motion::entering,
    now, panel, screens, settings, sidebar,
    ui::{TextStyles as _, faded, layered, measured},
    usage, workflows, worktrees,
};
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement, ParentElement, Render, SharedString, StyleRefinement, Styled, Task, Window, div,
    px,
};

pub struct Shown {
    chat: Entity<ChatPage>,
    /// The pages shown in the chat's place, the last one last. Now, Settings and Usage stay as they were left, with what
    /// was opened there and how far they were scrolled, and any other does until the next page.
    pages: Vec<(Place, AnyView)>,
    flows: workflows::Left,
    /// What shows, none before the first place did, and what it is called.
    place: Option<Place>,
    title: SharedString,
    /// What its card holds, and how often that was drawn anew.
    within: Entity<Within>,
    drawn: u64,
    goes: Option<Goes>,
}

/// What a card holds: a view of its own, which can stand while the card goes on fading in.
struct Within(Option<AnyView>);

impl Render for Within {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let within = div().flex().flex_col().size_full();
        within.children(self.0.clone())
    }
}

/// A place that is gone to and does not show yet.
struct Goes {
    place: Place,
    /// Its page, made as it is gone to, so that it asks for what it shows.
    page: Option<AnyView>,
    /// The chat it shows, held while it is read.
    chat: Option<Entity<Chat>>,
    /// It took too long.
    late: bool,
    _late: Task<()>,
}

impl Shown {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            chat: cx.new(|cx| ChatPage::new(window, cx)),
            pages: Vec::new(),
            flows: workflows::Left::default(),
            place: None,
            title: SharedString::default(),
            within: cx.new(|_| Within(None)),
            drawn: 0,
            goes: None,
        }
    }

    pub fn chat(&self) -> &Entity<ChatPage> {
        &self.chat
    }

    /// Leaves nothing of the pages one was at before, for what looks at the window anew.
    #[cfg(test)]
    pub fn forgets(&mut self) {
        let shown = self.place.clone();
        self.pages.retain(|(own, _)| Some(own) == shown.as_ref());
        self.flows = workflows::Left::default();
    }

    /// Whether what it shows stands until the place that is gone to can be seen.
    pub fn stands(&self) -> bool {
        self.goes.is_some()
    }

    /// Turns to the place the window went to as soon as that can be seen: what was there stands until then.
    /// The window asks before it lays anything out, since what is beside a place goes with it: a frame only
    /// stands in the room it was drawn in.
    pub fn turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if *cx.model().workspace.read(cx).phase() == Opened::Opening {
            return;
        }
        let place = &cx.model().nav.read(cx).place().clone();
        if self.place.as_ref() == Some(place) {
            // One turned away from before it came is as any other that is left.
            if self.goes.take().is_some() {
                self.flows.rests(place, cx);
            }
            return;
        }
        if self.goes.as_ref().is_none_or(|goes| goes.place != *place) {
            let page = self.page(place, window, cx);
            workflows::reads(&mut self.flows, &self.chat, place, window, cx);
            // A sub-agent's page is made of its chat.
            let workspace = cx.model().workspace.clone();
            let chat = place
                .of_chat()
                .and_then(|id| workspace.update(cx, |workspace, cx| workspace.hold(id, cx)));
            let late = cx.spawn(async move |shown, cx| {
                cx.background_executor().timer(STANDS).await;
                let _ = shown.update(cx, |shown: &mut Self, cx| {
                    if let Some(goes) = &mut shown.goes {
                        goes.late = true;
                        cx.notify();
                    }
                });
            });
            self.goes = Some(Goes {
                place: place.clone(),
                page,
                chat,
                late: false,
                _late: late,
            });
        }
        let came = match &self.goes {
            Some(goes) if !goes.late => {
                let chat = goes.chat.clone();
                let is_read = |chat: &Entity<Chat>| chat.read(cx).reading != Reading::Reading;
                chat.as_ref().is_none_or(is_read)
                    && !cx.model().nav.read(cx).awaits()
                    && !worktrees::awaits(place, cx)
                    && !workflows::awaits(place, cx)
                    && !goes.page.as_ref().is_some_and(|page| now::awaits(page, cx))
                    && !chat
                        .filter(|_| goes.place.is_chat())
                        .is_some_and(|chat| chat::awaits(&chat, chat::View::of(window, cx), cx))
            }
            _ => true,
        };
        if came || self.place.is_none() {
            self.place = Some(place.clone());
            // The page that stood goes with its place, and what that showed.
            let page = self.goes.take().and_then(|goes| goes.page);
            if let Some(page) = page {
                let stays =
                    |place: &Place| matches!(place, Place::Now | Place::Settings | Place::Usage);
                self.pages.retain(|(own, _)| own != place && stays(own));
                self.pages.push((place.clone(), page));
            }
            self.flows.rests(place, cx);
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.came(cx));
        }
    }

    fn known(&self, place: &Place) -> Option<&AnyView> {
        let mut own = self.pages.iter().filter(|(own, _)| own == place);
        own.next().map(|(_, page)| page)
    }

    /// The page of `place`, unless that shows a chat: the one that was left there, where there is one. Either way it
    /// asks for all it shows from now on, which the window waits for.
    fn page(&self, place: &Place, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyView> {
        if let Some(page) = self.known(place) {
            match place {
                Place::Now => now::comes_back(page, cx),
                Place::Settings => settings::comes_back(page, window, cx),
                Place::Usage => usage::comes_back(page, window, cx),
                _ => {}
            }
            return Some(page.clone());
        }
        Some(match place {
            Place::NewChat | Place::Chat(_) | Place::Agent { .. } | Place::Workflow(_) => {
                return None;
            }
            Place::Now => now::page(window, cx),
            Place::Settings => settings::page(window, cx),
            Place::Usage => usage::page(window, cx),
            Place::Screen { environment, id } => {
                screens::page(environment.clone(), id.clone(), window, cx)
            }
            Place::Result { chat, id } => panel::result_page(chat, id, cx),
        })
    }

    /// What the card of the place that shows holds.
    fn within(&mut self, place: &Place, cx: &mut Context<Self>) -> AnyView {
        if let Some(page) = self.known(place) {
            return page.clone();
        }
        // Asked each time: a chat may become a workflow's while it shows.
        let around = workflows::around(&mut self.flows, &self.chat, place, cx);
        around.unwrap_or_else(|| self.chat.clone().into())
    }

    fn title(place: &Place, cx: &App) -> SharedString {
        let workspace = cx.model().workspace.read(cx);
        match place {
            Place::NewChat => {
                workflows::title_around(None, cx).unwrap_or_else(|| "New conversation".into())
            }
            Place::Chat(id) => workflows::title_around(Some(id), cx)
                .or_else(|| workspace.row(id).map(|row| row.title.clone()))
                .unwrap_or_default(),
            Place::Now => "Now".into(),
            Place::Settings => "Settings".into(),
            Place::Usage => "Usage".into(),
            Place::Workflow(id) => workflows::name(id, cx),
            Place::Screen { id, .. } => screens::title(id, cx),
            Place::Result { chat, id } => panel::result_name(chat, id, cx),
            Place::Agent { chat, id } => chat::name_of(chat, id, cx),
        }
    }

    /// What the window has to say above what it shows: what is wrong until it no longer is, and what was
    /// told until that is put away.
    fn banners(&self, cx: &mut Context<Self>) -> Vec<El> {
        let line = |key: &'static str, says: SharedString, bad: bool| {
            let mark = icon(if bad { "circle-alert" } else { "info" }, 15.);
            el("div.told")
                .key(key)
                .class_if(bad, "bad")
                .role(if bad { "alert" } else { "status" })
                .says(says.clone())
                .child(mark)
                .child(el("span").child(says))
                .child(el("span.gap"))
        };
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let mut banners = Vec::new();
        if let Opened::Failed(error) = workspace.phase() {
            let again = model.workspace.clone();
            let again = soft("Try again")
                .class("small")
                .key("open-again")
                .press(move |_, _, cx| again.update(cx, |workspace, cx| workspace.open(cx)));
            let said = format!("Could not load your workspace. {error}");
            banners.push(line("told/failed", said.into(), true).child(again));
        }
        let trouble = workspace.trouble.clone();
        banners.extend(
            trouble
                .clone()
                .map(|trouble| line("told/trouble", trouble, true)),
        );
        // What is still wrong is not told twice.
        let told = model.nav.read(cx).notice().cloned();
        if let Some(told) = told.filter(|told| Some(told) != trouble.as_ref()) {
            let nav = model.nav.clone();
            let away = ib("x", "Dismiss")
                .key("dismiss-notice")
                .press(move |_, _, cx| nav.update(cx, |nav, cx| nav.dismiss(cx)));
            banners.push(line("told/notice", told, false).child(away));
        }
        banners
    }

    /// The card of a page (`.page-card`). The chat brings its own, beside its side panel, and so
    /// does a workflow, beside its graph.
    fn card(
        &self,
        place: &Place,
        page: impl IntoElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        // The two stand in one workspace, which fades in as the window comes to it. From one to the
        // other, and to another of each, they open in place.
        if place.has_box() || matches!(place, Place::Workflow(_)) {
            let shown = entering(&"workspace".into(), look.duration, window, cx);
            return faded(page, shown).reaching(px(24.)).into_any_element();
        }
        // The page of a screen is live, and fills the card to its corners.
        if matches!(place, Place::Screen { .. }) {
            let id = SharedString::from(format!("{place:?}"));
            let shown = entering(&id.into(), look.duration, window, cx);
            return faded(page, shown).into_any_element();
        }
        let id = SharedString::from(format!("{place:?}"));
        let shown = entering(&id.into(), look.duration, window, cx);
        let card = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_hidden()
            .child(page);
        // A page puts what scrolls in it on a layer by itself, and the sidebar's list all that comes
        // after it.
        let card = match sidebar::scrolls(cx) {
            true => layered(card).into_any_element(),
            false => card.into_any_element(),
        };
        faded(card, shown).into_any_element()
    }
}

impl Render for Shown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let place = cx.model().nav.read(cx).place().clone();
        let opening = *cx.model().workspace.read(cx).phase() == Opened::Opening;
        let stands = !opening && self.stands();
        // The one that stands, or the place gone to.
        let place = self.place.clone().filter(|_| stands).unwrap_or(place);
        if !stands {
            self.title = Self::title(&place, cx);
        }
        let shown = if opening {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(el("i.light.work"))
                .into_any_element()
        } else {
            if !stands {
                let within = self.within(&place, cx);
                self.within.update(cx, |own, _| own.0 = Some(within));
                // The parts of it are kept by themselves (`ui::kept`).
                self.drawn += 1;
            }
            let fills = StyleRefinement::default().flex_1().min_h(px(0.));
            let within = self.within.clone().cached_while(fills, self.drawn);
            let within = div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .child(within.stands(stands))
                // What it would do is done to the next place.
                .children(stands.then(|| div().absolute().inset_0().occlude()));
            self.card(&place, within, window, cx)
        };
        let whole = div()
            .interface_text(&look)
            .flex()
            .flex_col()
            .size_full()
            .children(self.banners(cx))
            .child(shown);
        measured(format!("shown {place:?}"), whole)
    }
}
