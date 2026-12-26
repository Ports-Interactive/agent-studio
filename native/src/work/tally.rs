//! What a call does, from what it reported alone.
#[cfg(test)]
mod tests;

use super::{
    outcome::is_background,
    visual::{does, is_command, is_edit, is_named, publishes_artifact, ran},
};
use crate::model::{Category, Tool};
use agent_studio_core::command_reads::Act;

/// A kind of action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Hook,
    HookContext,
    Read,
    Edit,
    Files,
    /// A folder that was listed.
    Folder,
    /// What a command asked Git without changing anything: its log, its status, a diff.
    Git,
    Command,
    Search,
    Browse,
    Agent,
    /// A launch that returned while its work went on.
    Background,
    BackgroundAgent,
    Message,
    Received,
    Directory,
    Skill,
    Image,
    Generated,
    Artifact,
    Rest,
    Tool,
}

impl Kind {
    pub fn of(tool: &Tool) -> Self {
        if tool.category == Category::Hook {
            return if does(tool, "hookContext") {
                Self::HookContext
            } else {
                Self::Hook
            };
        }
        if tool.background == Some(true) {
            return Self::Background;
        }
        let agents = tool.category == Category::Agent;
        if agents && !tool.agents.is_empty() && tool.agents.iter().all(is_background) {
            return Self::BackgroundAgent;
        }
        const READS: [&str; 3] = ["Read", "Read file", "Read skill file"];
        const FINDS: [&str; 6] = [
            "Glob",
            "Grep",
            "List files",
            "Find files",
            "Search files",
            "Search file contents",
        ];
        match tool.operation.as_deref().unwrap_or_default() {
            "viewImage" => Self::Image,
            "generateImage" => Self::Generated,
            // A command goes by all it does, whatever its CLI calls it.
            operation if ran(tool, operation) => match tool.act() {
                Some(Act::Read) => Self::Read,
                Some(Act::Search) => Self::Files,
                Some(Act::List) => Self::Folder,
                Some(Act::Git) => Self::Git,
                None => Self::Command,
            },
            _ if does(tool, "read") || is_named(tool, &READS) => Self::Read,
            _ if is_edit(tool) => Self::Edit,
            "glob" | "grep" => Self::Files,
            _ if is_named(tool, &FINDS) => Self::Files,
            _ if is_command(tool) => Self::Command,
            _ if tool.category == Category::Search => match tool.name.as_ref() {
                "Open web page" => Self::Browse,
                _ => Self::Search,
            },
            _ if agents => Self::Agent,
            "sendMessage" => Self::Message,
            "receivedMessage" => Self::Received,
            "listAgents" => Self::Directory,
            "rest" => Self::Rest,
            _ if tool.category == Category::Skill => Self::Skill,
            _ if is_named(tool, &["View image", "view_image"]) => Self::Image,
            _ if publishes_artifact(tool) => Self::Artifact,
            _ => Self::Tool,
        }
    }
}
