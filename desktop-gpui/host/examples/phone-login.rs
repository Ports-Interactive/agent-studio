//! Only for qa/installed-phone.mjs. A test relay may trigger each of two
//! predefined turns once. No relay data ever becomes a provider argument.
//! Neither provider transcripts, login details nor session IDs cross the pipe.
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, BufRead, IsTerminal, Write},
    path::Path,
};
use studio_host::{Client, Reply};
use uuid::Uuid;

type Check<T> = Result<T, &'static str>;

fn publish(value: Value) -> Check<()> {
    let mut pipe = io::stdout().lock();
    writeln!(pipe, "{value}")
        .and_then(|()| pipe.flush())
        .map_err(|_| "pipe")
}

fn call(host: &Client, command: &'static str, data: Value) -> Check<Value> {
    match host.request(command, data).recv() {
        Ok(Reply::Done(Ok(v))) => Ok(v),
        _ => Err(command),
    }
}

fn trigger(input: &str, round: usize) -> Check<()> {
    match (round, input) {
        (0, "first") | (1, "second") => Ok(()),
        _ => Err("trigger"),
    }
}

// Never pass provider-controlled output through to the test log. Distinguish
// formatting from an outage while still rejecting every non-prefix response.
fn rejection(text: &str, word: &str) -> &'static str {
    let lower = text.to_ascii_lowercase();
    let contains = |hints: &[&str]| hints.iter().any(|hint| lower.contains(hint));
    if text.eq_ignore_ascii_case(word) {
        "unexpected case"
    } else if text.trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace()) == word {
        "unexpected formatting"
    } else if lower.contains(&word.to_ascii_lowercase()) {
        "unexpected extra text"
    } else if contains(&["limit", "quota", "credit", "429", "resource_exhausted"]) {
        "possible quota message"
    } else if contains(&["login", "sign in", "authenticat"]) {
        "possible login message"
    } else if contains(&["unavailable", "overload", "internal error", "try again"]) {
        "possible service message"
    } else {
        "unexpected answer"
    }
}

fn allowed_text<'a>(event: &'a Value, word: &str) -> Check<Option<&'a str>> {
    if event["kind"] != "text" {
        return Ok(None);
    }
    let text = event["text"].as_str().ok_or("format")?.trim();
    if !word.starts_with(text) {
        return Err(rejection(text, word));
    }
    Ok((!text.is_empty()).then_some(text))
}

#[derive(Default)]
struct Answer {
    matched: bool,
    rejected: Option<&'static str>,
}

impl Answer {
    fn observe<'a>(&mut self, event: &'a Value, word: &str) -> Option<&'a str> {
        // Antigravity can stream its refusal as text before the provider
        // finishes decoding the typed limit. Drain through completion, but
        // never forward any text after an unexpected fragment.
        if event["kind"] == "usagelimit" {
            self.rejected = Some("quota");
        }
        if self.rejected == Some("quota") {
            return None;
        }
        match allowed_text(event, word) {
            Ok(Some(text)) if self.rejected.is_none() => {
                self.matched = text == word;
                Some(text)
            }
            Err(reason) => {
                self.rejected = Some(reason);
                None
            }
            _ => None,
        }
    }

    fn finish(self, complete: bool) -> Check<()> {
        match self.rejected {
            Some(reason) => Err(reason),
            None if complete && self.matched => Ok(()),
            None => Err("reply"),
        }
    }
}

fn run(host: &Client, args: Value, word: &str) -> Check<()> {
    let stream = host.request("run_agent", args);
    let mut answer = Answer::default();
    loop {
        match stream.recv() {
            Ok(Reply::Event(event)) => {
                if let Some(text) = answer.observe(&event, word) {
                    publish(json!({"text":text}))?;
                }
            }
            Ok(Reply::Done(Ok(result))) => return answer.finish(result == "complete"),
            Ok(Reply::Done(Err(message))) if answer.rejected != Some("quota") => {
                let reason = rejection(&message, word);
                return match reason {
                    "possible quota message"
                    | "possible login message"
                    | "possible service message" => Err(reason),
                    _ => answer.finish(false),
                };
            }
            _ => return answer.finish(false),
        }
    }
}

fn identity(root: &Path, chat: Uuid) -> Check<String> {
    let path = root.join("native-sessions").join(format!("{chat}.json"));
    if path.canonicalize().ok().as_ref() != Some(&path) {
        return Err("session path");
    }
    let bytes = fs::read(path).map_err(|_| "session")?;
    let record: Value = serde_json::from_slice(&bytes).map_err(|_| "session record")?;
    record["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or("session identity")
}

fn exercise(root: &Path, provider: &str, haiku: bool) -> Check<()> {
    let open = || Client::start_with_installed_clis(root).map_err(|_| "host");
    let mut host = open()?;
    let workspace = call(
        &host,
        "prepare_installed_workspace",
        json!({"providers":[provider]}),
    )?;
    let connection = &workspace["preferences"]["connectionByProvider"][provider];
    let account = json!({"provider":provider,"connectionId":connection});
    let status = call(&host, "detect_connection", account.clone())?;
    if status["auth"] != "ready" || status["installed"] != true {
        return Err("login");
    }
    let catalog = call(&host, "list_models", account)?;
    let count = catalog[provider]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("models")?
        .len();
    let model = if haiku {
        if !catalog[provider]
            .as_array()
            .is_some_and(|list| list.iter().any(|item| item["id"] == "haiku"))
        {
            return Err("haiku unavailable");
        }
        "haiku"
    } else {
        ""
    };
    let word = format!(
        "IRIS{}",
        Uuid::new_v4().simple().to_string()[..10].to_ascii_uppercase()
    );
    let prompts = [
        format!("Do not use any tools. Reply with just this exact word without punctuation or formatting. {word}"),
        "What was the exact word you repeated earlier? Reply with just the word without punctuation, formatting or tools.".to_owned()
    ];
    let chat = Uuid::new_v4();
    publish(
        json!({"fleet":workspace["fleet"],"chat":chat,"word":word,"prompts":prompts,"models":count}),
    )?;
    let mut commands = io::stdin().lock().lines();
    let mut messages = vec![];
    let mut last = Value::Null;
    let mut session = None;
    for (round, prompt) in prompts.iter().enumerate() {
        let line = commands.next().and_then(Result::ok).ok_or("closed")?;
        trigger(&line, round)?;
        let run_id = Uuid::new_v4();
        messages.push(json!({"role":"user","text":prompt}));
        let args = json!({"connectionId":connection, "request":{
            "conversationId":chat, "runId":run_id, "lastReply":last,
            "agent":{"provider":provider,"model":model,"instructions":"","reasoning":"","planMode":provider=="gemini"},
            "messages":messages
        }});
        run(&host, args, &word)?;
        call(
            &host,
            "release_conversation",
            json!({"conversationId":chat,"closed":true}),
        )?;
        host.shutdown();
        let actual = identity(root, chat)?;
        if session.get_or_insert_with(|| actual.clone()) != &actual {
            return Err("session changed");
        }
        if round == 0 {
            messages.push(json!({"role":"assistant","text":word}));
            last = json!({"runId":run_id});
            host = open()?;
        }
        publish(json!({"complete":round+1}))?;
    }
    Ok(())
}

fn start() -> Check<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let haiku = args.len() == 3 && args[0] == "claude" && args[2] == "--haiku";
    if !cfg!(windows)
        || (args.len() != 2 && !haiku)
        || !matches!(args[0].as_str(), "codex" | "claude" | "gemini")
        || args[1] != "--use-installed-login"
        || io::stdin().is_terminal()
        || io::stdout().is_terminal()
    {
        return Err("invocation");
    }
    let directory = fs::canonicalize(".").map_err(|_| "directory")?;
    let exe = env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|_| "program")?;
    let prefix = format!("phone-{}-", args[0]);
    if exe.parent() != Some(&directory)
        || !directory
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with(&prefix))
        || !directory
            .parent()
            .is_some_and(|p| p.ends_with("artifacts/gpui"))
    {
        return Err("isolation");
    }
    let root = directory.join("profile");
    fs::create_dir(&root).map_err(|_| "fresh profile")?;
    exercise(&root, &args[0], haiku)
}

fn main() {
    if studio_host::run_helper() {
        return;
    }
    if let Err(reason) = start() {
        let _ = publish(json!({"failed":reason}));
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_cannot_supply_provider_input_or_repeat_turns() {
        assert!(trigger("first", 0).is_ok());
        assert!(trigger("second", 1).is_ok());
        for (i, line) in [
            (0, "second"),
            (1, "first"),
            (2, "second"),
            (0, "first "),
            (0, "first\nprompt"),
            (1, "{}"),
        ] {
            assert!(trigger(line, i).is_err());
        }
    }

    #[test]
    fn reject_a_refusal_even_if_the_stream_later_contains_the_correct_answer() {
        let word = "IRIS123";
        let event = |text| json!({"kind":"text","text":text});
        let mut stream = Answer::default();
        assert_eq!(stream.observe(&event("IRI"), word), Some("IRI"));
        assert_eq!(
            stream.observe(&event("You have exhausted your quota"), word),
            None
        );
        assert_eq!(stream.observe(&event(word), word), None);
        assert_eq!(stream.rejected, Some("possible quota message"));
        assert_eq!(stream.observe(&json!({"kind":"usagelimit"}), word), None);
        assert_eq!(stream.observe(&event("private"), word), None);
        assert_eq!(stream.finish(true), Err("quota"));
        let mut rejected = Answer::default();
        rejected.observe(&event("other"), word);
        assert_eq!(rejected.observe(&event(word), word), None);
        assert_eq!(rejected.finish(true), Err("unexpected answer"));
        let mut incomplete = Answer::default();
        incomplete.observe(&event("IRI"), word);
        assert_eq!(incomplete.finish(true), Err("reply"));
        for complete in [true, false] {
            let mut exact = Answer::default();
            assert_eq!(exact.observe(&event(word), word), Some(word));
            assert_eq!(exact.finish(complete).is_ok(), complete);
        }
    }

    #[test]
    fn only_the_expected_answer_can_leave() {
        let word = "IRIS123";
        let event = |text| json!({"kind":"text","text":text,"detail":"private"});
        assert_eq!(allowed_text(&event("IRI"), word), Ok(Some("IRI")));
        assert_eq!(allowed_text(&event(" IRIS123\n"), word), Ok(Some(word)));
        assert_eq!(
            allowed_text(&json!({"kind":"activity","text":"private"}), word),
            Ok(None)
        );
        assert!(allowed_text(&event("IRIS123 and more"), word).is_err());
        assert!(allowed_text(&event("other"), word).is_err());
        for (value, reason) in [
            ("iris123", "unexpected case"),
            ("**IRIS123**.", "unexpected formatting"),
            ("IRIS123 and more", "unexpected extra text"),
            ("Rate limit reached: private", "possible quota message"),
            ("Sign in as private", "possible login message"),
            ("Service unavailable", "possible service message"),
            ("other private output", "unexpected answer"),
        ] {
            assert_eq!(allowed_text(&event(value), word), Err(reason));
        }
    }
}
