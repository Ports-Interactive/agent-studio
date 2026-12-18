//! Run with ../../verify.mjs. The isolated runner starts a fresh v1 relay
//! on loopback and a native helper whose fixture CLI directory is empty.
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, IsTerminal},
    path::{Path, PathBuf},
    time::Duration,
};
use studio_bridge::{Bridge, BridgeEvent, Command, Phase, Relay};
use studio_domain::{Store, millis, new_id};
use studio_host::{Client, Reply};
use studio_screens::{Computer, Edit, Effect, Item, JobState, Kind, Library, Stream};

struct Host {
    client: Client,
    profile: PathBuf,
    installation: Value,
    screen: String,
    name: String,
}

impl Host {
    fn create(directory: &Path, name: &str) -> Self {
        let profile = directory.join(name);
        let cli = directory.join("empty CLI directory");
        fs::create_dir_all(&cli).unwrap();
        let client = Client::start_with_cli_dir(&profile, &cli).unwrap();
        assert!(profile.join(".studio-qa").is_file());
        let installation = call(&client, "get_installation", json!({})).unwrap();
        let environment = installation["id"].as_str().unwrap();
        let screen = new_id();
        let site = directory.join(format!("{name} synthetic folder"));
        fs::create_dir(&site).unwrap();
        let scripts = if cfg!(windows) {
            (
                "powershell",
                "Write-Output 'first'\n[Console]::Error.WriteLine('warned')\nWrite-Output 'second'\nexit 3",
                "Write-Output 'started'\nStart-Sleep -Seconds 120",
            )
        } else {
            (
                "bash",
                "echo first; echo warned >&2; echo second; exit 3",
                "echo started; sleep 120",
            )
        };
        let record = json!({"id":screen,"revision":1,"title":format!("{name} report"),"html":"<div>Saved screen</div>",
            "actions":[{"name":"report","shell":scripts.0,"script":scripts.1},{"name":"slow","shell":scripts.0,"script":scripts.2}],
            "site":{"environmentId":environment,"folder":site,"project":site},
            "conversationId":new_id(),"runId":new_id(),
            "createdAt":"2026-11-24T00:00:00.000Z","updatedAt":"2026-11-24T00:00:01.000Z"});
        let files = profile.join("screens");
        fs::create_dir_all(&files).unwrap();
        fs::write(
            files.join(format!("{screen}.json")),
            serde_json::to_vec(&record).unwrap(),
        )
        .unwrap();
        call(
            &client,
            "manage_screen",
            json!({"request":{"op":"save","id":screen,"key":"sample","value":name}}),
        )
        .unwrap();
        Self {
            client,
            profile,
            installation,
            screen,
            name: name.into(),
        }
    }

    fn id(&self) -> &str {
        self.installation["id"].as_str().unwrap()
    }

    fn computer(&self) -> Computer {
        Computer::new(&self.name, &self.name, self.id())
    }

    async fn connect(&self, origin: &str, key: &str) -> Bridge {
        let account = new_id();
        let connection = new_id();
        let mut env = self.installation.clone();
        env["name"] = json!("Synthetic");
        let data = json!({"version":3,"preferences":studio_domain::Meta::default().preferences,
            "fleet":{"computers":[{"id":self.installation["computerId"],"name":self.name}],
                     "environments":[env],
                     "accounts":[{"id":account,"name":"Unconnected","purpose":"work","provider":"codex"}],
                     "connections":[{"id":connection,"environmentId":self.id(),"accountId":account,"profile":"isolated","sharedContext":"none"}]},
            "conversations":[]});
        let mut workspace = Store::open(data.clone()).unwrap();
        workspace.mark_all();
        call(&self.client, "save_workspace", json!({"workspace":data})).unwrap();
        let (bridge, events) =
            Bridge::isolated(self.client.clone(), self.id().into(), self.profile.clone());
        bridge
            .send(Command::Seed(workspace.patch().unwrap()))
            .unwrap();
        bridge
            .send(Command::Presence(json!({"connections":[],"running":[]})))
            .unwrap();
        bridge
            .send(Command::Pair {
                origin: origin.into(),
                key: key.into(),
            })
            .unwrap();
        let mut ready = false;
        let mut connected = false;
        let mut advertised = false;
        while !ready || !connected || !advertised {
            match events.recv().await.unwrap() {
                BridgeEvent::Presence(hosts) => {
                    advertised = hosts
                        .iter()
                        .any(|h| h.environment_id == self.id() && h.online);
                }
                BridgeEvent::Ready { environment_id, .. } => {
                    assert_eq!(environment_id, self.id());
                    ready = true;
                }
                BridgeEvent::Connection {
                    phase: Phase::Connected,
                    ..
                } => connected = true,
                BridgeEvent::Connection {
                    phase: Phase::Disconnected,
                    ..
                } => panic!("Synthetic host disconnected"),
                BridgeEvent::Error(_) => panic!("Synthetic host could not connect"),
                _ => {}
            }
        }
        tokio::spawn(async move {
            while let Ok(event) = events.recv().await {
                if let BridgeEvent::Error(_) = event {
                    eprintln!("Screen bridge reported a transport error.");
                }
            }
        });
        bridge
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.client.shutdown();
    }
}

fn call(client: &Client, name: &str, args: Value) -> Result<Value, String> {
    match client
        .request(name, args)
        .recv_timeout(Duration::from_secs(45))
        .unwrap()
    {
        Reply::Done(answer) => answer,
        _ => panic!("Unexpected streamed response"),
    }
}

struct Route<'a> {
    local: &'a Host,
    remote: &'a Host,
    viewer: Relay,
}

impl Route<'_> {
    async fn ask(&self, environment: &str, request: Value) -> Result<Value, String> {
        if environment == self.local.id() {
            return call(
                &self.local.client,
                "manage_screen",
                json!({"request":request}),
            );
        }
        assert_eq!(environment, self.remote.id());
        let id = new_id();
        let mut job = self
            .viewer
            .submit(
                &id,
                environment,
                "screens",
                &json!({"environmentId":environment,"request":request}),
            )
            .await
            .expect("submit to isolated relay");
        while !job.status.terminal() {
            tokio::time::sleep(Duration::from_millis(75)).await;
            job = self.viewer.job(&id).await.expect("read relay status");
        }
        if let Some(error) = job.error {
            return Err(error);
        }
        job.result.ok_or_else(|| "Missing relay result".into())
    }

    async fn settle(&self, app: &mut Library, stop_when_started: bool) -> Vec<Effect> {
        let mut other = vec![];
        loop {
            let mut effects = app.effects();
            if effects.is_empty() {
                break;
            }
            effects.sort_by_key(
                |effect| !matches!(effect,Effect::Request{request,..} if request["op"]=="stop"),
            );
            for effect in effects {
                match effect {
                    Effect::Request {
                        ticket,
                        environment,
                        request,
                    } => {
                        let answer = self.ask(&environment, request).await;
                        app.complete(ticket, answer, millis());
                    }
                    Effect::Wake { .. } => {}
                    effect => other.push(effect),
                }
            }
            if stop_when_started
                && let Some(jobs) = app.jobs()
                && !jobs.busy
                && jobs.running() > 0
                && jobs.output.text().contains("started")
            {
                let id = jobs.shown().unwrap().id.clone();
                app.stop(&id).unwrap();
            }
            if let Some(panel) = app.jobs() {
                assert!(
                    panel.list_error.is_none(),
                    "job list failed: {:?}",
                    panel.list_error
                );
                assert!(
                    panel.output_error.is_none(),
                    "output failed: {:?}",
                    panel.output_error
                );
            }
        }
        other
    }

    async fn edit(&self, app: &mut Library, computer: &str, edit: Edit) {
        app.change(computer, edit).unwrap();
        let outcome = self.settle(app, false).await;
        assert!(
            !outcome.iter().any(|e| matches!(e, Effect::Error { .. })),
            "{outcome:?}"
        );
    }

    async fn exercise(&self) {
        let mut app = Library::default();
        app.set_computers(vec![self.remote.computer(), self.local.computer()])
            .unwrap();
        app.refresh();
        let first = self.settle(&mut app, false).await;
        assert!(first.is_empty(), "{first:?}");
        let screens = app
            .tree("")
            .into_iter()
            .filter(|r| r.kind == Kind::Screen)
            .collect::<Vec<_>>();
        assert_eq!(screens.len(), 2);
        assert_eq!(screens[0].computer, "Local");
        assert_eq!(screens[1].computer, "Remote");
        for host in [self.local, self.remote] {
            let computer = &host.name;
            let screen = &host.screen;
            self.edit(&mut app, computer, Edit::new_group("Tools 12", None))
                .await;
            self.edit(&mut app, computer, Edit::new_group("Tools 2", None))
                .await;
            let groups = app
                .tree("")
                .into_iter()
                .filter(|row| row.kind == Kind::Group && row.computer == *computer)
                .collect::<Vec<_>>();
            assert_eq!(groups[0].title, "Tools 2");
            assert_eq!(groups[1].title, "Tools 12");
            let parent = groups[0].id.clone();
            let child = groups[1].id.clone();
            self.edit(
                &mut app,
                computer,
                Edit::Move {
                    item: Item::Group(child.clone()),
                    parent: Some(parent.clone()),
                },
            )
            .await;
            self.edit(
                &mut app,
                computer,
                Edit::Rename {
                    group: child.clone(),
                    name: "Reports".into(),
                },
            )
            .await;
            app.change(computer, Edit::new_group("reports", Some(parent.clone())))
                .unwrap();
            assert!(
                self.settle(&mut app, false)
                    .await
                    .iter()
                    .any(|e| matches!(e,Effect::Error{message,..} if message.contains("already")))
            );
            self.edit(
                &mut app,
                computer,
                Edit::Move {
                    item: Item::Screen(screen.clone()),
                    parent: Some(child.clone()),
                },
            )
            .await;
            assert!(!app.accepts(
                computer,
                &Item::Group(parent.clone()),
                computer,
                Some(&child)
            ));
            let other = if computer == "Local" {
                "Remote"
            } else {
                "Local"
            };
            assert!(!app.accepts(computer, &Item::Screen(screen.clone()), other, None));
            app.refresh_one(computer);
            self.settle(&mut app, false).await;
            let shelf = app.shelf(computer).unwrap();
            assert_eq!(
                shelf
                    .path(shelf.screen(screen).unwrap().group.as_deref())
                    .len(),
                2
            );
            assert_eq!(shelf.screen(screen).unwrap().revision, 1);
            app.open(computer, screen).unwrap();
            assert!(
                matches!(self.settle(&mut app,false).await.as_slice(),[Effect::Open{environment,detail,values,..}]
                if environment==host.id() && detail["html"]=="<div>Saved screen</div>" && values["sample"]==*computer)
            );
            self.edit(&mut app, computer, Edit::Ungroup { group: child })
                .await;
            assert_eq!(
                app.shelf(computer)
                    .unwrap()
                    .screen(screen)
                    .unwrap()
                    .group
                    .as_ref(),
                Some(&parent)
            );

            app.show_jobs(computer, screen).unwrap();
            self.settle(&mut app, false).await;
            assert!(app.jobs().unwrap().jobs.is_empty());
            app.start_action("report", Default::default(), true)
                .unwrap();
            self.settle(&mut app, false).await;
            let panel = app.jobs().unwrap();
            assert_eq!(panel.shown().unwrap().outcome(), "Exit 3");
            let output = panel.output.text();
            assert!(output.contains("first") && output.contains("second"));
            assert!(
                panel
                    .output
                    .chunks()
                    .any(|chunk| chunk.stream == Stream::Stderr && chunk.text.contains("warned"))
            );
            let prior = panel.shown().unwrap().id.clone();
            app.start_action("slow", Default::default(), true).unwrap();
            self.settle(&mut app, true).await;
            let panel = app.jobs().unwrap();
            assert_eq!(panel.shown().unwrap().state, JobState::Stopped);
            assert!(panel.output.text().contains("started"));
            assert_eq!(panel.running(), 0);
            let stopped = panel.shown().unwrap().id.clone();
            app.forget(&stopped).unwrap();
            self.settle(&mut app, false).await;
            assert_eq!(app.jobs().unwrap().selected.as_ref(), Some(&prior));
            app.close_jobs();
            app.show_jobs(computer, screen).unwrap();
            self.settle(&mut app, false).await;
            assert_eq!(app.jobs().unwrap().output.text(), output);
            app.forget(&prior).unwrap();
            self.settle(&mut app, false).await;
            assert!(app.jobs().unwrap().jobs.is_empty());
            app.close_jobs();
            self.edit(&mut app, computer, Edit::Ungroup { group: parent })
                .await;
            if computer == "Local" {
                self.edit(
                    &mut app,
                    computer,
                    Edit::Delete {
                        screen: screen.clone(),
                    },
                )
                .await;
                assert!(
                    !host
                        .profile
                        .join("screens")
                        .join(format!("{screen}.json"))
                        .exists()
                );
                assert!(
                    !host
                        .profile
                        .join("screens")
                        .join(format!("{screen}.data.json"))
                        .exists()
                );
            }
        }
    }
}

async fn serve(root: &Path) {
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    let start: Value = serde_json::from_str(&line).unwrap();
    let origin = start["origin"].as_str().unwrap();
    assert!(origin.starts_with("http://127.0.0.1:"));
    let key = start["key"].as_str().unwrap();
    let local = Host::create(root, "Local");
    let remote = Host::create(root, "Remote");
    let bridge = tokio::time::timeout(Duration::from_secs(30), remote.connect(origin, key))
        .await
        .expect("Remote computer did not advertise a heartbeat to the isolated relay");
    let viewer = Relay::pair(origin, local.id(), key, None).await.unwrap();
    let route = Route {
        local: &local,
        remote: &remote,
        viewer,
    };
    if start["native"] == true {
        route.exercise().await;
    }
    println!(
        "{}",
        json!({"ready":true,"environment":remote.id(),"screen":remote.screen})
    );
    std::io::Write::flush(&mut io::stdout()).unwrap();
    line.clear();
    io::stdin().read_line(&mut line).unwrap();
    bridge.send(Command::Shutdown).unwrap();
}

fn main() {
    if studio_host::run_helper() {
        return;
    }
    assert_eq!(std::env::args().nth(1).as_deref(), Some("--pipe"));
    assert!(!io::stdin().is_terminal() && !io::stdout().is_terminal());
    let root = PathBuf::from(std::env::var_os("STUDIO_SCREEN_FIXTURE").unwrap());
    assert_eq!(std::env::temp_dir(), root);
    assert!(root.join(".synthetic-screens").is_file());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(serve(&root));
}
