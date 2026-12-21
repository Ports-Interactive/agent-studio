// Opt-in: what the window's start made of a server's registry and chats, for the port of it in the
// app's server with no window to be compared with (src-tauri/core/src/server/differential_tests.rs,
// docs/RUST-MIGRATION.md, ticket 8): registering this computer (`registerInstallation`), adding its
// CLIs' logins (`ensureEnvironmentConnections`), and what `restoreWorkspace` and the start's loop
// change in a chat (`runsOn`, `conversationLocation`), on registries and chats made at random.
//   SERVER_START_CASES_OUT=<file.jsonl> npx vitest run src/lib/server-start-cases.test.ts
//   SERVER_START_CASES=<file.jsonl> cargo test --manifest-path src-tauri/Cargo.toml \
//     -p agent-studio-core server::differential -- --ignored
import { afterEach, test, vi } from 'vitest';
import { appendFileSync, writeFileSync } from 'node:fs';
import { initialWorkspace, restoreWorkspace, type Conversation } from './domain';
import { registerInstallation, type Fleet, type Installation } from './fleet';
import {
  conversationLocation,
  ensureEnvironmentConnections,
  type LoginIdentities,
  type LoginIdentity,
} from './locations';
import { runsOn } from './transport';

const out = process.env.SERVER_START_CASES_OUT ?? '';
const CASES = Number(process.env.SERVER_START_CASES_COUNT ?? 3000);

afterEach(() => {
  vi.restoreAllMocks();
});

/** A seeded generator, so a run can be made again. */
function random(seed: number) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const below = (n: number) => Math.floor(next() * n);
  const pick = <T>(items: readonly T[]): T => items[below(items.length)];
  const chance = (p: number) => next() < p;
  return { below, pick, chance };
}
type Random = ReturnType<typeof random>;

const uuid = (kind: number, n: number) =>
  `${kind.toString(16).padStart(8, '0')}-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;
const providers = ['codex', 'claude', 'gemini'] as const;
const platforms = ['windows', 'macos', 'linux', 'wsl', 'preview'] as const;

function makeFleet(r: Random): Fleet {
  const computers = Array.from({ length: 1 + r.below(3) }, (_, i) => ({
    id: uuid(1, i),
    name: r.pick(['VPS', 'Desk', 'Laptop']),
  }));
  const environments: Fleet['environments'] = [];
  for (let i = 0; i < 1 + r.below(5); i++) {
    const platform = r.pick(platforms);
    const distribution = r.chance(0.5) ? r.pick(['Ubuntu', 'ubuntu', 'Debian']) : undefined;
    environments.push({
      id: uuid(2, i),
      computerId: r.chance(0.9) ? r.pick(computers).id : uuid(1, 99),
      name: r.pick(['Linux', 'WSL', 'Windows', 'WSL · Ubuntu']),
      platform,
      ...(distribution ? { distribution } : {}),
      ...(i > 0 && r.chance(0.4) ? { discoveredOn: environments[r.below(i)].id } : {}),
    });
  }
  const accounts = Array.from({ length: r.below(5) }, (_, i) => ({
    id: uuid(3, i),
    name: r.pick(['Work', 'Claude CLI login', 'Codex CLI login', 'Gemini CLI login', 'Personal']),
    provider: r.pick(providers),
    purpose: r.pick(['personal', 'work'] as const),
  }));
  const connections = Array.from({ length: r.below(6) }, (_, i) => ({
    id: uuid(4, i),
    environmentId: r.chance(0.9) ? r.pick(environments).id : uuid(2, 99),
    accountId: accounts.length && r.chance(0.9) ? r.pick(accounts).id : uuid(3, 99),
    profile: r.pick(['existing', 'isolated'] as const),
  }));
  return { computers, environments, accounts, connections };
}

function makeInstallation(r: Random, fleet: Fleet): Installation {
  const distribution = r.chance(0.4) ? r.pick(['Ubuntu', 'ubuntu', 'Arch', '']) : undefined;
  return {
    id: r.chance(0.6) ? r.pick(fleet.environments).id : uuid(2, 98),
    computerId: r.chance(0.5) ? r.pick(fleet.computers).id : uuid(1, 98),
    name: 'VPS',
    platform: r.pick(platforms),
    ...(distribution !== undefined ? { distribution } : {}),
  };
}

/** Ids made as `crypto.randomUUID` would, one after the other, for the app's to match. */
function countIds() {
  let made = 0;
  vi.spyOn(crypto, 'randomUUID').mockImplementation(
    () => uuid(0xf, ++made) as ReturnType<typeof crypto.randomUUID>,
  );
}

function makeChat(r: Random, fleet: Fleet): Conversation {
  const connection = () =>
    r.chance(0.7) && fleet.connections.length
      ? r.pick(fleet.connections).id
      : r.chance(0.5)
        ? uuid(4, 97)
        : undefined;
  const settings = (connectionId = connection()) => ({
    provider: 'claude' as const,
    model: '',
    reasoning: '' as const,
    instructions: '',
    ...(connectionId ? { connectionId } : {}),
  });
  const messages: Conversation['messages'] = [];
  const assistants: string[] = [];
  for (let i = 0; i < r.below(6); i++) {
    const id = uuid(5, i);
    if (r.chance(0.35)) {
      messages.push({
        id,
        role: 'user',
        blocks: [],
        status: 'complete',
        createdAt: '2026-12-20T14:00:00.000Z',
      });
      continue;
    }
    const status = r.pick(['complete', 'running', 'running', 'error', 'cancelled'] as const);
    messages.push({
      id,
      role: 'assistant',
      blocks: [],
      status,
      createdAt: '2026-12-20T14:00:00.000Z',
      ...(r.chance(0.85) ? { runId: uuid(6, i) } : {}),
      ...(r.chance(0.7) ? { settings: settings() } : {}),
      ...(assistants.length && r.chance(0.3) ? { tookOver: r.pick(assistants) } : {}),
      ...(r.chance(0.3) ? { backgroundWait: 1766239201000 } : {}),
      ...(r.chance(0.2) ? { resting: { revision: 1 } } : {}),
    });
    assistants.push(id);
  }
  const place = r.chance(0.6) && fleet.environments.length ? r.pick(fleet.environments) : undefined;
  return {
    id: uuid(7, 0),
    settings: settings(),
    title: 'A chat',
    ...(r.chance(0.6)
      ? { titleStatus: r.pick(['pending', 'generated', 'fallback'] as const) }
      : {}),
    createdAt: '2026-12-20T13:00:00.000Z',
    updatedAt: '2026-12-20T14:00:00.000Z',
    messages,
    ...(place
      ? {
          location: {
            computerId: place.computerId,
            environmentId: place.id,
            ...(r.chance(0.3) ? { executionEnvironmentId: r.pick(fleet.environments).id } : {}),
            path: r.pick(['', '/srv']),
          },
        }
      : {}),
  };
}

test.skipIf(!out)('a server start by the window’s rules', () => {
  writeFileSync(out, '');
  const write = (value: unknown) => appendFileSync(out, JSON.stringify(value) + '\n');
  let skipped = 0;
  for (let seed = 1; seed <= CASES; seed++) {
    const r = random(seed);
    const fleet = makeFleet(r);
    // Registering this computer.
    const installation = makeInstallation(r, fleet);
    const registered = structuredClone(fleet);
    registerInstallation(registered, installation);
    write({ rule: 'register', fleet, installation, after: registered });
    // Adding the logins of the CLIs found on an environment.
    const environmentId = r.chance(0.9) ? r.pick(fleet.environments).id : uuid(2, 96);
    const detected = providers.filter(() => r.chance(0.7));
    if (r.chance(0.5)) detected.reverse();
    const values: LoginIdentity[] = ['me@example.com', 'you@example.com', null, undefined, ''];
    const logins = new Map<string, LoginIdentity>();
    for (const environment of fleet.environments)
      for (const provider of providers) logins.set(`${environment.id} ${provider}`, r.pick(values));
    const connected = new Map(fleet.connections.map((c) => [c.id, r.pick(values)]));
    const identities: LoginIdentities = {
      login: (environment, provider) => logins.get(`${environment} ${provider}`),
      connection: (id) => connected.get(id),
    };
    countIds();
    const ensured = structuredClone(fleet);
    ensureEnvironmentConnections(ensured, environmentId, detected, identities);
    vi.restoreAllMocks();
    const named = (value: LoginIdentity) => (typeof value === 'string' && value ? value : null);
    write({
      rule: 'ensure',
      fleet,
      environmentId,
      detected,
      logins: [...logins].flatMap(([key, value]) =>
        named(value) ? [[...key.split(' '), value]] : [],
      ),
      connections: [...connected].flatMap(([id, value]) => (named(value) ? [[id, value]] : [])),
      after: ensured,
    });
    // What the start changes in a chat: a server's own replies it ran ended, a title still being
    // chosen, a folder for a chat that names none.
    const host = r.chance(0.8) ? r.pick(fleet.environments).id : uuid(2, 95);
    const live = new Set<string>();
    const chat = makeChat(r, fleet);
    for (const message of chat.messages)
      if (message.runId && r.chance(0.2)) live.add(message.runId);
    const after = structuredClone(fleet);
    const here: Installation = { ...installation, id: host };
    registerInstallation(after, here);
    let result: Conversation;
    try {
      const workspace = restoreWorkspace(
        {
          ...initialWorkspace(),
          fleet: structuredClone(fleet),
          conversations: [structuredClone(chat)],
        },
        {
          runsHere: (c, m, saved) => !(m.runId && live.has(m.runId)) && runsOn(saved, c, m, host),
        },
      );
      result = workspace.conversations[0];
    } catch {
      skipped++;
      continue;
    }
    if (!result.location) result.location = conversationLocation(result, after, here);
    write({
      rule: 'restore',
      chat,
      before: fleet,
      after,
      host,
      live: [...live],
      result: JSON.parse(JSON.stringify(result)),
    });
  }
  if (skipped > CASES / 10) throw new Error(`${skipped} chats the schema refused`);
});
