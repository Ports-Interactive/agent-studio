use super::*;
use gpui_kit::rgb;

const WAY: (Duration, Curve) = (Duration::from_millis(260), [0.22, 1., 0.36, 1.]);

fn row(key: &str, sums: bool) -> Row {
    Row {
        key: key.to_owned().into(),
        name: format!("named {key}").into(),
        sums,
        draw: Rc::new(|_, _| div().into_any_element()),
    }
}

/// Lays rows out one under another from `top`, 30 pixels each, and answers how far below its
/// place each is drawn.
fn lay(moves: &mut Moves, rows: &[Row], top: f32, now: Instant) -> Vec<f32> {
    for row in rows {
        moves.drawn(&row.key);
    }
    let mut laid = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        let place = px(top + at as f32 * 30.);
        let below = moves.place(&"group".into(), (&row.key, at == 0), place, now, WAY);
        laid.push(below.as_f32());
    }
    laid
}

#[test]
fn the_rows_below_one_that_folds_slide_up_and_it_fades_where_it_was() {
    let (group, now) = (SharedString::from("group"), Instant::now());
    let later = |ms| now + Duration::from_millis(ms);
    let mut moves = Moves::default();
    let three = [row("a", true), row("b", false), row("c", false)];
    moves.changed(&group, &[], &three, now);
    assert_eq!(moves.came.len(), 3);
    assert_eq!(lay(&mut moves, &three, 100., now), [0., 0., 0.]);
    // The chat scrolled meanwhile: only where rows are in their group counts.
    let two = [three[0].clone(), three[2].clone()];
    moves.changed(&group, &three, &two, later(2000));
    assert!(moves.came.is_empty(), "none of them is new");
    let gone = moves.gone(&group, Duration::from_millis(260), later(2000));
    assert_eq!(gone.len(), 1);
    assert_eq!(gone[0].top, px(30.));
    assert_eq!(lay(&mut moves, &two, 40., later(2010)), [0., 30.]);
    let on_its_way = lay(&mut moves, &two, 40., later(2060))[1];
    assert!(on_its_way > 0. && on_its_way < 30.);
    assert_eq!(lay(&mut moves, &two, 40., later(2280)), [0., 0.]);
    let gone = moves.gone(&group, Duration::from_millis(260), later(2270));
    assert!(gone.is_empty());
    assert_eq!(lay(&mut moves, &two, 40., later(2300)), [0., 0.]);
}

#[test]
fn a_row_folded_while_the_others_slide_has_them_go_on_from_where_they_are() {
    let (group, now) = (SharedString::from("group"), Instant::now());
    let later = |ms| now + Duration::from_millis(ms);
    let mut moves = Moves::default();
    let rows = [
        row("a", true),
        row("b", false),
        row("c", false),
        row("d", false),
    ];
    moves.changed(&group, &[], &rows, now);
    lay(&mut moves, &rows, 0., now);
    let three = [rows[0].clone(), rows[2].clone(), rows[3].clone()];
    moves.changed(&group, &rows, &three, now);
    lay(&mut moves, &three, 0., now);
    let half = lay(&mut moves, &three, 0., later(40))[2];
    let two = [rows[0].clone(), rows[3].clone()];
    moves.changed(&group, &three, &two, later(40));
    let from = lay(&mut moves, &two, 0., later(40))[1];
    assert!((from - (half + 30.)).abs() < 0.1, "{from} after {half}");
}

#[test]
fn a_first_call_that_folds_turns_into_the_summary_in_its_place() {
    let (group, now) = (SharedString::from("group"), Instant::now());
    let mut moves = Moves::default();
    let calls = [row("a", false), row("b", false)];
    moves.changed(&group, &[], &calls, now);
    lay(&mut moves, &calls, 0., now);
    let later = now + Duration::from_secs(5);
    let summed = [row("a", true), row("b", false)];
    moves.changed(&group, &calls, &summed, later);
    assert!(moves.drawn(&"a".into()).is_some(), "the summary comes");
    assert!(moves.drawn(&"b".into()).is_none());
    assert!(moves.gone(&group, Duration::from_secs(1), later).is_empty());
    assert_eq!(lay(&mut moves, &summed, 0., later), [0., 0.]);
}

#[test]
fn rows_whose_group_begins_off_the_screen_go_to_their_places_at_once() {
    let (group, now) = (SharedString::from("group"), Instant::now());
    let mut moves = Moves::default();
    let rows = [row("a", true), row("b", false), row("c", false)];
    lay(&mut moves, &rows, 0., now);
    // Of the next frame only the last is on screen.
    moves.drawn(&"c".into());
    let below = moves.place(&group, (&"c".into(), false), px(10.), now, WAY);
    assert_eq!(below, px(0.));
    let two = [rows[0].clone(), rows[2].clone()];
    moves.changed(&group, &rows, &two, now);
    moves.drawn(&"c".into());
    let below = moves.place(&group, (&"c".into(), false), px(-20.), now, WAY);
    assert_eq!(below, px(0.));
}

#[test]
fn what_changes_is_told_from_what_was_so_from_the_first() {
    let (name, now) = (SharedString::from("tool:a"), Instant::now());
    let mut moves = Moves::default();
    assert_eq!(moves.since(&name, "stands", 1, now), None);
    let later = now + Duration::from_secs(1);
    assert_eq!(moves.since(&name, "stands", 1, later), None);
    assert_eq!(moves.since(&name, "stands", 2, later), Some(later));
    let after = later + Duration::from_secs(1);
    assert_eq!(moves.since(&name, "stands", 2, after), Some(later));
    assert_eq!(moves.since(&name, "within", 2, after), None);
}

#[test]
fn the_veil_leaves_words_as_quiet_as_they_were_and_its_gap_crosses_them() {
    // The themes the app comes with, dark and light.
    for colors in [
        [0xececee, 0xb4b4bb, 0x111113],
        [0x18181b, 0x3f3f46, 0xffffff],
    ] {
        let [text, quiet, ground] = colors.map(rgb);
        let hidden = veil(text.into(), quiet.into(), ground.into());
        let read = |text: f32, ground: f32| text + (ground - text) * hidden;
        for (made, wanted) in [
            (read(text.r, ground.r), quiet.r),
            (read(text.g, ground.g), quiet.g),
            (read(text.b, ground.b), quiet.b),
        ] {
            assert!((made - wanted).abs() < 0.015, "{made} for {wanted}");
        }
    }
    // The gap is the 60 pixels after the veil's first 100: it comes in from before a verb 100
    // pixels wide, and goes until it is past it.
    for (ms, left) in [(0, 160.), (720, 80.), (1440, 0.), (2000, 0.), (2400, 160.)] {
        let swept = swept(Duration::from_millis(ms), px(100.)).as_f32();
        assert!((swept - left).abs() < 0.1, "{swept} at {ms}");
    }
}
