//! What a reader does with what is beside a chat: a page an agent made, and the cards that open one.
use super::*;

#[gpui_kit::test]
fn a_viewer_shows_the_page_or_its_source_and_saves_it(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    let run = window.ask("first");
    window.says(&run, vec![show_("counter", 1, "Counter: 1/2")]);
    window.browsing.load(window.cx);
    let web = window.browsing.of(&page_of("counter", 1));
    assert_eq!(web.heard("show").len(), 1);
    window.is_told("a page");
    window.click("tab/Source");
    window.is_read("Source of Counter: 1/2");
    window.is_told("the source of a page");
    window.click("tab/Preview");
    // Loaded again, the page begins anew.
    window.click("page/again");
    let shows = window.browsing.of(&page_of("counter", 1));
    shows.load(window.cx);
    assert!(!shows.heard("show").is_empty());
    let staged = window.staged.clone();
    staged.answers("save_artifact", |_| Err("The disk is full.".into()));
    window.click("page/save");
    window.is_seen("The disk is full.");
    staged.answers("save_artifact", |_| {
        Ok(json!("C:/Downloads/Counter 12.html"))
    });
    window.click("page/save");
    window.is_seen("Saved to Downloads");
    let asked = staged.asked("save_artifact");
    assert_eq!(asked[1]["filename"], "Counter 12.html");
    assert_eq!(asked[1]["source"], page_of("counter", 1));
    assert_eq!(asked[1]["language"], "html");
}

/// An older version of a page is looked at from its bar.
#[gpui_kit::test]
fn an_older_version_is_looked_at(cx: &mut TestAppContext) {
    let page = |revision: u64| {
        json!([{ "id": "notes", "revision": revision, "title": "Notes", "language": "html",
            "source": page_of("notes", revision) }])
    };
    let reply = |id: &str, revision: u64| {
        json!({ "id": id, "role": "assistant", "status": "complete", "createdAt": "",
            "runId": format!("run-{id}"), "blocks": [], "artifacts": page(revision) })
    };
    let mut window = open(json!([reply("one", 1), reply("two", 2)]), cx);
    window.opens(Beside::Artifact {
        message: "two".into(),
        id: "notes".into(),
    });
    window.is_seen("Version 2");
    window.click("page/version");
    window.is_told("the versions of a page");
    keys("end enter", window.cx);
    window.is_seen("Version 1");
    window.browsing.load(window.cx);
    window.browsing.of(&page_of("notes", 1));
}

/// The pages of a reply open from their cards.
#[gpui_kit::test]
fn cards_open_what_they_name(cx: &mut TestAppContext) {
    // Html it only explains is code there, and a page from beneath the answer.
    let answer = "```svg\n<svg/>\n```\n\nUse flexbox:\n\n```html\n<div>Hi</div>\n```";
    let messages = json!([{
        "id": "reply", "role": "assistant", "status": "complete", "createdAt": "",
        "blocks": [{ "type": "markdown", "text": answer }],
        "publishedArtifacts": [{ "id": REPORT, "revision": 1, "url": address(REPORT),
            "title": "Report" }],
        "screens": [{ "id": "screen", "revision": 1, "title": "Builds",
            "environmentId": "here" }],
    }]);
    let mut window = open(messages, cx);
    for name in [
        "Report Page",
        "Builds Screen",
        "SVG artifact 1 Drawing",
        "HTML artifact 2 Page",
    ] {
        window.is_read(name);
    }
    window.click("reply/written/reply:0:0");
    window.shows("SVG artifact 1");
    window.click(&format!("reply/page/{REPORT}"));
    window.shows("Report");
    window.click("page/browser");
    assert_eq!(window.cx.opened_url(), Some(address(REPORT)));
    window.click("reply/screen/screen");
    window.cx.update(|_, cx| {
        let place = cx.model().nav.read(cx).place().clone();
        let screen = Place::Screen {
            environment: "here".into(),
            id: "screen".into(),
        };
        assert_eq!(place, screen);
    });
}
