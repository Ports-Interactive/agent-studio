---
paths:
  - "src/lib/workflow*.ts"
  - "src/lib/components/{Workflow*,DriverPicker,TemplateField}.svelte"
  - "relay/workflows.ts"
  - "src-tauri/core/src/workflow_files.rs"
  - "src-tauri/core/src/workflows.rs"
  - "src-tauri/core/src/workflows/**"
  - "src-tauri/core/src/providers/workflow_calls.rs"
  - "native/src/workflows/**"
  - "tests/app-workflows.spec.ts"
  - "docs/promises/workflows.md"
---

# Workflows

A static workflow is a graph of steps that people and agents edit. A dynamic one gives an orchestrator agent a goal. Saved runs and the code still call the second a mission: never say that to the user. docs/promises/workflows.md has what a user counts on.

**Who runs them.**

- One app drives a run, under a lease it renews: the computer the workflow names, else one it may go on at. One that cannot renew starts nothing. The phone and the windows follow and command, and never drive.
- The app does it itself, window or not (`src-tauri/core/src/workflows/`). The page's copies of the rules (`workflow-engine.ts`, `workflow-mission.ts`, `workflow-tools.ts` and their neighbours) still serve the phone: change both together. No usual test compares the two: `node scripts/workflow-cases.mjs <file>` records the page's, workflows made at random among them, and `workflows/differential_tests.rs` replays them in Rust.
- Lock order in the core: `Workflows.memory` before `shared()`; `claiming` before `drivers`; `drivers` before a run's `run` and before `shared()`. Never take a driver's own lock from `roles` or `state`, and never hold the memory lock across `save_memory`.
- The documents' forms are the zod schemas, exported for the core. After a change: `UPDATE_WORKFLOW_SCHEMA=1 npx vitest run src/lib/workflow-schema.test.ts`.

**Definitions and runs live in the workflow store,** never in the workspace: the relay's where it has one, else this computer's. Writes that meet merge item by item, and a deleted id never comes back.

- Until the store has listed all its runs, treat every chat a workflow started as the workflow's: a window that loaded again once listed a run's 17 chats as the user's.

**A run's chats belong to the run,** also those a step keeps over many runs.

- They stay out of Active, History, the badge and alerts, and are read only. The chat a workflow was started in, and its assistant, stay the user's to write in.
- They show under the row of the chat they work for while they work, and Sub-chats lists the rest.
- The run alerts once, for what its agents ask. A static run that an agent started, and any run another run started, rings only for its questions. Nothing wakes an agent as its run ends: it has to wait for it. One a trigger started never rings only because it ended.

**What a run may count on.**

- Nothing is capped by count, size or time.
- A limit, an offline computer, a signed-out account and an interrupted reply are waits, never failures. A step without an account takes the least used one and says which it waits for, never one that Settings leaves out of balancing, unless it keeps none there. An orchestrator at its limit goes on with another account, also where one was chosen.
- Each run keeps the definition it began with. What is seen as watching begins fires nothing. Two computers derive a run's id from its event, so they start one.
- A command runs as it is written, never as a template: values come as `PARAM_<NAME>` alone. A webhook checks its secret, and its signature where it has one.
- Automatic runs off, and a trigger's days and hours, hold back what starts by itself, never what somebody starts.
- `workflow_run` returns at once. A reply that needs the result calls `workflow_status` with `wait: true`.

**2.0's page** (`native/src/workflows`): the graph, and one panel beside it with the step, the runs and the chat.

- The graph arranges itself (`graph/lay.rs`): no two cards touch, whatever leads where, and what somebody put aside counts only in a graph that is mostly as the app lays it. Agents save places of their own. After a change look at large graphs, the owner's have up to 116 steps: the test `workflows_of_a_copy` and `native-speed.mjs flow flow-zoom`.
- What stands in the panel is as wide as `workflows::panel_wide`, never as `frame::page_wide`, or Send lies out of the window.
- Texts show their values by name, while the workflow keeps `{{step.output}}`. Give a value a new step hands on a name in `values::gives`.
- A run that failed goes on from its step by being written as running again, since a computer takes up only runs in progress.
- There is no slash command: `/workflows` is Claude Code's.

With a real CLI: `node scripts/app-workflows-native-smoke.mjs <a QA build>` after a change to who runs them or when they start, `node scripts/workflows-native-smoke.mjs` after one to the tools.
