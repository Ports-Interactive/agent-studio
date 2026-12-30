//! Run-owned human input. Only native acknowledgment records successful delivery.
use super::{about::About, images::ChatImage, SkillReference};
use crate::{mentions::Mention, protocol::RunEvent, reply_record::refinements, runner::EventSink};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::{mpsc, oneshot};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    pub id: String,
    pub text: String,
}
/// What a message to a running reply carries besides its text, as one that starts a reply does.
/// Codex alone takes any of it into a turn under way (`Session::carries`), but whom it is `about`
/// is told every agent in words. It never joins the receipt, whose shape earlier releases validate
/// strictly: the images and the sub-agent go beside it, and the text keeps what names the rest.
#[derive(Clone, Default)]
pub struct Carried {
    pub images: Vec<ChatImage>,
    pub skills: Vec<SkillReference>,
    pub mentions: Vec<Mention>,
    pub about: Option<About>,
}
impl Carried {
    /// Whether any agent takes it into a turn under way.
    fn is_empty(&self) -> bool {
        self.images.is_empty() && self.skills.is_empty() && self.mentions.is_empty()
    }
    /// Its images are references, whose bytes are put in later (`chat_images::fill`) and which the
    /// message keeps once sent.
    fn valid(&self, text: &str) -> bool {
        self.images
            .iter()
            .all(|image| image.data.is_none() && image.validate().is_ok())
            && self.about.as_ref().is_none_or(About::valid)
            && self.skills.iter().all(SkillReference::valid)
            && self.mentions.iter().all(|mention| {
                crate::mentions::valid(mention) && crate::mentions::has_token(text, &mention.token)
            })
    }
}
/// A message to a running reply as a window sends it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Message {
    id: String,
    text: String,
    #[serde(default)]
    images: Vec<ChatImage>,
    #[serde(default)]
    skills: Vec<SkillReference>,
    #[serde(default)]
    mentions: Vec<Mention>,
    #[serde(default)]
    about: Option<About>,
}
impl Message {
    /// Its text and what it carries, checked as the window sent them.
    pub fn split(self) -> Result<(Input, Carried), String> {
        let carried = Carried {
            images: self.images,
            skills: self.skills,
            mentions: self.mentions,
            about: self.about,
        };
        if !carried.valid(&self.text) {
            return Err(
                "This message holds an image, skill or mention that cannot be sent.".into(),
            );
        }
        let input = Input {
            id: self.id,
            text: self.text,
        };
        Ok((input, carried))
    }
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub id: String,
    pub text: String,
    pub run_id: String,
    pub sequence: usize,
}
struct Run {
    connection: Option<String>,
    ready: bool,
    carries: bool,
    entries: Vec<(Input, Option<Result<(), String>>)>,
    tx: mpsc::UnboundedSender<Delivery>,
}
#[derive(Clone, Default)]
pub struct Hub(Arc<Mutex<HashMap<String, Run>>>);
pub struct Delivery {
    pub input: Input,
    pub carried: Carried,
    ack: oneshot::Sender<Result<(), String>>,
}
impl Delivery {
    /// Its text as the agent whose CLI is that of `provider` reads it.
    pub fn said(&self, provider: &str) -> String {
        match &self.carried.about {
            Some(about) => about.told(&self.input.text, provider),
            None => self.input.text.clone(),
        }
    }
}
pub struct Session {
    hub: Hub,
    run_id: String,
    channel: EventSink,
    pub rx: mpsc::UnboundedReceiver<Delivery>,
}
impl Hub {
    pub fn open(&self, run_id: &str, connection: Option<String>, channel: EventSink) -> Session {
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.lock().unwrap().insert(
            run_id.into(),
            Run {
                connection,
                ready: false,
                carries: false,
                entries: vec![],
                tx,
            },
        );
        Session {
            hub: self.clone(),
            run_id: run_id.into(),
            channel,
            rx,
        }
    }
    #[cfg(test)]
    pub async fn send(
        &self,
        run_id: &str,
        connection: Option<&str>,
        input: Input,
    ) -> Result<(), String> {
        self.deliver(run_id, connection, input, Carried::default())
            .await
    }
    pub async fn deliver(
        &self,
        run_id: &str,
        connection: Option<&str>,
        input: Input,
        carried: Carried,
    ) -> Result<(), String> {
        if uuid::Uuid::parse_str(&input.id).is_err()
            || !refinements::written(&input.text)
            || refinements::is_command(&input.text)
        {
            return Err("Steering requires plain text. Queue commands, skills, and images for the next reply.".into());
        }
        let rx = {
            let mut runs = self.0.lock().map_err(|_| "Steering is unavailable")?;
            let run = runs
                .get_mut(run_id)
                .ok_or("This reply has ended. Your steering was not sent.")?;
            if run.connection.as_deref() != connection {
                return Err("This reply belongs to another connection.".into());
            }
            if let Some((previous, result)) = run.entries.iter().find(|(v, _)| v.id == input.id) {
                if previous != &input {
                    return Err("This steering identity was already used.".into());
                }
                return result.clone().unwrap_or_else(|| {
                    Err(
                        "Delivery is still awaiting confirmation. Check the reply before retrying."
                            .into(),
                    )
                });
            }
            if !carried.is_empty() && !run.carries {
                return Err("Only text reaches this reply while it runs. Queue images, skills and mentions for the next one.".into());
            }
            if !run.ready {
                return Err("This reply is not ready for steering. Keep the draft and try when the agent is running.".into());
            }
            let (ack, rx) = oneshot::channel();
            run.entries.push((input.clone(), None));
            run.tx
                .send(Delivery {
                    input,
                    carried,
                    ack,
                })
                .map_err(|_| "This reply has ended. Your steering was not sent.")?;
            rx
        };
        rx.await.map_err(|_| "The reply ended before confirming steering. Check its saved history before resending.".to_string())?
    }
}
impl Session {
    pub fn ready(&self, ready: bool) {
        if let Ok(mut runs) = self.hub.0.lock() {
            if let Some(run) = runs.get_mut(&self.run_id) {
                run.ready = ready;
            }
        }
    }
    /// This reply's provider takes what a message carries besides its text (`Carried`).
    pub fn carries(&self) {
        if let Ok(mut runs) = self.hub.0.lock() {
            if let Some(run) = runs.get_mut(&self.run_id) {
                run.carries = true;
            }
        }
    }
    pub fn delivered(&self, delivery: Delivery, result: Result<(), String>) {
        if let Ok(mut runs) = self.hub.0.lock() {
            if let Some(run) = runs.get_mut(&self.run_id) {
                if let Some(index) = run
                    .entries
                    .iter()
                    .position(|(v, _)| v.id == delivery.input.id)
                {
                    run.entries[index].1 = Some(result.clone());
                    if result.is_ok() {
                        let about = delivery.carried.about;
                        let _ = self.channel.send(RunEvent::Steering {
                            steering: Receipt {
                                id: delivery.input.id,
                                text: delivery.input.text,
                                run_id: self.run_id.clone(),
                                sequence: index + 1,
                            },
                            at: crate::protocol::moment(None),
                            // As the message keeps them: their bytes went to the provider alone.
                            images: delivery
                                .carried
                                .images
                                .into_iter()
                                .map(|image| ChatImage {
                                    data: None,
                                    ..image
                                })
                                .collect(),
                            about,
                        });
                    }
                }
            }
        }
        let _ = delivery.ack.send(result);
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(mut runs) = self.hub.0.lock() {
            runs.remove(&self.run_id);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> Input {
        Input {
            id: uuid::Uuid::new_v4().to_string(),
            text: "Focus on tests".into(),
        }
    }
    #[tokio::test]
    async fn pins_delivery_to_live_run_and_account_and_records_only_acknowledgment() {
        let hub = Hub::default();
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut session = hub.open(
            "run",
            Some("account".into()),
            EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string())),
        );
        let value = input();
        assert!(hub
            .send("run", Some("account"), value.clone())
            .await
            .is_err());
        session.ready(true);
        assert!(hub.send("run", Some("other"), value.clone()).await.is_err());
        assert!(hub
            .send("stale", Some("account"), value.clone())
            .await
            .is_err());
        let sender = hub.clone();
        let copy = value.clone();
        let task = tokio::spawn(async move { sender.send("run", Some("account"), copy).await });
        let delivery = session.rx.recv().await.unwrap();
        assert!(events.try_recv().is_err());
        assert!(hub
            .send("run", Some("account"), value.clone())
            .await
            .is_err());
        session.delivered(delivery, Ok(()));
        task.await.unwrap().unwrap();
        // The time it was confirmed travels beside the receipt, whose four fields earlier
        // releases validate strictly.
        let event = serde_json::to_value(events.recv().await.unwrap()).unwrap();
        assert_eq!(event["kind"], "steering");
        let mut fields: Vec<_> = event["steering"].as_object().unwrap().keys().collect();
        fields.sort();
        assert_eq!(fields, ["id", "runId", "sequence", "text"]);
        assert_eq!(event["steering"]["id"], value.id);
        let at = event["at"].as_str().unwrap();
        assert!(at.ends_with('Z') && chrono::DateTime::parse_from_rfc3339(at).is_ok());
        hub.send("run", Some("account"), value.clone())
            .await
            .unwrap();
        assert!(session.rx.try_recv().is_err());
        assert!(events.try_recv().is_err());
        session.ready(false);
        assert!(hub.send("run", Some("account"), input()).await.is_err());
        drop(session);
        assert!(hub.send("run", Some("account"), value).await.is_err());
    }
    #[tokio::test]
    async fn one_about_a_sub_agent_is_told_so() {
        let hub = Hub::default();
        let (tx, mut events) = mpsc::unbounded_channel();
        let sink = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
        let mut session = hub.open("run", None, sink);
        session.ready(true);
        let message: Message = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::new_v4(), "text": "Look at the ebb",
            "about": {"id": "claude:launch", "name": "Read the tides", "agentId": "a1"},
        }))
        .unwrap();
        let (input, carried) = message.split().unwrap();
        let sender = hub.clone();
        // An agent that takes no images as it works takes this.
        let sent = tokio::spawn(async move { sender.deliver("run", None, input, carried).await });
        let delivery = session.rx.recv().await.unwrap();
        let said = delivery.said("claude");
        assert!(said.contains("(agent a1)") && said.ends_with("Look at the ebb"));
        session.delivered(delivery, Ok(()));
        sent.await.unwrap().unwrap();
        let event = serde_json::to_value(events.recv().await.unwrap()).unwrap();
        assert_eq!(event["steering"]["text"], "Look at the ebb");
        assert_eq!(event["about"]["name"], "Read the tides");
        // No receipt begins with a slash, for which earlier releases refuse the chat: such words wait for
        // the reply's end, though what says whom they are for would stand ahead of them.
        let slash = Input {
            id: uuid::Uuid::new_v4().to_string(),
            text: "/look at the ebb".into(),
        };
        let about = serde_json::json!({"id": "claude:launch", "name": "Read the tides"});
        let about = Carried {
            about: Some(serde_json::from_value(about).unwrap()),
            ..Carried::default()
        };
        let refused = hub.deliver("run", None, slash, about);
        let refused = tokio::time::timeout(std::time::Duration::from_secs(5), refused).await;
        assert!(refused.expect("it is refused at once").is_err());
        let nobody = serde_json::json!({"id": uuid::Uuid::new_v4(), "text": "Go", "about": {"id": "", "name": "S"}});
        let nobody: Message = serde_json::from_value(nobody).unwrap();
        assert!(nobody.split().is_err());
    }
    #[tokio::test]
    async fn rejection_and_process_loss_are_not_success_and_bad_input_is_rejected() {
        let hub = Hub::default();
        let mut session = hub.open(
            "run",
            None,
            EventSink::new(|_| panic!("No receipt without acknowledgment")),
        );
        session.ready(true);
        // A mark nobody sees, as some programs copy one along, hides no slash from the saved chat's check.
        for text in ["", " ", "\u{feff}", "/command", "\u{feff}/command", "a\0b"] {
            assert!(hub
                .send(
                    "run",
                    None,
                    Input {
                        text: text.into(),
                        ..input()
                    }
                )
                .await
                .is_err());
        }
        for reject in [true, false] {
            let sender = hub.clone();
            let task = tokio::spawn(async move { sender.send("run", None, input()).await });
            let delivery = session.rx.recv().await.unwrap();
            if reject {
                session.delivered(delivery, Err("Turn ended".into()));
            } else {
                drop(delivery);
            }
            assert!(task.await.unwrap().is_err());
        }
    }
    #[tokio::test]
    async fn images_skills_and_mentions_reach_only_a_provider_that_takes_them() {
        let message = |text: &str, extra: serde_json::Value| -> Message {
            let mut value = serde_json::json!({"id":uuid::Uuid::new_v4(),"text":text});
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::from_value(value).unwrap()
        };
        let image = serde_json::json!({"id":uuid::Uuid::new_v4(),"name":"shot.png","mediaType":"image/png","hash":"a".repeat(64),"bytes":9});
        // As `steer_run` hands it over: the bytes of its images are read before it is delivered.
        let whole = || {
            let (input, mut carried) = message(
                "Look at @src/a.ts",
                serde_json::json!({"images":[image],"skills":[{"name":"review","path":"/p/SKILL.md"}],"mentions":[{"kind":"file","name":"src/a.ts","path":"/p/src/a.ts","token":"@src/a.ts"}]}),
            )
            .split()
            .unwrap();
            carried.images[0].data = Some("iVBORw0KGgo=".into());
            (input, carried)
        };
        let hub = Hub::default();
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut session = hub.open(
            "run",
            None,
            EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string())),
        );
        session.ready(true);
        let (input, carried) = whole();
        let refused = hub.deliver("run", None, input, carried).await.unwrap_err();
        assert!(
            refused.starts_with("Only text reaches this reply"),
            "{refused}"
        );
        session.carries();
        for (text, extra) in [
            (
                "Look",
                serde_json::json!({"images":[{"id":"x","name":"a","mediaType":"image/png"}]}),
            ),
            // Bytes sent along would leave the reply an image without a reference.
            (
                "Look",
                serde_json::json!({"images":[{"id":uuid::Uuid::new_v4(),"name":"a.png","mediaType":"image/png","data":"iVBORw0KGgo="}]}),
            ),
            (
                "Look",
                serde_json::json!({"skills":[{"name":"re view","path":"/p"}]}),
            ),
            // A mention its text does not hold.
            (
                "Look",
                serde_json::json!({"mentions":[{"kind":"app","name":"Demo","path":"app://demo","token":"$demo"}]}),
            ),
        ] {
            assert!(message(text, extra).split().is_err());
        }
        let (input, carried) = whole();
        let (sent, ()) = tokio::join!(hub.deliver("run", None, input, carried), async {
            let delivery = session.rx.recv().await.unwrap();
            assert_eq!(delivery.carried.skills[0].name, "review");
            assert_eq!(delivery.carried.mentions[0].token, "@src/a.ts");
            assert_eq!(delivery.carried.images[0].base64(), "iVBORw0KGgo=");
            session.delivered(delivery, Ok(()));
        });
        sent.unwrap();
        let event = serde_json::to_value(events.recv().await.unwrap()).unwrap();
        assert_eq!(event["images"], serde_json::json!([image]));
        assert_eq!(event["steering"]["text"], "Look at @src/a.ts");
        assert!(event["steering"].get("images").is_none());
    }
    #[tokio::test]
    async fn steering_of_any_length_and_number_reaches_the_reply() {
        // Past the 30,000 characters, 8 inputs and 60,000 characters a reply earlier releases took.
        let hub = Hub::default();
        let mut session = hub.open("run", None, EventSink::new(|_| Ok(())));
        session.ready(true);
        for index in 0..10 {
            let text = format!("{index}{}", "😀".repeat(15_001));
            let sender = hub.clone();
            let value = Input {
                text: text.clone(),
                ..input()
            };
            let task = tokio::spawn(async move { sender.send("run", None, value).await });
            let delivery = session.rx.recv().await.unwrap();
            assert_eq!(delivery.input.text, text);
            session.delivered(delivery, Ok(()));
            task.await.unwrap().unwrap();
        }
    }
}
