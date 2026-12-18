//! Optional read-only projection of an Agent Studio conversation or export.
//! Deserialize only the display fields. No account, native session, prompt
//! settings, image payload, page source, tool arguments or paths are restored.
use super::*;
use crate::state::Exchange;
use serde::Deserialize;
#[cfg(not(target_family = "wasm"))]
use std::io::BufReader;
use std::path::PathBuf;

#[derive(Deserialize)]
struct FileRoot {
    title: Option<String>,
    messages: Option<Vec<Message>>,
    #[serde(default)]
    conversations: Vec<SavedChat>,
}
#[derive(Deserialize)]
struct SavedChat {
    title: String,
    messages: Vec<Message>,
}
#[derive(Deserialize)]
struct Message {
    role: String,
    #[serde(default)]
    blocks: Vec<Block>,
    #[serde(rename = "modelName")]
    model: Option<String>,
    #[serde(rename = "durationMs")]
    duration: Option<f32>,
}
#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}
struct Projection {
    title: String,
    rows: Vec<Exchange>,
}
impl SavedChat {
    fn into_preview(self) -> Option<Projection> {
        let mut pending = vec![];
        let mut rows = vec![];
        for msg in self.messages {
            let mut texts = vec![];
            let mut activities = 0;
            let mut notes = 0;
            for block in msg.blocks {
                match block.kind.as_str() {
                    "markdown" => {
                        if let Some(t) = block.text {
                            texts.push(t);
                        }
                    }
                    "activity" => activities += 1,
                    "reasoning" => notes += 1,
                    _ => {}
                }
            }
            let body = texts.join("\n\n");
            if msg.role == "user" {
                pending.push(if body.is_empty() {
                    "[Attachment]".to_string()
                } else {
                    body
                });
                continue;
            }
            if msg.role != "assistant" {
                continue;
            }
            let model = msg.model.unwrap_or_else(|| "Assistant".into());
            let code = match model.to_lowercase() {
                n if n.contains("opus") || n.contains("sonnet") || n.contains("claude") => 1,
                n if n.contains("gemini") => 2,
                _ => 0,
            };
            let ask = std::mem::take(&mut pending).join("\n\n");
            let mut record = Exchange::fixed(
                ask,
                engine::Answer {
                    body: if body.is_empty() {
                        "No recorded text.".into()
                    } else {
                        body
                    },
                    page: false,
                    steps: [
                        format!("{} Markdown blocks", texts.len()),
                        format!("{activities} activity entries"),
                        format!("{notes} reasoning blocks"),
                    ],
                },
                code,
            );
            record.recorded = Some(model.into());
            record.elapsed = msg.duration.unwrap_or_default() / 1000.;
            rows.push(record);
        }
        if !pending.is_empty() {
            let mut record = Exchange::fixed(
                pending.join("\n\n"),
                engine::Answer {
                    body: "No recorded reply.".into(),
                    page: false,
                    steps: ["No reply".into(), "".into(), "".into()],
                },
                0,
            );
            record.recorded = Some("Transcript".into());
            rows.push(record);
        }
        (!rows.is_empty()).then_some(Projection {
            title: self.title,
            rows,
        })
    }
}
fn parse(reader: impl std::io::Read) -> Result<Vec<Projection>, String> {
    let mut root: FileRoot = serde_json::from_reader(reader)
        .map_err(|_| "Expected an Agent Studio conversation or JSON export".to_string())?;
    if let Some(messages) = root.messages {
        root.conversations.push(SavedChat {
            title: root.title.unwrap_or_else(|| "Transcript".into()),
            messages,
        });
    }
    let views: Vec<_> = root
        .conversations
        .into_iter()
        .filter_map(SavedChat::into_preview)
        .collect();
    if views.is_empty() {
        Err("No messages in this file".into())
    } else {
        Ok(views)
    }
}
#[cfg(not(target_family = "wasm"))]
fn read(path: PathBuf) -> Result<Vec<Projection>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    parse(BufReader::new(file))
}
impl Studio {
    pub fn open_file(&self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        let picker = path.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Open Agent Studio JSON".into()),
            })
        });
        cx.spawn(async move |weak, app| {
            #[cfg(not(target_family = "wasm"))]
            let docs = {
                let chosen = if let Some(p) = path {
                    p
                } else {
                    let Some(pick) = picker else { return };
                    match pick.await {
                        Ok(Ok(Some(mut files))) => {
                            if let Some(p) = files.pop() {
                                p
                            } else {
                                return;
                            }
                        }
                        Ok(Ok(None)) => return,
                        _ => {
                            let _ = weak.update(app, |s, cx| {
                                s.flash("Could not open file picker", cx);
                                cx.notify();
                            });
                            return;
                        }
                    }
                };
                app.background_executor()
                    .spawn(async move { read(chosen) })
                    .await
            };
            #[cfg(target_family = "wasm")]
            let docs = {
                let _ = path;
                match browser::open_transcript().await {
                    Ok(value) => match value.as_string() {
                        Some(text) => parse(text.as_bytes()),
                        None => return,
                    },
                    Err(_) => Err("Could not read transcript".to_owned()),
                }
            };
            let _ = weak.update_in(app, |s, w, cx| match docs {
                Ok(views) => {
                    let mut id = 0;
                    for doc in views.into_iter().rev() {
                        id = s.chats.len();
                        s.chats
                            .push(Chat::new(doc.title, doc.rows[0].model, doc.rows));
                        s.watch(id, cx);
                    }
                    s.search.update(cx, |input, cx| input.set_value("", w, cx));
                    s.switch(id, w, cx);
                }
                Err(e) => {
                    s.flash(&e, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
#[cfg(test)]
mod tests {
    use super::parse;
    #[test]
    fn bundled_example_is_replayable() {
        let bytes = include_bytes!("../Sample conversation.json");
        let docs = parse(&bytes[..]).unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].rows.len(), 1);
        let turn = &docs[0].rows[0];
        assert!(turn.prompt.contains("reading position"));
        assert!(turn.reply.contains("Ctrl+End"));
        assert!(!turn.page);
    }

    #[test]
    fn projection_ignores_activity_bodies_and_pages() {
        let bytes = br#"{
          "title": "Example",
          "messages": [
            {
              "role": "user",
              "blocks": [
                {
                  "type": "markdown",
                  "text": "Hello"
                }
              ]
            },
            {
              "role": "assistant",
              "modelName": "Local sample",
              "durationMs": 3000,
              "blocks": [
                {
                  "type": "activity",
                  "text": "internal"
                },
                {
                  "type": "markdown",
                  "text": "World"
                }
              ],
              "artifacts": [
                {
                  "source": "<script></script>"
                }
              ]
            }
          ]
        }"#;
        let docs = parse(&bytes[..]).unwrap();
        let row = &docs[0].rows[0];
        assert_eq!(row.prompt.as_str(), "Hello");
        assert_eq!(row.reply.as_str(), "World");
        assert_eq!(row.elapsed, 3.);
        assert!(!row.page);
    }
    #[test]
    fn rejects_invalid_and_reads_portable() {
        assert!(parse(&b"wrong"[..]).is_err());
        assert!(parse(&b"{}"[..]).is_err());
        let docs = parse(
            &br#"{"conversations":[{"title":"hi","messages":[{"role":"user","blocks":[]}]}]}"#[..],
        )
        .unwrap();
        assert_eq!(docs[0].rows.len(), 1);
    }
}
