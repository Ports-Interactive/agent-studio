//! Steering: what is written while a reply runs, sent to that reply rather than after it
//! (docs/STEERING.md; `steer` in src/routes/+page.svelte).
use super::{images::Attached, send::Post, standing::Running};
use crate::model::{HasModel, new_id};
use gpui_kit::{App, SharedString, Task};
use serde_json::{Value, json};
use std::collections::HashMap;

/// A message sent to a running reply whose answer was lost goes again as the one it was.
struct Attempt {
    run: SharedString,
    key: String,
    id: SharedString,
}

#[derive(Default)]
pub struct Steers {
    /// What is on its way to each reply, by its run.
    going: HashMap<SharedString, SharedString>,
    attempt: Option<Attempt>,
}

/// What a message says to a running reply: a skill as Codex names one, and an image alone by its
/// name.
fn said(post: &Post) -> String {
    let written = post.text.trim();
    let skill = post.skills.first();
    let named = skill.filter(|skill| {
        let rest = written.strip_prefix('/');
        rest.is_some_and(|rest| rest.starts_with(&*skill.name))
    });
    if named.is_some() {
        return format!("${}", &written[1..]);
    }
    if !written.is_empty() {
        return written.to_owned();
    }
    let names: Vec<&str> = post.images.iter().map(|image| &*image.name).collect();
    names.join(", ")
}

impl Steers {
    /// What is on its way to the reply of `run`.
    pub fn going(&self, run: Option<&SharedString>) -> Option<&SharedString> {
        self.going.get(run?)
    }

    /// Sends `post` to the reply `running`. The answer comes once it took it, or refused it.
    pub fn send(
        &mut self,
        running: &Running,
        post: &Post,
        cx: &mut App,
    ) -> Task<Result<(), String>> {
        let Some(run) = running.run.clone() else {
            return Task::ready(Err("This reply has ended.".into()));
        };
        let text = said(post);
        let ids = post.images.iter().map(|image: &Attached| &*image.id);
        let key: Vec<&str> = std::iter::once(text.as_str()).chain(ids).collect();
        let key = key.join("\n");
        let known = self.attempt.as_ref();
        let known = known.filter(|known| known.run == run && known.key == key);
        let id = known.map_or_else(new_id, |known| known.id.clone());
        self.attempt = Some(Attempt {
            run: run.clone(),
            key,
            id: id.clone(),
        });
        self.going
            .insert(run.clone(), post.text.trim().to_owned().into());
        let mut input = json!({ "id": id, "text": text });
        for (name, list) in [
            ("images", json!(post.images)),
            ("skills", json!(post.skills)),
            ("mentions", json!(post.mentions)),
        ] {
            if list.as_array().is_some_and(|list| !list.is_empty()) {
                input[name] = list;
            }
        }
        let model = cx.model();
        let host = model.workspace.read(cx);
        let host = host.host_of(running.connection.as_deref());
        let asked = json!({
            "runId": run, "input": input, "connectionId": running.connection,
        });
        let steered = model.client.at::<Value>(&host, "steer_run", asked);
        cx.spawn(async move |_| steered.await.map(drop))
    }

    /// The reply of `run` answered. One that took it is asked nothing again.
    pub fn answered(&mut self, run: &str, took: bool) {
        self.going.remove(run);
        if took {
            self.attempt = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SkillReference;

    #[test]
    fn a_skill_is_named_as_codex_names_one_and_an_image_alone_by_its_name() {
        let skill = SkillReference {
            name: "review".into(),
            path: "/skills/review".into(),
        };
        let post = |text: &str, skills: Vec<SkillReference>| Post {
            text: text.into(),
            skills,
            ..Post::default()
        };
        assert_eq!(
            said(&post(" /review it ", vec![skill.clone()])),
            "$review it"
        );
        assert_eq!(said(&post("Plain /review", vec![skill])), "Plain /review");
        let image = |name: &str| Attached {
            name: name.to_owned().into(),
            ..Attached::default()
        };
        let pictures = Post {
            images: vec![image("a.png"), image("b.png")],
            ..Post::default()
        };
        assert_eq!(said(&pictures), "a.png, b.png");
    }
}
