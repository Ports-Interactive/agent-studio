//! The files of a chat's project, for the map of where it read and wrote, and one of them whole. Both
//! are read where the chat runs, and only within its folder.
use super::{command, git, making, Place};
use serde::Deserialize;
use serde_json::{json, Value};
use std::process::Stdio;

const NO_TEXT: &str = "This file is no text.";
const GONE: &str = "This file is not there.";

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    /// Every file of the folder's repository, those git ignores left out, with its lines.
    List { path: String },
    /// The text of one of them, by its place in the folder.
    Read { path: String, file: String },
}

/// Every file of a folder's repository with how many lines it has, none for one that is no text.
async fn lines(place: &Place, path: &str) -> Result<Vec<(String, Option<u64>)>, String> {
    let known = [
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ];
    // Files kept outside git's own storage are pictures, sounds and worlds of gigabytes.
    let counted = [
        "grep",
        "--untracked",
        "-z",
        "-I",
        "-c",
        "",
        "--",
        ".",
        ":(exclude,attr:filter=lfs)",
    ];
    let (known, counted) = tokio::join!(
        git(place, path, &known, &[], None),
        git(place, path, &counted, &[], None),
    );
    // Git answers a search that found nothing as one that failed.
    Ok(counts(&known?, &counted.unwrap_or_default()))
}

fn counts(known: &[u8], counted: &[u8]) -> Vec<(String, Option<u64>)> {
    let known = String::from_utf8_lossy(known);
    let counted = String::from_utf8_lossy(counted);
    let counted: std::collections::HashMap<&str, u64> = counted
        .lines()
        .filter_map(|line| {
            let (path, count) = line.split_once('\0')?;
            Some((path, count.parse().ok()?))
        })
        .collect();
    let mut files: Vec<_> = known
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(|path| (path.to_owned(), counted.get(path).copied()))
        .collect();
    files.sort();
    files.dedup();
    files
}

/// Whether `file` names something within a folder, by its slashes.
fn within(file: &str) -> bool {
    let parts = || file.split('/');
    !file.is_empty()
        && !file.contains(['\\', ':', '\0'])
        && parts().all(|part| !part.is_empty() && part != "." && part != "..")
}

fn read_here(folder: &str, file: &str) -> Result<Vec<u8>, String> {
    let gone = |_| GONE.to_string();
    let root = std::fs::canonicalize(folder).map_err(gone)?;
    let whole = std::fs::canonicalize(root.join(file)).map_err(gone)?;
    // A link may lead out of the folder.
    if !whole.starts_with(&root) {
        return Err(GONE.into());
    }
    std::fs::read(whole).map_err(gone)
}

async fn read(place: &Place, folder: String, file: String) -> Result<String, String> {
    if !within(&file) {
        return Err(GONE.into());
    }
    let bytes = match place {
        Place::Here => crate::panics::spawn_blocking(move || read_here(&folder, &file))
            .await
            .map_err(|error| error.to_string())??,
        Place::Wsl(_) => {
            let mut command = command(place, "cat", &[]);
            command.arg("--").arg(place.join(&folder, &file));
            let output = command.stdin(Stdio::null()).output().await;
            let output = output.map_err(|_| "WSL is not available.")?;
            if !output.status.success() {
                return Err(GONE.into());
            }
            output.stdout
        }
    };
    if bytes.contains(&0) {
        return Err(NO_TEXT.into());
    }
    String::from_utf8(bytes).map_err(|_| NO_TEXT.into())
}

/// Answers a window's request about the files of a folder of one of this computer's environments.
pub async fn manage(
    app: crate::App,
    environment_id: String,
    request: Request,
) -> Result<Value, String> {
    let distribution = crate::folders::environment_distribution(&app, &environment_id)?;
    let linux = distribution.is_some() || !cfg!(windows);
    let place = distribution.map_or(Place::Here, Place::Wsl);
    match request {
        Request::List { path } => {
            crate::folders::validate_path(&path, linux)?;
            making::ready(&app, &environment_id, &path).await;
            Ok(json!(lines(&place, &path).await?))
        }
        Request::Read { path, file } => {
            crate::folders::validate_path(&path, linux)?;
            making::ready(&app, &environment_id, &path).await;
            Ok(json!(read(&place, path, file).await?))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_no_text_has_no_lines() {
        let counted = counts(b"src/a.ts\0logo.png\0empty.txt\0", b"src/a.ts\x0012\n");
        assert_eq!(
            counted,
            [
                ("empty.txt".into(), None),
                ("logo.png".into(), None),
                ("src/a.ts".into(), Some(12))
            ]
        );
    }

    #[tokio::test]
    async fn a_folders_files_are_listed_and_read_and_none_outside_it() {
        let whole = tempfile::tempdir().unwrap();
        let folder = whole.path().join("pool");
        std::fs::create_dir_all(folder.join("src")).unwrap();
        let path = folder.to_string_lossy().into_owned();
        git(&Place::Here, &path, &["init", "--quiet"], &[], None)
            .await
            .unwrap();
        std::fs::write(folder.join("src/tide.ts"), "one\ntwo\n").unwrap();
        std::fs::write(folder.join("logo.png"), [0u8, 1, 2, 0]).unwrap();
        std::fs::write(folder.join("left.log"), "x").unwrap();
        std::fs::write(folder.join(".gitignore"), "*.log\n").unwrap();
        std::fs::write(whole.path().join("secret.txt"), "x").unwrap();
        assert_eq!(
            lines(&Place::Here, &path).await.unwrap(),
            [
                (".gitignore".into(), Some(1)),
                ("logo.png".into(), None),
                ("src/tide.ts".into(), Some(2)),
            ]
        );
        let read = |file: &str| read(&Place::Here, path.clone(), file.to_owned());
        assert_eq!(read("src/tide.ts").await.unwrap(), "one\ntwo\n");
        assert_eq!(read("logo.png").await.unwrap_err(), NO_TEXT);
        for outside in [
            "../secret.txt",
            "src/../../secret.txt",
            "",
            "/secret.txt",
            "src/none.ts",
        ] {
            assert_eq!(read(outside).await.unwrap_err(), GONE, "{outside}");
        }
    }
}
