use super::*;

pub(super) fn owner<'a>(chat: &'a Conversation, message: &'a Message) -> &'a str {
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
            media: None,
        }))
    }
}

impl Studio {
    pub(in crate::workspace) fn message_parts(
        &self,
        chat: &Conversation,
        at: usize,
        rows: Vec<Part>,
        tag: &str,
        compact: bool,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let p = palette();
        let m = &chat.messages[at];
        let progress = tag.starts_with("progress:");
        let mut result = Vec::with_capacity(rows.len());
        let mut tokens = rows.into_iter().enumerate().peekable();
        while let Some((n, part)) = tokens.next() {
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
                                media: None,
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
                        _ => {
                            let mut groups = vec![(field, i)];
                            if files::lone(m, field, i) {
                                while let Some((_, Part::Record(next, index))) = tokens.peek() {
                                    if !files::lone(m, next, *index) {
                                        break;
                                    }
                                    groups.push((*next, *index));
                                    tokens.next();
                                }
                            }
                            self.file_cards(chat, at, &groups, cx)
                        }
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

    pub(super) fn record_line(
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
}
