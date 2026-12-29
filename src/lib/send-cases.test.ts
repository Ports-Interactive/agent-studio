// Opt-in: what the window's rules make of real chats for a run request, for the app's port of them to
// be compared with (src-tauri/core/src/sends/differential_tests.rs, docs/decisions/one-core.md).
// SEND_CASES_REAL names a copy of an app data folder (its workspace.json and chats/, never the live
// ones) and SEND_CASES_OUT the file of cases:
//   SEND_CASES_REAL=<copy> SEND_CASES_OUT=<file.jsonl> npx vitest run src/lib/send-cases.test.ts
//   SEND_CASES=<file.jsonl> SEND_CASES_CHATS=<copy>/chats cargo test --release -p agent-studio-core \
//     sends::differential -- --ignored
import { test } from 'vitest';
import { appendFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { historyFor, lastReplyOf, type Conversation } from './domain';
import { sharedChatSchema } from './sync';
import { estimatePromptTokens } from './usage';

const dir = process.env.SEND_CASES_REAL ?? '';
const out = process.env.SEND_CASES_OUT ?? '';

test.skipIf(!dir || !out)('run requests of real chats', { timeout: 0 }, () => {
  const workspace = JSON.parse(readFileSync(join(dir, 'workspace.json'), 'utf8'));
  writeFileSync(out, '');
  let cases = 0;
  const record = (file: string, conversation: Conversation, ended?: string) => {
    const { settings } = conversation;
    const history = historyFor(
      ended
        ? {
            ...conversation,
            messages: conversation.messages.map((m) =>
              m.id === ended ? { ...m, status: 'complete' as const } : m,
            ),
          }
        : conversation,
    );
    const answer = {
      history,
      lastReply: lastReplyOf(conversation) ?? null,
      accountSwitch:
        !!settings.connectionId &&
        conversation.messages.some(
          (m) =>
            m.role === 'assistant' &&
            !!m.settings?.connectionId &&
            m.settings.connectionId !== settings.connectionId,
        ),
      estimate: estimatePromptTokens(settings, history),
    };
    appendFileSync(
      out,
      JSON.stringify({ rule: 'request', file, ended: ended ?? null, settings, answer }) + '\n',
    );
    cases++;
  };
  for (const entry of workspace.chats as { file: string }[]) {
    // A chat the app saved again while its folder was copied.
    if (!existsSync(join(dir, 'chats', entry.file))) continue;
    const conversation = sharedChatSchema.parse(
      JSON.parse(readFileSync(join(dir, 'chats', entry.file), 'utf8')),
    );
    record(entry.file, conversation);
    // The same chat, its last unfinished reply handing over to the next message.
    const stopped = conversation.messages.findLast(
      (m) => m.role === 'assistant' && m.status !== 'complete',
    );
    if (stopped) record(entry.file, conversation, stopped.id);
  }
  console.log(`${cases} cases from ${workspace.chats.length} chats`);
});
