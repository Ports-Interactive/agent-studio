//! App-server test peer for GPUI's revision journey. All pages are generated
//! under the explicitly marked test home. Control files let the driver exercise
//! each state in the UI before the next real show_artifact call.
use super::{super::home, Server};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

const CHANNELS: [&str; 3] = ["desktop", "chromium", "webkit"];

fn folder(channel: &str) -> PathBuf {
    assert!(CHANNELS.contains(&channel));
    let root = home();
    assert!(root.parent().unwrap().join(".studio-qa").is_file());
    let folder = root.join(format!("artifact-revisions-{channel}"));
    assert!(folder.join("ready").is_file());
    folder
}

pub(super) fn begin(server: &Server, prompt: &str) -> bool {
    let Some(channel) = CHANNELS
        .iter()
        .find(|channel| prompt.contains(&format!("[artifact-revisions-{channel}]")))
    else {
        return false;
    };
    issue(server, channel, 0);
    true
}

fn issue(server: &Server, channel: &str, step: usize) {
    let (id,title,extension,body)=match step{
        0=>("invalid","Refused","txt","Unlabelled text.".to_owned()),
        1|2|5|6=>{
            let (id,title)=match step{
                1=>("atlas","Atlas one"),
                2=>("atlas","Atlas two"),
                5=>("clock","Clock two"),
                _=>("atlas","Atlas four")
            };
            let body=format!(r#"<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>
<style>body{{font:16px system-ui;background:#f9f6ec;color:#242735;margin:24px}}button{{font:inherit}}</style></head>
<body><h1>{title}</h1><button onclick="this.textContent='Active'">Activate</button><div style="height:2000px"></div></body></html>"#);
            (id,title,"html",body)
        }
        3=>("atlas","Atlas SVG","svg",r##"<svg xmlns="http://www.w3.org/2000/svg" width="100%" viewBox="0 0 360 280">
<rect width="360" height="280" rx="8" fill="#172639"/><path d="M0 190L110 110L230 140L360 40V280H0Z" fill="#33695a"/>
<circle cx="251" cy="74" r="25" fill="#f2bd74"/><text x="24" y="247" fill="white" font-family="system-ui" font-size="24">Atlas · Lima</text></svg>"##.to_owned()),
        4|7=>("clock",if step==4{"Clock one"}else{"Clock three"},"html",r#"<!doctype html><title>Clock</title><button onclick="this.textContent='Active'">Activate</button>"#.to_owned()),
        _=>unreachable!()
    };
    let file = folder(channel).join(format!("{step}.{extension}"));
    fs::write(&file, body).unwrap();
    server.dynamic(
        &format!("studio-artifacts-{channel}-{step}"),
        "show_artifact",
        json!({"id":id,"title":title,"path":file}),
    );
}

pub(super) fn resume(server: &Server, key: &str, result: &Value) {
    let (channel, step) = key
        .strip_prefix("studio-artifacts-")
        .unwrap()
        .split_once('-')
        .unwrap();
    let step = step.parse::<usize>().unwrap();
    let folder = folder(channel);
    let status = result["contentItems"][0]["text"].as_str().unwrap();
    if step == 0 {
        assert_eq!(result["success"], false);
        assert!(status.contains("is not an HTML or SVG page"));
        issue(server, channel, 1);
        return;
    }
    assert_eq!(result["success"], true);
    let images = result["contentItems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| {
            v["type"] == "inputImage"
                && v["imageUrl"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("data:image/png;base64,iVBORw0KGgo"))
        })
        .count();
    assert!(images == 4 || (images == 0 && status.contains("could not be previewed")));
    fs::write(folder.join(format!("preview-{step}")), images.to_string()).unwrap();
    if step == 7 {
        server.message(
            "Atlas and clock.\n\n<!-- artifact:atlas -->\n\n<!-- artifact:clock -->",
            "final_answer",
        );
        server.end("completed");
        return;
    }
    let gate = folder.join(format!("continue-{step}"));
    let deadline = Instant::now() + Duration::from_secs(120);
    while !gate.exists() {
        if folder.join("stop").exists() || Instant::now() >= deadline {
            server.end("failed");
            return;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    issue(server, channel, step + 1);
}
