//! The window's start of a server and this module's, on the same registries and chats
//! (docs/RUST-MIGRATION.md, ticket 8): each case of a file holds what `registerInstallation`,
//! `ensureEnvironmentConnections` or `restoreWorkspace` with the start's loop made of one, as
//! `src/lib/server-start-cases.test.ts` records them on ones made at random:
//!   SERVER_START_CASES_OUT=<file.jsonl> npx vitest run src/lib/server-start-cases.test.ts
//!   SERVER_START_CASES=<file.jsonl> cargo test -p agent-studio-core server::differential -- --ignored
use super::{fleet, restarted};
use crate::{cut_off, profiles::Installation, relay_sync::json::same};
use serde_json::Value;
use std::{collections::HashSet, io::BufRead};

fn texts(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

#[test]
#[ignore = "Opt-in: compares the window's recorded cases (SERVER_START_CASES) with this module"]
fn the_window_and_the_server_start_alike() {
    let Ok(path) = std::env::var("SERVER_START_CASES") else {
        eprintln!("SERVER_START_CASES names no file of cases");
        return;
    };
    let cases = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let (mut alike, mut differ) = (0usize, 0usize);
    for (number, line) in cases.lines().enumerate() {
        let case: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let (made, expected) = match case["rule"].as_str().unwrap() {
            "register" => {
                let installation: Installation =
                    serde_json::from_value(case["installation"].clone()).unwrap();
                let mut made = case["fleet"].clone();
                fleet::register_installation(&mut made, &installation);
                (made, &case["after"])
            }
            "ensure" => {
                let mut identities = fleet::Identities::default();
                for login in case["logins"].as_array().unwrap() {
                    let login: Vec<&str> = texts(login).collect();
                    identities
                        .logins
                        .insert((login[0].into(), login[1].into()), login[2].into());
                }
                for connection in case["connections"].as_array().unwrap() {
                    let connection: Vec<&str> = texts(connection).collect();
                    identities
                        .connections
                        .insert(connection[0].into(), connection[1].into());
                }
                let detected: Vec<String> = texts(&case["detected"]).map(String::from).collect();
                let mut made = case["fleet"].clone();
                let mut count = 0;
                let mut next = || {
                    count += 1;
                    format!("0000000f-0000-4000-8000-{count:012x}")
                };
                fleet::ensure_environment_connections(
                    &mut made,
                    case["environmentId"].as_str().unwrap(),
                    &detected,
                    &identities,
                    &mut next,
                );
                (made, &case["after"])
            }
            "restore" => {
                let live: HashSet<&str> = texts(&case["live"]).collect();
                let mut made = case["chat"].clone();
                restarted::restart(
                    &mut made,
                    &case["before"],
                    &case["after"],
                    case["host"].as_str().unwrap(),
                    &|run| live.contains(run),
                    &cut_off::Stop::now(cut_off::By::App),
                );
                // What cut a reply off is the app's alone to tell.
                for message in made["messages"].as_array_mut().into_iter().flatten() {
                    if let Some(message) = message.as_object_mut() {
                        message.remove(cut_off::MARK);
                    }
                }
                (made, &case["result"])
            }
            rule => panic!("an unknown rule: {rule}"),
        };
        if same(&made, expected) {
            alike += 1;
            continue;
        }
        differ += 1;
        if differ <= 5 {
            eprintln!(
                "line {}: {}\n  app:    {made}\n  window: {expected}",
                number + 1,
                case["rule"]
            );
        }
    }
    eprintln!("{alike} cases alike, {differ} otherwise");
    assert!(alike > 0, "the file holds cases");
    assert_eq!(
        differ, 0,
        "the app starts a server otherwise than the window"
    );
}
