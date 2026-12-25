//! Input templates (tests/input-templates.spec.ts): written, filled in over the draft, edited and
//! deleted.
use super::*;

const TEMPLATE: &str = "00000000-0000-4000-8000-000000000401";

fn with_template(name: &str, body: &str) -> Value {
    let mut workspace = workspace(vec![]);
    workspace["inputTemplates"] = json!([{ "id": TEMPLATE, "name": name, "body": body }]);
    workspace
}

fn kept(stand: &Stand) -> Value {
    stand.app.settings()["inputTemplates"].clone()
}

fn row(part: &str) -> String {
    format!("template/{TEMPLATE}{part}")
}

#[gpui_kit::test]
fn a_template_is_written_and_filled_in_after_the_draft(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.fill("Existing draft  ");
    stand.click("templates");
    assert!(!stand.shows("template-search/none"));
    // A new one begins with what is written, and its name has the keyboard.
    stand.click("new-template");
    stand.types("Review a change");
    stand.click("template-text");
    crate::testing::choose_all(stand.cx);
    stand.types("Review {{change}}. Focus on {{areas to check}}. {{ change }}");
    stand.click("save-template");
    let saved = kept(&stand);
    assert_eq!(saved[0]["name"], "Review a change");
    let id = saved[0]["id"].as_str().unwrap().to_owned();

    // Nothing goes in while a field is empty.
    stand.click(&format!("template/{id}/use"));
    stand.click("insert-template");
    assert!(stand.shows("templates-dialog"));
    stand.click("template-field/change");
    stand.types("Login flow");
    stand.click("template-field/areas to check");
    stand.types("{{change}} $& <b>");
    stand.click("insert-template");
    assert!(!stand.shows("templates-dialog"));
    let result = "Existing draft  \n\nReview Login flow. Focus on {{change}} $& <b>. Login flow";
    assert_eq!(stand.text(), result);
    assert_eq!(stand.caret(), result.len());
    assert!(stand.sent().is_empty());
    assert!(!stand.app.settings().to_string().contains("Login flow"));
    stand.types("!");
    assert_eq!(stand.text(), format!("{result}!"), "it has the keyboard");
}

#[gpui_kit::test]
fn a_template_is_edited_and_deleted(cx: &mut TestAppContext) {
    let mut stand = open(
        with_template("Old", "Use {{constructor}}"),
        Place::NewChat,
        cx,
    );
    stand.click("templates");
    stand.click(&row("/edit"));
    crate::testing::choose_all(stand.cx);
    stand.types("Explain a topic");
    stand.click("template-text");
    crate::testing::choose_all(stand.cx);
    stand.types("Broken {{field");
    stand.click("save-template");
    assert_eq!(
        kept(&stand)[0]["name"],
        "Old",
        "what is broken is not saved"
    );
    crate::testing::choose_all(stand.cx);
    stand.types("Explain ");
    // A field goes in where the caret is, its name selected to be written over.
    stand.click("add-field");
    stand.types("topic");
    stand.click("save-template");
    let saved = kept(&stand);
    assert_eq!(saved[0]["body"], "Explain {{topic}}");
    assert_eq!(saved[0]["name"], "Explain a topic");
    assert_eq!(saved[0]["id"], TEMPLATE);

    stand.click(&row("/edit"));
    stand.click("delete-template");
    stand.press("escape");
    assert_eq!(kept(&stand).as_array().unwrap().len(), 1);
    stand.click("delete-template");
    stand.click("sure/yes");
    assert!(!stand.shows(&row("")));
    assert_eq!(kept(&stand), json!([]));
    stand.press("escape");
    assert!(!stand.shows("templates-dialog"));
}

#[gpui_kit::test]
fn a_template_another_device_changed_is_not_written_over(cx: &mut TestAppContext) {
    let mut stand = open(
        with_template("Shared", "Write about {{topic}}"),
        Place::NewChat,
        cx,
    );
    stand.click("templates");
    stand.click(&row("/edit"));
    stand.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let change = |raw: &mut serde_json::Map<String, Value>| {
                raw["inputTemplates"][0]["body"] = "New version {{topic}}".into();
            };
            workspace.change_settings(change, cx);
        });
    });
    settle(stand.cx);
    stand.click("template-text");
    stand.types("Stale ");
    stand.click("save-template");
    assert!(stand.shows("template-error"));
    assert_eq!(kept(&stand)[0]["body"], "New version {{topic}}");
}

#[gpui_kit::test]
fn templates_close_with_the_chat_they_were_opened_over(cx: &mut TestAppContext) {
    let mut stand = open(with_template("Notes", "Notes"), Place::NewChat, cx);
    stand.click("templates");
    assert!(stand.shows("templates-dialog"));
    stand.go(Place::Settings);
    assert!(!stand.shows("templates-dialog"));
}

#[gpui_kit::test]
fn templates_are_found_by_their_names(cx: &mut TestAppContext) {
    let mut stand = open(with_template("Release notes", "Notes"), Place::NewChat, cx);
    stand.click("templates");
    stand.click("template-search");
    stand.types("RELEASE");
    assert!(stand.shows(&row("")));
    stand.types("x");
    assert!(!stand.shows(&row("")));
}
