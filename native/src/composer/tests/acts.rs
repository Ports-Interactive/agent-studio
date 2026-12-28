//! What the box does as its user has it: what Enter does, where a message goes that is sent while a
//! reply runs, and what comes back into it.
use super::*;
use crate::look;

fn running(settings: Value) -> Value {
    chat(ONE, "Runs", settings, json!({ "status": "running" }))
}

fn at(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

impl Stand<'_> {
    fn acts(&mut self, what: &str, to: &str) {
        self.cx
            .update(|_, cx| look::set(&format!("do.{what}"), json!(to), cx));
        settle(self.cx);
    }

    fn steered(&self) -> Vec<Value> {
        let asked = self.app.asked("steer_run").into_iter();
        asked.map(|asked| asked["input"]["text"].clone()).collect()
    }

    fn plans(&mut self) -> bool {
        self.cx
            .update(|_, cx| cx.model().next.read(cx).settings(cx).plans())
    }
}

#[gpui_kit::test]
fn enter_begins_another_line_where_its_user_has_it_so(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.acts("enter", "line");
    stand.fill("One");
    stand.press("enter");
    stand.types("Two");
    assert_eq!(stand.text(), "One\nTwo");
    assert!(stand.sent().is_empty());
    stand.press("ctrl-enter");
    assert_eq!(stand.last_text(), "One\nTwo");
    assert_eq!(stand.text(), "");
}

#[gpui_kit::test]
fn ctrl_enter_sends_the_other_way_while_a_reply_runs(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(codex())]), at(ONE), cx);
    stand.fill("After it");
    stand.press("enter");
    stand.fill("Into it");
    stand.press("ctrl-enter");
    assert_eq!(
        (stand.queued(), stand.steered()),
        (vec!["After it".into()], vec!["Into it".into()])
    );
    // The other way round where its user has it steer.
    stand.acts("working", "steer");
    stand.fill("Into it too");
    stand.press("enter");
    stand.fill("After that");
    stand.click("steer");
    assert_eq!(stand.queued(), ["After it", "After that"]);
    assert_eq!(stand.steered(), ["Into it", "Into it too"]);
    // A command waits for the next reply whatever its user has.
    stand.fill("/test-skill now");
    stand.press("enter");
    assert_eq!((stand.queued().len(), stand.steered().len()), (3, 2));
}

#[gpui_kit::test]
fn a_message_that_waits_goes_into_the_reply_or_back_into_the_box(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(codex())]), at(ONE), cx);
    for text in ["First", "Second", "Third"] {
        stand.fill(text);
        stand.press("enter");
    }
    let id = |at: usize, stand: &Stand| {
        let settings = stand.app.settings();
        settings["queuedMessages"][at]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let first = id(0, &stand);
    stand.click(&format!("queued/{first}/steer"));
    assert_eq!(stand.steered(), ["First"]);
    assert_eq!(
        (stand.queued(), stand.text()),
        (vec!["Second".into(), "Third".into()], String::new())
    );
    // The up key takes the last back into an empty box, and moves the caret in any other.
    stand.click("message");
    stand.press("up");
    assert_eq!(
        (stand.queued(), stand.text()),
        (vec!["Second".to_owned()], "Third".into())
    );
    stand.press("up");
    assert_eq!(stand.queued(), ["Second"]);
    let second = id(0, &stand);
    stand.click(&format!("queued/{second}/back"));
    assert_eq!(stand.text(), "Second\n\nThird");
    assert!(stand.queued().is_empty() && !stand.shows("queued"));
}

#[gpui_kit::test]
fn shift_tab_plans_first_and_a_chip_says_so(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("message");
    stand.press("shift-tab");
    assert!(stand.plans() && stand.shows("chip/plan"));
    stand.types("Look");
    assert_eq!(stand.text(), "Look", "the keyboard stays");
    stand.click("chip/plan");
    assert!(!stand.plans() && !stand.shows("chip/plan"));
    // With a key of its user's own, Shift+Tab goes back as anywhere else.
    stand
        .cx
        .update(|_, cx| look::set("keys.plan", json!("Ctrl P"), cx));
    stand.click("message");
    stand.press("shift-tab");
    stand.types("!");
    assert!(!stand.plans());
    assert_eq!(stand.text(), "Look");
}

/// The box as its user has it: on a card, in one line, or with room for more.
#[gpui_kit::test]
fn the_box_has_three_shapes(cx: &mut TestAppContext) {
    let idle = chat(ONE, "Idle", codex(), json!({}));
    let mut stand = open(workspace(vec![idle]), at(ONE), cx);
    let high = |shape: &str, stand: &mut Stand| {
        stand
            .cx
            .update(|_, cx| look::set("composer", json!(shape), cx));
        settle(stand.cx);
        place("composer", stand.cx).unwrap().size.height
    };
    let [card, line, tall] = ["card", "line", "tall"].map(|shape| high(shape, &mut stand));
    assert!(line < card && card < tall, "{line} {card} {tall}");
}

#[gpui_kit::test]
fn the_tools_are_those_its_user_chose_and_the_rest_are_in_the_menu(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    let tools = |tools: Value, stand: &mut Stand| {
        stand.cx.update(|_, cx| look::set("tools", tools, cx));
        settle(stand.cx);
    };
    // From the start + and Templates, which the menu has as well.
    tools(json!(look::Arranged::default().tools), &mut stand);
    for tool in ["mode", "fast", "attach", "compare", "branch"] {
        assert!(!stand.shows(tool), "{tool}");
    }
    for way in [&["templates"][..], &["plus", "menu/Templates"]] {
        for name in way {
            stand.click(name);
        }
        assert!(stand.shows("templates-dialog"), "{way:?}");
        stand.press("escape");
        assert!(!stand.shows("templates-dialog"), "{way:?}");
    }
    tools(json!(["plus"]), &mut stand);
    assert!(!stand.shows("templates"));
    stand.click("plus");
    stand.click("menu/Plan first");
    assert!(stand.plans());
    tools(json!(["mode", "fast"]), &mut stand);
    assert!(!stand.shows("plus"));
    stand.click("mode");
    assert!(!stand.plans());
}
