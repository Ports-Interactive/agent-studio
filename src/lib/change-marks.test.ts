import { expect, it } from 'vitest';
import { createChangeMarks } from './change-marks';

it('starts with everything unsaved and unsynced', () => {
  const marks = createChangeMarks();
  expect(marks.unsaved()).toBe(true);
  expect(marks.takeUnsaved()).toBeUndefined();
  expect(marks.takeUnsynced()).toEqual({ chats: undefined, meta: true });
  expect(marks.unsaved()).toBe(false);
  expect(marks.takeUnsynced()).toEqual({ chats: new Set(), meta: false });
});

it('names one conversation for the next save and the next sync', () => {
  const marks = createChangeMarks();
  marks.takeUnsaved();
  marks.takeUnsynced();
  marks.chat('a');
  marks.chat('b');
  expect(marks.takeUnsaved()).toEqual(new Set(['a', 'b']));
  expect(marks.takeUnsynced()).toEqual({ chats: new Set(['a', 'b']), meta: false });
});

it('publishes what a reply the app records reports, which the app alone saves', () => {
  const touched: [string | undefined, string | undefined][] = [];
  const marks = createChangeMarks((chat, message) => touched.push([chat, message]));
  marks.takeUnsaved();
  marks.takeUnsynced();
  marks.recorded('a', 'reply');
  marks.recorded('b', 'call', true);
  expect(touched).toEqual([
    ['a', 'reply'],
    ['b', 'call'],
  ]);
  expect(marks.unsaved()).toBe(false);
  expect(marks.unsavedChat('a')).toBe(false);
  // Only a call's time moved on in b, which goes out without hurry.
  expect(marks.takeUnsynced()).toEqual({
    chats: new Set(['a']),
    meta: false,
    quiet: new Set(['b']),
  });
});

it('counts what a save took as unsaved until that save is written', () => {
  const marks = createChangeMarks();
  marks.takeUnsaved();
  // A message queued in a chat's settings, whose save waits behind a read of what the app synced.
  marks.meta();
  marks.chat('b');
  const first = marks.takeForSave();
  expect(first.chats).toEqual(new Set(['b']));
  expect(marks.unsaved()).toBe(false);
  expect([marks.unsavedIndex(), marks.unsavedChat('b'), marks.unsavedChat('c')]).toEqual([
    true,
    true,
    false,
  ]);
  // A save of every conversation keeps every one unsaved until it is written.
  marks.chat();
  const all = marks.takeForSave();
  expect(all.chats).toBeUndefined();
  expect(marks.unsavedChat('c')).toBe(true);
  all.written();
  expect([marks.unsavedIndex(), marks.unsavedChat('b'), marks.unsavedChat('c')]).toEqual([
    true,
    true,
    false,
  ]);
  first.written();
  expect([marks.unsavedIndex(), marks.unsavedChat('b')]).toEqual([false, false]);
  // One that failed leaves everything unsaved.
  marks.chat('a');
  const failed = marks.takeForSave();
  marks.failedSave();
  failed.written();
  expect([marks.unsavedIndex(), marks.unsavedChat('c')]).toEqual([true, true]);
});

it('marks everything when a change names no conversation', () => {
  const marks = createChangeMarks();
  marks.takeUnsaved();
  marks.takeUnsynced();
  marks.chat('a');
  marks.chat();
  marks.chat('b');
  expect(marks.takeUnsaved()).toBeUndefined();
  expect(marks.takeUnsynced()).toEqual({ chats: undefined, meta: true });
});

it('keeps settings apart from the conversations', () => {
  const marks = createChangeMarks();
  marks.takeUnsaved();
  marks.takeUnsynced();
  marks.meta();
  expect(marks.unsaved()).toBe(true);
  // The index carries the settings, so the save sends no conversation.
  expect(marks.takeUnsaved()).toEqual(new Set());
  expect(marks.takeUnsynced()).toEqual({ chats: new Set(), meta: true });
});

it('saves local and received data without publishing it', () => {
  const marks = createChangeMarks();
  marks.takeUnsaved();
  marks.takeUnsynced();
  marks.local();
  marks.received('a');
  expect(marks.unsaved()).toBe(true);
  expect(marks.takeUnsaved()).toEqual(new Set(['a']));
  expect(marks.takeUnsynced()).toEqual({ chats: new Set(), meta: false });
  marks.received();
  expect(marks.takeUnsaved()).toBeUndefined();
  expect(marks.takeUnsynced()).toEqual({ chats: new Set(), meta: false });
});

it('saves everything after a failed save', () => {
  const marks = createChangeMarks();
  marks.takeUnsaved();
  marks.chat('a');
  marks.takeUnsaved();
  marks.failedSave();
  expect(marks.unsaved()).toBe(true);
  expect(marks.takeUnsaved()).toBeUndefined();
});

it('hands unpublished changes back to the next sync', () => {
  const marks = createChangeMarks();
  marks.takeUnsynced();
  marks.chat('a');
  marks.meta();
  const taken = marks.takeUnsynced();
  // Changes made while that sync ran wait beside the ones it hands back.
  marks.chat('b');
  marks.restoreUnsynced(taken);
  expect(marks.takeUnsynced()).toEqual({ chats: new Set(['a', 'b']), meta: true });
  marks.restoreUnsynced({ chats: undefined, meta: false });
  expect(marks.takeUnsynced()).toEqual({ chats: undefined, meta: false });
});

it("keeps a running call's elapsed time apart from changes someone waits for", () => {
  const marks = createChangeMarks();
  marks.takeUnsaved();
  marks.takeUnsynced();
  marks.quiet('a', 'reply');
  marks.quiet('b', 'reply');
  // Saved like any change.
  expect(marks.takeUnsaved()).toEqual(new Set(['a', 'b']));
  // A conversation that changed otherwise too is published for that.
  marks.chat('b');
  const taken = marks.takeUnsynced();
  expect(taken).toEqual({ chats: new Set(['b']), meta: false, quiet: new Set(['a']) });
  // Handed back, it stays what it was.
  marks.restoreUnsynced(taken);
  expect(marks.takeUnsynced()).toEqual({
    chats: new Set(['b']),
    meta: false,
    quiet: new Set(['a']),
  });
  // A change that names nothing publishes everything anyway.
  marks.quiet('a', 'reply');
  marks.chat();
  expect(marks.takeUnsynced()).toEqual({ chats: undefined, meta: true });
});

it('tells which conversation and message each change touched', () => {
  const touched: [string | undefined, string | undefined][] = [];
  const marks = createChangeMarks((chat, message) => touched.push([chat, message]));
  marks.chat('a', 'reply');
  marks.quiet('a', 'reply');
  marks.received('b');
  marks.received();
  marks.chat('c');
  marks.chat();
  // Settings and this device's own choices touch no conversation.
  marks.meta();
  marks.local();
  expect(touched).toEqual([
    ['a', 'reply'],
    ['a', 'reply'],
    ['b', undefined],
    [undefined, undefined],
    ['c', undefined],
    [undefined, undefined],
  ]);
});

it('counts what a sync took as changed until it settles, and resumes from what was saved', () => {
  const marks = createChangeMarks();
  // Nothing is known at the start, nor while a sync publishes everything.
  expect(marks.pending().chats).toBeUndefined();
  expect(marks.takeUnsynced().chats).toBeUndefined();
  expect(marks.pending().chats).toBeUndefined();
  expect(marks.settleUnsynced()).toBe(true);
  expect(marks.pending()).toEqual({ chats: new Set(), meta: false });
  // Received data never counts.
  marks.chat('a');
  marks.received('b');
  marks.quiet('q', 'running');
  marks.takeUnsynced();
  // Taken but not yet published, it still counts, beside a change made meanwhile.
  marks.chat('c');
  expect(marks.pending()).toEqual({ chats: new Set(['a', 'q', 'c']), meta: false });
  expect(marks.settleUnsynced()).toBe(true);
  expect(marks.pending()).toEqual({ chats: new Set(['c']), meta: false });
  // Handed back unpublished, it counts again.
  marks.meta();
  marks.restoreUnsynced(marks.takeUnsynced());
  expect(marks.settleUnsynced()).toBe(true);
  expect(marks.pending()).toEqual({ chats: new Set(['c']), meta: true });
  // A sync that took nothing leaves nothing new to save.
  marks.takeUnsynced();
  expect(marks.settleUnsynced()).toBe(true);
  marks.takeUnsynced();
  expect(marks.settleUnsynced()).toBe(false);
  expect(marks.settleUnsynced()).toBe(false);
  // A change naming no conversation makes it unknown again.
  marks.chat();
  expect(marks.pending().chats).toBeUndefined();
  // A reload resumes from what its copy saved instead.
  marks.resume({ chats: ['x'], meta: true });
  expect(marks.pending()).toEqual({ chats: new Set(['x']), meta: true });
  expect(marks.takeUnsynced()).toEqual({ chats: new Set(['x']), meta: true });
});

it('saves what a start changed over the file its app holds, and syncs everything once', () => {
  const marks = createChangeMarks();
  // Nothing is known at the start: the first save would send every conversation.
  expect(marks.takeUnsaved()).toBeUndefined();
  const started = createChangeMarks();
  started.saved(['a', 'b']);
  expect(started.unsaved()).toBe(true);
  expect(started.takeUnsaved()).toEqual(new Set(['a', 'b']));
  // The first sync still compares every conversation.
  expect(started.pending().chats).toBeUndefined();
  expect(started.takeUnsynced()).toEqual({ chats: undefined, meta: true });
  // A start that changed nothing still saves the rest of the workspace.
  const unchanged = createChangeMarks();
  unchanged.saved([]);
  expect(unchanged.unsaved()).toBe(true);
  expect(unchanged.takeUnsaved()).toEqual(new Set());
  expect(unchanged.unsaved()).toBe(false);
  // Changes made meanwhile join them.
  const busy = createChangeMarks();
  busy.saved(['a']);
  busy.chat('c');
  expect(busy.takeUnsaved()).toEqual(new Set(['a', 'c']));
});
