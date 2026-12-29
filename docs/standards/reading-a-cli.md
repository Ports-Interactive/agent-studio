# Reading what a CLI sends

How to learn the exact messages of Claude Code and Codex without waiting for a rare one to happen, and what they really ran.

## What they can send

- **Codex tells its whole protocol:** `codex app-server generate-ts --experimental --out <folder>` writes it as TypeScript, and
  `codex features list` its switches. A small Node client that does `initialize` and `thread/start` (ephemeral, read-only) answers most
  questions without a model.
- **Claude Code:** `npm pack @anthropic-ai/claude-agent-sdk`, whose version follows the CLI's, has `sdk.d.ts` with most lines explained.
  Internal fields are left out there. The changelogs of `anthropics/claude-code` and `anthropics/claude-agent-sdk-typescript` name most
  fields with the version they came in.
- **The installed program:** `grep -a -o ".\{0,300\}<words>.\{0,300\}" <claude.exe>` finds a text and what stands around it. Since
  2.1.339 it holds its strings but no longer its code.
- **A cheap probe:** `claude -p … --model haiku --output-format stream-json --verbose --settings <file> --strict-mcp-config
  --no-session-persistence`, with the variables of the chat taken out ([real-app.md](real-app.md)) and the tools that reach outside
  refused. Hooks that write their input into a file show fields no line has. Delete the folder it leaves under the profile's `projects`
  and in `%TEMP%\claude`.
- For a sign-in use a profile made for that alone, and a `BROWSER` that does not exist, so that no page opens.

Write what you found, with the version, beside the code that reads it, and keep the real line as a test's sample.

## What they did

- **Codex** keeps every thread in `~/.codex/sessions/<date>/rollout-*.jsonl`, or in its profile's `sessions`. `session_meta` says who
  began it and its parent, `turn_context` the model and effort of each turn, `response_item` the tools it saw, and `token_count` what it
  took. Most of `agent_studio`'s on this computer come from tests: go by their folder before you conclude anything.
- **Claude Code** keeps a session as `projects/<folder>/<session>.jsonl`, and a sub-agent's as
  `<session>/subagents/agent-<id>.jsonl`, with `agent-<id>.meta.json` for what its call asked for.
- Which reply of a chat that was: [DIAGNOSTICS.md](../DIAGNOSTICS.md), Finding a reply.
