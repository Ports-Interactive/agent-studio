//! AboutSettings.svelte: which version runs, and what each release changed (changelog.rs).
use super::{
    changelog::{self, Release, code_spans},
    parts::{alert, first, heading, paragraph, state},
};
use crate::{
    format::{self, Look},
    identity::{PRODUCT_NAME, VERSION},
    look::{HasLook, Tokens},
    motion::fading,
    ui::{Held, TextStyles, Touchable, card, disclosure, hairline, measured, ringed, spoken_item},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    base, canvas, div, fill, point, prelude::*, px, size,
};
use std::{collections::HashMap, rc::Rc};

/// How many releases show until the rest are asked for.
const FIRST: usize = 5;

pub(super) struct About {
    /// None while the changelog is read.
    releases: Option<Rc<Vec<Release>>>,
    all: bool,
    /// The releases the reader opened or closed, by their version.
    open: HashMap<SharedString, bool>,
}

impl About {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let read = cx.background_spawn(async { changelog::read() });
            first(cx, read, |card: &mut Self, releases, _| {
                card.releases = Some(Rc::new(releases));
            });
            Self {
                releases: None,
                all: false,
                open: HashMap::new(),
            }
        })
    }

    /// The release open at first: the one that runs, or the newest where this build is not listed.
    fn first_open(releases: &[Release]) -> Option<&SharedString> {
        let mut versions = releases.iter().map(|release| &release.version);
        versions
            .find(|version| **version == VERSION)
            .or(releases.first().map(|release| &release.version))
    }

    fn release(
        &self,
        release: &Release,
        first: bool,
        open_first: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let version = release.version.clone();
        let open = self.open.get(&version).copied().unwrap_or(open_first);
        let current = version == VERSION;
        let day = format::parse(&format!("{}T12:00:00Z", release.date));
        let day = day
            .map(|at| format::time(at, Look::Date))
            .unwrap_or_default();
        let named = version.clone();
        let label = match current {
            true => format!("{version} {day} Current"),
            false => format!("{version} {day}"),
        };
        let heading = move |heading: &crate::ui::Heading, cx: &App| {
            let look = cx.look();
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .w_full()
                .gap_x(px(8.))
                .gap_y(px(4.))
                .px(px(10.))
                .py(px(7.))
                .bg(if heading.hovered {
                    look.hover
                } else {
                    look.hover.opacity(0.)
                })
                .child(heading.chevron(13., look.text_faint))
                .child(
                    div()
                        .font(look.code.font(FontWeight(500.)))
                        .text_size(look.text_base)
                        .line_height(look.code.line(look.text_base, look.scale))
                        .text_color(look.text)
                        .child(named),
                )
                .child(
                    div()
                        .sized(look.text_sm, &look)
                        .text_color(look.text_muted)
                        .child(day),
                )
                .when(current, |this| {
                    this.child(
                        div()
                            .px(px(7.))
                            .rounded_full()
                            .bg(look.accent_soft)
                            .text_color(look.accent_text)
                            .text_size(look.text_2xs)
                            .weight(600.)
                            .line_height(look.text_px(18.))
                            .child("Current"),
                    )
                })
        };
        let toggled = version.clone();
        let toggle = cx.processor(move |card: &mut Self, open, _, cx| {
            card.open.insert(toggled.clone(), open);
            cx.notify();
        });
        let whole = release.clone();
        let shown = disclosure(
            SharedString::from(format!("release-{version}")),
            label,
            open,
        )
        .heading(heading)
        .ring_inside()
        .content(move |_, cx| body(&whole, cx))
        .on_change(toggle);
        div()
            .when(!first, |this| this.border_t_1().border_color(look.border))
            .child(shown)
    }

    /// The control that shows the rest of them.
    fn rest(
        &self,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let held = Held::new("rest", None, true, window, cx);
        let border = if held.hovered() {
            look.border_hover
        } else {
            look.border_strong
        };
        let color = if held.hovered() {
            look.text
        } else {
            look.text_secondary
        };
        let border = fading(&held.id, "border", border, window, cx);
        let color = fading(&held.id, "color", color, window, cx);
        let label = if self.all {
            "Show fewer releases".into()
        } else {
            format!("Show all {count} releases")
        };
        let toggle = cx.listener(|card: &mut Self, _, _, cx| {
            card.all = !card.all;
            cx.notify();
        });
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(label.clone())
            .aria_expanded(self.all)
            .flex()
            .items_center()
            .px(px(10.))
            .py(px(5.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_sm)
            .bg(look.surface_2)
            .text_color(color)
            .sized(look.text_xs, &look)
            .weight(500.)
            .cursor_pointer()
            .on_click(toggle)
            .child(label);
        div()
            .flex()
            .pt(px(10.))
            .child(ringed(button, &held, look.radius_sm))
    }
}

/// What a release changed, in its groups.
fn body(release: &Release, cx: &App) -> AnyElement {
    let look = cx.look();
    let summary = (!release.summary.is_empty()).then(|| {
        let summary = paragraph(release.summary.clone(), cx);
        summary.mt(px(2.)).mb(px(8.))
    });
    let groups = release.groups.iter().map(|group| {
        let changes = group.changes.iter().map(|change| line(change, &look, cx));
        div()
            .child(heading(
                4,
                group.title.clone(),
                div()
                    .mt(px(8.))
                    .mb(px(4.))
                    .sized(look.text_sm, &look)
                    .letter_spacing(look.tracking_tight, &look)
                    .weight(600.)
                    .text_color(look.text_secondary)
                    .child(group.title.clone()),
            ))
            .child(
                div()
                    .id(group.title.clone())
                    .role(Role::List)
                    .aria_label(group.title.clone())
                    .pl(px(18.))
                    .text_size(look.text_base)
                    .leading(look.leading_normal)
                    .text_color(look.text_secondary)
                    .children(changes.collect::<Vec<_>>()),
            )
    });
    div()
        .pr(px(14.))
        .pb(px(12.))
        .pl(px(18.) + look.control_px(13.))
        .children(summary)
        .children(groups.collect::<Vec<_>>())
        .into_any_element()
}

/// A change, with the dot a browser puts before an item of a list.
fn line(change: &str, look: &Tokens, cx: &App) -> impl IntoElement + use<> {
    let spans = code_spans(change);
    let words = if spans.iter().any(|(_, code)| *code) {
        words(&spans, look, cx).into_any_element()
    } else {
        SharedString::from(change.to_owned()).into_any_element()
    };
    let says = change.replace('`', "");
    spoken_item(SharedString::from(says.clone()), says)
        .relative()
        .child(dot(look.text_base, look))
        .child(words)
}

/// The dot before a line of a list whose text is `text` large. Chromium makes it of whole pixels of
/// the display, from how far the font reaches up.
fn dot(text: Pixels, look: &Tokens) -> impl IntoElement + use<> {
    let color = look.text_secondary;
    let scale = look.scale;
    let ascent = (look.baseline(text) * scale).as_f32().round() as i32;
    let above = look.half_leading(text * look.leading_normal, text);
    let above = (above.as_f32() * scale).round() as i32;
    let third = ascent * 2 / 3;
    let wide = (third + 1) / 2;
    let left = -(third + 7 + 1) + 1;
    let down = above + 3 * (ascent - third) / 2;
    let device = move |pixels: i32| px(pixels as f32 / scale);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = bounds.origin + point(device(left), device(down));
            let at = at.map(|value| window.pixel_snap(value));
            let round = device(wide);
            let dot = fill(gpui_kit::Bounds::new(at, size(round, round)), color);
            window.paint_quad(dot.corner_radii(round / 2.));
        },
    )
    .absolute()
    .size_0()
}

/// The words of a line, each with what stands against it: a piece of code and the comma after it
/// are one, which no line ends between.
fn whole_words<'a>(spans: &[(&'a str, bool)]) -> Vec<Vec<(&'a str, bool)>> {
    let mut words = vec![Vec::new()];
    for (text, code) in spans {
        let pieces: Vec<&str> = match code {
            true => vec![text],
            false => text.split(' ').collect(),
        };
        for (at, piece) in pieces.into_iter().enumerate() {
            if at > 0 {
                words.push(Vec::new());
            }
            if let Some(word) = words.last_mut().filter(|_| !piece.is_empty()) {
                word.push((piece, *code));
            }
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// Words with code among them, each piece of which stands in a chip, on the line the letters around
/// it stand on.
fn words(spans: &[(&str, bool)], look: &Tokens, cx: &App) -> impl IntoElement + use<> {
    let text = cx.text_system();
    let font = text.resolve_font(&look.font(400.));
    let space = text.advance(font, look.text_base, ' ');
    let space = space.map_or(px(0.), |space| space.width);
    let (size, small) = (look.text_base, look.text_base * 0.9);
    let above = look.half_leading(size * look.leading_normal, size);
    let border = hairline(look);
    let down = above + look.baseline(size) - look.code.baseline(small, look.scale) - border;
    let piece = |(text, code): &(&str, bool)| {
        // A word alone never ends a line within it.
        let piece = div().flex_none().whitespace_nowrap();
        let piece = match code {
            false => piece,
            true => piece
                .mt(down)
                .px(px(4.))
                .border(border)
                .border_color(look.border)
                .rounded(look.radius_xs)
                .bg(look.code_inline_bg)
                .font(look.code.font(FontWeight(400.)))
                .text_size(small)
                .line_height(look.code.line(small, look.scale))
                .text_color(look.text),
        };
        piece.child((*text).to_owned())
    };
    let words = whole_words(spans).into_iter().map(|word| {
        let pieces = word.iter().map(piece);
        let word = div().flex().flex_none().items_start().mr(space);
        word.children(pieces.collect::<Vec<_>>())
    });
    div()
        .flex()
        .flex_wrap()
        .mr(-space)
        .children(words.collect::<Vec<_>>())
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let releases = self.releases.clone();
        let shown = match &releases {
            None => vec![paragraph("Loading the changelog…", cx).into_any_element()],
            Some(releases) if releases.is_empty() => {
                vec![alert("The changelog could not be loaded.", cx)]
            }
            Some(releases) => {
                let first_open = Self::first_open(releases);
                let count = if self.all { releases.len() } else { FIRST };
                let rows = releases
                    .iter()
                    .take(count)
                    .enumerate()
                    .map(|(at, release)| {
                        let open = Some(&release.version) == first_open;
                        let row = self.release(release, at == 0, open, cx);
                        measured(format!("release/{at}"), row)
                    });
                let rows: Vec<_> = rows.collect();
                let list = div()
                    .max_w(look.text_px(640.))
                    .border_1()
                    .border_color(look.border)
                    .rounded(look.radius_lg)
                    .overflow_hidden()
                    .children(rows)
                    .into_any_element();
                let rest = (releases.len() > FIRST)
                    .then(|| self.rest(releases.len(), window, cx).into_any_element());
                [list].into_iter().chain(rest).collect()
            }
        };
        card("info", "About")
            .child(state(format!("{PRODUCT_NAME} {VERSION}"), cx))
            .child(heading(
                3,
                "Changelog",
                div()
                    .mt(px(16.))
                    .mb(px(8.))
                    .sized(look.text_base, &look)
                    .letter_spacing(look.tracking_tight, &look)
                    .weight(600.)
                    .child("Changelog"),
            ))
            .children(shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_never_ends_between_code_and_what_stands_against_it() {
        let spans = code_spans("An `if` that runs (`git log -1`), then stops");
        assert_eq!(
            whole_words(&spans),
            [
                vec![("An", false)],
                vec![("if", true)],
                vec![("that", false)],
                vec![("runs", false)],
                vec![("(", false), ("git log -1", true), ("),", false)],
                vec![("then", false)],
                vec![("stops", false)],
            ]
        );
    }
}
