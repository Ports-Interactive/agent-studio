//! Give a saved chat one restricted name request. A delayed completion can
//! update its own pending label but cannot override a later manual edit.
use super::*;
use domain::naming::Naming;
use studio_bridge::Command;

struct Ticket {
    id: String,
    remote: bool,
}

#[derive(Default)]
pub(super) struct Names(HashMap<String, Ticket>);

impl Workspace {
    pub(super) fn pending_names(&self) -> usize {
        self.names.0.len()
    }

    pub(super) fn cancel_name(&mut self, chat: &str) {
        let Some(ticket) = self.names.0.remove(chat) else {
            return;
        };
        self.calls.remove(&ticket.id);
        if ticket.remote {
            let _ = self.link.send(Command::Cancel(ticket.id));
        }
        #[cfg(not(target_family = "wasm"))]
        if !ticket.remote
            && let Some(host) = &self.native
        {
            let _ = host.request(new_id(), "cancel_title", json!({"conversationId":chat}));
        }
    }
}

impl Studio {
    pub(super) fn generate_title(
        &mut self,
        run: &Dispatch,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = Naming::new(&run.chat, &run.connection_id) else {
            return;
        };
        let ticket = new_id();
        let remote = !self.ws().local(&run.connection_id);
        self.ws_mut().names.0.insert(
            name.chat.clone(),
            Ticket {
                id: ticket.clone(),
                remote,
            },
        );
        self.request_name(name, ticket, w, cx)
    }
    fn request_name(
        &mut self,
        name: Naming,
        ticket: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        if ws.names.0.get(&name.chat).is_none_or(|t| t.id != ticket) {
            return;
        }
        let Some(args) = ws.store.get(&name.chat).and_then(|chat| name.request(chat)) else {
            self.ws_mut().names.0.remove(&name.chat);
            self.copy_comparison_title(&name.chat);
            self.flush(w, cx);
            return;
        };
        if ws.sync.closing || ws.provider(&name.connection) != Some(name.provider) {
            self.finish_name(name, Value::Null, w, cx);
            return;
        }
        self.request_with_id(
            ticket.clone(),
            "generate_title",
            args,
            w,
            cx,
            move |s, reply, w, cx| {
                let ws = s.ws();
                if ws.names.0.get(&name.chat).is_none_or(|t| t.id != ticket) {
                    return;
                }
                // An earlier window can be finishing its own request. Wait off the
                // window thread until it leaves, unless the chat has gone away.
                if !ws.sync.closing
                    && matches!(&reply,Err(e) if e.contains("Title generation is already busy"))
                {
                    let instance = ws.instance.clone();
                    cx.spawn_in(w, async move |weak, app| {
                        app.background_executor()
                            .timer(Duration::from_secs(3))
                            .await;
                        let _ = weak.update_in(app, |s, w, cx| {
                            if s.ws().instance == instance {
                                s.request_name(name, ticket, w, cx);
                            }
                        });
                    })
                    .detach();
                    return;
                }
                s.finish_name(name, reply.unwrap_or(Value::Null), w, cx);
            },
        );
    }
    fn finish_name(&mut self, name: Naming, answer: Value, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        ws.names.0.remove(&name.chat);
        if ws.store.get(&name.chat).is_some_and(|c| name.pending(c))
            && let Some(chat) = ws.store.edit(&name.chat)
            && name.finish(chat, &answer)
        {
            let settings = self.ws().usage_settings(&name.connection);
            self.poll_usage(settings, true, None, w, cx);
        }
        self.copy_comparison_title(&name.chat);
        self.flush(w, cx);
        if !self.ws().sync.closing && self.ws().store.get(&name.chat).is_some() {
            self.choose_folder_icon(&name.chat, w, cx);
        }
    }
}
