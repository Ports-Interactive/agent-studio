//! A visual a reply shows (VisualizationView.svelte), in the text of its reply: its name and what can be done
//! with it above a page of its own, which is as high as what it shows, or above what the agent wrote.
use super::shelf::held;
use crate::{
    chat::{Of, Piece, recall},
    kit::{Child, El, el, ib_of, scrolled},
    look::HasLook,
    model::Visualization,
    panels::{self, Beside},
    text::{Said, selectable},
    web::{Content, Source, WebPage, web_view},
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, SharedString, Window};

/// How high what the agent wrote shows at most before it scrolls.
const CODE: f32 = 420.;

/// The page of a visual, for as long as its chat is on screen.
struct Visual {
    revision: u64,
    page: Entity<WebPage>,
}

fn page(visual: &Visualization, cx: &mut App) -> Entity<WebPage> {
    let source = visual.source.to_string();
    WebPage::new(Source::App(Content::Visual { source }), cx)
}

impl Visual {
    fn new(visual: &Visualization, cx: &mut Context<Self>) -> Self {
        Self {
            revision: visual.revision,
            page: page(visual, cx),
        }
    }

    /// A visual its agent wrote anew is another page, in the place of the last.
    fn follow(&mut self, visual: &Visualization, cx: &mut Context<Self>) {
        if self.revision != visual.revision {
            self.revision = visual.revision;
            self.page = page(visual, cx);
        }
    }
}

/// What is open of the piece `key` while what the agent wrote shows in place of the page.
fn wrote(key: &SharedString) -> SharedString {
    format!("{key}/wrote").into()
}

/// The piece of the visual `id` of a message.
pub fn piece(of: &Of, id: &str, cx: &mut App) -> Option<Piece> {
    let visual = of
        .read(cx)?
        .visualizations
        .iter()
        .find(|visual| visual.id == id)?
        .clone();
    let key = of.key(format!("visual/{id}"));
    let shown = held(
        &of.chat_id,
        &key,
        |cx| cx.new(|cx| Visual::new(&visual, cx)),
        cx,
    );
    shown.update(cx, |shown, cx| shown.follow(&visual, cx));
    let height = shown.read(cx).page.read(cx).height();
    let code = recall::is_open(&of.page(cx), &wrote(&key), cx);
    let version = crate::ui::made_of((height.as_f32().to_bits(), visual.revision, code));
    let (of, id, source) = (of.clone(), key.clone(), visual.source.clone());
    let piece = Piece::new(key, version, move |window, cx| {
        draw(&of, &visual, &shown, (&id, code), window, cx).into_any_element()
    });
    // Its own words are the page's: only what the agent wrote is text of the chat's.
    Some(piece.says(move |_| {
        if code {
            Said::one(source.clone())
        } else {
            Vec::new()
        }
    }))
}

fn draw(
    of: &Of,
    visual: &Visualization,
    shown: &Entity<Visual>,
    (id, code): (&SharedString, bool),
    window: &mut Window,
    cx: &mut App,
) -> El {
    let page = shown.read(cx).page.clone();
    let title = &visual.title;
    let key = |name: &str| SharedString::from(format!("{id}/{name}"));
    let beside = || Beside::Visual {
        message: of.message.clone(),
        id: visual.id.clone(),
    };
    let button = |glyph: &str, name: &'static str| {
        ib_of(glyph, 14., name)
            .key(key(glyph))
            .says(format!("{name}: {title}"))
    };
    let restarts = page.clone();
    let within = of.page(cx);
    let turn = |open: bool| {
        let (chat, key) = (within.clone(), wrote(id));
        move |cx: &mut App| recall::set_open(&chat, &key, open, cx)
    };
    let (shuts, turns) = (turn(false), turn(!code));
    let chat = of.chat_id.clone();
    let (docks, opens) = ((chat.clone(), beside()), (chat, beside()));
    let acts = [
        button("rotate-ccw", "Start again").press(move |_, window, cx| {
            shuts(cx);
            restarts.update(cx, |page, cx| page.reload(window, cx));
        }),
        button("code", "What the agent wrote")
            .class_if(code, "is-on")
            .pressed(code)
            .press(move |_, _, cx| turns(cx)),
        button("panel-right", "Beside the chat")
            .press(move |_, _, cx| panels::open(&docks.0, docks.1.clone(), cx)),
        button("maximize-2", "Larger")
            .press(move |_, _, cx| panels::open_large(&opens.0, opens.1.clone(), cx)),
    ];
    let head = el("header")
        .child(el("h4").role("heading").child(title.clone()))
        .child(el("span.v-acts").children(acts));
    let shows: Child = match code {
        true => {
            let text = selectable(key("code"), visual.source.clone());
            let own = el("pre.v-code").style(format!("max-height:{CODE}px"));
            scrolled(key("scroll"), own.put(text), window, cx).into()
        }
        // It lies on the card, which shows wherever the page draws nothing.
        false => {
            let page = web_view(&page).on(cx.look().surface_1);
            Child::Any(
                page.named(format!("{title} visualization"))
                    .into_any_element(),
            )
        }
    };
    el("figure.visual")
        .key(id.clone())
        .role("region")
        .says(title.clone())
        .own("--h", "0px")
        .child(head)
        .child(el("div.v-in").child(shows))
}
