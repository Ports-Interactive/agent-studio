// Opt-in: merge scenarios built from a copy of real chats, each recorded with what mergeShared gave,
// for the app's port of the rules to be compared with (src-tauri/core/src/relay_sync/
// differential_tests.rs, docs/decisions/one-core.md). SYNC_CASES_REAL names a copy of an app data
// folder (its workspace.json, chats/, sync-state.json and sync-chats/, never the live ones),
// SYNC_CASES_OUT the file of cases, and SYNC_CASES_CHUNK an optional range of chats, smallest first:
//   SYNC_CASES_REAL=<copy> SYNC_CASES_OUT=<file.jsonl> npx vitest run src/lib/sync-cases.test.ts
//   RELAY_SYNC_CASES=<file.jsonl> cargo test --release -p agent-studio-core differential -- --ignored
// The largest chats take three scenarios each, and give cases of hundreds of megabytes.
import { test } from 'vitest';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { mergeShared, sharedChatSchema, sharedMetaSchema, type MergeOptions } from './sync';
import type { Conversation, Message } from './domain';

const dir = process.env.SYNC_CASES_REAL ?? '';
const out = process.env.SYNC_CASES_OUT ?? '';
const [from, to] = (process.env.SYNC_CASES_CHUNK ?? '0:100000').split(':').map(Number);
const clone = <T>(v: T): T => structuredClone(v);
const read = (folder: string, file: string) =>
  JSON.parse(readFileSync(join(dir, folder, file), 'utf8'));

test.skipIf(!dir || !out)('merge scenarios of real chats', { timeout: 0 }, () => {
  const workspace = JSON.parse(readFileSync(join(dir, 'workspace.json'), 'utf8'));
  const checkpoint = JSON.parse(readFileSync(join(dir, 'sync-state.json'), 'utf8'));
  const localMeta = sharedMetaSchema.parse(workspace.rest);
  const baseMeta = sharedMetaSchema.parse(checkpoint.rest.base);
  const based = new Map<string, string>(checkpoint.chats.map((c: any) => [c.id, c.file]));
  // Smallest first, so a chunk holds about as much as the next.
  const chats = [...workspace.chats].sort((a: any, b: any) => a.bytes - b.bytes).slice(from, to);
  writeFileSync(out, '');
  let cases = 0;
  const small = { fleet: { computers: [], environments: [], accounts: [], connections: [] } };
  const record = (
    base: Conversation | undefined,
    local: Conversation | undefined,
    remote: Conversation | undefined,
    meta: { base?: any; local?: any; remote?: any } = {},
    deadIds: Set<string> = new Set(),
  ) => {
    const dead: [string, string, boolean][] = [];
    const options: MergeOptions = {
      deadRun: (c: Conversation, m: Message) => {
        const r = deadIds.has(m.id);
        dead.push([c.id, m.id, r]);
        return r;
      },
    };
    const input = {
      base: { ...(meta.base ?? small), conversations: base ? [base] : [] },
      local: { ...(meta.local ?? small), conversations: local ? [local] : [] },
      remote: { ...(meta.remote ?? small), conversations: remote ? [remote] : [] },
    };
    let output: unknown, error: string | undefined;
    try {
      output = mergeShared(clone(input.base), clone(input.local), clone(input.remote), options);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
    // Written a part at a time: three copies of the largest chat are more text than one string holds.
    const workspace = (value: any) => {
      if (!value) return void appendFileSync(out, 'null');
      const { conversations, ...meta } = value;
      const head = JSON.stringify(meta);
      appendFileSync(out, head.slice(0, -1) + (head.length > 2 ? ',' : '') + '"conversations":[');
      (conversations as unknown[]).forEach((chat, index) => {
        if (index) appendFileSync(out, ',');
        appendFileSync(out, JSON.stringify(chat));
      });
      appendFileSync(out, ']}');
    };
    appendFileSync(out, '{"input":{"base":');
    workspace(input.base);
    appendFileSync(out, ',"local":');
    workspace(input.local);
    appendFileSync(out, ',"remote":');
    workspace(input.remote);
    appendFileSync(out, '},"dead":' + JSON.stringify(dead) + ',"received":[],"output":');
    workspace(output);
    appendFileSync(out, (error === undefined ? '' : ',"error":' + JSON.stringify(error)) + '}\n');
    cases++;
  };
  const lastReply = (c: Conversation) => {
    for (let i = c.messages.length - 1; i >= 0; i--)
      if (c.messages[i].role === 'assistant') return i;
    return -1;
  };
  // A later step of the chat's last reply: one more note, a later usage revision.
  const progressed = (c: Conversation): Conversation | undefined => {
    const i = lastReply(c);
    if (i < 0 || !c.messages[i].runId) return undefined;
    const copy = clone(c);
    const m = copy.messages[i];
    m.blocks = [
      ...m.blocks,
      { type: 'activity', text: 'One more step', progress: { id: 'qa-step', revision: 1 } },
    ];
    m.usage = { ...(m.usage ?? {}), revision: (m.usage?.revision ?? 0) + 1 };
    return copy;
  };
  // An earlier step: its last block not recorded yet.
  const earlier = (c: Conversation): Conversation | undefined => {
    const i = lastReply(c);
    if (i < 0 || !c.messages[i].runId || c.messages[i].blocks.length < 2) return undefined;
    const copy = clone(c);
    copy.messages[i].blocks = copy.messages[i].blocks.slice(0, -1);
    return copy;
  };
  for (const entry of chats) {
    const local = sharedChatSchema.parse(read('chats', entry.file));
    const file = based.get(entry.id);
    const base = file ? sharedChatSchema.parse(read('sync-chats', file)) : undefined;
    const at = base ?? local;
    // As each side now holds it.
    record(base, local, at);
    record(base, local, local);
    // The relay holds a later step of the reply, or an earlier one.
    const later = progressed(at);
    if (later) record(base, local, later);
    if (entry.bytes > 20_000_000) {
      record(base, local, undefined);
      continue;
    }
    const older = earlier(local);
    if (older) record(base, local, older);
    if (later) record(base, older ?? local, later);
    // One-sided changes on each side: archived there, renamed here.
    const archived = { ...clone(at), archived: !at.archived };
    const renamed = { ...clone(local), title: `${local.title} (renamed here)` };
    record(base, renamed, archived);
    // Renamed on both sides, and its settings changed there.
    record(base, renamed, { ...clone(at), title: `${at.title} (renamed there)` });
    record(base, local, {
      ...clone(at),
      settings: { ...at.settings, model: `${at.settings.model}-other` },
    });
    // Deleted there, or here while the relay's reply went on.
    record(base, local, undefined);
    if (later) record(base, undefined, later);
    record(base, undefined, at);
    // Another device sent a message there.
    const sent = clone(at);
    sent.messages.push({
      id: '00000000-0000-4000-8000-00000000a001',
      role: 'user',
      blocks: [{ type: 'markdown', text: 'From the phone' }],
      status: 'complete',
      createdAt: '2026-12-20T01:00:00.000Z',
    } as Message);
    sent.updatedAt = '2026-12-20T01:00:00.000Z';
    record(base, local, sent);
    // An older relay dropped the reasoning and questions of its replies.
    const stripped = clone(local);
    for (const m of stripped.messages) {
      m.blocks = m.blocks.filter((b) => b.type !== 'reasoning');
      delete m.questions;
    }
    record(local, local, stripped);
    record(stripped, stripped, local);
    // Rewound there: its history replaced.
    if (at.messages.length > 2) {
      const rewound = clone(at);
      rewound.historyRevision = (rewound.historyRevision ?? 0) + 1;
      rewound.messages = rewound.messages.slice(0, -2);
      record(base, local, rewound);
    }
    // A restart interrupted the reply here, which the relay holds as running.
    const i = lastReply(local);
    if (i >= 0 && local.messages[i].runId) {
      const stopped = clone(local);
      stopped.messages[i] = {
        ...stopped.messages[i],
        status: 'cancelled',
        error: 'This response was interrupted when the app closed.',
      };
      const running = clone(local);
      running.messages[i] = { ...running.messages[i], status: 'running' };
      running.messages[i].blocks = [
        ...running.messages[i].blocks,
        { type: 'markdown', text: ' and more' },
      ];
      record(base, stopped, running, {}, new Set([stopped.messages[i].id]));
      record(base, stopped, running);
    }
    // Unchanged on both sides but for the baseline.
    record(undefined, local, local);
    record(undefined, local, at);
  }
  // The settings: pinned there, snoozed here, a template on both sides.
  const remoteMeta = clone(baseMeta);
  remoteMeta.pins = [
    ...(remoteMeta.pins ?? []),
    { conversationId: '00000000-0000-4000-8000-00000000b001', at: '2026-12-20T02:00:00.000Z' },
  ];
  const changedLocal = clone(localMeta);
  changedLocal.snoozes = [
    ...(changedLocal.snoozes ?? []),
    { conversationId: '00000000-0000-4000-8000-00000000b002', at: '2026-12-20T02:00:00.000Z' },
  ];
  record(undefined, undefined, undefined, {
    base: baseMeta,
    local: changedLocal,
    remote: remoteMeta,
  });
  record(undefined, undefined, undefined, { base: baseMeta, local: localMeta, remote: baseMeta });
  record(undefined, undefined, undefined, { base: localMeta, local: localMeta, remote: baseMeta });
  console.log(`${cases} cases from ${chats.length} chats`);
});
