//! Agent-visible snapshots. Resolve account and computer labels from the current
//! workspace and referenced replies only. Never copy transcript or profile data.
use super::*;
use studio_domain::Environment;

impl Host<'_> {
    pub fn installed(&self, env: &str, provider: Provider) -> bool {
        self.fleet().connections.iter().any(|c| {
            c.environment_id == env
                && self
                    .fleet()
                    .account(&c.account_id)
                    .is_some_and(|a| a.provider == provider)
                && self.auth(c).is_none_or(|a| a.installed)
        })
    }
    pub fn folders(&self, env: &str) -> Vec<&str> {
        let mut seen = HashSet::new();
        list(&self.world.meta.preferences["recentLocations"])
            .iter()
            .filter_map(|v| {
                let target = v["executionEnvironmentId"]
                    .as_str()
                    .unwrap_or_else(|| text(&v["environmentId"]));
                let path = text(&v["path"]);
                (target == env && !path.is_empty() && seen.insert(path)).then_some(path)
            })
            .collect()
    }
    pub fn computer(&self, e: &Environment) -> Value {
        let id = &e.id;
        let providers = Provider::ALL
            .into_iter()
            .filter(|p| self.installed(id, *p))
            .collect::<Vec<_>>();
        let mut row = json!({"id":id,"name":self.name(id),"platform":e.platform,
            "online":self.online(id).map_or(json!("unknown"),Value::Bool),"agents":providers,"recentFolders":self.folders(id)});
        if self.server(id) {
            row["server"] = true.into();
        }
        if self.local == id {
            row["orchestratorHere"] = true.into();
        }
        row
    }
    pub fn accounts(&self) -> Vec<Value> {
        self.fleet().connections.iter().filter_map(|c|{
            let a=self.fleet().account(&c.account_id)?;
            let status=self.auth(c);
            let ready=status.is_some_and(|s|s.installed&&s.auth=="ready")&&self.online(&c.environment_id)==Some(true);
            let settings=Settings{provider:a.provider,connection_id:Some(c.id.clone()),..Default::default()};
            let snapshot=self.world.usage.get(&settings);
            let usage=studio_usage::usage_report(snapshot.as_ref(),&settings,self.now);
            let mut row=json!({"id":c.id,"name":a.name,"provider":a.provider,"computer":self.name(&c.environment_id),"ready":ready,"usage":usage});
            if !ready{row["detail"]=json!(status.map_or("Not checked yet",|s|s.detail.as_str()));}
            Some(row)
        }).collect()
    }
}

impl Driver {
    pub fn mission_state(&self, host: &Host<'_>, include: &[&str]) -> Value {
        let run = &self.run;
        let mission = run.mission.as_ref();
        let mut goal = json!({"id":self.id,"title":run.title,"text":mission.map(|m|&m.text),"status":run.status,"orchestratorComputer":host.name(host.local)});
        if let Some(location) = mission
            .and_then(|m| m.location.as_ref())
            .filter(|l| !l.path.is_empty())
        {
            goal["folder"] = json!({"computer":host.name(location.target()),"path":location.path});
        }
        let wants = |part: &str| include.is_empty() || include.contains(&part);
        let mut state = json!({"goal":goal});
        if wants("plan") {
            state["plan"] = json!(run.tasks);
        }
        if wants("agents") {
            state["agents"]=Value::Array(run.agents.iter().filter(|a|a.role!="orchestrator").map(|a|{
                let chat=host.chat(&a.conversation_id);
                let reply=chat.and_then(|c|c.messages.iter().find(|m|Some(&m.id)==a.reply_id.as_ref()));
                let account=a.connection_id.as_deref().or_else(||chat.and_then(|c|c.settings.connection_id.as_deref()))
                    .and_then(|id|host.fleet().owner(id)).map_or(a.provider.as_str(),|a|a.name.as_str());
                let folder=chat.and_then(|c|c.location.as_ref()).filter(|l|!l.path.is_empty())
                    .or(a.location.as_ref()).filter(|l|!l.path.is_empty()).map_or("(Standalone)",|l|l.path.as_str());
                let model=if a.model.is_empty(){"CLI default"}else{&a.model};
                let mut row=json!({"id":a.conversation_id,"title":a.title,"status":a.status,"computer":host.name(&a.environment_id),
                    "folder":folder,"account":account,"provider":a.provider,"model":model,"startedAt":a.started_at});
                if let Some(id)=&a.task_id{row["taskId"]=json!(id);}
                if let Some(wait)=&a.wait{row["waits"]=json!(wait);}
                if let Some(at)=&a.ended_at{row["endedAt"]=json!(at);}
                if let Some(m)=reply.filter(|m|m.status==Status::Complete){row["replyCharacters"]=json!(m.text().encode_utf16().count());}
                if !a.after.is_empty(){row["after"]=json!(a.after);}
                row
            }).collect());
        }
        if wants("notes") {
            state["notes"]=Value::Array(run.notes.iter().filter(|n|n.deleted!=Some(true)).map(|n|json!({"id":n.id,"title":n.title,"text":n.text,"author":n.author,"updatedAt":n.updated_at})).collect());
        }
        if wants("questions") {
            state["questions"]=Value::Array(run.questions.iter().map(|q|{
                let mut row=json!({"id":q.id,"status":q.status,"questions":q.questions.iter().map(|v|&v["question"]).collect::<Vec<_>>()});
                if q.status!="pending"{row["answer"]=answer_text(q).into();}
                row
            }).collect());
        }
        if wants("timers") {
            state["timers"] = json!(
                run.timers
                    .iter()
                    .filter(|t| t.status == "pending")
                    .collect::<Vec<_>>()
            );
        }
        if wants("computers") {
            state["computers"] = Value::Array(
                host.fleet()
                    .environments
                    .iter()
                    .map(|e| host.computer(e))
                    .collect(),
            );
        }
        if wants("accounts") {
            state["accounts"] = Value::Array(host.accounts());
        }
        if wants("history") {
            state["history"] = json!(self.mission.recent);
        }
        state
    }
    pub(super) fn mission_update(&self, host: &Host<'_>) -> String {
        let mut events = vec![];
        let mut replies = String::new();
        for item in &self.run.inbox {
            let time = parse_time(&item.at).map(clock).unwrap_or_default();
            events.push(format!(
                "- {time} {}",
                item.text.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
            if item.kind == "agent"
                && let Some(id) = &item.conversation_id
                && let Some(chat) = host.chat(id)
                && let Some(reply) = chat.messages.iter().find(|m| {
                    m.status == Status::Complete && Some(&m.id) == item.message_id.as_ref()
                })
            {
                let actor = self
                    .run
                    .agents
                    .iter()
                    .find(|a| a.conversation_id == *id)
                    .map_or_else(|| format!("chat {id}"), |a| format!("\"{}\"", a.title));
                let body = reply.text();
                let body = if body.trim().is_empty() {
                    "(empty)"
                } else {
                    body.trim()
                };
                replies += &format!("Reply of {actor} ({time}):\n\n{body}\n\n");
            }
        }
        let workers = |status: &str| {
            self.run
                .agents
                .iter()
                .filter(|a| a.role != "orchestrator" && a.status == status)
                .count()
        };
        let n = workers("running");
        let w = workers("waiting");
        let q = self
            .run
            .questions
            .iter()
            .filter(|q| q.status == "pending")
            .count();
        let done = self.run.tasks.iter().filter(|t| t.status == "done").count();
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        format!(
            "[Workflow update]\n{}\n\n{replies}Status: {n} agent{} running, {w} waiting; {q} question{} open; plan {done}/{} tasks done.\n\nContinue the workflow.",
            events.join("\n"),
            plural(n),
            plural(q),
            self.run.tasks.len()
        )
    }
}
