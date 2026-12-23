//! The files a reply edited, or the memories, with their diffs, and those of the whole chat
//! (FileChanges.svelte). Every file is a piece of the chat's column, so a reply that edited hundreds of
//! them costs what is on screen of it: the box around them is drawn slice by slice.
use super::{
    Shows, appearing,
    edited::{self, Parted},
};
use crate::{
    chat::Piece,
    look::{HasLook, Tokens},
    motion::{fading, moving},
    text::Said,
    ui::{Held, Hinted, TabStyle, TextStyles, Touchable, icon, measured, ringed, tabs},
    work::{
        body::kind_mark,
        changes::{self, ChangeKind, Changed, Changes, shown_path},
        diff::{self, Diff},
        marks::{colored, corners, drawing, figures, told},
        moves, opened,
        pieces::version,
        visual::file_mark,
    },
};
use gpui_kit::{
    AnyElement, App, Div, FontWeight, IntoElement, ParentElement, Role, SharedString, Styled,
    Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// How many files a list shows until all of them are asked for.
const FIRST: usize = 5;

/// The parts of a message whose lists are of the reply's own files or the whole chat's.
const FILES: &str = "footer/files";
const MEMORY: &str = "footer/memory";
/// The list of the whole chat's.
const CHAT: &str = "chat";

/// Whether the message `id` lists what the edits of its whole chat came to, which those of every
/// other reply change.
pub fn lists_whole_chat(id: &str, cx: &App) -> bool {
    let whole = |place| opened::shows(id, place, cx).as_deref() == Some(CHAT);
    [FILES, MEMORY].into_iter().any(whole)
}

/// What is listed, and where what is open of it is kept.
struct Listed {
    shows: Rc<Shows>,
    memory: bool,
    /// The reply's own, or the whole chat's.
    whole: bool,
    parted: Rc<Parted>,
    /// The folder paths are shown within.
    base: Option<String>,
    /// Names what is open of the list among what is open of the message.
    place: SharedString,
}

impl Listed {
    fn changes(&self) -> &Changes {
        match self.memory {
            true => &self.parted.memories,
            false => &self.parted.files,
        }
    }

    fn scope(&self) -> &'static str {
        if self.whole { CHAT } else { "response" }
    }

    /// The name a file's diff is open under.
    fn name(&self, file: &Changed) -> SharedString {
        let previous = file.previous.as_deref().unwrap_or_default();
        format!("{}:{previous}:{}", self.scope(), file.path).into()
    }

    fn key(&self, part: impl std::fmt::Display) -> SharedString {
        self.shows.of.key(format_args!("{}/{part}", self.place))
    }

    /// The diff an open file shows.
    fn said(&self, slice: Slice, cx: &App) -> Vec<Said> {
        let Slice::File { at, .. } = slice else {
            return Vec::new();
        };
        let file = self.changes().files.get(at);
        let is_open = |file: &&Changed| {
            let name = self.name(file);
            opened::is_open(&self.shows.of.message, &self.place, &name, cx)
        };
        let has_diff = |file: &&Changed| file.unavailable.is_none() && !file.hunks.is_empty();
        let file = file.filter(is_open).filter(has_diff);
        let diff = file.map(|file| Diff::new(&file.hunks, file.kind == ChangeKind::Added));
        diff.iter().map(Diff::said).collect()
    }
}

pub fn pieces(shows: &Rc<Shows>, memory: bool, made_of: u64, cx: &mut App) -> Vec<Piece> {
    let of = &shows.of;
    let place = if memory { MEMORY } else { FILES };
    let whole = opened::shows(&of.message, place, cx).as_deref() == Some(CHAT);
    // Both lists show paths within the folder that the whole chat's share.
    let chat = edited::of_chat(of, cx);
    let folder = shows.lane.folder(cx);
    let all = chat.files.files.iter().chain(&chat.memories.files);
    let listed = Rc::new(Listed {
        shows: shows.clone(),
        memory,
        whole,
        base: changes::base(all, folder.as_deref()),
        parted: if whole {
            chat
        } else {
            edited::of_reply(of, cx)
        },
        place: place.into(),
    });
    let changes = listed.changes();
    let every = opened::is_open(&of.message, place, &format!("all:{}", listed.scope()), cx);
    let count = changes.files.len();
    let shown = if every { count } else { count.min(FIRST) };
    let (more, limited) = (count > FIRST, changes.limited);
    let mut slices: Vec<(SharedString, u64, Slice)> = vec![("top".into(), 0, Slice::Top)];
    if count == 0 {
        slices.push(("none".into(), 0, Slice::Nothing));
    }
    for (at, file) in changes.files.iter().take(shown).enumerate() {
        let name = listed.name(file);
        let open = opened::is_open(&of.message, place, &name, cx);
        let slice = Slice::File {
            at,
            first: at == 0,
            last: at + 1 == shown,
        };
        slices.push((name, version((open, at == 0, at + 1 == shown)), slice));
    }
    if more {
        slices.push(("more".into(), u64::from(every), Slice::More(every)));
    }
    if limited {
        slices.push(("limited".into(), 0, Slice::Limited));
    }
    let last = slices.len() - 1;
    // One sum is another's place in memory only once nothing shows it.
    let sum = Rc::as_ptr(&listed.parted).addr();
    let pieces = slices
        .into_iter()
        .enumerate()
        .map(|(at, (name, own, slice))| {
            let (listed, bottom) = (listed.clone(), at == last);
            let made_of = version((made_of, own, bottom, listed.whole, sum));
            let said = listed.clone();
            let piece = Piece::new(listed.key(&name), made_of, move |window, cx| {
                let content = slice.draw(&listed, window, cx);
                let look = cx.look();
                let slice = side(at == 0, bottom, &look).child(content);
                let slice = slice.into_any_element();
                let drawn = appearing(&listed.shows.of, slice, window, cx);
                div()
                    .w_full()
                    .when(at == 0, |this| this.pt(px(6.)))
                    .child(drawn)
                    .into_any_element()
            });
            piece.says(move |cx| said.said(slice, cx))
        });
    pieces.collect()
}

/// A slice of the box around the list.
fn side(top: bool, bottom: bool, look: &Tokens) -> Div {
    div()
        .w_full()
        .border_l_1()
        .border_r_1()
        .border_color(look.border)
        .bg(look.surface_1)
        .when(top, |this| this.border_t_1().rounded_t(look.radius_lg))
        .when(bottom, |this| this.border_b_1().rounded_b(look.radius_lg))
        .sized(look.text_sm, look)
}

#[derive(Clone, Copy)]
enum Slice {
    Top,
    Nothing,
    File { at: usize, first: bool, last: bool },
    More(bool),
    Limited,
}

impl Slice {
    fn draw(self, listed: &Rc<Listed>, window: &mut Window, cx: &mut App) -> AnyElement {
        let look = cx.look();
        let note = |said: String| {
            told(div(), said.clone())
                .px(px(12.))
                .py(px(9.))
                .text_size(look.text_xs)
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .child(said)
        };
        match self {
            Self::Top => top(listed, &look),
            Self::Nothing => {
                let what = if listed.memory { "memory" } else { "file" };
                let said = match listed.changes().recorded {
                    true => format!("No net {what} changes recorded."),
                    false if listed.memory => {
                        "Memory changes were not recorded for this response.".to_owned()
                    }
                    false => "File changes were not recorded for this response.".to_owned(),
                };
                div()
                    .pt(px(8.))
                    .px(px(8.))
                    .pb(px(2.))
                    .child(note(said))
                    .into_any_element()
            }
            Self::File { at, first, last } => div()
                .px(px(8.))
                .when(first, |this| this.pt(px(8.)))
                .pb(px(if last { 8. } else { 6. }))
                .child(file(listed, at, window, cx))
                .into_any_element(),
            Self::More(every) => {
                let count = listed.changes().files.len();
                let label = match every {
                    true => "Show fewer files".to_owned(),
                    false => format!("Show all {count} files"),
                };
                let row = div().flex().px(px(8.)).pb(px(8.));
                row.child(more(listed, label, every, window, cx))
                    .into_any_element()
            }
            Self::Limited => note(
                "The recording limit was reached. Some file changes are unavailable.".to_owned(),
            )
            .into_any_element(),
        }
    }
}

/// Which edits are listed, and what they came to.
fn top(listed: &Rc<Listed>, look: &Tokens) -> AnyElement {
    let changes = listed.changes();
    let (added, removed) = changes.counts();
    let count = changes.files.len();
    let label = match listed.memory {
        true => "Memory change scope",
        false => "File change scope",
    };
    let scopes = vec![
        ("response".into(), "This response".into()),
        ("chat".into(), "All chat changes".into()),
    ];
    let (of, place) = (listed.shows.of.clone(), listed.place.clone());
    let tabs = tabs(listed.key("tabs"), label, scopes, listed.scope())
        .style(TabStyle::Small)
        .along(px(4.))
        .on_change(move |scope, _, cx| {
            opened::show(&of, &place, Some(scope.clone()), cx);
        });
    let files = format!("{count} {}", if count == 1 { "file" } else { "files" });
    let sum = |sign: char, count: u64, color, hint: &'static str| {
        div()
            .id(hint)
            .role(Role::Label)
            .aria_value(format!("{hint}: {count}"))
            .text_color(color)
            .hint(hint)
            .child(format!("{sign}{count}"))
    };
    let counts = (added > 0 || removed > 0).then(|| {
        [
            sum('+', added, look.success, "Lines added to existing files"),
            sum(
                '−',
                removed,
                look.danger,
                "Lines removed from existing files",
            ),
        ]
    });
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .pl(px(6.))
        .pr(px(8.))
        .py(px(6.))
        .border_b_1()
        .border_color(look.border)
        .child(tabs)
        .child(
            div()
                .flex()
                .gap(px(8.))
                .sized(look.text_xs, look)
                .font_features(figures(look))
                .text_color(look.text_muted)
                .child(told(div(), files.clone()).child(files))
                .children(counts.into_iter().flatten()),
        )
        .into_any_element()
}

fn more(
    listed: &Rc<Listed>,
    label: String,
    every: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let held = Held::new(listed.key("all"), None, true, window, cx);
    let border = match held.hovered() {
        true => look.border_hover,
        false => look.border_strong,
    };
    let border = fading(&held.id, "border", border, window, cx);
    let (of, place) = (listed.shows.of.clone(), listed.place.clone());
    let name: SharedString = format!("all:{}", listed.scope()).into();
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(label.clone())
        .aria_expanded(every)
        .relative()
        .px(px(10.))
        .py(px(5.))
        .border_1()
        .border_color(border)
        .rounded(look.radius_sm)
        .bg(look.surface_2)
        .sized(look.text_xs, &look)
        .weight(500.)
        .text_color(look.text_secondary)
        .cursor_pointer()
        .on_click(move |_, _, cx| opened::set_open(&of, &place, &name, !every, cx))
        .child(label);
    ringed(button, &held, look.radius_sm).into_any_element()
}

/// A file, which opens to its diff.
fn file(listed: &Rc<Listed>, at: usize, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let Some(file) = listed.changes().files.get(at) else {
        return div().into_any_element();
    };
    let name = listed.name(file);
    let open = opened::is_open(&listed.shows.of.message, &listed.place, &name, cx);
    let base = listed.base.as_deref();
    let path = shown_path(&file.path, base);
    let previous = file.previous.as_ref().map(|was| shown_path(was, base));
    let held = Held::new(
        listed.key(format_args!("{name}/row")),
        None,
        true,
        window,
        cx,
    );
    let ground = match held.hovered() {
        true => look.hover,
        false => gpui_kit::transparent_black(),
    };
    let ground = fading(&held.id, "background", ground, window, cx);
    let turned = if open { 0.25 } else { 0. };
    let (over, curve) = (look.duration_fast, look.ease_out);
    let turned = moving(&held.id, "arrow", turned, over, curve, window, cx);
    let known = file.counts.filter(|_| file.kind != ChangeKind::Added);
    let was = previous.as_ref().map(|was| format!("{was} → "));
    let mut says = format!("{}{path}, {}", was.unwrap_or_default(), file.kind.label());
    if let Some((added, removed)) = known {
        says.push_str(&format!(", {added} added, {removed} removed"));
    } else if file.counts.is_none() {
        says.push_str(", Diff unavailable");
    }
    let count = |sign: char, count: u64, color| {
        div()
            .flex_none()
            .font_features(figures(&look))
            .text_color(color)
            .child(format!("{sign}{count}"))
    };
    let counts = known.map(|(added, removed)| {
        [
            count('+', added, look.success),
            count('−', removed, look.danger),
        ]
    });
    let words = previous
        .map(|was| (format!("{was} → ").into(), Some(look.text_muted)))
        .into_iter()
        .chain([(path.into(), None)]);
    let (of, place) = (listed.shows.of.clone(), listed.place.clone());
    let inner = look.radius_md - px(1.);
    let toggles = name.clone();
    let row = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(says)
        .aria_expanded(open)
        .relative()
        .block()
        .w_full()
        .rounded_t(inner)
        .when(!open, |this| this.rounded_b(inner))
        .bg(ground)
        .cursor_pointer()
        .hint(file.path.clone())
        .on_click(move |_, _, cx| opened::set_open(&of, &place, &toggles, !open, cx))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(7.))
                .px(px(10.))
                .py(px(7.))
                .sized(look.text_sm, &look)
                .child(
                    icon("chevron-right", 13.)
                        .color(look.text_faint)
                        .turned(turned),
                )
                .child(drawing(file_mark(&file.path), 14., look.text_muted, cx))
                .child(
                    div()
                        .flex_grow(1.)
                        .flex_shrink(1.)
                        .flex_basis(look.text_px(160.))
                        .min_w(px(0.))
                        .font(look.code.font(FontWeight(400.)))
                        .text_size(look.text_xs)
                        .line_height(look.code.line(look.text_xs, look.scale))
                        .text_color(look.text)
                        .child(colored(words)),
                )
                .child(match file.kind {
                    ChangeKind::Added => kind_mark(file.kind, &look)
                        .id("new")
                        .bg(look.success_soft)
                        .text_color(look.success)
                        .hint("New file created in this scope")
                        .into_any_element(),
                    kind => kind_mark(kind, &look).into_any_element(),
                })
                .children(counts.into_iter().flatten())
                .children(file.counts.is_none().then(|| {
                    div()
                        .flex_none()
                        .text_color(look.text_muted)
                        .child("Diff unavailable")
                })),
        );
    let content = open.then(|| {
        let content = content(listed, at, &name, window, cx);
        let message = &listed.shows.of.message;
        let opened = opened::since(message, &listed.place, &name, cx);
        moves::revealed(opened, content, window, cx)
    });
    // What the corners of its diff would cover.
    let around = open.then(|| corners(inner, look.surface_1));
    let box_ = div()
        .relative()
        .w_full()
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_md)
        .bg(look.bg)
        .overflow_hidden()
        .child(ringed(row, &held, look.radius_sm).offset(px(-2.)))
        .children(content)
        .children(around);
    measured(listed.key(&name), box_).into_any_element()
}

/// The diff of an open file, or why there is none.
fn content(
    listed: &Rc<Listed>,
    at: usize,
    name: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let file = &listed.changes().files[at];
    let why = match (file.unavailable, file.hunks.is_empty(), file.kind) {
        (Some(why), ..) => why,
        (None, true, ChangeKind::Renamed) => "File renamed without recorded text changes.",
        (None, true, _) => "Empty file; no text diff.",
        (None, false, _) => {
            let id = listed.key(format_args!("{name}/diff"));
            let of = Rc::as_ptr(&listed.parted) as usize;
            let kept = window.use_keyed_state(id.clone(), cx, |_, _| None::<(usize, Rc<Diff>)>);
            let known = kept.read(cx).as_ref().filter(|(known, _)| *known == of);
            let diff = known.map(|(_, diff)| diff.clone()).unwrap_or_else(|| {
                let diff = Rc::new(Diff::new(&file.hunks, file.kind == ChangeKind::Added));
                kept.update(cx, |kept, _| *kept = Some((of, diff.clone())));
                diff
            });
            let table = diff::table(id.clone(), &file.path, &diff, true, window, cx);
            return measured(id, table).into_any_element();
        }
    };
    told(div(), why)
        .px(px(12.))
        .py(px(9.))
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(why)
        .into_any_element()
}
