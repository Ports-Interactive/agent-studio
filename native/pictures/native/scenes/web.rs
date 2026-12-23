//! Web pages in the window: a visual, the same one opened large, an artifact, a screen, a model and
//! a video, from the samples both sides are given (../../samples.mjs).
use super::at;
use agent_studio_native::{
    look::HasLook,
    ui::{Button, TextStyles, dialog, measured},
    web::{self, Content, Named, PageEvent, Phase, Source, WebPage, web_view},
};
use gpui_kit::{
    AnyElement, App, Context, Entity, Global, IntoElement, ParentElement, Pixels, ScrollHandle,
    Styled, Window, div, prelude::*, px,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf};

/// The reply that shows the model and the video, and the call that kept their files.
pub const RUN: &str = "00000000-0000-4000-8000-00000000feed";
pub const TOOL: &str = "samples";

/// The state of the scene a window shows now, for who drives it.
pub struct Shown<T>(pub Entity<T>);

impl<T: 'static> Global for Shown<T> {}

pub fn shown<T: 'static>(cx: &App) -> &Entity<T> {
    &cx.global::<Shown<T>>().0
}

/// Whether every page of the gallery shows what it holds.
pub fn is_shown(cx: &App) -> bool {
    let mut pages = shown::<State>(cx).read(cx).pages.values();
    pages.all(|page| *page.read(cx).phase() == Phase::Shown)
}

/// Where the samples are.
pub fn samples() -> PathBuf {
    std::env::var_os("NATIVE_SAMPLES")
        .expect("NATIVE_SAMPLES names the samples' folder")
        .into()
}

pub struct State {
    pages: BTreeMap<&'static str, Entity<WebPage>>,
    open: bool,
    /// What the screen's page said it heard, the last last.
    pub heard: Vec<String>,
}

impl State {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let read = |name: &str| std::fs::read_to_string(samples().join(name)).unwrap();
        let large = Content::Artifact {
            source: read("visual.html"),
            visual: true,
            scroll: Vec::new(),
        };
        let contents = [
            (
                "visual",
                Content::Visual {
                    source: read("visual.html"),
                },
            ),
            ("large", large),
            (
                "artifact",
                Content::Artifact {
                    source: read("artifact.html"),
                    visual: false,
                    scroll: Vec::new(),
                },
            ),
            (
                "screen",
                Content::Screen {
                    source: read("screen.html"),
                    screen: Named {
                        id: "screen".into(),
                        title: "Build status".into(),
                    },
                    values: json!({}),
                    shell: "powershell".into(),
                },
            ),
            (
                "model",
                Content::Model {
                    name: "figure.glb".into(),
                    format: "glb".into(),
                    url: web::model_address(RUN, 0, TOOL),
                    lighting: "studio".into(),
                    chat: true,
                    left: web::Left::default(),
                },
            ),
            (
                "video",
                Content::Video {
                    name: "clip.webm".into(),
                    url: format!("http://studio-file.localhost/{RUN}/0/{TOOL}"),
                    time: 0.,
                },
            ),
        ];
        let pages: BTreeMap<_, _> = contents
            .into_iter()
            .map(|(name, content)| (name, WebPage::new(Source::App(content), cx)))
            .collect();
        for page in pages.values() {
            cx.subscribe(page, |this, page, event: &PageEvent, cx| {
                if let PageEvent::Screen(call) = event {
                    if call["method"] == "save" {
                        this.heard = call["value"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|what| what.as_str().map(str::to_owned))
                            .collect();
                    }
                    page.read(cx).answer(&call["id"], Ok(Value::Null));
                }
            })
            .detach();
        }
        Self {
            pages,
            open: false,
            heard: Vec::new(),
        }
    }

    pub fn page(&self, name: &str) -> &Entity<WebPage> {
        &self.pages[name]
    }
}

/// The colors of the swatches: eight steps of each channel, then every fourth gray.
pub fn colors() -> Vec<[u8; 3]> {
    let step = |at: usize| (at * 255 / 7) as u8;
    let cube = (0..512).map(|at| [step(at / 64), step(at / 8 % 8), step(at % 8)]);
    cube.chain((0..64).map(|at| [at as u8 * 4; 3])).collect()
}

/// How many swatches a row has, and how long the sides of each are.
pub const ROW: usize = 32;
pub const SWATCH: f32 = 12.;

/// A page of the swatches, for the same ones to be drawn beside it, and what lies over both.
pub struct Swatches {
    pub page: Entity<WebPage>,
    pub open: bool,
}

impl Swatches {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let cells: String = colors()
            .into_iter()
            .map(|[r, g, b]| format!("<i style='background:rgb({r},{g},{b})'></i>"))
            .collect();
        let source = format!(
            "<style>body{{display:grid!important;grid-template-columns:repeat({ROW},{SWATCH}px);\
             grid-auto-rows:{SWATCH}px}}</style>{cells}"
        );
        Self {
            page: WebPage::new(Source::App(Content::Visual { source }), cx),
            open: false,
        }
    }
}

pub fn draw_swatches(state: &Entity<Swatches>, cx: &mut App) -> AnyElement {
    let Swatches { page, open } = state.read(cx);
    let (page, open) = (page.clone(), *open);
    let wide = ROW as f32 * SWATCH;
    let drawn = colors().into_iter().enumerate().map(|(at, [r, g, b])| {
        let color = gpui_kit::rgb(u32::from_be_bytes([0, r, g, b]));
        at_swatch(at).bg(color)
    });
    div()
        .child(at(0., 0.).w(px(wide)).child(web_view(&page)))
        .child(at(wide, 0.).children(drawn))
        .when(open, |this| this.child(dialog("dialog", "Over it")))
        .into_any_element()
}

/// Two pages that overlap, red and blue, and between them something green of the window's own.
pub struct Stack(pub [Entity<WebPage>; 2]);

impl Stack {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self(["red", "blue"].map(|color| {
            let source = format!("<div style='height:200px;background:{color}'></div>");
            WebPage::new(Source::App(Content::Visual { source }), cx)
        }))
    }
}

pub fn draw_stack(state: &Entity<Stack>, cx: &mut App) -> AnyElement {
    let [red, blue] = &state.read(cx).0;
    div()
        .child(at(0., 0.).w(px(200.)).child(web_view(red)))
        .child(at(100., 0.).size(px(200.)).bg(gpui_kit::rgb(0x00ff00)))
        .child(at(150., 100.).w(px(200.)).child(web_view(blue)))
        .into_any_element()
}

/// How many visuals the chat has, and how high the room of each is.
pub const VISUALS: usize = 40;
pub const VISUAL: f32 = 260.;

/// A long chat of visuals, one of which scrolls by itself.
pub struct Chat {
    pub pages: Vec<Entity<WebPage>>,
    pub scroll: ScrollHandle,
}

/// The visual that scrolls by itself.
pub const SCROLLS: usize = 1;

impl Chat {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let visual = |at: usize| {
            if at == SCROLLS {
                let lines: String = (0..60).map(|line| format!("<p>Line {line}</p>")).collect();
                return format!(
                    "<h3>Visual {at}</h3><div style='height:140px;overflow:auto'>{lines}</div>"
                );
            }
            let bars: String = (0..6)
                .map(|bar| {
                    let (wide, color) = (20 + (at * 13 + bar * 29) % 75, bar % 6 + 1);
                    format!(
                        "<div style='width:{wide}%;height:14px;margin:6px 0;border-radius:4px;\
                         background:var(--viz-series-{color})'></div>"
                    )
                })
                .collect();
            format!("<h3>Visual {at}</h3><p>Its own words and bars.</p>{bars}")
        };
        Self {
            pages: (0..VISUALS)
                .map(|at| {
                    let source = visual(at);
                    WebPage::new(Source::App(Content::Visual { source }), cx)
                })
                .collect(),
            scroll: ScrollHandle::new(),
        }
    }

    /// The pages on screen, and whether each shows.
    pub fn on_screen(&self, cx: &App) -> Vec<(usize, Phase)> {
        let pages = self.pages.iter().enumerate();
        pages
            .filter(|(_, page)| page.read(cx).is_on_screen())
            .map(|(at, page)| (at, page.read(cx).phase().clone()))
            .collect()
    }

    pub fn live(&self, cx: &App) -> usize {
        let pages = self.pages.iter();
        pages.filter(|page| page.read(cx).is_live()).count()
    }
}

/// The chat, or its words alone.
pub fn draw_chat(state: &Entity<Chat>, with_pages: bool, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let Chat { pages, scroll } = state.read(cx);
    let rows = pages.iter().enumerate().map(|(at, page)| {
        div()
            .flex_none()
            .h(px(VISUAL))
            .child(div().text_color(look.text_muted).child(format!(
                "What the reply says of visual {at}, in the chat's own text."
            )))
            .when(with_pages, |row| {
                row.child(web_view(page).rounded(look.radius_md))
            })
    });
    div()
        .id("chat")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .px(px(200.))
        .children(rows)
        .into_any_element()
}

fn at_swatch(place: usize) -> gpui_kit::Div {
    let (row, column) = (place / ROW, place % ROW);
    at(column as f32 * SWATCH, row as f32 * SWATCH).size(px(SWATCH))
}

/// The room of one page.
fn room(left: f32, top: f32, width: f32, height: Pixels) -> gpui_kit::Div {
    at(left, top).w(px(width)).h(height)
}

pub fn draw(state: &Entity<State>, _: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let now = state.read(cx);
    let page = |name: &str| web_view(now.page(name));
    let (visual, open) = (now.page("visual").read(cx).height(), now.open);
    let set = |open: bool| {
        let state = state.clone();
        move |cx: &mut App| {
            state.update(cx, |state, cx| {
                state.open = open;
                cx.notify();
            })
        }
    };
    let (opens, closes) = (set(true), set(false));
    let named =
        |name: &'static str, view: web::WebView| measured(name, div().size_full().child(view));
    div()
        .child(room(24., 24., 360., visual).child(named("visual", page("visual"))))
        .child(room(804., 348., 372., px(300.)).child(named("large", page("large"))))
        .child(room(408., 24., 372., px(300.)).child(named("artifact", page("artifact"))))
        .child(
            room(804., 24., 372., px(300.)).child(measured(
                "screen",
                // ScreenView.svelte's frame.
                div()
                    .size_full()
                    .border_1()
                    .border_color(look.border)
                    .rounded(look.radius_xl)
                    .child(page("screen").rounded(look.radius_xl - px(1.))),
            )),
        )
        .child(
            room(24., 420., 360., px(225.))
                .child(named("model", page("model").rounded(look.radius_xs))),
        )
        .child(room(408., 420., 372., px(210.)).child(named("video", page("video"))))
        .child(at(24., 672.).child(measured(
            "open",
            Button::new("open", "Over it").on_click(move |_, _, cx| opens(cx)),
        )))
        .when(open, |this| {
            this.child(
                dialog("dialog", "Over it")
                    .on_close(move |_, cx| closes(cx))
                    .child(
                        div()
                            .text_color(look.text_muted)
                            .text_size(look.text_base)
                            .leading(look.leading_normal)
                            .child("Pages under a dialog are blurred like the rest."),
                    ),
            )
        })
        .into_any_element()
}
