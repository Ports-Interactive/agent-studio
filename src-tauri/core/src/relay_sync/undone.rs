//! What of a reply's edits is undone, as its message tells it (src/lib/undone-edits.ts, whose rules these
//! follow). `undoneEdits` names the files under a revision of its own, so that what was brought back since is
//! told from what an older copy still says; the computer that ran the reply writes it (undo.rs). `filesUndone`
//! is all that releases before it know: every file is undone, a mark their merges only ever add. It counts
//! where there is no `undoneEdits`, and stays beside one it does not agree with where an older release brings
//! it back, since those would add it again at every sync.
use super::json::{get, list, number_or, truthy};
use crate::undo::Found;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const EDITS: &str = "undoneEdits";
const ALL: &str = "filesUndone";

/// `undoneEdits` of a message.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edits {
    pub revision: u64,
    /// The files as the reply's recorded edits name them.
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
}

/// How a reply is marked.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Marked {
    run_id: String,
    files_undone: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    undone_edits: Option<Edits>,
}

fn marked(message: &Value) -> bool {
    truthy(message.get(ALL))
}

/// Whether any edit of the reply is undone, which its next reply hears.
pub fn is_undone(files_undone: Option<bool>, edits: Option<&Edits>) -> bool {
    edits.map_or(files_undone == Some(true), |edits| {
        edits.all || !edits.files.is_empty()
    })
}

/// The marks of two copies of one reply together: those of the later revision.
pub fn merge(a: &Value, b: &Value, merged: &mut Map<String, Value>) {
    let revision = |edits: &Value| number_or(Some(edits), "revision", 0.0);
    let all = |edits: &Value| truthy(edits.get("all"));
    let later = match (get(a, EDITS), get(b, EDITS)) {
        (None, None) => {
            if marked(a) || marked(b) {
                merged.insert(ALL.into(), true.into());
            }
            return;
        }
        (Some(one), None) | (None, Some(one)) => one,
        (Some(one), Some(other)) => {
            let rank = |edits: &Value| (revision(edits), all(edits), list(edits, "files").len());
            if rank(other) > rank(one) {
                other
            } else {
                one
            }
        }
    };
    // What an older release still says stays with what is told here.
    let lingers = |copy: &Value| {
        marked(copy)
            && get(copy, EDITS).is_none_or(|own| revision(own) == revision(later) && !all(own))
    };
    let whole = all(later) || lingers(a) || lingers(b);
    merged.insert(EDITS.into(), later.clone());
    if whole {
        merged.insert(ALL.into(), true.into());
    } else {
        merged.remove(ALL);
    }
}

/// Marks the replies of the chat as `found` tells of their files, and answers how each is marked. No text
/// where they are marked so already.
pub fn mark(chat: &str, found: &[Found]) -> (Option<String>, Vec<Marked>) {
    let Ok(mut conversation) = serde_json::from_str::<Value>(chat) else {
        return (None, Vec::new());
    };
    let (mut changed, mut marks) = (false, Vec::new());
    let messages = conversation["messages"].as_array_mut();
    for message in messages.into_iter().flatten() {
        let run = message["runId"].as_str();
        let Some(found) = found.iter().find(|found| Some(&*found.run) == run) else {
            continue;
        };
        let known = get(message, EDITS).and_then(|own| Edits::deserialize(own).ok());
        let mut edits = known;
        let is = match &edits {
            Some(edits) => {
                edits.all == found.all && (edits.all || same_files(&edits.files, &found.files))
            }
            None => marked(message) == found.all && (found.all || found.files.is_empty()),
        };
        if !is {
            let told = Edits {
                revision: edits.map_or(0, |edits| edits.revision) + 1,
                files: found.files.clone(),
                all: found.all,
            };
            message[EDITS] = serde_json::json!(told);
            match found.all {
                true => message[ALL] = true.into(),
                false => {
                    message.as_object_mut().map(|message| message.remove(ALL));
                }
            }
            edits = Some(told);
            changed = true;
        }
        marks.push(Marked {
            run_id: found.run.clone(),
            files_undone: marked(message),
            undone_edits: edits,
        });
    }
    if !changed {
        return (None, marks);
    }
    let revision = conversation["historyRevision"].as_u64().unwrap_or(0) + 1;
    conversation["historyRevision"] = revision.into();
    (serde_json::to_string(&conversation).ok(), marks)
}

fn same_files(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|file| b.contains(file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn merged(a: &Value, b: &Value) -> Value {
        let mut both = a.as_object().cloned().unwrap();
        merge(a, b, &mut both);
        Value::Object(both)
    }

    /// The same whichever of the two is this computer's copy.
    fn together(a: Value, b: Value, both: Value) {
        assert_eq!(merged(&a, &b), both, "{a} with {b}");
        assert_eq!(merged(&b, &a), both, "{b} with {a}");
        // It rests there: neither copy changes it once it was taken in.
        assert_eq!(merged(&both, &a), both, "{both} with {a} again");
        assert_eq!(merged(&both, &b), both, "{both} with {b} again");
    }

    fn told(revision: u64, files: &[&str]) -> Value {
        json!({ "undoneEdits": { "revision": revision, "files": files } })
    }

    fn whole(revision: u64) -> Value {
        json!({ "filesUndone": true, "undoneEdits": { "revision": revision, "files": ["a"], "all": true } })
    }

    #[test]
    fn what_was_told_last_stands_on_every_device() {
        together(json!({}), told(1, &["a"]), told(1, &["a"]));
        together(told(1, &["a"]), whole(2), whole(2));
        // Brought back: the mark goes, and no copy from before brings it back.
        together(whole(1), told(2, &[]), told(2, &[]));
        together(whole(3), told(2, &[]), whole(3));
        together(told(1, &["a"]), told(2, &["b"]), told(2, &["b"]));
    }

    #[test]
    fn an_older_release_tells_of_all_files_or_of_none() {
        let old = json!({ "filesUndone": true });
        together(json!({}), old.clone(), old.clone());
        together(old.clone(), whole(1), whole(1));
        // It would add its mark again at each sync, so that stays, and says nothing: `undoneEdits` does.
        let lingers = json!({ "filesUndone": true, "undoneEdits": { "revision": 2, "files": [] } });
        together(old.clone(), told(2, &[]), lingers.clone());
        assert!(!is_undone(
            Some(true),
            Some(&Edits::deserialize(&lingers["undoneEdits"]).unwrap())
        ));
        // What such a release sends has no `undoneEdits`, which it takes from no other copy.
        together(old, lingers.clone(), lingers.clone());
        together(json!({}), told(2, &["a"]), told(2, &["a"]));
        // The next Undo of them starts anew.
        together(lingers, whole(3), whole(3));
        assert!(is_undone(Some(true), None) && !is_undone(None, None));
    }

    #[test]
    fn a_reply_is_marked_with_its_files_and_once() {
        let chat = json!({"id": "chat", "historyRevision": 4, "messages": [
            {"id": "a", "role": "assistant", "runId": "one"},
            {"id": "b", "role": "assistant", "runId": "two", "filesUndone": true},
        ]});
        let found = |run: &str, files: &[&str], all: bool| Found {
            run: run.into(),
            files: files.iter().map(|file| (*file).into()).collect(),
            all,
        };
        let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        let (text, marks) = mark(
            &chat.to_string(),
            &[
                found("one", &["a.ts"], false),
                found("two", &["b.ts"], true),
            ],
        );
        let first = read(&text.unwrap());
        assert_eq!(first["historyRevision"], 5);
        assert_eq!(
            first["messages"][0]["undoneEdits"],
            json!({ "revision": 1, "files": ["a.ts"] })
        );
        assert!(first["messages"][0].get("filesUndone").is_none());
        assert_eq!(
            first["messages"][1], chat["messages"][1],
            "an older mark says it already"
        );
        assert_eq!(
            json!(marks),
            json!([
                { "runId": "one", "filesUndone": false, "undoneEdits": { "revision": 1, "files": ["a.ts"] } },
                { "runId": "two", "filesUndone": true },
            ])
        );
        let all = found("one", &["a.ts", "c.ts"], true);
        let (text, _) = mark(&first.to_string(), std::slice::from_ref(&all));
        let undone = read(&text.unwrap());
        assert_eq!(undone["messages"][0]["filesUndone"], true);
        assert_eq!(undone["messages"][0]["undoneEdits"]["revision"], 2);
        assert_eq!(mark(&undone.to_string(), &[all]).0, None);
        // Brought back, the mark is gone, and what was told of last is that.
        let (text, marks) = mark(
            &undone.to_string(),
            &[found("one", &[], false), found("two", &[], false)],
        );
        let back = read(&text.unwrap());
        assert_eq!(back["historyRevision"], 7);
        for (at, revision) in [(0, 3), (1, 1)] {
            assert!(back["messages"][at].get("filesUndone").is_none());
            assert_eq!(
                back["messages"][at]["undoneEdits"],
                json!({ "revision": revision, "files": [] })
            );
        }
        assert_eq!(marks.len(), 2);
        assert_eq!(
            mark(&back.to_string(), &[found("three", &["x"], true)]),
            (None, Vec::new())
        );
    }
}
