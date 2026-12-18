use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

/// The child creates a new temporary workspace and key. It has no access to the installed
/// relay settings. The test consumes the key from an anonymous pipe and never prints it.
pub struct Fixture {
    pub origin: String,
    pub key: String,
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Fixture {
    pub fn start() -> Self {
        let mut child = Command::new("node")
            .arg("../relay-client/tests/fixture.mjs")
            .arg("--pipe")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env_remove("AGENT_STUDIO_RELAY_TOKEN")
            .env_remove("AGENT_STUDIO_RELAY_DATA")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let hello: Value = serde_json::from_str(&line).unwrap();
        Self {
            origin: hello["origin"].as_str().unwrap().into(),
            key: hello["key"].as_str().unwrap().into(),
            child,
            stdin,
            stdout,
        }
    }
    pub fn command(&mut self, command: &str) -> Value {
        writeln!(self.stdin, "{command}").unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "close");
        let _ = self.child.wait();
    }
}
