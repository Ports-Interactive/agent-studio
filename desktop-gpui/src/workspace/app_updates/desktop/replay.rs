//! Optional UI journey. The harness supplies expected calls and synthetic
//! events in the disposable host's tmp folder. There is no installer, package,
//! remote transport, credential, settings file or shell command in this path.
use super::*;
use std::path::Path;

pub(super) fn enabled(ws: &Workspace) -> bool {
    ws.inspect.is_some()
        && native::installed_verification().is_none()
        && std::env::var_os("STUDIO_GPUI_TEST_CLI_DIR").is_some()
        && std::env::var_os("STUDIO_GPUI_PROFILE").is_some()
        && std::env::var_os("STUDIO_GPUI_TEST_APP_UPDATES").is_some_and(|v| v == "1")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replay {
    expected: Value,
    #[serde(default)]
    events: Vec<Value>,
    reply: Reply,
}

fn script(root: &Path, method: &str, args: &Value) -> Result<Replay, ()> {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    let ordinary = |path: &Path, dir: bool| {
        fs::symlink_metadata(path).is_ok_and(|m| {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    return false;
                }
            }
            if dir { m.is_dir() } else { m.is_file() }
        })
    };
    let temp = root.join("tmp");
    let path = temp.join(format!("qa-{method}.json"));
    if !root.is_absolute()
        || !ordinary(root, true)
        || !ordinary(&root.join(".studio-qa"), false)
        || root
            .join(".studio-installed-clis")
            .try_exists()
            .unwrap_or(true)
        || root.join(".studio-native").try_exists().unwrap_or(true)
        || !ordinary(&temp, true)
        || !ordinary(&path, false)
    {
        return Err(());
    }
    let replay: Replay =
        serde_json::from_slice(&fs::read(path).map_err(|_| ())?).map_err(|_| ())?;
    if replay.expected != *args {
        return Err(());
    }
    if method == "install_app_update" {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(temp.join("qa-update-receipt.json"))
            .map_err(|_| ())?;
        file.write_all(args.to_string().as_bytes())
            .map_err(|_| ())?;
        file.sync_all().map_err(|_| ())?;
    }
    Ok(replay)
}

pub(super) fn send(
    s: &mut Studio,
    method: &'static str,
    args: Value,
    done: Callback,
    w: &mut Window,
    cx: &mut Context<Studio>,
) {
    let instance = s.ws().instance.clone();
    let root = crate::profile_dir().map(Path::to_owned);
    cx.spawn_in(w, async move |weak, app| {
        let request = app
            .background_executor()
            .spawn(async move {
                root.as_deref()
                    .ok_or(())
                    .and_then(|root| script(root, method, &args))
            })
            .await;
        let _ = weak.update_in(app, |s, w, cx| {
            if s.ws().instance != instance || !enabled(s.ws()) {
                return;
            }
            let reply = match request {
                Ok(trace) => {
                    for event in trace.events {
                        s.app_updates_event(event, cx);
                    }
                    trace.reply
                }
                Err(()) => Err("Unexpected QA update request.".to_owned()),
            };
            done(s, reply, w, cx);
        });
    })
    .detach();
}
