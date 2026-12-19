//! Keep a chat restored from a temporarily inaccessible disk file readable
//! during the first light save. The workspace reader includes such an entry,
//! while the last committed manifest still lists it under "missing".
use crate::chat_files::{Found, Reading, WORKSPACE};
use std::{io, path::Path};

pub(crate) fn lookup(
    root: &Path,
    id: &str,
    opened: Option<&Reading>,
) -> io::Result<Option<String>> {
    let current = WORKSPACE.find(root, id)?;
    if current.is_some() {
        return Ok(current);
    }
    let Some(Reading::Files(files)) = opened else {
        return Ok(None);
    };
    let Some(entry) = files.get(id) else {
        return Ok(None);
    };
    // No fallback to an unlisted, deleted or other generation's file. The
    // original open already checked its name. Check length and identity again
    // in case a different file appeared while this generation was held.
    let Found::Listed(manifest) = WORKSPACE.read(root)? else {
        return Ok(None);
    };
    if !manifest.missing.contains(entry) {
        return Ok(None);
    }
    let text = WORKSPACE.text(root, entry)?;
    #[derive(serde::Deserialize)]
    struct Named {
        id: String,
    }
    let chat: Named = serde_json::from_str(&text)?;
    if chat.id != id {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(text))
}

#[cfg(test)]
mod tests {
    use crate::{
        parts::Opened,
        workspace_file::{self as local, Held},
    };
    use serde_json::{json, Value};
    use std::{collections::HashMap, fs};

    const CHAT: &str = "a0000000-0000-4000-8000-000000000000";
    const OTHER: &str = "b0000000-0000-4000-8000-000000000000";
    const MESSAGE: &str = "c0000000-0000-4000-8000-000000000000";

    #[test]
    fn returned_file_restores_full_work_before_its_first_save() {
        let place = tempfile::tempdir().unwrap();
        let root = place.path();
        let mut held = Held::default();
        let mut chat = json!({"id":CHAT, "title":"Apples", "messages":[
            {"id":MESSAGE, "role":"assistant","status":"complete",
                "blocks":[{"type":"reasoning","text":"Unshown"},{"type":"markdown","text":"Result"}]}
        ]});
        let original = json!({"version":3,"preferences":{},"conversations":[chat]});
        local::save_whole(root, &mut held, original).unwrap();
        let path = fs::read_dir(root.join("chats"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let backup = root.join("withheld");
        fs::rename(&path, &backup).unwrap();
        assert!(matches!(
            local::open(root, &mut held).unwrap(),
            Some(Opened::Parts { lost: 1, .. })
        ));
        let manifest = fs::read(root.join("workspace.json")).unwrap();
        fs::rename(&backup, &path).unwrap();
        let ids = vec![CHAT.to_owned()];
        let mut held = Held::default();
        let Some(Opened::Parts {
            read,
            rest,
            lost: 0,
            ..
        }) = local::open(root, &mut held).unwrap()
        else {
            panic!("A returned file should be read on the next start");
        };
        let light: Value =
            serde_json::from_slice(&local::read_light(root, &held, read, &ids).unwrap()).unwrap();
        assert_eq!(light[0]["kept"], json!([MESSAGE]));
        let saved = || {
            local::read_saved(root, &held, &ids)
                .map(|v| serde_json::from_slice::<Value>(&v).unwrap())
        };
        assert_eq!(saved().unwrap(), json!([chat]));

        // A manifest without this entry cannot recover it from an older read.
        fs::write(
            root.join("workspace.json"),
            br#"{"version":4,"saves":8,"chats":[],"rest":{}}"#,
        )
        .unwrap();
        assert_eq!(saved().unwrap(), json!([null]));
        fs::write(root.join("workspace.json"), &manifest).unwrap();
        let bytes = fs::read(&path).unwrap();
        let wrong = String::from_utf8(bytes.clone())
            .unwrap()
            .replace(CHAT, OTHER);
        fs::write(&path, wrong).unwrap();
        assert!(saved().is_err());
        fs::write(&path, &bytes).unwrap();
        let mut update = light[0]["chat"].clone();
        update["archived"] = json!(true);
        local::save_restoring(
            root,
            &mut held,
            rest,
            vec![serde_json::value::to_raw_value(&update).unwrap()],
            &ids,
            None,
            &HashMap::from([(CHAT.to_owned(), vec![MESSAGE.to_owned()])]),
        )
        .unwrap();
        chat["archived"] = json!(true);
        assert_eq!(
            local::read_whole(root, &mut Held::default())
                .unwrap()
                .unwrap()["conversations"],
            json!([chat])
        );
    }
}
