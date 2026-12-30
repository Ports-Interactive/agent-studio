//! Steering: what is written while a reply runs, sent to that reply rather than after it
//! (`steer` in src/routes/+page.svelte).
use super::{images::Attached, send::Post, standing::Running};
use crate::model::{About, HasModel, new_id};
use gpui_kit::{App, SharedString, Task};
use serde_json::{Value, json};
use std::collections::HashMap;

/// A message sent to a running reply whose answer was lost goes again as the one it was.
struct Attempt {
    key: String,
    id: SharedString,
}

/// By the run of the reply and the sub-agent it is about, or none for the reply itself. A chat and its fork have
/// their sub-agents by the same names.
type To = (SharedString, SharedString);

#[derive(Default)]
pub struct Steers {
    /// What is on its way to each reply, by its run.
    going: HashMap<SharedString, SharedString>,
    /// What went last without an answer.
    attempts: HashMap<To, Attempt>,
}

fn to(run: &str, about: Option<&About>) -> To {
    let who = about.map(|about| about.id.clone()).unwrap_or_default();
    (run.to_owned().into(), who)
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
        let to = to(&run, post.about.as_ref());
        let known = self.attempts.get(&to);
        let known = known.filter(|known| known.key == key);
        let id = known.map_or_else(new_id, |known| known.id.clone());
        let attempt = Attempt {
            key,
            id: id.clone(),
        };
        self.attempts.insert(to, attempt);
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
        if let Some(about) = &post.about {
            input["about"] = json!(about);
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

    /// The reply of `run` answered to what is `about` somebody. One that took it is asked nothing again.
    pub fn answered(&mut self, run: &str, about: Option<&About>, took: bool) {
        self.going.remove(run);
        if took {
            self.attempts.remove(&to(run, about));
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
