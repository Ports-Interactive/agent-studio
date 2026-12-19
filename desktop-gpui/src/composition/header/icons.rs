//! Project marks are catalog entries, never SVG supplied by the provider.
//! Keep an index by the same normalized folder identity as relay reconciliation.
use super::{glyphs::glyph, *};
use std::{cell::RefCell, sync::Weak};
use studio_relay::folder_icon_key;

fn key(location: &Location) -> String {
    folder_icon_key(&location.environment_id, &location.path)
}
fn icon_key(value: &Value) -> Option<String> {
    Some(folder_icon_key(
        value["environmentId"].as_str()?,
        value["path"].as_str()?,
    ))
}
#[derive(Default)]
struct Index {
    base: Weak<domain::Meta>,
    names: HashMap<String, String>,
}
impl Index {
    fn names(&mut self, meta: &Arc<domain::Meta>) -> &HashMap<String, String> {
        // A write through Arc::make_mut invalidates a Weak pointer even if no
        // earlier snapshot is retained by a save or synchronization request.
        let current = Arc::downgrade(meta);
        if !self.base.ptr_eq(&current) {
            self.names = meta
                .list("folderIcons")
                .iter()
                .filter_map(|item| Some((icon_key(item)?, item["icon"].as_str()?.into())))
                .collect();
            self.base = current;
        }
        &self.names
    }
}
#[derive(Default)]
pub(super) struct Icons {
    index: RefCell<Index>,
    requests: HashSet<String>,
}
impl Icons {
    fn exists(&self, meta: &Arc<domain::Meta>, id: &str) -> bool {
        self.index.borrow_mut().names(meta).contains_key(id)
    }
    pub(super) fn get(&self, meta: &Arc<domain::Meta>, folder: &Location) -> Option<&'static [u8]> {
        glyph(self.index.borrow_mut().names(meta).get(&key(folder))?)
    }
}
pub(super) fn draw(data: Option<&'static [u8]>, size: f32, tint: u32) -> AnyElement {
    match data {
        Some(data) => svg()
            .data(data)
            .size(control_px(size))
            .flex_none()
            .text_color(rgb(tint))
            .into_any_element(),
        None => icon("folder", size, tint).into_any_element(),
    }
}
impl Workspace {
    pub(in crate::workspace) fn folder_icon(
        &self,
        location: Option<&Location>,
        size: f32,
        tint: u32,
    ) -> AnyElement {
        match location.filter(|loc| !loc.path.is_empty()) {
            None => icon("message-square", size, tint).into_any_element(),
            Some(project) => draw(
                self.writing.header.icons.get(&self.store.meta, project),
                size,
                tint,
            ),
        }
    }
}
struct Request {
    session: usize,
    chat: String,
    first: String,
    id: String,
    project: Location,
    args: Value,
}
fn first_line(message: &domain::Message) -> String {
    // Only the small catalog prompt uses the v1 transport excerpt. Avoid
    // cloning a potentially very long source message to derive that excerpt.
    let mut blocks = message.blocks.iter().filter_map(|b| match b.as_ref() {
        domain::Block::Markdown { text, .. } => Some(text.as_str()),
        _ => None,
    });
    let initial = blocks.next().unwrap_or_default();
    initial
        .chars()
        .chain(blocks.flat_map(|text| "\n\n".chars().chain(text.chars())))
        .take(1000)
        .collect()
}
impl Request {
    fn from(app: &Studio, chat_id: &str) -> Option<Self> {
        let ws = app.ws();
        let chat = ws.store.get(chat_id)?;
        let project = ws
            .repos
            .index
            .row_location(chat)
            .filter(|project| !project.path.is_empty())?
            .into_owned();
        let icons = &ws.writing.header.icons;
        let id = key(&project);
        if icons.requests.contains(&id) || icons.exists(&ws.store.meta, &id) {
            return None;
        }
        let first = chat
            .messages
            .first()
            .filter(|message| message.role == domain::Role::User)?;
        let settings = chat
            .messages
            .get(1)
            .and_then(|reply| reply.settings.as_ref())
            .unwrap_or(&chat.settings);
        let connection = ws
            .store
            .meta
            .fleet
            .validate_selection(settings, Some(&project))
            .ok()?;
        let args = json!({"conversationId":chat_id,"provider":settings.provider,"folder":paths::context(&project.path),"firstMessage":first_line(first),"connectionId":connection.id});
        Some(Self {
            session: app.session,
            chat: chat_id.to_string(),
            first: first.id.clone(),
            id,
            project,
            args,
        })
    }
    fn current(&self, app: &Studio) -> bool {
        if app.session != self.session {
            return false;
        }
        let ws = app.ws();
        if !ws.ready || ws.sync.closing || ws.writing.header.icons.exists(&ws.store.meta, &self.id)
        {
            return false;
        }
        let Some(chat) = ws.store.get(&self.chat) else {
            return false;
        };
        let settings = chat
            .messages
            .get(1)
            .and_then(|reply| reply.settings.as_ref())
            .unwrap_or(&chat.settings);
        chat.messages
            .first()
            .is_some_and(|message| message.id == self.first)
            && ws
                .repos
                .index
                .row_location(chat)
                .is_some_and(|project| key(&project) == self.id)
            && ws
                .store
                .meta
                .fleet
                .validate_selection(settings, Some(&self.project))
                .is_ok_and(|connection| {
                    self.args["connectionId"] == connection.id
                        && self.args["provider"] == settings.provider.id()
                })
    }
}
fn record(location: &Location, reply: &Value, now: u64) -> Option<Value> {
    let name = reply["icon"].as_str()?;
    glyph(name)?;
    let provider = reply["provider"].as_str().filter(|s| !s.is_empty())?;
    let model = reply["model"].as_str()?;
    Some(
        json!({"environmentId":location.environment_id,"path":location.path,"icon":name,
        "source":{"provider":provider,"model":model},"chosenAt":domain::iso(now)}),
    )
}
fn insert(meta: &mut domain::Meta, item: Value) {
    let Some(id) = icon_key(&item) else { return };
    let entries = meta
        .extra
        .entry("folderIcons".to_string())
        .or_insert_with(|| json!([]));
    let Some(entries) = entries.as_array_mut() else {
        return;
    };
    entries.retain(|e| icon_key(e).as_ref() != Some(&id));
    entries.push(item);
    entries.sort_by_cached_key(|e| icon_key(e).map(|k| k.encode_utf16().collect::<Vec<_>>()));
}
impl Studio {
    pub(in crate::workspace) fn choose_folder_icon(
        &mut self,
        chat_id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = Request::from(self, chat_id) else {
            return;
        };
        self.ws_mut()
            .writing
            .header
            .icons
            .requests
            .insert(request.id.clone());
        self.generate_project_mark(request, w, cx);
    }
    fn generate_project_mark(&mut self, request: Request, w: &mut Window, cx: &mut Context<Self>) {
        if !request.current(self) {
            return;
        }
        self.request(
            "generate_folder_icon",
            request.args.clone(),
            w,
            cx,
            move |s, result, w, cx| {
                if !request.current(s) {
                    return;
                }
                match result {
                    Err(error) if error.contains("Folder icon choice is already busy") => {
                        cx.spawn_in(w, async move |weak, app| {
                            app.background_executor()
                                .timer(Duration::from_secs(3))
                                .await;
                            let _ = weak
                                .update_in(app, |s, w, cx| s.generate_project_mark(request, w, cx));
                        })
                        .detach();
                    }
                    Ok(reply) => {
                        if let Some(icon) = record(&request.project, &reply, millis()) {
                            insert(s.ws_mut().store.meta_mut(), icon);
                            s.flush(w, cx);
                            cx.notify();
                        }
                    }
                    // Keep the generic mark for this session, as the app does
                    // when a provider cannot name a folder.
                    Err(_) => {}
                }
            },
        );
    }
}
#[cfg(test)]
mod tests {
    use super::{Index, first_line, insert, key, record};
    use serde_json::json;
    use std::sync::Arc;
    use studio_domain::{Location, Message, Meta};
    #[test]
    fn source_excerpt_does_not_mutate_the_real_message() {
        let msg = Message::user("🌿".repeat(2500), 0);
        assert_eq!(first_line(&msg), "🌿".repeat(1000));
        assert_eq!(msg.text().chars().count(), 2500);
    }
    #[test]
    fn catalog_only_and_fallback_are_stable_when_metadata_changes() {
        let mut index = Index::default();
        let mut meta = Arc::new(Meta::default());
        let mut where_ = Location {
            environment_id: "distro".into(),
            path: r"C:\Project".into(),
            ..Default::default()
        };
        assert!(index.names(&meta).is_empty());
        assert!(
            record(
                &where_,
                &json!({"icon":"<svg/>","provider":"codex","model":"b"}),
                0
            )
            .is_none()
        );
        let ok = record(
            &where_,
            &json!({"icon":"book-open","provider":"codex","model":"b"}),
            0,
        )
        .unwrap();
        insert(Arc::make_mut(&mut meta), ok);
        where_.path = "c:/project/".into();
        assert_eq!(index.names(&meta)[&key(&where_)], "book-open");
        let newer = record(
            &where_,
            &json!({"icon":"code","provider":"claude","model":"c"}),
            1,
        )
        .unwrap();
        insert(Arc::make_mut(&mut meta), newer);
        assert_eq!(index.names(&meta).len(), 1);
        assert_eq!(index.names(&meta)[&key(&where_)], "code");
    }
}
