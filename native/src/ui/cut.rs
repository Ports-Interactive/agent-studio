//! Text in one line, cut short where its box ends as a browser cuts it: after the last letter that
//! leaves room for the ellipsis, wherever in a word that is and whatever stands before it. GPUI's own
//! cut adds up the widths of single letters, which kerned and spaced text is narrower than, and drops
//! the spaces and punctuation before the ellipsis.
use super::Pass;
use gpui_kit::{
    App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
    LineLayout, Pixels, ShapedLine, SharedString, Style, TextAlign, TextRun, Window, point, px,
    size,
};
use std::rc::Rc;

/// `text` in one line, as wide as it is where there is room, and cut short elsewhere.
pub fn cut(text: impl Into<SharedString>) -> Cut {
    Cut {
        text: in_one_line(text.into()),
    }
}

pub struct Cut {
    text: SharedString,
}

/// The text as it was shaped, and what its ellipsis is shaped with.
pub struct Shaped {
    line: ShapedLine,
    run: TextRun,
    size: Pixels,
    height: Pixels,
    align: TextAlign,
}

/// Breaks and runs of spaces as the one space each shows as in a line that never wraps.
fn in_one_line(text: SharedString) -> SharedString {
    let odd = |pair: &[u8]| pair[0].is_ascii_whitespace() && pair[1].is_ascii_whitespace();
    let breaks = text.contains(['\n', '\r', '\t']);
    if !breaks && !text.as_bytes().windows(2).any(odd) {
        return text;
    }
    let words = text.split_ascii_whitespace();
    words.collect::<Vec<_>>().join(" ").into()
}

/// How much of the line fits in `room`: the bytes before the letter that would end beyond it.
fn fits(line: &LineLayout, room: Pixels) -> usize {
    if room <= px(0.) {
        return 0;
    }
    line.index_for_x(room).unwrap_or(line.len)
}

impl Element for Cut {
    type RequestLayoutState = Rc<Shaped>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Pass {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Rc<Shaped>) {
        let style = window.text_style();
        let rem = window.rem_size();
        let text_size = style.font_size.to_pixels(rem);
        let height = style.line_height_in_pixels(rem);
        let run = style.to_run(self.text.len());
        let system = window.text_system();
        let line = system.shape_line(
            self.text.clone(),
            text_size,
            std::slice::from_ref(&run),
            None,
        );
        let width = line.width();
        let shaped = Rc::new(Shaped {
            line,
            run,
            size: text_size,
            height,
            align: style.text_align,
        });
        let id = window.request_measured_layout(Style::default(), move |known, room, _, _| {
            let width = known.width.unwrap_or(match room.width {
                AvailableSpace::Definite(most) => width.min(most),
                AvailableSpace::MinContent => px(0.),
                AvailableSpace::MaxContent => width,
            });
            size(width, height)
        });
        (id, shaped)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Rc<Shaped>,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        shaped: &mut Rc<Shaped>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Shaped {
            line,
            run,
            size,
            height,
            align,
        } = &**shaped;
        let (at, width) = (bounds.origin, bounds.size.width);
        // A box as wide as its text may be a 64th of a pixel narrower.
        if line.width() <= width + px(1. / 64.) {
            let _ = line.paint(at, *height, *align, Some(width), window, cx);
            return;
        }
        const ELLIPSIS: &str = "…";
        let run = TextRun {
            len: ELLIPSIS.len(),
            ..run.clone()
        };
        let system = window.text_system();
        let ellipsis = system.shape_line(ELLIPSIS.into(), *size, &[run], None);
        let (start, _) = line.split_at(fits(line, width - ellipsis.width()));
        let end = point(at.x + start.width(), at.y);
        let _ = start.paint(at, *height, TextAlign::Left, None, window, cx);
        let _ = ellipsis.paint(end, *height, TextAlign::Left, None, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn text_is_cut_after_the_last_letter_that_fits_be_it_a_space(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        cx.update(|window, _| {
            // Letters are 0.6 of their size wide here.
            let text = SharedString::from("Fix: the test");
            let run = window.text_style().to_run(text.len());
            let line = window.text_system().shape_line(text, px(10.), &[run], None);
            assert_eq!(line.width(), px(78.));
            assert_eq!(fits(&line, px(100.)), 13);
            assert_eq!(fits(&line, px(54.1)), 9, "the space before `test` stays");
            assert_eq!(fits(&line, px(53.9)), 8);
            assert_eq!(fits(&line, px(24.1)), 4, "the colon stays");
            assert_eq!(fits(&line, px(3.)), 0);
            assert_eq!(fits(&line, px(-4.)), 0);
        });
    }

    #[test]
    fn breaks_and_runs_of_spaces_show_as_one_space() {
        assert_eq!(in_one_line("Plain text".into()), "Plain text");
        assert_eq!(in_one_line("Two\nlines\t here".into()), "Two lines here");
        assert_eq!(in_one_line("a  b".into()), "a b");
    }
}
