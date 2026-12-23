//! Everything Model context writes is told to whoever does not see it, in each of its tabs and however
//! what it shows stands.
use super::*;
use crate::testing::{reads, silent};

#[track_caller]
fn tells(line: &str, cx: &mut VisualTestContext) {
    let told = reads(cx);
    assert!(told.iter().any(|told| told == line), "{line}: {told:#?}");
}

#[track_caller]
fn all_is_told(when: &str, cx: &mut VisualTestContext) {
    let mut silent = silent(cx);
    // Its button says of which skill.
    silent.retain(|text| text != "Use in next message");
    assert_eq!(silent, Vec::<String>::new(), "{when}");
}

#[gpui_kit::test]
fn what_an_agent_is_given_is_read_aloud(cx: &mut TestAppContext) {
    let mut found = inventory(vec![
        file("CLAUDE.md", 400_978),
        entry("deploy", "skills", "reported"),
        entry("draw", "skills", "disabled"),
    ]);
    found["truncated"] = true.into();
    found["notes"] = json!(["Hooks are read from the profile alone."]);
    let staged = staged("claude", Vec::new(), cx);
    staged.holds("read_context");
    let cx = open(cx);
    tells("Status Inspecting the selected CLI profile…", cx);
    all_is_told("while it is read", cx);
    staged.release("read_context", Ok(found.clone()));
    settle(cx);
    tells("Label Large instruction files", cx);
    all_is_told("the instructions", cx);
    for tab in ["Skills", "Memories", "Hooks"] {
        click(&format!("context/tab/{tab}"), cx);
        all_is_told(tab, cx);
    }
    write("context/filter", "nothing has this", cx);
    all_is_told("a filter nothing has", cx);
    staged.answers("read_context", |_| Err("The folder is gone.".into()));
    click("context/again", cx);
    let told = reads(cx);
    let checked = |line: &&String| {
        line.starts_with("Status Checked") && line.ends_with("Showing last saved result")
    };
    assert!(told.iter().any(|line| checked(&line)), "{told:#?}");
    all_is_told("once it could not be read again", cx);
}

#[gpui_kit::test]
fn a_files_cut_is_read_aloud(cx: &mut TestAppContext) {
    let mut found = inventory(vec![file("AGENTS.md", 400_978)]);
    found["provider"] = "codex".into();
    found["instructionLimit"] = 32_768.into();
    let staged = staged("codex", Vec::new(), cx);
    staged.answers("read_context", move |_| Ok(found.clone()));
    let cx = open(cx);
    tells("Label Instruction files cut", cx);
    all_is_told("a file that is cut", cx);
}

#[gpui_kit::test]
fn the_plugins_and_what_becomes_of_them_are_read_aloud(cx: &mut TestAppContext) {
    let staged = staged("claude", Vec::new(), cx);
    staged.holds("manage_plugins");
    let cx = open(cx);
    click("context/tab/Plugins", cx);
    tells("Status Waiting for the selected CLI…", cx);
    all_is_told("while the CLI is asked", cx);
    let listed = json!({
        "plugins": [{ "id": "fixture@local", "name": "Fixture", "version": "1.0",
            "scope": "user", "enabled": true }],
        "details": ["Skills (1)", "Hooks (2)"], "message": "Saved for the next reply.",
    });
    staged.release("manage_plugins", Ok(listed.clone()));
    staged.answers("manage_plugins", move |_| Ok(listed.clone()));
    settle(cx);
    cx.simulate_resize(size(px(1200.), px(1600.)));
    click("plugin/fixture@local/details", cx);
    all_is_told("a plugin's details", cx);
    click("plugin/fixture@local/toggle", cx);
    tells("Status Saved for the next reply.", cx);
    click("plugin/fixture@local/uninstall", cx);
    click("plugin/fixture@local/evaluate", cx);
    click("plugins/temporary", cx);
    all_is_told("its questions and forms", cx);
    staged.answers("manage_plugins", |_| Err("The CLI is not there.".into()));
    click("plugins/again", cx);
    tells("Label The CLI is not there.", cx);
    all_is_told("what went wrong", cx);
}

#[gpui_kit::test]
fn the_servers_and_their_sign_in_are_read_aloud(cx: &mut TestAppContext) {
    let mut docs = entry("docs-mcp", "mcps", "needsAuth");
    docs["detail"] = "https://example.com/mcp".into();
    let mut same = entry("other-mcp", "mcps", "connected");
    same["detail"] = docs["detail"].clone();
    let staged = staged("claude", vec![docs, same], cx);
    staged.answers("manage_mcp", |_| {
        Ok(json!({
            "status": "pending", "operationId": SIGN_IN, "callbackAllowed": true,
            "authorizationUrl": "https://example.com/oauth?state=synthetic", "servers": [],
            "message": "Waiting for CLI confirmation.",
        }))
    });
    let cx = open(cx);
    click("context/tab/MCPs", cx);
    click("servers/add", cx);
    all_is_told("the form of a new one", cx);
    click("servers/add", cx);
    click("server/docs-mcp/sign-out", cx);
    all_is_told("whether to sign out", cx);
    click("server/docs-mcp/stay", cx);
    click("server/docs-mcp/sign-in", cx);
    tells("Status Waiting for CLI confirmation.", cx);
    click("servers/callback", cx);
    all_is_told("a sign-in", cx);
}

#[gpui_kit::test]
fn the_native_prompt_is_read_aloud(cx: &mut TestAppContext) {
    let staged = staged("claude", Vec::new(), cx);
    staged.holds("read_native_instructions");
    let cx = open(cx);
    click("context/tab/Native prompt", cx);
    tells("Status Reading the conversation’s native record…", cx);
    all_is_told("while it is read", cx);
    let mut found = recorded("New");
    found["notice"] = "Another model wrote it.".into();
    staged.release("read_native_instructions", Ok(found));
    settle(cx);
    click("prompt/0", cx);
    all_is_told("what was recorded", cx);
    staged.answers("read_native_instructions", |_| Err("No record.".into()));
    click("prompt/again", cx);
    let told = reads(cx);
    assert!(
        told.iter()
            .any(|line| line.ends_with("could not be read. No record.")),
        "{told:#?}"
    );
    all_is_told("once it could not be", cx);
}
