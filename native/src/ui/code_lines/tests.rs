use super::*;

fn texts(code: &Code) -> Vec<&str> {
    (0..code.count()).map(|at| code.line(at).text).collect()
}

#[test]
fn a_text_comes_apart_at_its_line_endings() {
    assert_eq!(
        texts(&Code::new("one\ntwo\r\n\nfour")),
        ["one", "two", "", "four"]
    );
    assert_eq!(texts(&Code::new("one\n")), ["one"]);
    assert_eq!(texts(&Code::new("\n\n")), ["", ""]);
    assert!(texts(&Code::new("")).is_empty());
    let code = Code::new("a\nbb").numbered(Some(41));
    assert_eq!(code.line(1).numbers, [Some(42), None]);
    assert_eq!(code.longest(), [1, 0]);
}

#[test]
fn a_line_is_as_high_as_a_browser_makes_it() {
    // In 64ths of a pixel, on a display at 150%.
    let high = |size: f32, times: f32| {
        let line = code_leading(px(size), times, 1.5);
        (line.as_f32() * 1.5 * 64.).round()
    };
    assert_eq!(high(13., 1.45), 1809.);
    assert_eq!(high(14., 1.6), 2150.);
    // As 1.x's page has a heading with the line under it, and a name to edit, in larger text.
    let larger = 16. / 13.;
    assert_eq!(high(16. * larger, 1.25) + high(12. * larger, 1.6), 4630.);
    assert_eq!(high(16. * larger, 1.45), 2740.);
}

#[test]
fn colors_come_apart_with_the_lines() {
    let run = |end, color| Run {
        end,
        paint: Paint {
            color,
            ..Paint::default()
        },
    };
    // A comment over two lines, then a word.
    let code = Code::new("abc\ndefg\nh").painted(vec![
        run(1, Syntax::Plain),
        run(6, Syntax::Comment),
        run(7, Syntax::Plain),
        run(10, Syntax::Keyword),
    ]);
    let parts = |at: usize| {
        let paints = code.line(at).paints.into_iter();
        paints
            .map(|(range, paint)| (range, paint.color))
            .collect::<Vec<_>>()
    };
    assert_eq!(parts(0), [(1..3, Syntax::Comment)]);
    assert_eq!(parts(1), [(0..2, Syntax::Comment), (3..4, Syntax::Keyword)]);
    assert_eq!(parts(2), [(0..1, Syntax::Keyword)]);
}

#[test]
fn tabs_reach_their_stops_and_what_has_no_letter_takes_no_room() {
    assert_eq!(shown("a\tb", 4), "a   b");
    assert_eq!(shown("a\tb", 2), "a b");
    assert_eq!(shown("\t\tx", 4), "        x");
    assert_eq!(shown("\u{1b}[31mred", 4), "[31mred");
    assert!(matches!(shown("plain é", 4), Cow::Borrowed(_)));
    let text = "a\tbé\tc";
    for (at, _) in text.char_indices() {
        assert_eq!(moved(text, 4, moved(text, 4, at, false), true), at);
    }
    assert_eq!(moved(text, 4, 2, false), 4);
}

/// The places of many marks are found in one go.
#[test]
fn places_in_a_line_are_found_as_one_by_one() {
    let text = "\tone\u{7}\ttwo é\t\tthree\t";
    let places = text.char_indices().map(|(at, _)| at).chain([text.len()]);
    let mut walk = Walk::new(text, 4);
    for at in places {
        assert_eq!(walk.drawn(at), moved(text, 4, at, false), "{at}");
    }
}

#[test]
fn the_longest_few_lines_are_known() {
    let lengths = [3, 9, 1, 7, 9, 2, 8];
    assert_eq!(longest(lengths.into_iter()), [1, 4, 6, 3]);
    assert_eq!(longest([5].into_iter()), [0]);
    assert!(longest([].into_iter()).is_empty());
}

#[test]
fn headings_among_the_lines_take_more_room() {
    let set = Set {
        font: gpui_kit::font("Geist Mono"),
        size: px(10.),
        leading: px(20.),
        color: gpui_kit::red(),
        faint: gpui_kit::red(),
        selection: gpui_kit::red(),
        along: px(0.),
        left: px(0.),
        right: px(0.),
        numbers: Vec::new(),
        stays: None,
        head: [px(3.), px(10.)],
        tabs: 4,
    };
    let heads = [0, 3];
    let tops: Vec<f32> = (0..5).map(|at| set.top(at, &heads).as_f32()).collect();
    assert_eq!(tops, [0., 26., 46., 66., 92.]);
    for (y, at) in [(0., 0), (25., 0), (26., 1), (70., 3), (95., 4), (900., 4)] {
        assert_eq!(set.at(px(y), 5, &heads), at, "{y}");
    }
}
