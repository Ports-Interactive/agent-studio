// Writes what the window shows at its fullest: full.json beside this file. The chats and settings of
// whole.json and settings.json, a fleet as large as some have it, of thirty connections on three
// computers, and a long chat with something of all that text is made of. shell_tests/swaps.rs,
// drawn_tests.rs and scripts/native-speed.mjs go through it.
//
//   node native/pictures/workspaces/full.mjs
import { readFileSync, writeFileSync } from 'node:fs';

const beside = (file) => new URL(file, import.meta.url);
const known = (file) => JSON.parse(readFileSync(beside(file), 'utf8'));

const full = known('whole.json');
Object.assign(full.answers, known('settings.json').answers);

const [first] = full.fleet.connections;
const { statuses, usage } = full.accounts;
for (let at = 0; at < 24; at++) {
  const provider = at % 3 === 2 ? 'codex' : 'claude';
  const [id, account] = [`connection-${at}`, `account-${at}`];
  full.fleet.accounts.push({ id: account, name: `Account ${at}`, provider, purpose: 'work' });
  // Some of them on each of the computer's two systems.
  const { environmentId } = full.fleet.connections[at % 4 === 3 ? 4 : 0];
  full.fleet.connections.push({ id, environmentId, accountId: account, profile: 'isolated' });
  statuses[id] = { ...statuses[first.id], id: provider };
  const windows = usage[first.id].windows.map((window) => ({
    ...window,
    usedPercent: (window.usedPercent + at * 7) % 101,
    ...(window.bucket ? { bucket: provider } : {}),
  }));
  usage[id] = { ...usage[first.id], provider, windows: windows.slice(at % 2) };
}

const ANSWER = `## What changed

The window draws a place **whole** from its first frame on, as \`Shown::follow\` has it, and what was there before stands until then:

- a chat that is still read
- a page whose first answers are on their way

| Place | Before | Now |
|---|---:|---:|
| Settings | 7 | 1 |
| Cost report | 6 | 1 |

\`\`\`rust
fn follow(&mut self, place: &Place) -> bool {
    self.place.as_ref() != Some(place) // it stands
}
\`\`\`

It is read [off the window's thread](https://example.com/thread), a few milliseconds long.`;
const settings = { provider: 'claude', model: 'opus', reasoning: 'high', connectionId: first.id };
const at = '2026-12-22T12:00:00.000Z';
const said = (turn, role, text) => ({
  id: `long-${role}-${turn}`,
  role,
  status: 'complete',
  createdAt: at,
  runId: `long-run-${turn}`,
  modelName: 'Opus 5.6',
  settings,
  ...(role === 'assistant' ? { durationMs: 65_000 } : {}),
  blocks: [{ type: 'markdown', text }],
});
full.conversations.push({
  id: 'long',
  title: 'Everything text is made of',
  titleStatus: 'generated',
  createdAt: at,
  updatedAt: at,
  settings,
  location: full.conversations[0].location,
  messages: Array.from({ length: 30 }, (_, turn) => [
    said(turn, 'user', 'And then?'),
    said(turn, 'assistant', ANSWER),
  ]).flat(),
});

writeFileSync(beside('full.json'), `${JSON.stringify(full, null, 1)}\n`);
