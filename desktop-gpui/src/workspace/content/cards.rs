use super::*;

fn owner<'a>(chat: &'a Conversation, message: &'a Message) -> &'a str {
    message
        .settings
        .as_ref()
        .unwrap_or(&chat.settings)
        .connection_id
        .as_deref()
        .unwrap_or_default()
}
pub(super) fn page_key(message: &Message, tag: &str) -> String {
    format!("{}:{tag}", message.id)
}

impl Workspace {
    pub(super) fn page_record(
        &self,
        chat: &Conversation,
        m: &Message,
        record: &Value,
        published: bool,
    ) -> Option<Rc<Document>> {
        let id = record["id"].as_str()?;
        if !published {
            return Some(Document::page(
                &chat.id,
                page_key(m, &format!("artifact:{id}")),
                parts::from_record(record)?,
            ));
        }
        let connection = owner(chat, m);
        let account = &self.store.meta.fleet.connection(connection)?.account_id;
        let url = record["url"].as_str()?;
        Some(Rc::new(Document {
            key: Key::new(&chat.id, format!("published:{account}:{id}")),
            data: Content::published(account, url),
            title: record["title"].as_str().unwrap_or("Claude artifact").into(),
            connection: connection.to_owned(),
            page: None,
            location: None,
        }))
    }
}

impl Studio {
    pub(in crate::workspace) fn message_parts(
        &self,
        chat: &Conversation,
        m: &Message,
        rows: Vec<Part>,
        tag: &str,
        compact: bool,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let p = palette();
        let progress = tag.starts_with("progress:");
        let mut result = Vec::with_capacity(rows.len());
        for (n, part) in rows.into_iter().enumerate() {
            let body = match part {
                Part::Json(text) => {
                    crate::prose::structured(format!("reply-json-{}-{tag}-{n}", m.id), text)
                        .relative()
                        .when_some(self.ws().inspect.as_ref(), |d, p| {
                            d.child(p.bounds("structured-output".into()))
                        })
                }
                Part::Text(text) => {
                    let size = if progress {
                        self.chat_size * 0.94
                    } else {
                        self.chat_size
                    };
                    crate::prose::render(
                        format!("reply-{}-{tag}-{n}", m.id),
                        text,
                        compact,
                        size,
                        self.motion && m.running(),
                        self.ws().console(chat),
                    )
                    .when(progress, |d| d.text_color(rgb(p.sub)))
                }
                Part::Fence(index, page) => self.page_card(
                    Document::page(&chat.id, page_key(m, &format!("{tag}:{index}")), page),
                    cx,
                ),
                Part::Record(field, i) => {
                    let record = &m.list(field)[i];
                    let id = record["id"].as_str().unwrap_or_default();
                    let name = record["title"].as_str().unwrap_or_default().to_owned();
                    let connection = owner(chat, m).to_owned();
                    match field {
                        "artifacts" | "publishedArtifacts" => match self.ws().page_record(
                            chat,
                            m,
                            record,
                            field == "publishedArtifacts",
                        ) {
                            Some(doc) => self.page_card(doc, cx),
                            None => label("Page unavailable.", 12., p.muted),
                        },
                        "visualizations" => {
                            let Some(source) = record["source"].as_str().filter(|s| !s.is_empty())
                            else {
                                continue;
                            };
                            let key = Key::new(&chat.id, page_key(m, &format!("visual:{id}")));
                            let doc = Rc::new(Document {
                                key: key.clone(),
                                title: name.clone(),
                                connection,
                                data: Content::visual(source),
                                page: None,
                                location: None,
                            });
                            let height = self
                                .ws()
                                .content
                                .grid
                                .borrow()
                                .slots
                                .get(&key)
                                .and_then(|s| s.height)
                                .unwrap_or(148.);
                            let view = self.viewport(doc.clone(), false, cx);
                            col()
                                .w_full()
                                .min_w_0()
                                .gap(zoom_px(4.))
                                .child(
                                    row()
                                        .w_full()
                                        .child(title(name, 13., p.txt).min_w_0().truncate())
                                        .child(fill_space())
                                        .child(self.symbol(
                                            format!("visual-expand-{}", key.id),
                                            "Expand",
                                            "maximize-2",
                                            cx,
                                            move |s, w, cx| {
                                                s.show_document(doc.clone(), true, w, cx)
                                            },
                                        )),
                                )
                                .child(col().w_full().h(px(height)).flex_none().child(view))
                        }
                        "screens" => {
                            let record_id = id.to_owned();
                            self.record_line(
                                format!("screen-{}-{id}", m.id),
                                name,
                                "panels-top-left",
                                "Screen".into(),
                                cx,
                                move |s, w, cx| s.read_screen(&connection, &record_id, w, cx),
                            )
                        }
                        _ => self.file_cards(chat, m, record, connection, cx),
                    }
                }
            };
            result.push(
                body.when(self.ws().active == chat.id, |d| {
                    d.relative().child(
                        self.chat()
                            .reader
                            .marks
                            .part(format!("message:{}:{tag}:{n}", m.id)),
                    )
                })
                .into_any_element(),
            );
        }
        result
    }

    fn record_line(
        &self,
        id: String,
        name: String,
        glyph: &'static str,
        info: String,
        cx: &Context<Self>,
        action: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
    ) -> Div {
        let p = palette();
        div().w_full().min_w_0().child(
            self.action(id, name.clone(), cx, action)
                .w_full()
                .min_h(control_px(44.))
                .gap(zoom_px(9.))
                .px(zoom_px(12.))
                .py(zoom_px(6.))
                .border_1()
                .border_color(rgb(p.line))
                .rounded(radius(9.))
                .bg(rgb(p.sheet))
                .child(icon(glyph, 16., p.muted))
                .child(title(name, 12.5, p.txt).truncate().flex_1().min_w_0())
                .child(label(info, 11., p.muted))
                .child(icon("chevron-right", 14., p.dim)),
        )
    }
    fn page_card(&self, doc: Rc<Document>, cx: &Context<Self>) -> Div {
        let p = palette();
        let id = &doc.key.id;
        let mut row = row()
            .w_full()
            .min_w_0()
            .h(control_px(42.))
            .gap(zoom_px(3.))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(9.))
            .bg(rgb(p.sheet))
            .pr(zoom_px(4.));
        if let Some(page) = &doc.page
            && !page.complete
        {
            return row
                .pl(zoom_px(10.))
                .gap(zoom_px(9.))
                .child(spinning(self.motion, p.muted))
                .child(
                    title(doc.title.clone(), 12.5, p.txt)
                        .truncate()
                        .min_w_0()
                        .flex_1(),
                )
                .child(label(
                    format!("{} lines", page.source.lines().count()),
                    11.,
                    p.muted,
                ));
        }
        let open = doc.clone();
        row = row.child(
            self.action(
                format!("open-page-{id}"),
                doc.title.clone(),
                cx,
                move |s, w, cx| {
                    s.show_document(open.clone(), true, w, cx);
                },
            )
            .h_full()
            .flex_1()
            .min_w_0()
            .gap(zoom_px(9.))
            .px(zoom_px(10.))
            .child(icon(
                if doc.page.is_some() {
                    "file-code"
                } else {
                    "globe"
                },
                16.,
                p.muted,
            ))
            .child(title(doc.title.clone(), 12.5, p.txt).min_w_0().truncate()),
        );
        if let Content::Published { url, .. } = &doc.data {
            let url = url.clone();
            row = row.child(self.symbol(
                format!("browser-{id}"),
                "Open in browser",
                "arrow-up-right",
                cx,
                move |_, _, cx| {
                    if studio_surfaces::published(&url) {
                        cx.open_url(&url);
                    }
                },
            ));
            if !cfg!(windows) {
                return row;
            }
        }
        let open = doc.clone();
        row.child(self.symbol(
            format!("dock-page-{id}"),
            "Open in side panel",
            "panel-right",
            cx,
            move |s, w, cx| {
                s.show_document(open.clone(), false, w, cx);
            },
        ))
    }

    fn file_cards(
        &self,
        chat: &Conversation,
        m: &Message,
        record: &Value,
        connection: String,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let id = record["id"].as_str().unwrap_or_default();
        let Some(env) = self
            .ws()
            .store
            .meta
            .fleet
            .connection(&connection)
            .map(|c| &c.environment_id)
        else {
            return label("The original connection is unavailable.", 12., p.muted);
        };
        let mut body = col().w_full().min_w_0().gap(zoom_px(5.));
        let Some(files) = record["files"].as_array() else {
            return body;
        };
        // A group can hold many files. Share its metadata across controls
        // and only deserialize once the user opens a particular file.
        let compare = record["compare"] == true;
        let record = Rc::new(record.clone());
        for (i, item) in files.iter().enumerate() {
            let name = if compare {
                format!("Compare {} files", files.len())
            } else {
                item["name"].as_str().unwrap_or("File").to_owned()
            };
            let env = env.clone();
            let connection = connection.clone();
            let group = record.clone();
            let kind = item["mediaType"].as_str().unwrap_or_default();
            let glyph = if compare {
                "git-compare"
            } else if kind.starts_with("image/") {
                "image"
            } else if kind.starts_with("model/") {
                "box"
            } else if kind.starts_with("audio/") || kind.starts_with("video/") {
                "play"
            } else {
                "file-text"
            };
            let key = Key::new(&chat.id, page_key(m, &format!("files:{id}")));
            let title = name.clone();
            let info = if compare {
                String::new()
            } else {
                file_size(item["bytes"].as_u64().unwrap_or_default())
            };
            body = body.child(self.record_line(
                format!("open-files-{}-{id}-{i}", m.id),
                name,
                glyph,
                info,
                cx,
                move |s, w, cx| {
                    let data = if compare {
                        Content::compare(&env, (*group).clone())
                    } else {
                        Content::files(&env, (*group).clone(), i)
                    };
                    match data {
                        Ok(data) => s.show_document(
                            Rc::new(Document {
                                key: key.clone(),
                                title: title.clone(),
                                connection: connection.clone(),
                                data,
                                page: None,
                                location: None,
                            }),
                            true,
                            w,
                            cx,
                        ),
                        Err(e) => s.warn(e, cx),
                    }
                },
            ));
            if compare {
                break;
            }
        }
        if let Some(caption) = record["caption"].as_str().filter(|s| !s.is_empty()) {
            body = body.child(label(caption.to_owned(), 12., p.muted).w_full());
        }
        body
    }
}
fn file_size(bytes: u64) -> String {
    let mut size = bytes as f64;
    for unit in ["B", "KB", "MB", "GB", "TB", "PB", "EB"] {
        if size < 1024. {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{size:.1} {unit}")
            };
        }
        size /= 1024.;
    }
    format!("{bytes} B")
}
