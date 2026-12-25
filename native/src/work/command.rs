//! What a shell command is and does, as the core tells it (command_kind.rs), by the icon of its kind.
use super::visual::Mark;
use agent_studio_core::command_kind::{self, Kind};

pub use command_kind::{Primary, named, primary};

/// What a shell command does, judged by its first program that does something (`commandKind`).
pub fn kind(command: &str) -> Mark {
    match command_kind::kind(command) {
        Kind::Git => Mark::Git,
        Kind::PullRequest => Mark::PullRequest,
        Kind::Package => Mark::Package,
        Kind::Test => Mark::Test,
        Kind::Build => Mark::Build,
        Kind::Lint => Mark::Lint,
        Kind::Server => Mark::Server,
        Kind::Script => Mark::Script,
        Kind::Container => Mark::Container,
        Kind::Network => Mark::Network,
        Kind::Remote => Mark::Remote,
        Kind::List => Mark::List,
        Kind::Read => Mark::Read,
        Kind::Search => Mark::Search,
        Kind::Delete => Mark::Delete,
        Kind::Create => Mark::Create,
        Kind::Move => Mark::Move,
        Kind::Process => Mark::Process,
        Kind::Wait => Mark::Wait,
        Kind::Write => Mark::Write,
        Kind::AgentCli => Mark::AgentCli,
        Kind::Terminal => Mark::Terminal,
    }
}

/// The lines a hook of the CLI put before a command, and the command.
pub fn apart(command: &str) -> (&str, &str) {
    let first = primary(command).line;
    let mut at = 0;
    for line in command.split_inclusive('\n') {
        if line.trim() == first {
            return command.split_at(at);
        }
        at += line.len();
    }
    ("", command)
}
