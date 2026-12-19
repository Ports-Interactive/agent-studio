use super::{
    super::reference::reference,
    location::{self as place, computers, inside, known, remember, target},
    paths::{self, Listing},
};
use serde_json::json;
use studio_domain::{Fleet, Location};

#[test]
fn host_paths_filter_counts_and_breadcrumbs_follow_the_source_browser() {
    let mut cases = Vec::new();
    let mut expected = Vec::new();
    for path in [
        "",
        "/",
        "C:",
        "d:/",
        r"e:\work\Talk",
        r"C:\Apps\\Folder\",
        "Z:/a/b/c/d////",
        " X:/A/b/c/d ",
        "relative/path",
        " file ",
        "~",
        "~/Projects/this",
        r"~\\documents",
        "~other",
        " //",
        "//wsl.localhost/Ubuntu/one//two/三/",
        "//wsl$/Debian",
        r"\\WSL.LOCALHOST\Ubuntu\home\Person\code",
        r"\\host\\share\h\j\k\l",
        r"\\domain",
        r"\\",
        r"///wsl$/test",
        " /a/b/c ",
        "/dev/🌿/c/",
        "/dev/🌿/c/root",
        "/DEV/Привет/世界/adieu/one",
        "/literal\\backslash/",
    ] {
        for home in [
            None,
            Some("/tmp/test"),
            Some(r"C:\Users\fixture\"),
            Some(r"\\host\share\users\"),
        ] {
            cases.push(json!({"kind":"path","text":path,"draft":home}));
            expected.push(json!([
                paths::absolute(path),
                paths::expanded(path, home),
                paths::segments(path),
                paths::compact(path),
                paths::context(path),
                paths::name(path),
                paths::share(path)
                    .map(|(distribution, path)| json!({"distribution":distribution,"path":path}))
            ]));
        }
    }
    for n in [0, 1, 2, 3, 4, 5, 6] {
        let entries = json!([
            {"path":"a","name":"Alpha"},
            {"path":"b","name":"galaxy","hidden":true},
            {"path":"c","name":"alpha beta","repository":true},
            {"path":"d","name":"Alas","repository":true,"hidden":true},
            {"path":"e","name":"ALpha b"},
            {"path":"f","name":"🍊🌿"}
        ]);
        let items = &entries.as_array().unwrap()[..n];
        let source = Listing::parse(json!({"path":"/tmp","entries":items})).unwrap();
        for query in ["", "a", " AL ", "ph", "🍊", "🌿", " b", "empty"] {
            for hidden in [false, true] {
                cases.push(json!({"kind":"folder","text":query,"item":items,"persistent":hidden}));
                expected.push(json!([
                    source.description,
                    source
                        .filter(query, hidden)
                        .into_iter()
                        .map(|i| &source.entries[i].path)
                        .collect::<Vec<_>>()
                ]));
            }
        }
    }
    assert_eq!(expected, reference(&cases));
}

#[test]
fn large_directories_preserve_tail_matches_and_legacy_incomplete_status() {
    let entries: Vec<_> = (0..12_345)
        .map(|i| json!({"name":format!("Directory {i}"),"path":format!("/qa/{i}")}))
        .collect();
    let source = Listing::parse(json!({"path":"/qa","entries":entries})).unwrap();
    assert_eq!(source.filter("", true).len(), 12_345);
    assert_eq!(source.filter("12344", true), vec![12344]);
    assert_eq!(source.description, "12345 folders");
    let partial = Listing::parse(
        json!({"path":"/qa","entries":[{"path":"/qa/one","name":"one"}],"truncated":true}),
    )
    .unwrap();
    assert_eq!(partial.description, "1 folder · first 1 shown");
    assert!(Listing::parse(json!({"path":"relative","entries":[]})).is_err());
}

pub(super) fn fixture() -> Fleet {
    serde_json::from_value(json!({
        "computers":[{"id":"win","name":"Local"},{"id":"cloud","name":"Server"},{"id":"empty","name":"Pending"}],
        "environments":[
            {"id":"windows","name":"Desktop","computerId":"win","platform":"windows"},
            {"id":"distro","name":"Distro 1","computerId":"win","platform":"wsl","discoveredOn":"windows","distribution":"Ubuntu"},
            {"id":"other","name":"Distro 2","computerId":"win","platform":"wsl","discoveredOn":"windows","distribution":"Else"},
            {"id":"linux","name":"Linux","computerId":"cloud","platform":"linux"}
        ],
        "accounts":[{"id":"a","name":"Account","purpose":"work","provider":"claude"}],
        "connections":[
            {"id":"1","accountId":"a","environmentId":"windows","profile":"existing"},
            {"id":"2","accountId":"a","environmentId":"distro","profile":"existing"},
            {"id":"3","accountId":"a","environmentId":"linux","profile":"existing"}
        ]
    })).unwrap()
}

#[test]
fn windows_distribution_views_keep_legacy_execution_and_resolve_new_choices() {
    let fleet = fixture();
    let rows = computers(&fleet);
    let mut cases = vec![json!({"kind":"computer","item":fleet})];
    let mut expected = vec![json!(
        rows.iter()
            .map(|c| json!([
                c.id,
                c.computer_id,
                c.name,
                c.host_name.unwrap_or_default(),
                c.environments.iter().map(|e| &e.id).collect::<Vec<_>>(),
                c.folders(&fleet).iter().map(|e| &e.id).collect::<Vec<_>>()
            ]))
            .collect::<Vec<_>>()
    )];
    let mut recent = Vec::new();
    let mut chats = Vec::new();
    for path in [
        "",
        r"\\wsl.localhost\UBUNTU\dev\a",
        r"\\wsl$\unmanaged\work",
        "D:/projects",
        "/root",
        "//wsl$/Ubuntu/a/b",
    ] {
        for (computer, environment, execution) in [
            ("win", "windows", None),
            ("win", "distro", None),
            ("win", "other", None),
            ("win", "distro", Some("windows")),
            ("win", "distro", Some("distro")),
            ("win", "unknown", None),
            ("cloud", "windows", None),
            ("cloud", "linux", None),
            ("win", "windows", Some("linux")),
        ] {
            let location = Location {
                computer_id: computer.into(),
                environment_id: environment.into(),
                execution_environment_id: execution.map(str::to_owned),
                path: path.to_owned(),
                ..Default::default()
            };
            cases.push(json!({"kind":"inside","location":location,"item":fleet}));
            expected.push(json!([
                inside(&fleet, location.clone()),
                target(&fleet, &location).map(|e| &e.id),
                place::key(&location)
            ]));
            if path.ends_with("projects") {
                chats.push(location);
            } else {
                remember(&mut recent, &location);
                remember(&mut recent, &location);
            }
        }
    }
    for row in rows {
        if let Some(location) = row.standalone() {
            assert_eq!(row.id, place::computer_id(&fleet, &location));
            assert_eq!(location.path, "");
        }
        let conversations = chats
            .iter()
            .map(|l| json!({"location":l}))
            .collect::<Vec<_>>();
        cases.push(json!({"kind":"recent","text":row.id,"item":{"fleet":fleet,"preferences":{"recentLocations":recent},"conversations":conversations}}));
        expected.push(json!(known(&fleet, row.id, &recent, chats.iter().cloned())));
    }
    assert_eq!(expected, reference(&cases));
}
