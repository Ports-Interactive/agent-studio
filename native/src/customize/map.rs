//! The window as a small drawing, 298 by 196: where each of its parts is as it is arranged now, and what is
//! drawn there. A part is pressed on it, and framed in the window as the pointer passes it.
use super::{choices::part, choose, over};
use crate::{
    kit::{El, el, svg},
    look::arranged::{Arranged, Edge, PanelAt, SideKind},
    model::HasModel,
};
use gpui_kit::{
    App, FocusHandle, InteractiveElement as _, KeyDownEvent, SharedString,
    StatefulInteractiveElement as _,
};
use std::{collections::HashMap, fmt::Write as _};

const WIDE: f32 = 298.;
const HIGH: f32 = 196.;

type Place = [f32; 4];

/// The drawing, and where the parts are on it, in the order the arrows go along them.
pub(super) struct Map {
    pub svg: String,
    pub parts: Vec<(&'static str, Place)>,
}

/// What is drawn so far.
struct Pen(String);

impl Pen {
    fn block(&mut self, [x, y, wide, high]: Place, kind: &str, round: f32) {
        if wide > 0. && high > 0. {
            let _ = write!(
                self.0,
                r#"<rect class="m-{kind}" x="{x}" y="{y}" width="{wide}" height="{high}" rx="{round}"/>"#
            );
        }
    }

    fn line(&mut self, x: f32, y: f32, wide: f32, kind: &str) {
        self.block([x, y, wide, 2.4], kind, 1.2);
    }

    /// Lines of text, `gap` from one to the next.
    fn lines(&mut self, x: f32, y: f32, wide: f32, count: usize, gap: f32) {
        for (at, share) in [1., 0.84, 0.93, 0.6]
            .into_iter()
            .cycle()
            .take(count)
            .enumerate()
        {
            self.line(x, y + at as f32 * gap, wide * share, "line");
        }
    }
}

pub(super) fn map(own: &Arranged) -> Map {
    let mut pen = Pen(format!(r#"<svg viewBox="0 0 {WIDE} {HIGH}">"#));
    let side = match own.side.kind {
        SideKind::List => 92.,
        SideKind::Rail => 24.,
        SideKind::Hidden => 10.,
    };
    let left = own.side.at == Edge::Left;
    let (at, main) = (
        if left { 0. } else { WIDE - side },
        if left { side } else { 0. },
    );
    let wide = WIDE - side;
    let low = own.panel.at == PanelAt::Bottom;
    let (panel_wide, panel_high) = if low { (wide, 50.) } else { (84., HIGH - 20.) };
    let (panel_x, panel_y) = (main + wide - panel_wide, HIGH - panel_high);
    let chat = if low { wide } else { wide - panel_wide };
    let chat_high = if low { HIGH - 50. } else { HIGH };
    match own.side.kind {
        SideKind::List => list(&mut pen, at, side),
        SideKind::Rail => {
            let marks = ["line", "line", "acc", "info", "need", "text", "info"];
            for (y, kind) in [8., 24., 50., 64., 78., 92., 106.].into_iter().zip(marks) {
                pen.block([at + 8.5, y, 7., 7.], kind, 2.);
            }
            pen.block([at + 8.5, HIGH - 13., 7., 7.], "line", 2.);
        }
        SideKind::Hidden => {}
    }
    let sheet = main + if left { 0. } else { 4. };
    pen.block([sheet, 20., wide - 4., HIGH - 24.], "bg", 5.);
    match own.top.tabs {
        true => {
            pen.block([main + 6., 5., 52., 20.], "bg", 4.);
            pen.block([main + 12., 9.5, 5.4, 5.4], "acc", 1.4);
            pen.line(main + 21., 11., 28., "text");
            pen.block([main + 68., 9.5, 5.4, 5.4], "info", 1.4);
            pen.line(main + 77., 11., 30., "line");
        }
        false => pen.block([main + 6., 4., wide - 14., 12.], "none", 3.),
    }
    head_and_chat(&mut pen, main, chat, chat_high);
    match low {
        true => pen.block([panel_x, panel_y, panel_wide - 4., 0.8], "rim", 0.),
        false => pen.block([panel_x, 20., 0.8, HIGH - 24.], "rim", 0.),
    }
    for (at, (x, wide)) in [(0., 13.), (20., 17.), (44., 15.)].into_iter().enumerate() {
        pen.line(
            panel_x + 8. + x,
            panel_y + 7.,
            wide,
            if at == 0 { "text" } else { "line" },
        );
    }
    if low {
        for at in 0..4 {
            pen.block(
                [panel_x + 8. + at as f32 * 45., panel_y + 16., 41., 24.],
                "box",
                3.,
            );
        }
    } else {
        for at in 0..4 {
            let (x, y) = ((at % 2) as f32 * 35.5, (at / 2) as f32 * 25.);
            pen.block([panel_x + 7. + x, panel_y + 20. + y, 33., 22.], "box", 3.);
        }
        pen.lines(panel_x + 8., panel_y + 78., 62., 4, 8.);
        pen.block([panel_x + 7., panel_y + 114., 68., 10.], "box", 3.);
    }
    pen.0.push_str("</svg>");
    Map {
        svg: pen.0,
        parts: vec![
            ("sidebar", [at, 0., side, HIGH]),
            ("now", [at, 19., side, 14.]),
            ("row", [at, 45., side, 15.]),
            ("footer", [at, HIGH - 17., side, 17.]),
            ("tabs", [main, 0., wide, 20.]),
            ("header", [main, 20., chat, 19.]),
            ("messages", [main, 39., chat, chat_high - 39. - 52.]),
            (
                "composer",
                [main, chat_high - 52., chat, if low { 52. } else { 48. }],
            ),
            (
                "panel",
                [panel_x, panel_y, panel_wide - 4., panel_high - 4.],
            ),
        ],
    }
}

/// The sidebar with its list of chats.
fn list(pen: &mut Pen, at: f32, wide: f32) {
    pen.block([at + 7., 7., wide - 14., 9.], "box", 3.);
    pen.block([at + 9., 24., 5., 5.], "text", 1.2);
    pen.line(at + 18., 25.3, 15., "text");
    for (n, kind) in ["need", "bad", "acc", "acc", "line"]
        .into_iter()
        .enumerate()
    {
        pen.block([at + wide - 34. + n as f32 * 5., 23.5, 2.6, 6.], kind, 1.);
    }
    for (n, (x, wide)) in [(0., 14.), (19., 17.), (41., 16.), (62., 14.)]
        .into_iter()
        .enumerate()
    {
        pen.line(at + 8. + x, 38., wide, if n == 0 { "text" } else { "line" });
    }
    pen.block([at + 4., 46., wide - 8., 13.], "box", 3.);
    let kinds = [
        "acc", "info", "need", "text", "info", "acc", "bad", "need", "info",
    ];
    let names = [48., 40., 52., 34., 46., 50., 38., 44., 30.];
    for (n, (kind, wide)) in kinds.into_iter().zip(names).enumerate() {
        let down = n as f32 * 13.4;
        pen.block([at + 9., 49.2 + down, 6.6, 6.6], kind, 1.6);
        pen.line(
            at + 20.,
            51.3 + down,
            wide,
            if n == 0 { "text" } else { "line" },
        );
    }
    for (n, high) in [4., 7., 5.].into_iter().enumerate() {
        pen.block(
            [at + 9. + n as f32 * 4.2, HIGH - 5. - high, 2.6, high],
            "line",
            0.8,
        );
    }
    pen.block([at + wide - 16., HIGH - 12., 7., 7.], "line", 2.);
}

/// The head of a chat, its messages as far as they have room, and the message box with the limits.
fn head_and_chat(pen: &mut Pen, x: f32, wide: f32, high: f32) {
    pen.block([x + 10., 28., 46., 2.6], "text", 1.2);
    for n in 0..3 {
        pen.block([x + wide - 15. - n as f32 * 11., 26., 6., 6.], "line", 1.6);
    }
    pen.block([x, 38.5, wide, 0.8], "rim", 0.);
    pen.block([x + wide - 58., 46., 48., 11.], "box", 4.);
    let fits = |y: f32, tall: f32| y + tall <= high - 52.;
    if fits(64., 6.) {
        pen.block([x + 10., 64., 6., 6.], "acc", 1.5);
        pen.line(x + 20., 65.8, 22., "text");
    }
    if fits(76., 9.) {
        pen.lines(x + 20., 76., wide - 36., 2, 6.4);
    }
    if fits(92., 18.) {
        pen.block([x + 20., 92., wide - 32., 18.], "box", 3.);
        pen.line(x + 25., 96., wide - 62., "bad");
        pen.line(x + 25., 102.5, wide - 52., "ok");
    }
    if fits(117., 9.) {
        pen.lines(x + 20., 117., wide - 40., 2, 6.4);
    }
    if fits(133., 9.) {
        pen.lines(x + 20., 133., wide - 52., 1, 6.4);
    }
    pen.block([x + 9., high - 48., wide - 18., 29.], "box", 5.);
    pen.line(x + 16., high - 41., 34., "line");
    pen.block([x + wide - 24., high - 31., 9., 8.], "acc", 2.2);
    for (n, used) in [7., 12., 17.].into_iter().enumerate() {
        let at = x + 10. + n as f32 * 31.;
        pen.line(at, high - 12., 20., "box");
        pen.line(at, high - 12., used, if n == 0 { "line" } else { "need" });
    }
}

/// The drawing with its parts to press, `chosen` among them. `places` holds the keyboard's on each.
pub(super) fn draw(
    own: &Arranged,
    chosen: &'static str,
    places: &HashMap<&'static str, FocusHandle>,
    cx: &App,
) -> El {
    let Map { svg: drawn, parts } = map(own);
    let picking = cx.model().frame.read(cx).picking;
    let order: Vec<&'static str> = parts.iter().map(|own| own.0).collect();
    let focuses = places.clone();
    let steps = move |event: &KeyDownEvent, window: &mut gpui_kit::Window, cx: &mut App| {
        let way = match event.keystroke.key.as_str() {
            "right" | "down" => 1,
            "left" | "up" => order.len() - 1,
            _ => return,
        };
        cx.stop_propagation();
        let at = order.iter().position(|id| *id == chosen).unwrap_or(0);
        let to = order[(at + way) % order.len()];
        choose(to, cx);
        if let Some(focus) = focuses.get(to) {
            focus.focus(window, cx);
        }
    };
    let buttons = parts.into_iter().map(|(id, [x, y, wide, high])| {
        let own = part(id);
        let on = id == chosen;
        let place = format!(
            "left:{:.2}%;top:{:.2}%;width:{:.2}%;height:{:.2}%",
            x / WIDE * 100.,
            y / HIGH * 100.,
            wide / WIDE * 100.,
            high / HIGH * 100.,
        );
        let button = el("button.mp")
            .key(SharedString::from(format!("map/{id}")))
            .role("radio")
            .ticked(on)
            .says(own.name)
            .style(place)
            .child(el("span").child(own.short))
            // The pointer on one of those within the sidebar is on that one alone.
            .block_mouse_except_scroll()
            .on_hover(move |on, _, cx| match on {
                true => over::point_out(Some(id), cx),
                false if !picking => over::let_go(id, cx),
                false => {}
            })
            .press(move |_, _, cx| choose(id, cx));
        match places.get(id) {
            Some(focus) => button.focused_by(&focus.clone().tab_stop(on)),
            None => button,
        }
    });
    let buttons: Vec<El> = buttons.collect();
    el("div.map")
        .key("map")
        .role("radiogroup")
        .says("Parts of the window")
        .on_key_down(steps)
        .child(svg(&drawn))
        .children(buttons)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_drawing_stands_as_the_window_does() {
        let of = |over: serde_json::Value| map(&Arranged::of(&over));
        let place = |map: &Map, id: &str| map.parts.iter().find(|own| own.0 == id).unwrap().1;
        let usual = of(json!({}));
        assert_eq!(place(&usual, "sidebar"), [0., 0., 92., HIGH]);
        assert_eq!(place(&usual, "panel")[0], WIDE - 84.);
        let turned =
            of(json!({ "side": { "at": "right", "kind": "rail" }, "panel": { "at": "bottom" } }));
        assert_eq!(place(&turned, "sidebar"), [WIDE - 24., 0., 24., HIGH]);
        assert_eq!(place(&turned, "composer")[0], 0.);
        assert_eq!(place(&turned, "panel"), [0., HIGH - 50., WIDE - 28., 46.]);
        assert!(
            !turned.svg.contains("m-none")
                && of(json!({ "top": { "tabs": false } }))
                    .svg
                    .contains("m-none")
        );
    }
}
