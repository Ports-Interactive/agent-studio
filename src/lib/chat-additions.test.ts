import { expect, it } from 'vitest';
import { withAdditions } from '../../scripts/chat-additions.ts';
import cases from '../../src-tauri/core/src/chat_additions/cases.json';

// The scripts read a chat and what a running reply added beside it as the app does: its own test reads these
// cases too (src-tauri/core/src/chat_additions/tests.rs).
it.each(cases)('reads $case as the app does', ({ own, lines, now }) => {
  expect(withAdditions(Buffer.from(own), Buffer.from(lines))).toEqual(now);
});
