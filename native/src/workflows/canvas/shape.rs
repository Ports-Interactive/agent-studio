//! A card as it is drawn (`WorkflowCard.svelte`): where its text, icons, buttons and ports lie in it.
//! It is worked out once, as the card or the look changes, and drawn at any place and zoom from
//! that: a graph's cards keep the sizes 1.x's have, whatever the interface's text size, which its
//! zoom follows instead (`.unscaled`).
use super::{
    routes::Side,
    setter::{PortLabel, Setter, TEXT_2XS, TEXT_SM, TEXT_XS, Text, height, moved},
    view::Rect,
};
use crate::{
    look::{Tokens, mix},
    ui::hairline,
    workflows::cards::{CARD_WIDTH, Card, CardKind, CardRow, CardStatus, Opens, Tint},
};
use agent_studio_core::workflows::model::Position;
use gpui_kit::{Bounds, Font, Hsla, Pixels, SharedString, Window, point, px, size};

const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 10.0;
/// The tile its icon stands in, which its title and state stand beside.
const TILE: f32 = 24.0;
/// A port's side.
pub const PORT: f64 = 10.0;

pub struct Glyph {
    pub path: SharedString,
    pub at: Bounds<Pixels>,
    pub color: Hsla,
    /// It turns while something goes on.
    pub turns: bool,
}

/// A button that opens a chat or a run.
pub struct Opener {
    pub at: Bounds<Pixels>,
    pub opens: Opens,
    pub label: SharedString,
    pub hint: SharedString,
    icon: SharedString,
    icon_at: Bounds<Pixels>,
    /// Its words as they are, and under the pointer.
    words: Option<[Text; 2]>,
}

impl Opener {
    pub fn icon(&self, color: Hsla) -> Glyph {
        Glyph {
            path: self.icon.clone(),
            at: self.icon_at,
            color,
            turns: false,
        }
    }

    pub fn words(&self, pointed: bool) -> Option<&Text> {
        self.words
            .as_ref()
            .map(|words| &words[usize::from(pointed)])
    }
}

/// A port a connection leaves by.
pub struct Exit {
    pub id: SharedString,
    pub side: Side,
    /// Its middle, from the card's corner.
    pub at: Position,
    pub color: Hsla,
    pub label: Option<PortLabel>,
    /// The way out for a failure that nothing follows, which shows only while the step is edited.
    pub unused: bool,
}

pub struct Shape {
    pub height: f64,
    /// How wide its border is.
    pub edge: Pixels,
    pub tile: (Bounds<Pixels>, Hsla),
    pub glyphs: Vec<Glyph>,
    pub texts: Vec<Text>,
    pub openers: Vec<Opener>,
    /// The line over its rows.
    pub rule: Option<Bounds<Pixels>>,
    pub exits: Vec<Exit>,
}

fn glyph(name: &str, at: Bounds<Pixels>, color: Hsla) -> Glyph {
    Glyph {
        path: format!("icons/{name}.svg").into(),
        at,
        color,
        turns: name == TURNS,
    }
}

const TURNS: &str = "loader-circle";

/// The sign of a state, or none where it says nothing.
fn mark(status: CardStatus) -> Option<&'static str> {
    Some(match status {
        CardStatus::Idle => return None,
        CardStatus::Running => TURNS,
        CardStatus::Attention => "message-circle-question-mark",
        CardStatus::Waiting | CardStatus::Queued => "hourglass",
        CardStatus::Done | CardStatus::Skipped => "circle-check",
        CardStatus::Failed => "circle-x",
        CardStatus::Stopped => "circle-stop",
        CardStatus::Planned => "circle-dashed",
    })
}

pub fn mark_color(status: CardStatus, look: &Tokens) -> Hsla {
    match status {
        CardStatus::Running => look.accent_text,
        CardStatus::Attention => look.warning,
        CardStatus::Done => look.success,
        CardStatus::Failed => look.danger,
        _ => look.text_muted,
    }
}

fn square(x: f32, y: f32, side: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(side), px(side)))
}

/// Where something `inner` high begins to stand in the middle of a row `outer` high.
fn middle(outer: Pixels, inner: Pixels) -> Pixels {
    (outer - inner) / 2.
}

impl Shape {
    pub fn new(card: &Card, look: &Tokens, window: &Window) -> Self {
        let edge = f32::from(hairline(look));
        let setter = Setter {
            look,
            window,
            left: edge + PAD_X,
            top: edge + PAD_Y,
            inner: CARD_WIDTH as f32 - 2.0 * (edge + PAD_X),
        };
        let mut shape = Self {
            height: 0.0,
            edge: px(edge),
            tile: (square(setter.left, setter.top, TILE), look.surface_2),
            glyphs: Vec::new(),
            texts: Vec::new(),
            openers: Vec::new(),
            rule: None,
            exits: Vec::new(),
        };
        let mut y = shape.header(card, &setter);
        y = shape.below(card, y, &setter);
        if !card.rows.is_empty() {
            y = shape.rows(&card.rows, y, &setter);
        } else if let Some(chat) = &card.chat {
            y = shape.open_chat(chat, y, &setter);
        }
        shape.height = f64::from(y + px(setter.top));
        shape.exits(card, &setter);
        shape
    }

    /// Its icon, title, count and state. Answers where what follows begins.
    fn header(&mut self, card: &Card, setter: &Setter) -> Pixels {
        const GAP: f32 = 8.0;
        let look = setter.look;
        let top = px(setter.top);
        let (ink, ground) = match card.tint {
            Tint::Plain => (look.text_secondary, look.surface_2),
            Tint::Accent => (look.accent_text, look.accent_soft),
            Tint::Info => (look.info, look.info_soft),
            Tint::Warning => (look.warning, look.warning_soft),
        };
        self.tile.1 = ground;
        let inset = (TILE - 14.0) / 2.0;
        let icon = square(setter.left + inset, setter.top + inset, 14.0);
        self.glyphs.push(glyph(card.icon, icon, ink));
        let mut right = setter.left + setter.inner;
        if let Some(sign) = mark(card.status) {
            right -= 14.0;
            let at = square(right, setter.top + inset, 14.0);
            self.glyphs
                .push(glyph(sign, at, mark_color(card.status, look)));
        }
        // Its state keeps its gap even while there is none.
        right -= GAP;
        if !card.count.is_empty() {
            let font = Font {
                features: look.interface.with(&[("tnum", 1)]),
                ..setter.font(400.)
            };
            let line = setter.line(TEXT_XS);
            let place = point(px(0.), top + middle(px(TILE), line));
            let (count, wide) = setter.one(
                &card.count,
                font,
                TEXT_XS,
                look.text_muted,
                setter.inner,
                place,
            );
            right -= f32::from(wide);
            self.texts.push(moved(count, point(px(right), px(0.))));
            right -= GAP;
        }
        let left = setter.left + TILE + GAP;
        let at = point(px(left), top + middle(px(TILE), setter.line(TEXT_SM)));
        let font = setter.font(600.);
        let room = (right - left).max(0.0);
        self.texts.push(
            setter
                .one(&card.title, font, TEXT_SM, look.text, room, at)
                .0,
        );
        top + px(TILE)
    }

    /// What it is about, or what keeps its workflow from running.
    fn below(&mut self, card: &Card, y: Pixels, setter: &Setter) -> Pixels {
        const GAP: f32 = 5.0;
        const SIGN: f32 = 12.0;
        let look = setter.look;
        let line = px(TEXT_XS * look.leading_snug);
        let top = y + px(6.);
        let font = setter.font(400.);
        let (x, color, lines) = if !card.issue.is_empty() {
            let at = square(setter.left, f32::from(top) + 1.0, SIGN);
            self.glyphs.push(glyph("circle-alert", at, look.danger));
            let room = setter.inner - SIGN - GAP;
            let lines = setter.set(&card.issue, font, TEXT_XS, look.danger, room, None);
            (setter.left + SIGN + GAP, look.danger, lines)
        } else if !card.subtitle.is_empty() {
            let color = look.text_muted;
            let lines = setter.set(&card.subtitle, font, TEXT_XS, color, setter.inner, Some(2));
            (setter.left, color, lines)
        } else {
            return y;
        };
        self.texts
            .push(setter.place(&lines, line, color, point(px(x), top)));
        top + height(&lines, line)
    }

    /// The chats and runs of its step or task.
    fn rows(&mut self, rows: &[CardRow], y: Pixels, setter: &Setter) -> Pixels {
        const GAP: f32 = 6.0;
        const SIGN: f32 = 12.0;
        const BUTTON: f32 = 24.0;
        let look = setter.look;
        let rule = Bounds::new(
            point(px(setter.left), y + px(8.)),
            size(px(setter.inner), self.edge),
        );
        self.rule = Some(rule);
        let mut top = rule.bottom() + px(6.);
        for (at, row) in rows.iter().enumerate() {
            if at > 0 {
                top += px(4.);
            }
            let (label, detail) = (setter.line(TEXT_XS), setter.line(TEXT_2XS));
            let words = if row.detail.is_empty() {
                label
            } else {
                label + detail
            };
            let high = words.max(px(26.));
            if let Some(sign) = mark(row.status) {
                let place = square(setter.left, f32::from(top + middle(high, px(SIGN))), SIGN);
                self.glyphs
                    .push(glyph(sign, place, mark_color(row.status, look)));
            }
            let left = setter.left + SIGN + GAP;
            let mut room = setter.left + setter.inner - left;
            if let Some(opens) = &row.opens {
                let (icon, what) = match opens {
                    Opens::Chat(_) => ("message-square", "chat"),
                    Opens::Run(_) => ("square-arrow-out-up-right", "run"),
                };
                let place = top + middle(high, px(BUTTON));
                let at = square(
                    setter.left + setter.inner - BUTTON,
                    f32::from(place),
                    BUTTON,
                );
                let inset = px((BUTTON - 13.0) / 2.0);
                self.openers.push(Opener {
                    at,
                    opens: opens.clone(),
                    label: format!("Open the {what} of {}", row.label).into(),
                    hint: format!("Open {what}").into(),
                    icon: format!("icons/{icon}.svg").into(),
                    icon_at: Bounds::new(at.origin + point(inset, inset), size(px(13.), px(13.))),
                    words: None,
                });
                room -= BUTTON + GAP;
            }
            let first = top + middle(high, words);
            let font = setter.font(400.);
            let at = point(px(left), first);
            let (text, _) = setter.one(&row.label, font.clone(), TEXT_XS, look.text, room, at);
            self.texts.push(text);
            if !row.detail.is_empty() {
                let at = point(px(left), first + label);
                let color = look.text_muted;
                self.texts
                    .push(setter.one(&row.detail, font, TEXT_2XS, color, room, at).0);
            }
            top += high;
        }
        top
    }

    fn open_chat(&mut self, chat: &SharedString, y: Pixels, setter: &Setter) -> Pixels {
        const WORDS: &str = "Open chat";
        const SIGN: f32 = 13.0;
        let look = setter.look;
        let line = setter.line(TEXT_XS);
        let high = line.max(px(SIGN));
        let top = y + px(8.);
        let inner = top + px(3.);
        let at = point(
            px(setter.left + 6.0 + SIGN + 5.0),
            inner + middle(high, line),
        );
        let words = [look.text_muted, look.text]
            .map(|color| setter.one(WORDS, setter.font(400.), TEXT_XS, color, setter.inner, at));
        let wide = words[0].1;
        let room = size(px(6.0 + SIGN + 5.0 + 6.0) + wide, high + px(6.));
        self.openers.push(Opener {
            at: Bounds::new(point(px(setter.left), top), room),
            opens: Opens::Chat(chat.clone()),
            label: WORDS.into(),
            hint: SharedString::default(),
            icon: "icons/message-square.svg".into(),
            icon_at: square(
                setter.left + 6.0,
                f32::from(inner + middle(high, px(SIGN))),
                SIGN,
            ),
            words: Some(words.map(|(words, _)| words)),
        });
        top + room.height
    }

    /// The ports its connections leave by: along its bottom, in order, and the one for a failure at
    /// its side.
    fn exits(&mut self, card: &Card, setter: &Setter) {
        let look = setter.look;
        let outputs: Vec<_> = card.outputs().collect();
        // Ports stand on the inner edge of the card's border.
        let edge = f64::from(self.edge);
        let inside = CARD_WIDTH - 2.0 * edge;
        let count = outputs.len() as f64;
        for (at, port) in outputs.iter().enumerate() {
            let middle = Position {
                x: edge + inside * (at + 1) as f64 / (count + 1.0),
                y: self.height - edge,
            };
            let color = match port.id.as_ref() {
                "true" | "each" => look.accent_strong,
                _ => look.border_strong,
            };
            let label = (!port.label.is_empty()).then(|| {
                let words = port_words(&port.label, look.text_muted, setter);
                setter.port_label(words, middle, Side::Bottom)
            });
            self.exits.push(Exit {
                id: port.id.clone(),
                side: Side::Bottom,
                at: middle,
                color,
                label,
                unused: false,
            });
        }
        if !card.has_error_port() {
            return;
        }
        let middle = Position {
            x: CARD_WIDTH - edge,
            y: self.height / 2.0,
        };
        let words = port_words("Error", look.danger, setter);
        self.exits.push(Exit {
            id: "error".into(),
            side: Side::Right,
            at: middle,
            color: look.danger,
            label: Some(setter.port_label(words, middle, Side::Right)),
            unused: !card.fails_over,
        });
    }

    /// Where a connection leaves a card at `at` by its port `port`, and by which side.
    pub fn leaves(&self, at: Position, port: &str) -> (Position, Side) {
        let exit = self.exits.iter().find(|exit| exit.id == port);
        // A connection from a port the step no longer has leaves from its middle.
        let Some(exit) = exit.or(self.exits.first()) else {
            let middle = Position {
                x: at.x + CARD_WIDTH / 2.0,
                y: at.y + self.height + PORT / 2.0 - f64::from(self.edge),
            };
            return (middle, Side::Bottom);
        };
        let (dx, dy) = match exit.side {
            Side::Bottom => (0.0, PORT / 2.0),
            Side::Right => (PORT / 2.0, 0.0),
        };
        let from = Position {
            x: at.x + exit.at.x + dx,
            y: at.y + exit.at.y + dy,
        };
        (from, exit.side)
    }

    /// Where a connection enters a card at `at`.
    pub fn enters(&self, at: Position) -> Position {
        Position {
            x: at.x + CARD_WIDTH / 2.0,
            y: at.y + f64::from(self.edge) - PORT / 2.0,
        }
    }

    /// The middle of the port connections enter a card at `at` by.
    pub fn entrance(&self, at: Position) -> Position {
        Position {
            x: at.x + CARD_WIDTH / 2.0,
            y: at.y + f64::from(self.edge),
        }
    }

    /// The card's place in the graph, in whole pixels as the page measures one.
    pub fn place(&self, at: Position) -> Rect {
        Rect::new(at, CARD_WIDTH, self.height.round())
    }
}

fn port_words(text: &str, color: Hsla, setter: &Setter) -> (Text, Pixels) {
    let at = point(px(0.), px(0.));
    setter.one(text, setter.font(400.), TEXT_2XS, color, 10_000.0, at)
}

/// The colors a card stands in, by its state.
pub struct Ground {
    pub border: Hsla,
    pub fill: Hsla,
}

/// How a card's border and fill look (`.workflow-card`): `pointed` while the pointer is over it.
pub fn ground(card: &Card, chosen: bool, pointed: bool, look: &Tokens) -> Ground {
    let border = if card.status == CardStatus::Failed || !card.issue.is_empty() {
        look.danger_border
    } else if card.status == CardStatus::Attention {
        look.warning_border
    } else if chosen || card.status == CardStatus::Running {
        look.accent_border
    } else if pointed {
        look.border_hover
    } else {
        look.border
    };
    let fill = match card.kind {
        // `color-mix(in srgb, var(--accent-soft) 40%, var(--surface-1))`
        CardKind::Orchestrator => mix(look.surface_1, look.accent_soft, 0.4),
        _ => look.surface_1,
    };
    Ground { border, fill }
}
