use super::*;
use crate::{
    kit::typed_area,
    testing::{keys, place, reads, settle, stage},
    ui::measured,
};
use gpui_kit::{
    AppContext as _, IntoElement as _, Modifiers, MouseButton, ParentElement as _, Styled as _,
    TestAppContext, VisualTestContext, base::input::TextareaState, div, point, px,
};

/// The words in `text`.
fn of(text: &str) -> Vec<&str> {
    words(text).into_iter().map(|word| &text[word]).collect()
}

#[test]
fn what_is_no_word_of_a_language_is_left_alone() {
    assert_eq!(
        of("Fix the bug, please: it's (re)written."),
        ["Fix", "the", "bug", "please", "it's"]
    );
    assert_eq!(
        of("“Well-known” names—often"),
        ["Well", "known", "names", "often"],
        "words that a dash joins are two"
    );
    let names = "/compact @src/app.ts C:\\Projects https://example.com `npm` v2.0 a_b $HOME x 10";
    assert_eq!(of(names), [""; 0]);
}

/// Every change of a text is read as the whole text would be.
#[test]
fn only_what_changed_is_read_again() {
    let parts = [
        "a", "bc ", " ", "é", "-", "\n", "word", "/x", "’", " wrod ", "1",
    ];
    let mut random = 7_u64;
    let mut next = |below: usize| {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (random >> 33) as usize % below
    };
    let mut seen = Seen::default();
    let mut text = String::new();
    for _ in 0..20_000 {
        let places: Vec<usize> = (0..=text.len())
            .filter(|at| text.is_char_boundary(*at))
            .collect();
        let (one, other) = (places[next(places.len())], places[next(places.len())]);
        // Mostly something short is written, over nothing or over a little.
        let (from, to) = match next(4) {
            0 => (one.min(other), one.max(other)),
            _ => (one, one),
        };
        let written: String = (0..next(4)).map(|_| parts[next(parts.len())]).collect();
        text.replace_range(from..to, &written);
        if text.len() > 200 {
            text.clear();
        }
        seen.follow(&text);
        assert_eq!(seen.text, text);
        assert_eq!(seen.doubtful, words(&text), "{text:?}");
    }
}

/// A field that holds `text`, checked by a dictionary that knows no word but those `known`, and what it
/// was asked.
fn checked_by<'a>(
    known: &'static [&'static str],
    text: &'static str,
    cx: &'a mut TestAppContext,
) -> (
    Entity<TextareaState>,
    Rc<RefCell<Vec<String>>>,
    &'a mut VisualTestContext,
) {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let told = asked.clone();
    cx.update(|cx| {
        let (mut asks, answers) = install(cx);
        cx.spawn(async move |_| {
            while let Some(ask) = asks.next().await {
                let words = match ask {
                    Ask::Words(words) => words,
                    Ask::Learn(word) => {
                        told.borrow_mut().push(format!("learn {word}"));
                        continue;
                    }
                };
                let answer = words.into_iter().map(|word| {
                    told.borrow_mut().push(word.to_string());
                    let guesses = vec!["right".into(), "rite".into()];
                    let is_known = known.contains(&&*word);
                    (word, (!is_known).then_some(guesses))
                });
                if answers.unbounded_send(answer.collect()).is_err() {
                    break;
                }
            }
        })
        .detach();
    });
    let state = Rc::new(RefCell::new(None));
    let kept = state.clone();
    let (_, cx) = stage(cx, move |window, cx| {
        let mut kept = kept.borrow_mut();
        let state = kept
            .get_or_insert_with(|| cx.new(|cx| TextareaState::new(window, cx).default_value(text)));
        let area = typed_area(state, "Notes").rows(4).spelled();
        measured("notes", div().p(px(16.)).child(area)).into_any_element()
    });
    settle(cx);
    let state = state.borrow().clone().unwrap();
    (state, asked, cx)
}

/// What the menu offers after a press of the other button on the beginning of the text.
fn asks(cx: &mut VisualTestContext) -> Vec<String> {
    let field = place("notes", cx).unwrap();
    let at = point(field.left() + px(16.), field.top() + px(18.));
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    settle(cx);
    let lines = reads(cx).into_iter();
    let items = lines.filter_map(|line| line.strip_prefix("MenuItem ").map(str::to_owned));
    items.collect()
}

#[gpui_kit::test]
fn a_wrong_word_is_corrected_from_its_menu(cx: &mut TestAppContext) {
    let (state, asked, cx) = checked_by(&["is", "it"], "Rihgt it is, it is", cx);
    assert_eq!(*asked.borrow(), ["Rihgt", "it", "is"], "each word once");
    let menu = asks(cx);
    assert_eq!(menu[..3], ["right", "rite", "Add to dictionary"]);
    keys("enter", cx);
    let text =
        |cx: &mut VisualTestContext| state.read_with(cx, |state, _| state.value().to_string());
    assert_eq!(text(cx), "right it is, it is");
    // What it was corrected to is a word too, which this dictionary does not know.
    assert_eq!(asked.borrow().last().unwrap(), "right");
}

#[gpui_kit::test]
fn a_word_is_right_once_it_was_added(cx: &mut TestAppContext) {
    let (_, asked, cx) = checked_by(&["is", "it"], "Gizmo it is", cx);
    assert_eq!(asks(cx)[2], "Add to dictionary");
    keys("down down enter", cx);
    assert_eq!(asked.borrow().last().unwrap(), "learn Gizmo");
    assert_eq!(asks(cx)[0], "Cut", "nothing is wrong with it any more");
}

/// What Windows itself says, in whichever of two languages this computer has the dictionary of.
#[cfg(windows)]
#[test]
#[ignore = "asks the dictionaries of this computer"]
fn windows_knows_its_words() {
    let words = [
        ("en-US", "receive", "recieve"),
        ("pt-BR", "receber", "recebber"),
    ];
    let mut knows = Vec::new();
    for (language, right, wrong) in words {
        let own = system::Dictionaries::of(vec![language.to_owned()]);
        assert_eq!(own.guesses(right), None, "{language}");
        if let Some(guesses) = own.guesses(wrong) {
            assert!(guesses.iter().any(|guess| guess == right), "{guesses:?}");
            knows.push(language);
        }
    }
    assert!(!knows.is_empty(), "it has neither dictionary");
}
